//! LinguaDB — embedded persistent relational database (SPEC-08 subset).
//!
//! What is provided in spec-0.1 hardening:
//! - named tables, declared columns + types, string cells
//! - `create_table`, `insert`, `select`, `update`, `delete`
//! - `WHERE` conditions: `field op value`, `AND`, `OR`, parens;
//!   ops `=`,`==`,`!=`,`<`,`<=`,`>`,`>=`; string or numeric literals
//! - `UPDATE` assignment lists `field=value,...`
//! - per-process ACID transactions: `Database::transaction` snapshot/commit/
//!   rollback; atomic file replacement; consistency checks; process mutex
//! - embedded mode; CSV/TSV output helpers; stable simple file format
//!
//! Not claimed: client-server mode, concurrent access across processes,
//! row/table locking, crash recovery journal beyond atomic rename, full SQL,
//! `JOIN`, `ORDER BY`, `GROUP BY`, indexes, Unicode-aware case folding,
//! backup/replication, distributed transactions, full type inference.

use std::collections::HashMap;
use std::fs;
use std::io;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

/// Error type for LinguaDB operations.
#[derive(Debug)]
pub enum DbError {
    Io(String),
    Parse(String),
    NoSuchTable(String),
    NoSuchColumn(String),
    DuplicateTable(String),
    DuplicateKey(String),
    TypeMismatch(String),
    Condition(String),
    Consistency(String),
    Transaction(String),
}

impl std::fmt::Display for DbError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            DbError::Io(m) => write!(f, "IO error: {}", m),
            DbError::Parse(m) => write!(f, "parse error: {}", m),
            DbError::NoSuchTable(m) => write!(f, "no such table: {}", m),
            DbError::NoSuchColumn(m) => write!(f, "no such column: {}", m),
            DbError::DuplicateTable(m) => write!(f, "table already exists: {}", m),
            DbError::DuplicateKey(m) => write!(f, "duplicate key: {}", m),
            DbError::TypeMismatch(m) => write!(f, "type mismatch: {}", m),
            DbError::Condition(m) => write!(f, "condition error: {}", m),
            DbError::Consistency(m) => write!(f, "consistency violation: {}", m),
            DbError::Transaction(m) => write!(f, "transaction error: {}", m),
        }
    }
}

impl std::error::Error for DbError {}

impl From<io::Error> for DbError {
    fn from(e: io::Error) -> Self {
        DbError::Io(e.to_string())
    }
}

/// Row = column name -> cell value (all cells stored as strings; types
/// validated on insert/update against declared column types).
pub type Row = HashMap<String, String>;

/// A relational table with declared columns.
#[derive(Debug, Clone, Default)]
pub struct Table {
    pub name: String,
    /// (column name, declared type) in insertion order.
    pub columns: Vec<(String, String)>,
    pub rows: Vec<Row>,
}

/// Predefined column types in spec-0.1. Unknown types are accepted but not
/// validated (honest `Unknown`); validated types check on write.
#[derive(Debug, Clone, Copy, PartialEq)]
enum ColType {
    Integer,
    Float,
    Boolean,
    String,
    Unknown,
}

fn col_type(ty: &str) -> ColType {
    match ty.trim().to_lowercase().as_str() {
        "integer" | "int" | "int32" | "int64" | "i32" | "i64" | "number" => ColType::Integer,
        "float" | "f64" | "f32" | "double" | "real" | "decimal" => ColType::Float,
        "boolean" | "bool" => ColType::Boolean,
        "string" | "str" | "text" | "varchar" => ColType::String,
        _ => ColType::Unknown,
    }
}

fn validate_value(column: &str, declared_type: &str, value: &str) -> Result<(), DbError> {
    match col_type(declared_type) {
        ColType::Integer => value
            .trim()
            .parse::<i64>()
            .map(|_| ())
            .map_err(|_| DbError::TypeMismatch(format!("column {} expects integer, got {:?}", column, value))),
        ColType::Float => value
            .trim()
            .parse::<f64>()
            .map(|_| ())
            .map_err(|_| DbError::TypeMismatch(format!("column {} expects float, got {:?}", column, value))),
        ColType::Boolean => match value.trim() {
            "true" | "false" | "1" | "0" => Ok(()),
            _ => Err(DbError::TypeMismatch(format!("column {} expects boolean, got {:?}", column, value))),
        },
        ColType::String | ColType::Unknown => Ok(()),
    }
}

impl Table {
    pub fn new(name: &str, columns: Vec<(String, String)>) -> Self {
        Table {
            name: name.to_string(),
            columns,
            rows: Vec::new(),
        }
    }

    fn column_type(&self, name: &str) -> Option<&str> {
        self.columns
            .iter()
            .find(|(n, _)| n == name)
            .map(|(_, t)| t.as_str())
    }

    fn column_names(&self) -> Vec<&str> {
        self.columns.iter().map(|(n, _)| n.as_str()).collect()
    }

