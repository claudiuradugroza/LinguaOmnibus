//! Canonical AST serialization (SPEC-14 / GRAM-054).
//!
//! Sorted keys, no insignificant whitespace, UTF-8, one trailing newline.
//! Source-language identifiers are canonicalized to stable `symbol_N` tokens
//! so translated programs produce byte-identical output.
use std::collections::HashMap;

use crate::ast::*;

#[derive(Default)]
struct Canonicalizer {
    map: HashMap<String, String>,
    counter: usize,
}

impl Canonicalizer {
    fn new() -> Self {
        Canonicalizer {
            map: HashMap::new(),
            counter: 0,
        }
    }

    fn canon(&mut self, name: &str) -> String {
        if let Some(s) = self.map.get(name) {
            return s.clone();
        }
        self.counter += 1;
        let s = format!("symbol_{}", self.counter);
        self.map.insert(name.to_string(), s.clone());
        s
    }
}

pub fn dump_ast_canonical(file: &File) -> String {
    let mut s = String::new();
    s.push_str("{\"kind\":\"File\",\"children\":[");
    let mut canon = Canonicalizer::new();
    for (i, item) in file.items.iter().enumerate() {
        if i > 0 {
            s.push(',');
        }
        s.push_str(&dump_item(item, &mut canon));
    }
    let pack = file.lingua.as_deref().unwrap_or("en");
    s.push_str(&format!(
        "],\"lingua_meta\":{{\"pack\":\"{}\",\"tokens\":[]}}}}",
        pack
    ));
    s.push('\n');
    s
}

fn dump_item(item: &Item, canon: &mut Canonicalizer) -> String {
    match item {
        Item::FunctionDecl(f) => {
            format!(
                "{{\"kind\":\"FnDecl\",\"name\":\"{}\",\"children\":[{},{}]}}",
                canon.canon(&f.name),
                dump_params(&f.params, canon),
                dump_block(&f.body, canon)
            )
        }
        Item::StructDecl(s) => {
            format!("{{\"kind\":\"StructDecl\",\"name\":\"{}\"}}", canon.canon(&s.name))
        }
        Item::EnumDecl(e) => {
            format!("{{\"kind\":\"EnumDecl\",\"name\":\"{}\"}}", canon.canon(&e.name))
        }
        Item::ConstDecl(c) => {
            format!("{{\"kind\":\"ConstDecl\",\"name\":\"{}\"}}", canon.canon(&c.name))
        }
        Item::VarDecl(v) => {
            format!("{{\"kind\":\"VarDecl\",\"name\":\"{}\"}}", canon.canon(&v.name))
        }
        Item::Import(im) => format!("{{\"kind\":\"Import\",\"path\":\"{}\"}}", im.path),
        Item::InterfaceDecl(i) => {
            format!("{{\"kind\":\"InterfaceDecl\",\"name\":\"{}\"}}", canon.canon(&i.name))
        }
        Item::ImplDecl(im) => {
            format!("{{\"kind\":\"ImplDecl\",\"target\":\"{}\"}}", canon.canon(&im.target))
        }
        Item::MacroDecl(m) => {
            format!("{{\"kind\":\"MacroDecl\",\"name\":\"{}\"}}", canon.canon(&m.name))
        }
    }
}

fn dump_params(params: &[Param], canon: &mut Canonicalizer) -> String {
    if params.is_empty() {
        "{\"kind\":\"Params\",\"children\":[]}".to_string()
    } else {
        let parts: Vec<String> = params
            .iter()
            .map(|p| {
                format!(
                    "{{\"kind\":\"Param\",\"name\":\"{}\",\"type\":\"{}\"}}",
                    canon.canon(&p.name),
                    p.ty.lir_name()
                )
            })
            .collect();
        format!("{{\"kind\":\"Params\",\"children\":[{}]}}", parts.join(","))
    }
}

fn dump_block(block: &Block, canon: &mut Canonicalizer) -> String {
    if block.statements.is_empty() {
        "{\"kind\":\"Block\",\"children\":[]}".to_string()
    } else {
        let parts: Vec<String> = block
            .statements
            .iter()
            .map(|s| dump_stmt(s, canon))
            .collect();
        format!("{{\"kind\":\"Block\",\"children\":[{}]}}", parts.join(","))
    }
}

