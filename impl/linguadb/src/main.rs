//! `linguadb` CLI — embedded persistent LinguaDB (SPEC-08 subset).
//!
//! Commands:
//!   linguadb create <table> [col:type,...]
//!   linguadb insert <table> <key=value,key=value,...>
//!   linguadb select <table> [condition]
//!   linguadb update <table> <key=value,key=value,...> [condition]
//!   linguadb delete <table> [condition]
//!   linguadb tables
//!   linguadb schema <table>
//!   linguadb version
//!
//! Conditions: `field = value`, `!=`, `<`, `<=`, `>`, `>=`, `AND`, `OR`,
//! parens; `'quoted'`/`"quoted"`/number values. Values are strings; integer/
//! float/bool columns are validated on write.
//!
//! Database directory: `$LINGUADB_DIR` or `./linguadb-data`.

use std::env;
use std::path::PathBuf;
use std::process::ExitCode;

use linguadb::{parse_assignments, Database, DbError, Row};

fn main() -> ExitCode {
    let args: Vec<String> = env::args().collect();
    if args.len() < 2 {
        usage();
        return ExitCode::FAILURE;
    }

    let result = match args[1].as_str() {
        "version" => {
            println!("linguadb 0.1.0");
            println!("format: LINGUADB-TABLE v1");
            println!("mode: embedded persistent");
            Ok(())
        }
        "create" => cmd_create(&args[2..]),
        "insert" => cmd_insert(&args[2..]),
        "select" => cmd_select(&args[2..]),
        "update" => cmd_update(&args[2..]),
        "delete" => cmd_delete(&args[2..]),
        "tables" => cmd_tables(&args[2..]),
        "schema" => cmd_schema(&args[2..]),
        _ => {
            eprintln!("Unknown command: {}", args[1]);
            usage();
            return ExitCode::FAILURE;
        }
    };

    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("error: {}", e);
            ExitCode::FAILURE
        }
    }
}

fn usage() {
    eprintln!("Usage: linguadb <command> [args...]");
    eprintln!("Commands: create, insert, select, update, delete, tables, schema, version");
    eprintln!("  create <table> [col:type,...]");
    eprintln!("  insert <table> <key=value,...>");
    eprintln!("  select <table> [condition]");
    eprintln!("  update <table> <key=value,...> [condition]");
    eprintln!("  delete <table> [condition]");
}

fn db_dir() -> PathBuf {
    env::var("LINGUADB_DIR")
        .map(PathBuf::from)
        .unwrap_or_else(|_| PathBuf::from("linguadb-data"))
}

fn open_db() -> Result<Database, DbError> {
    Database::open(db_dir())
}

fn cmd_create(args: &[String]) -> Result<(), DbError> {
    if args.is_empty() {
        return Err(DbError::Parse("usage: create <table> [col:type,...]".to_string()));
    }
    let table = &args[0];
    let mut columns: Vec<(String, String)> = Vec::new();
    if let Some(cols_str) = args.get(1) {
        for pair in cols_str.split(',') {
            let pair = pair.trim();
            if pair.is_empty() {
                continue;
            }
            let (name, ty) = match pair.split_once(':') {
                Some((n, t)) => (n.trim(), t.trim()),
                None => (pair, "String"),
            };
            columns.push((name.to_string(), ty.to_string()));
        }
    }
    let db = open_db()?;
    db.create_table(table, columns)?;
    println!("Table created successfully: {}", table);
    Ok(())
}

fn cmd_insert(args: &[String]) -> Result<(), DbError> {
    if args.len() < 2 {
        return Err(DbError::Parse("usage: insert <table> <key=value,...>".to_string()));
    }
    let table = &args[0];
    let assignments = parse_assignments(&args[1])?;
    let schema = open_db()?.schema(table)?;
    let mut row = Row::new();
    for (k, v) in assignments {
        row.insert(k, v);
    }
    // Fill missing columns with empty strings so that `Database::insert`
    // (which requires all columns) can validate types properly.
    for (name, _) in &schema {
        if !row.contains_key(name) {
            row.insert(name.clone(), String::new());
        }
    }
    let db = open_db()?;
    db.insert(table, row)?;
    println!("Inserted into {}", table);
    Ok(())
}

fn cmd_select(args: &[String]) -> Result<(), DbError> {
    if args.is_empty() {
        return Err(DbError::Parse("usage: select <table> [condition]".to_string()));
    }
    let table = &args[0];
    let condition = args.get(1).map(|s| s.as_str()).filter(|s| !s.trim().is_empty());
    let db = open_db()?;
    let schema = db.schema(table)?;
    let columns: Vec<String> = schema.iter().map(|(n, _)| n.clone()).collect();
    let rows = db.select(table, &[], condition)?;
    // header
    println!("{}", columns.join("\t"));
    for row in &rows {
        let cells: Vec<String> = columns
            .iter()
            .map(|c| row.get(c).cloned().unwrap_or_default())
            .collect();
        println!("{}", cells.join("\t"));
    }
    println!("({} row(s))", rows.len());
    Ok(())
}

fn cmd_update(args: &[String]) -> Result<(), DbError> {
    if args.len() < 2 {
        return Err(DbError::Parse("usage: update <table> <key=value,...> [condition]".to_string()));
    }
    let table = &args[0];
    let assignments = parse_assignments(&args[1])?;
    let condition = args.get(2).map(|s| s.as_str()).filter(|s| !s.trim().is_empty());
    let db = open_db()?;
    let count = db.update(table, &assignments, condition)?;
    println!("Updated {} row(s)", count);
    Ok(())
}

fn cmd_delete(args: &[String]) -> Result<(), DbError> {
    if args.is_empty() {
        return Err(DbError::Parse("usage: delete <table> [condition]".to_string()));
    }
    let table = &args[0];
    let condition = args.get(1).map(|s| s.as_str()).filter(|s| !s.trim().is_empty());
    let db = open_db()?;
    let count = db.delete(table, condition)?;
    println!("Deleted {} row(s)", count);
    Ok(())
}

fn cmd_tables(_args: &[String]) -> Result<(), DbError> {
    let db = open_db()?;
    let tables = db.tables()?;
    if tables.is_empty() {
        println!("(no tables)");
    } else {
        for t in tables {
            println!("{}", t);
        }
    }
    Ok(())
}

fn cmd_schema(args: &[String]) -> Result<(), DbError> {
    if args.is_empty() {
        return Err(DbError::Parse("usage: schema <table>".to_string()));
    }
    let db = open_db()?;
    let schema = db.schema(&args[0])?;
    for (name, ty) in schema {
        println!("{}\t{}", name, ty);
    }
    Ok(())
}