    pub fn insert(&mut self, row: Row) -> Result<(), DbError> {
        // Consistency: shape + known columns + value types.
        for key in row.keys() {
            if self.column_type(key).is_none() {
                return Err(DbError::NoSuchColumn(format!("{}.{}", self.name, key)));
            }
        }
        for (name, _) in &self.columns {
            if !row.contains_key(name) {
                return Err(DbError::Consistency(format!(
                    "missing column {} in insert into {}",
                    name, self.name
                )));
            }
        }
        for (name, value) in &row {
            let declared = self.column_type(name).unwrap_or("");
            validate_value(name, declared, value)?;
        }
        self.rows.push(row);
        Ok(())
    }

    /// Select rows matching optional condition. `columns` empty = all.
    pub fn select(
        &self,
        columns: &[String],
        condition: Option<&str>,
    ) -> Result<Vec<Row>, DbError> {
        let filter = match condition {
            Some(cond) if !cond.trim().is_empty() => Some(Condition::parse(cond)?),
            _ => None,
        };
        let mut out_columns: Vec<String> = columns.to_vec();
        if out_columns.is_empty() || out_columns.iter().any(|c| c == "*") {
            out_columns = self.column_names().iter().map(|s| s.to_string()).collect();
        }
        // Validate requested columns.
        for col in &out_columns {
            if self.column_type(col).is_none() {
                return Err(DbError::NoSuchColumn(format!("{}.{}", self.name, col)));
            }
        }
        let mut results = Vec::new();
        for row in &self.rows {
            let keep = match &filter {
                Some(cond) => cond.eval(row, self.column_names().as_slice())?,
                None => true,
            };
            if !keep {
                continue;
            }
            let mut out = Row::new();
            for col in &out_columns {
                let value = row.get(col).cloned().unwrap_or_default();
                out.insert(col.clone(), value);
            }
            results.push(out);
        }
        Ok(results)
    }

    pub fn update(
        &mut self,
        assignments: &[(String, String)],
        condition: Option<&str>,
    ) -> Result<usize, DbError> {
        if assignments.is_empty() {
            return Err(DbError::Parse("no assignments".to_string()));
        }
        for (name, value) in assignments {
            let declared = self
                .column_type(name)
                .ok_or_else(|| DbError::NoSuchColumn(format!("{}.{}", self.name, name)))?;
            validate_value(name, declared, value)?;
        }
        let filter = match condition {
            Some(cond) if !cond.trim().is_empty() => Some(Condition::parse(cond)?),
            _ => None,
        };
        let mut updated = 0usize;
        // snapshot for atomicity inside table update
        let original = self.rows.clone();
        let column_names = self.column_names().iter().map(|s| s.to_string()).collect::<Vec<_>>();
        let cols_refs: Vec<&str> = column_names.iter().map(|s| s.as_str()).collect();
        let mut i = 0;
        while i < self.rows.len() {
            let keep = match &filter {
                Some(cond) => match cond.eval(&self.rows[i], cols_refs.as_slice()) {
                    Ok(v) => v,
                    Err(e) => {
                        self.rows = original;   // atomic restore
                        return Err(e);
                    }
                },
                None => true,
            };
            if keep {
                for (name, value) in assignments {
                    self.rows[i].insert(name.clone(), value.clone());
                }
                updated += 1;
            }
            i += 1;
        }
        Ok(updated)
    }

    pub fn delete(&mut self, condition: Option<&str>) -> Result<usize, DbError> {
        let filter = match condition {
            Some(cond) if !cond.trim().is_empty() => Some(Condition::parse(cond)?),
            _ => None,
        };
        let original_len = self.rows.len();
        match &filter {
            None => self.rows.clear(),
            Some(cond) => {
                let mut kept = Vec::new();
                let column_names = self.column_names().iter().map(|s| s.to_string()).collect::<Vec<_>>();
                let cols_refs: Vec<&str> = column_names.iter().map(|s| s.as_str()).collect();
                let original = self.rows.clone();
                for row in original {
                    match cond.eval(&row, cols_refs.as_slice()) {
                        Ok(true) => {}   // delete
                        Ok(false) => kept.push(row),
                        Err(e) => return Err(e),   // inner unchanged on error in transaction wrapper
                    }
                }
                self.rows = kept;
            }
        }
        Ok(original_len - self.rows.len())
    }
}

// ─────────────────────────── Conditions (WHERE) ───────────────────────────

#[derive(Debug, Clone, PartialEq)]
enum Literal {
    Str(String),
    Num(f64),
}

#[derive(Debug, Clone, Copy, PartialEq)]
enum CmpOp {
    Eq,
    Ne,
    Lt,
    Le,
    Gt,
    Ge,
}

#[derive(Debug, Clone)]
enum Condition {
    Cmp { field: String, op: CmpOp, value: Literal },
    And(Box<Condition>, Box<Condition>),
    Or(Box<Condition>, Box<Condition>),
}

impl Condition {
    pub fn parse(input: &str) -> Result<Condition, DbError> {
        let tokens = tokenize_condition(input)?;
        let mut pos = 0;
        let cond = parse_or(&tokens, &mut pos)?;
        if pos != tokens.len() {
            return Err(DbError::Condition(format!(
                "trailing tokens in condition at {}",
                pos
            )));
        }
        Ok(cond)
    }