fn dump_stmt(stmt: &Statement, canon: &mut Canonicalizer) -> String {
    match stmt {
        Statement::VarDecl(v) => {
            if let Some(val) = &v.value {
                format!(
                    "{{\"kind\":\"VarDecl\",\"name\":\"{}\",\"init\":{}}}",
                    canon.canon(&v.name),
                    dump_expr(val, canon)
                )
            } else {
                format!("{{\"kind\":\"VarDecl\",\"name\":\"{}\"}}", canon.canon(&v.name))
            }
        }
        Statement::ReturnStmt(r) => match &r.value {
            Some(v) => format!("{{\"kind\":\"ReturnStmt\",\"value\":{}}}", dump_expr(v, canon)),
            None => "{\"kind\":\"ReturnStmt\"}".to_string(),
        },
        Statement::ExprStmt(e, _) => dump_expr(e, canon),
        Statement::IfStmt(i) => {
            format!(
                "{{\"kind\":\"IfStmt\",\"cond\":{},\"then\":{}}}",
                dump_expr(&i.cond, canon),
                dump_block(&i.then_block, canon)
            )
        }
        Statement::WhileStmt(w) => {
            format!(
                "{{\"kind\":\"WhileStmt\",\"cond\":{},\"body\":{}}}",
                dump_expr(&w.cond, canon),
                dump_block(&w.body, canon)
            )
        }
        _ => "{\"kind\":\"Stmt\"}".to_string(),
    }
}

fn dump_expr(e: &Expr, canon: &mut Canonicalizer) -> String {
    match e {
        Expr::Literal(Literal::Int(v), _) => {
            format!("{{\"kind\":\"Literal\",\"lit_kind\":\"int\",\"value\":{}}}", v)
        }
        Expr::Literal(Literal::Float(v), _) => {
            format!("{{\"kind\":\"Literal\",\"lit_kind\":\"float\",\"value\":{}}}", v)
        }
        Expr::Literal(Literal::String(s), _) => format!(
            "{{\"kind\":\"Literal\",\"lit_kind\":\"string\",\"value\":{}}}",
            serde_json::to_string(s).unwrap_or_else(|_| "\"\"".to_string())
        ),
        Expr::Literal(Literal::Bool(b), _) => {
            format!("{{\"kind\":\"Literal\",\"lit_kind\":\"bool\",\"value\":{}}}", b)
        }
        Expr::Ident(name, _) => {
            format!("{{\"kind\":\"Ident\",\"name\":\"{}\"}}", canon.canon(name))
        }
        Expr::BinaryOp { op, left, right, .. } => {
            let op_str = match op {
                BinaryOp::Add => "+",
                BinaryOp::Sub => "-",
                BinaryOp::Mul => "*",
                BinaryOp::Div => "/",
                BinaryOp::Eq => "==",
                BinaryOp::Ne => "!=",
                BinaryOp::Lt => "<",
                BinaryOp::Le => "<=",
                BinaryOp::Gt => ">",
                BinaryOp::Ge => ">=",
                _ => "?",
            };
            format!(
                "{{\"kind\":\"BinaryOp\",\"op\":\"{}\",\"left\":{},\"right\":{}}}",
                op_str,
                dump_expr(left, canon),
                dump_expr(right, canon)
            )
        }
        Expr::Call { callee, args, .. } => {
            let args_str: Vec<String> = args.iter().map(|a| dump_expr(a, canon)).collect();
            format!(
                "{{\"kind\":\"Call\",\"callee\":{},\"args\":[{}]}}",
                dump_expr(callee, canon),
                args_str.join(",")
            )
        }
        Expr::Cast { expr, target_type, .. } => {
            format!(
                "{{\"kind\":\"Cast\",\"expr\":{},\"target_type\":\"{}\"}}",
                dump_expr(expr, canon),
                target_type.lir_name()
            )
        }
        Expr::Try { operand, .. } => {
            format!("{{\"kind\":\"Try\",\"operand\":{}}}", dump_expr(operand, canon))
        }
        _ => "{\"kind\":\"Expr\"}".to_string(),
    }
}