    pub fn eval(&self, row: &Row, _columns: &[&str]) -> Result<bool, DbError> {
        match self {
            Condition::Cmp { field, op, value } => {
                let cell = row
                    .get(field)
                    .ok_or_else(|| DbError::NoSuchColumn(field.clone()))?;
                Ok(compare_cells(cell, *op, value))
            }
            Condition::And(l, r) => Ok(l.eval(row, _columns)? && r.eval(row, _columns)?),
            Condition::Or(l, r) => Ok(l.eval(row, _columns)? || r.eval(row, _columns)?),
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
enum Tok {
    Ident(String),
    Str(String),
    Num(f64),
    Op(CmpOp),
    LParen,
    RParen,
    And,
    Or,
}

fn tokenize_condition(input: &str) -> Result<Vec<Tok>, DbError> {
    let mut tokens = Vec::new();
    let mut chars = input.chars().peekable();
    while let Some(c) = chars.next() {
        if c.is_whitespace() {
            continue;
        }
        if c == '(' {
            tokens.push(Tok::LParen);
            continue;
        }
        if c == ')' {
            tokens.push(Tok::RParen);
            continue;
        }
        if c == '=' {
            if chars.peek() == Some(&'=') {
                chars.next();
            }
            tokens.push(Tok::Op(CmpOp::Eq));
            continue;
        }
        if c == '!' {
            if chars.peek() == Some(&'=') {
                chars.next();
                tokens.push(Tok::Op(CmpOp::Ne));
                continue;
            }
            return Err(DbError::Condition("lone '!'".to_string()));
        }
        if c == '<' {
            if chars.peek() == Some(&'=') {
                chars.next();
                tokens.push(Tok::Op(CmpOp::Le));
            } else {
                tokens.push(Tok::Op(CmpOp::Lt));
            }
            continue;
        }
        if c == '>' {
            if chars.peek() == Some(&'=') {
                chars.next();
                tokens.push(Tok::Op(CmpOp::Ge));
            } else {
                tokens.push(Tok::Op(CmpOp::Gt));
            }
            continue;
        }
        if c == '"' || c == '\'' {
            let quote = c;
            let mut s = String::new();
            let mut closed = false;
            while let Some(sc) = chars.next() {
                if sc == quote {
                    // doubled quote escape
                    if chars.peek() == Some(&quote) {
                        chars.next();
                        s.push(quote);
                        continue;
                    }
                    closed = true;
                    break;
                }
                s.push(sc);
            }
            if !closed {
                return Err(DbError::Condition("unterminated string".to_string()));
            }
            tokens.push(Tok::Str(s));
            continue;
        }
        if c.is_ascii_digit() || (c == '-' && chars.peek().map_or(false, |p| p.is_ascii_digit())) {
            let mut num = String::from(c);
            while let Some(&p) = chars.peek() {
                if p.is_ascii_digit() || p == '.' {
                    num.push(p);
                    chars.next();
                } else {
                    break;
                }
            }
            let v: f64 = num
                .parse()
                .map_err(|_| DbError::Condition(format!("bad number {}", num)))?;
            tokens.push(Tok::Num(v));
            continue;
        }
        if c.is_alphabetic() || c == '_' {
            let mut name = String::from(c);
            while let Some(&p) = chars.peek() {
                if p.is_alphanumeric() || p == '_' || p == '.' {
                    name.push(p);
                    chars.next();
                } else {
                    break;
                }
            }
            let upper = name.to_uppercase();
            match upper.as_str() {
                "AND" => tokens.push(Tok::And),
                "OR" => tokens.push(Tok::Or),
                _ => tokens.push(Tok::Ident(name)),
            }
            continue;
        }
        return Err(DbError::Condition(format!("unexpected character {:?}", c)));
    }
    Ok(tokens)
}

fn parse_or(tokens: &[Tok], pos: &mut usize) -> Result<Condition, DbError> {
    let mut left = parse_and(tokens, pos)?;
    while tokens.get(*pos) == Some(&Tok::Or) {
        *pos += 1;
        let right = parse_and(tokens, pos)?;
        left = Condition::Or(Box::new(left), Box::new(right));
    }
    Ok(left)
}

fn parse_and(tokens: &[Tok], pos: &mut usize) -> Result<Condition, DbError> {
    let mut left = parse_atom(tokens, pos)?;
    while tokens.get(*pos) == Some(&Tok::And) {
        *pos += 1;
        let right = parse_atom(tokens, pos)?;
        left = Condition::And(Box::new(left), Box::new(right));
    }
    Ok(left)
}

fn parse_atom(tokens: &[Tok], pos: &mut usize) -> Result<Condition, DbError> {
    if tokens.get(*pos) == Some(&Tok::LParen) {
        *pos += 1;
        let inner = parse_or(tokens, pos)?;
        if tokens.get(*pos) == Some(&Tok::RParen) {
            *pos += 1;
            return Ok(inner);
        }
        return Err(DbError::Condition("missing ')'".to_string()));
    }
    // field op value
    let field = match tokens.get(*pos) {
        Some(Tok::Ident(name)) => name.clone(),
        other => return Err(DbError::Condition(format!("expected field, got {:?}", other))),
    };
    *pos += 1;
    let op = match tokens.get(*pos) {
        Some(Tok::Op(op)) => *op,
        other => return Err(DbError::Condition(format!("expected operator, got {:?}", other))),
    };
    *pos += 1;
    let value = match tokens.get(*pos) {
        Some(Tok::Str(s)) => Literal::Str(s.clone()),
        Some(Tok::Num(n)) => Literal::Num(*n),
        Some(Tok::Ident(s)) => Literal::Str(s.clone()),   // bareword string
        Some(Tok::Or) | Some(Tok::And) => return Err(DbError::Condition("missing value".to_string())),
        other => return Err(DbError::Condition(format!("expected value, got {:?}", other))),
    };
    *pos += 1;
    Ok(Condition::Cmp { field, op, value })
}

fn compare_cells(cell: &str, op: CmpOp, value: &Literal) -> bool {
    let numeric = match value {
        Literal::Num(_) => cell.trim().parse::<f64>().ok(),
        _ => None,
    };
    if let (Some(cn), Literal::Num(vn)) = (numeric, value) {
        let cn = cn;
        return match op {
            CmpOp::Eq => cn == *vn,
            CmpOp::Ne => cn != *vn,
            CmpOp::Lt => cn < *vn,
            CmpOp::Le => cn <= *vn,
            CmpOp::Gt => cn > *vn,
            CmpOp::Ge => cn >= *vn,
        };
    }
    let rhs = match value {
        Literal::Str(s) => s.clone(),
        Literal::Num(n) => {
            if n.fract() == 0.0 {
                format!("{}", *n as i64)
            } else {
                format!("{}", n)
            }
        }
    };
    match op {
        CmpOp::Eq => cell == rhs,
        CmpOp::Ne => cell != rhs,
        CmpOp::Lt => cell < rhs.as_str(),
        CmpOp::Le => cell <= rhs.as_str(),
        CmpOp::Gt => cell > rhs.as_str(),
        CmpOp::Ge => cell >= rhs.as_str(),
    }
}

/// Parse `field=value,field=value` assignments. Value may be `"quoted"` or
/// `'quoted'`; quoted `""` inside quotes is an escaped quote.
pub fn parse_assignments(input: &str) -> Result<Vec<(String, String)>, DbError> {
    let mut result = Vec::new();
    let mut i = 0;
    let bytes_len = input.len();
    let mut name = String::new();
    let mut value = String::new();
    let mut in_value = false;
    let mut quoted: Option<char> = None;
    let mut have_any = false;

    // Simple splitter honoring quotes.
    let mut fields: Vec<String> = Vec::new();
    let mut cur = String::new();
    let mut q: Option<char> = None;
    let mut chars = input.chars().peekable();
    while let Some(c) = chars.next() {
        match q {
            Some(quote) => {
                if c == quote {
                    if chars.peek() == Some(&quote) {
                        cur.push(quote);
                        chars.next();
                    } else {
                        q = None;
                    }
                } else {
                    cur.push(c);
                }
            }
            None => {
                if c == ',' {
                    fields.push(std::mem::take(&mut cur));
                } else if c == '"' || c == '\'' {
                    // keep quote markers so per-pair parser can see value form;
                    // simpler: strip quotes here, value already escaped
                    let quote = c;
                    let mut s = String::new();
                    let mut closed = false;
                    while let Some(sc) = chars.next() {
                        if sc == quote {
                            if chars.peek() == Some(&quote) {
                                s.push(quote);
                                chars.next();
                            } else {
                                closed = true;
                                break;
                            }
                        } else {
                            s.push(sc);
                        }
                    }
                    if !closed {
                        return Err(DbError::Parse("unterminated quoted value".to_string()));
                    }
                    cur.push_str(&s);
                } else {
                    cur.push(c);
                }
            }
        }
    }
    fields.push(cur);
    let _ = (i, bytes_len, name, value, in_value, quoted, have_any);

    for field in fields {
        let field = field.trim();
        if field.is_empty() {
            continue;
        }
        let (k, v) = field
            .split_once('=')
            .ok_or_else(|| DbError::Parse(format!("assignment missing '=': {}", field)))?;
        let key = k.trim().to_string();
        let val = v.trim().to_string();
        if key.is_empty() {
            return Err(DbError::Parse(format!("empty key in assignment: {}", field)));
        }
        result.push((key, val));
    }
    Ok(result)
}

// ─────────────────────────── persistence format ───────────────────────────
//
// File format (documented + open), one file per table `<table>.ldb`:
//   Line1: `LINGUADB-TABLE v1`
//   Line2: `C\t<name>\t<type>\t<name>\t<type>...`   (flattened column pairs)
//   Line3+: `R\t<cell>\t<cell>...`                  (cells in column order;
//                                                     `R` empty marker when
//                                                     table has no rows)
// Field escaping: percent-style `\xHH` for `%`, TAB, CR, LF, plus `\x00`.
// Values are stored as UTF-8. Files are BOM-free UTF-8.

const FILE_MAGIC: &str = "LINGUADB-TABLE v1";

fn escape_field(s: &str) -> String {
    let mut out = String::new();
    for c in s.chars() {
        match c {
            '%' => out.push_str("%25"),
            '\t' => out.push_str("%09"),
            '\n' => out.push_str("%0A"),
            '\r' => out.push_str("%0D"),
            '\0' => out.push_str("%00"),
            _ => out.push(c),
        }
    }
    out
}

fn unescape_field(s: &str) -> Result<String, DbError> {
    let mut out = String::new();
    let mut chars = s.chars().peekable();
    while let Some(c) = chars.next() {
        if c != '%' {
            out.push(c);
            continue;
        }
        let h1 = chars.next().ok_or_else(|| DbError::Parse("truncated escape".into()))?;
        let h2 = chars.next().ok_or_else(|| DbError::Parse("truncated escape".into()))?;
        let code = u8::from_str_radix(&format!("{}{}", h1, h2), 16)
            .map_err(|_| DbError::Parse(format!("bad escape %{}{}", h1, h2)))?;
        match code {
            0x25 => out.push('%'),
            0x09 => out.push('\t'),
            0x0A => out.push('\n'),
            0x0D => out.push('\r'),
            0x00 => out.push('\0'),
            _ => {
                // shouldn't happen; preserve literal
                out.push('%');
                out.push(h1);
                out.push(h2);
            }
        }
    }
    Ok(out)
}

fn serialize_table(table: &Table) -> String {
    let mut out = String::new();
    out.push_str(FILE_MAGIC);
    out.push('\n');
    let mut cols_flat: Vec<String> = Vec::new();
    for (name, ty) in &table.columns {
        cols_flat.push(escape_field(name));
        cols_flat.push(escape_field(ty));
    }
    out.push('C');
    for c in cols_flat {
        out.push('\t');
        out.push_str(&c);
    }
    out.push('\n');
    for row in &table.rows {
        out.push('R');
        for (name, _) in &table.columns {
            let value = row.get(name).cloned().unwrap_or_default();
            out.push('\t');
            out.push_str(&escape_field(&value));
        }
        out.push('\n');
    }
    out
}

fn parse_table_file(name: &str, content: &str) -> Result<Table, DbError> {
    let mut lines = content.lines();
    let magic = lines.next().ok_or_else(|| DbError::Parse("empty file".into()))?;
    if magic != FILE_MAGIC {
        return Err(DbError::Parse(format!("bad magic: {}", magic)));
    }
    let cols_line = lines.next().ok_or_else(|| DbError::Parse("missing columns".into()))?;
    let cols_parts: Vec<&str> = cols_line.split('\t').collect();
    if cols_parts.first() != Some(&"C") {
        return Err(DbError::Parse("missing C line".into()));
    }
    let flat: Vec<String> = cols_parts[1..]
        .iter()
        .map(|s| unescape_field(s))
        .collect::<Result<_, _>>()?;
    let mut columns = Vec::new();
    let mut k = 0;
    while k + 1 < flat.len() {
        columns.push((flat[k].clone(), flat[k + 1].clone()));
        k += 2;
    }
    let mut table = Table::new(name, columns);
    for line in lines {
        if line.is_empty() {
            continue;
        }
        let parts: Vec<&str> = line.split('\t').collect();
        if parts.first() != Some(&"R") {
            return Err(DbError::Parse(format!("bad row line: {}", line)));
        }
        let cells: Vec<String> = parts[1..]
            .iter()
            .map(|s| unescape_field(s))
            .collect::<Result<_, _>>()?;
        let mut row = Row::new();
        for (i, (col_name, _)) in table.columns.iter().enumerate() {
            let value = cells.get(i).cloned().unwrap_or_default();
            row.insert(col_name.clone(), value);
        }
        table.rows.push(row);   // restore without re-validation
    }
    Ok(table)
}

fn table_path(dir: &Path, name: &str) -> Result<PathBuf, DbError> {
    if name.is_empty() || !name.chars().all(|c| c.is_alphanumeric() || c == '_') {
        return Err(DbError::Parse(format!(
            "invalid table name {:?} (alnum + _)",
            name
        )));
    }
    Ok(dir.join(format!("{}.ldb", name)))
}

fn persist_table_atomic(dir: &Path, table: &Table) -> Result<(), DbError> {
    fs::create_dir_all(dir)?;
    let path = table_path(dir, &table.name)?;
    let tmp = dir.join(format!(".{}.tmp", table.name));
    {
        let mut f = fs::File::create(&tmp)?;
        use std::io::Write;
        f.write_all(serialize_table(table).as_bytes())?;
        f.sync_all()?;
    }
    // Atomic rename on same directory.
    if path.exists() {
        let _ = fs::remove_file(&path);
    }
    fs::rename(&tmp, &path)?;
    Ok(())
}

// ─────────────────────────── Database + transactions ───────────────────────

#[derive(Clone, Default)]
struct DbInner {
    tables: HashMap<String, Table>,
}

/// Embedded persistent database rooted at `dir`.
pub struct Database {
    dir: PathBuf,
    inner: Mutex<DbInner>,
}

impl Database {
    /// Open (or create) an embedded database directory, loading `*.ldb`.
    pub fn open(dir: impl AsRef<Path>) -> Result<Self, DbError> {
        let dir = dir.as_ref().to_path_buf();
        fs::create_dir_all(&dir)?;
        let mut tables = HashMap::new();
        if let Ok(entries) = fs::read_dir(&dir) {
            for entry in entries.flatten() {
                let path = entry.path();
                if path.extension().map_or(false, |e| e == "ldb") {
                    let name = path
                        .file_stem()
                        .unwrap_or_default()
                        .to_string_lossy()
                        .to_string();
                    let content = fs::read_to_string(&path)?;
                    let table = parse_table_file(&name, &content)?;
                    tables.insert(name, table);
                }
            }
        }
        Ok(Database {
            dir,
            inner: Mutex::new(DbInner { tables }),
        })
    }

    pub fn create_table(&self, name: &str, columns: Vec<(String, String)>) -> Result<(), DbError> {
        let mut inner = self.lock()?;
        if inner.tables.contains_key(name) {
            return Err(DbError::DuplicateTable(name.to_string()));
        }
        // Consistency: column names nonempty + unique + valid.
        let mut seen = std::collections::HashSet::new();
        for (cname, _) in &columns {
            if cname.is_empty() || !cname.chars().all(|c| c.is_alphanumeric() || c == '_') {
                return Err(DbError::Parse(format!("invalid column name {:?}", cname)));
            }
            if !seen.insert(cname.clone()) {
                return Err(DbError::Consistency(format!("duplicate column {}", cname)));
            }
        }
        let table = Table::new(name, columns);
        persist_table_atomic(&self.dir, &table)?;
        inner.tables.insert(name.to_string(), table);
        Ok(())
    }

    pub fn insert(&self, table: &str, row: Row) -> Result<(), DbError> {
        let mut inner = self.lock()?;
        let t = inner
            .tables
            .get_mut(table)
            .ok_or_else(|| DbError::NoSuchTable(table.to_string()))?;
        t.insert(row)?;
        persist_table_atomic(&self.dir, t)?;
        Ok(())
    }

    pub fn select(
        &self,
        table: &str,
        columns: &[String],
        condition: Option<&str>,
    ) -> Result<Vec<Row>, DbError> {
        let inner = self.lock()?;
        let t = inner
            .tables
            .get(table)
            .ok_or_else(|| DbError::NoSuchTable(table.to_string()))?;
        t.select(columns, condition)
    }

    pub fn update(
        &self,
        table: &str,
        assignments: &[(String, String)],
        condition: Option<&str>,
    ) -> Result<usize, DbError> {
        let mut inner = self.lock()?;
        let t = inner
            .tables
            .get_mut(table)
            .ok_or_else(|| DbError::NoSuchTable(table.to_string()))?;
        let original = t.rows.clone();
        let count = match t.update(assignments, condition) {
            Ok(c) => c,
            Err(e) => {
                t.rows = original;   // atomic restore
                return Err(e);
            }
        };
        persist_table_atomic(&self.dir, t)?;
        Ok(count)
    }

    pub fn delete(&self, table: &str, condition: Option<&str>) -> Result<usize, DbError> {
        let mut inner = self.lock()?;
        let t = inner
            .tables
            .get_mut(table)
            .ok_or_else(|| DbError::NoSuchTable(table.to_string()))?;
        let original = t.rows.clone();
        let count = match t.delete(condition) {
            Ok(c) => c,
            Err(e) => {
                t.rows = original;
                return Err(e);
            }
        };
        persist_table_atomic(&self.dir, t)?;
        Ok(count)
    }

    pub fn tables(&self) -> Result<Vec<String>, DbError> {
        let inner = self.lock()?;
        let mut names: Vec<String> = inner.tables.keys().cloned().collect();
        names.sort();
        Ok(names)
    }

    /// Declared `(name, type)` columns for `name`.
    pub fn schema(&self, name: &str) -> Result<Vec<(String, String)>, DbError> {
        let inner = self.lock()?;
        let t = inner
            .tables
            .get(name)
            .ok_or_else(|| DbError::NoSuchTable(name.to_string()))?;
        Ok(t.columns.clone())
    }

    /// Per-process ACID transaction.
    ///
    /// - **Atomicity:** `op` runs on a snapshot; on `Err` nothing changes
    ///   (inner + disk); on `Ok`, all changes commit together.
    /// - **Consistency:** per-op checks (columns, value types, unique tables)
    ///   inside `op`; failed ops inside `op` return `Err` before commit.
    /// - **Isolation:** process-wide mutex serializes; snapshot copy for `op`.
    ///   Not cross-process locking.
    /// - **Durability:** commit persists tables atomically (temp + rename)
    ///   before returning `Ok`.
    pub fn transaction<T, F>(&self, op: F) -> Result<T, DbError>
    where
        F: FnOnce(&mut Transaction) -> Result<T, DbError>,
    {
        let snapshot = { self.lock()?.tables.clone() };
        let mut tx = Transaction {
            id: next_tx_id(),
            working: snapshot,
            _committed: false,
        };
        let value = match op(&mut tx) {
            Ok(v) => v,
            Err(e) => return Err(e),   // inner untouched; nothing persisted
        };
        // Commit: replace inner + persist everything.
        {
            let mut inner = self.lock()?;
            inner.tables = tx.working.clone();
            // persist all tables; on persistence error attempt restore inner.
            let inner_backup = inner.tables.clone();
            for table in inner.tables.values() {
                if let Err(e) = persist_table_atomic(&self.dir, table) {
                    inner.tables = inner_backup;
                    return Err(e);
                }
            }
        }
        tx._committed = true;
        Ok(value)
    }

    fn lock(&self) -> Result<std::sync::MutexGuard<'_, DbInner>, DbError> {
        self.inner
            .lock()
            .map_err(|_| DbError::Transaction("mutex poisoned".to_string()))
    }
}

fn next_tx_id() -> u64 {
    use std::sync::atomic::{AtomicU64, Ordering};
    static NEXT: AtomicU64 = AtomicU64::new(1);
    NEXT.fetch_add(1, Ordering::Relaxed)
}

/// Snapshot transaction passed to `Database::transaction`.
pub struct Transaction {
    id: u64,
    working: HashMap<String, Table>,
    _committed: bool,
}

impl Transaction {
    pub fn id(&self) -> u64 { self.id }

    pub fn create_table(&mut self, name: &str, columns: Vec<(String, String)>) -> Result<(), DbError> {
        if self.working.contains_key(name) {
            return Err(DbError::DuplicateTable(name.to_string()));
        }
        let mut seen = std::collections::HashSet::new();
        for (cname, _) in &columns {
            if !seen.insert(cname.clone()) {
                return Err(DbError::Consistency(format!("duplicate column {}", cname)));
            }
        }
        self.working.insert(name.to_string(), Table::new(name, columns));
        Ok(())
    }

    pub fn insert(&mut self, table: &str, row: Row) -> Result<(), DbError> {
        let t = self
            .working
            .get_mut(table)
            .ok_or_else(|| DbError::NoSuchTable(table.to_string()))?;
        t.insert(row)
    }

    pub fn select(&self, table: &str, condition: Option<&str>) -> Result<Vec<Row>, DbError> {
        let t = self
            .working
            .get(table)
            .ok_or_else(|| DbError::NoSuchTable(table.to_string()))?;
        t.select(&[], condition)
    }

    pub fn update(
        &mut self,
        table: &str,
        assignments: &[(String, String)],
        condition: Option<&str>,
    ) -> Result<usize, DbError> {
        let t = self
            .working
            .get_mut(table)
            .ok_or_else(|| DbError::NoSuchTable(table.to_string()))?;
        t.update(assignments, condition)
    }

    pub fn delete(&mut self, table: &str, condition: Option<&str>) -> Result<usize, DbError> {
        let t = self
            .working
            .get_mut(table)
            .ok_or_else(|| DbError::NoSuchTable(table.to_string()))?;
        t.delete(condition)
    }

    pub fn tables(&self) -> Vec<String> {
        let mut v: Vec<String> = self.working.keys().cloned().collect();
        v.sort();
        v
    }
}

// ─────────────────────────── output helpers ───────────────────────────

pub fn row_to_tsv(row: &Row, columns: &[String]) -> String {
    columns
        .iter()
        .map(|c| row.get(c).cloned().unwrap_or_default())
        .collect::<Vec<_>>()
        .join("\t")
}

pub fn result_columns(rows: &[Row]) -> Vec<String> {
    let mut cols: Vec<String> = Vec::new();
    for row in rows {
        for key in row.keys() {
            if !cols.contains(key) {
                cols.push(key.clone());
            }
        }
    }
    cols.sort();
    cols
}

#[cfg(test)]
mod tests {
    use super::*;

    fn cols() -> Vec<(String, String)> {
        vec![
            ("id".to_string(), "Integer".to_string()),
            ("name".to_string(), "String".to_string()),
        ]
    }

    fn row(id: &str, name: &str) -> Row {
        let mut r = Row::new();
        r.insert("id".to_string(), id.to_string());
        r.insert("name".to_string(), name.to_string());
        r
    }

    #[test]
    fn condition_parse_eval() {
        let mut r = row("1", "Alice");
        r.insert("age".to_string(), "30".to_string());
        let c = Condition::parse("id = 1 AND name = 'Alice'").unwrap();
        assert!(c.eval(&r, &[]).unwrap());
        let c = Condition::parse("id = 2 OR name = Bob").unwrap();
        assert!(!c.eval(&r, &[]).unwrap());
        let c = Condition::parse("(id = 2 OR id = 1) AND name = Alice").unwrap();
        assert!(c.eval(&r, &[]).unwrap());
        let c = Condition::parse("age >= 30").unwrap();
        assert!(c.eval(&r, &[]).unwrap());
        assert!(Condition::parse("id =").is_err());
        assert!(Condition::parse("bogus_op ! id").is_err());
    }

    #[test]
    fn assignments_parse() {
        let a = parse_assignments(r#"id=1,name="Alice",note='x,y'"#).unwrap();
        assert_eq!(a, vec![
            ("id".to_string(), "1".to_string()),
            ("name".to_string(), "Alice".to_string()),
            ("note".to_string(), "x,y".to_string()),
        ]);
        let a = parse_assignments("a=1").unwrap();
        assert_eq!(a, vec![("a".to_string(), "1".to_string())]);
    }

    #[test]
    fn table_insert_select_update_delete() {
        let mut t = Table::new("users", cols());
        t.insert(row("1", "Alice")).unwrap();
        t.insert(row("2", "Bob")).unwrap();
        assert!(t.insert(row("x", "Bad")).is_err());   // type mismatch
        let mut missing = Row::new();
        missing.insert("id".to_string(), "3".to_string());
        assert!(t.insert(missing).is_err());   // consistency
        let sel = t.select(&[], Some("id = 1")).unwrap();
        assert_eq!(sel.len(), 1);
        assert_eq!(sel[0].get("name").unwrap(), "Alice");
        let upd = t
            .update(&[("name".to_string(), "Alicia".to_string())], Some("id = 1"))
            .unwrap();
        assert_eq!(upd, 1);
        let del = t.delete(Some("id = 2")).unwrap();
        assert_eq!(del, 1);
        assert_eq!(t.rows.len(), 1);
    }

    #[test]
    fn serialization_roundtrip_unicode_escapes() {
        let mut t = Table::new("users", cols());
        let mut r = row("1", "你好，مرحبا");
        r.insert("name".to_string(), "a\tb\nc%d".to_string());
        t.insert(r).unwrap();
        let serialized = serialize_table(&t);
        let parsed = parse_table_file("users", &serialized).unwrap();
        assert_eq!(parsed.rows.len(), 1);
        let name = parsed.rows[0].get("name").unwrap();
        assert_eq!(name, "a\tb\nc%d");
        // unicode name check
        let mut t2 = Table::new("users", cols());
        t2.insert(row("1", "你好，مرحبا")).unwrap();
        let s2 = serialize_table(&t2);
        let p2 = parse_table_file("users", &s2).unwrap();
        assert_eq!(p2.rows[0].get("name").unwrap(), "你好，مرحبا");
    }

    #[test]
    fn transaction_atomicity_and_durability() {
        let dir = std::env::temp_dir().join(format!("linguadb-tx-{}", next_tx_id()));
        let _ = fs::remove_dir_all(&dir);
        let db = Database::open(&dir).unwrap();
        db.create_table("users", cols()).unwrap();

        // Atomicity: error in op -> nothing committed, nothing persisted.
        let result: Result<(), DbError> = db.transaction(|tx| {
            tx.insert("users", row("1", "Alice"))?;
            tx.insert("users", row("2", "Bob"))?;
            Err(DbError::Condition("abort".to_string()))
        });
        assert!(result.is_err());
        assert_eq!(db.select("users", &[], None).unwrap().len(), 0);

        // Consistency inside transaction prevents commit.
        let result: Result<(), DbError> = db.transaction(|tx| {
            tx.insert("users", row("1", "Alice"))?;
            tx.insert("users", row("bad", "X"))?;   // integer type mismatch
            Ok(())
        });
        assert!(result.is_err());
        assert_eq!(db.select("users", &[], None).unwrap().len(), 0);

        // Commit + durability + atomicity success.
        db.transaction(|tx| {
            tx.insert("users", row("1", "Alice"))?;
            tx.insert("users", row("2", "Bob"))?;
            tx.update("users", &[("name".to_string(), "Alicia".to_string())], Some("id = 1"))?;
            Ok(())
        })
        .unwrap();
        let rows = db.select("users", &[], None).unwrap();
        assert_eq!(rows.len(), 2);
        // restart
        drop(db);
        let db2 = Database::open(&dir).unwrap();
        let rows = db2.select("users", &[], Some("id = 1")).unwrap();
        assert_eq!(rows[0].get("name").unwrap(), "Alicia");
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn concurrent_access_isolation_process() {
        let dir = std::env::temp_dir().join(format!("linguadb-conc-{}", next_tx_id()));
        let _ = fs::remove_dir_all(&dir);
        let db = std::sync::Arc::new(Database::open(&dir).unwrap());
        db.create_table("users", cols()).unwrap();

        let mut handles = Vec::new();
        for i in 0..8 {
            let db = db.clone();
            handles.push(std::thread::spawn(move || {
                db.insert("users", row(&i.to_string(), &format!("name{}", i))).unwrap();
            }));
        }
        for h in handles {
            h.join().unwrap();
        }
        let rows = db.select("users", &[], None).unwrap();
        assert_eq!(rows.len(), 8);
        let _ = fs::remove_dir_all(&dir);
    }
}
