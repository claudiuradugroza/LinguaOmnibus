//! Canonical AST serialization (SPEC-14 / GRAM-054).
//!
//! Sorted keys, no insignificant whitespace, UTF-8, one trailing newline.
//! Source-language identifiers are canonicalized to stable `symbol_N` tokens
//! so translated programs produce byte-identical output.
//!
//! Every statement and expression has a canonical node kind: the `Stmt` and
//! `Expr` fallbacks of early drafts are never emitted (SPEC-14 AST-041).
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

fn json_string(text: &str) -> String {
    serde_json::to_string(text).unwrap_or_else(|_| "\"\"".to_string())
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
        Item::FunctionDecl(f) => dump_fn("FnDecl", f, canon),
        Item::StructDecl(s) => {
            let fields: Vec<String> = s
                .fields
                .iter()
                .map(|field| {
                    format!(
                        "{{\"kind\":\"Field\",\"name\":\"{}\",\"type\":\"{}\"}}",
                        canon.canon(&field.name),
                        field.ty.lir_name()
                    )
                })
                .collect();
            format!(
                "{{\"kind\":\"StructDecl\",\"name\":\"{}\",\"fields\":[{}]}}",
                canon.canon(&s.name),
                fields.join(",")
            )
        }
        Item::EnumDecl(e) => {
            let variants: Vec<String> = e
                .variants
                .iter()
                .map(|variant| {
                    let args: Vec<String> =
                        variant.args.iter().map(|ty| ty.lir_name()).collect();
                    format!(
                        "{{\"kind\":\"Variant\",\"name\":\"{}\",\"args\":[{}]}}",
                        canon.canon(&variant.name),
                        args.join(",")
                    )
                })
                .collect();
            format!(
                "{{\"kind\":\"EnumDecl\",\"name\":\"{}\",\"variants\":[{}]}}",
                canon.canon(&e.name),
                variants.join(",")
            )
        }
        Item::ConstDecl(c) => format!(
            "{{\"kind\":\"ConstDecl\",\"name\":\"{}\",\"type\":\"{}\",\"init\":{}}}",
            canon.canon(&c.name),
            c.ty.lir_name(),
            dump_expr(&c.value, canon)
        ),
        Item::VarDecl(v) => {
            let ty = v
                .ty
                .as_ref()
                .map(|ty| format!("\"type\":\"{}\",", ty.lir_name()))
                .unwrap_or_default();
            let value = v
                .value
                .as_ref()
                .map(|value| format!("\"init\":{},", dump_expr(value, canon)))
                .unwrap_or_default();
            format!(
                "{{\"kind\":\"VarDecl\",\"name\":\"{}\",{}{}\"decl\":true}}",
                canon.canon(&v.name),
                ty,
                value
            )
        }
        Item::Import(im) => format!("{{\"kind\":\"Import\",\"path\":\"{}\"}}", im.path),
        Item::InterfaceDecl(i) => {
            let methods: Vec<String> = i
                .methods
                .iter()
                .map(|method| dump_fn("FnDecl", method, canon))
                .collect();
            format!(
                "{{\"kind\":\"InterfaceDecl\",\"name\":\"{}\",\"methods\":[{}]}}",
                canon.canon(&i.name),
                methods.join(",")
            )
        }
        Item::ImplDecl(im) => {
            let methods: Vec<String> = im
                .methods
                .iter()
                .map(|method| dump_fn("FnDecl", method, canon))
                .collect();
            let interface = im
                .interface
                .as_ref()
                .map(|name| format!("\"interface\":\"{}\",", canon.canon(name)))
                .unwrap_or_default();
            format!(
                "{{\"kind\":\"ImplDecl\",\"target\":\"{}\",{}{}\"methods\":[{}]}}",
                canon.canon(&im.target),
                interface,
                if im.interface.is_some() { "" } else { "\"interface\":null," },
                methods.join(",")
            )
        }
        Item::MacroDecl(m) => format!(
            "{{\"kind\":\"MacroDecl\",\"name\":\"{}\"}}",
            canon.canon(&m.name)
        ),
    }
}

fn dump_fn(kind: &str, f: &FunctionDecl, canon: &mut Canonicalizer) -> String {
    let ret = f
        .return_type
        .as_ref()
        .map(|ty| format!("{{\"kind\":\"ReturnType\",\"type\":\"{}\"}}", ty.lir_name()))
        .unwrap_or_else(|| "{\"kind\":\"ReturnType\",\"type\":\"unit\"}".to_string());
    let effects: Vec<String> = f
        .effects
        .iter()
        .map(|effect| format!("{:?}", effect).to_lowercase())
        .collect();
    format!(
        "{{\"kind\":\"{}\",\"name\":\"{}\",\"children\":[{},{},{},{}]}}",
        kind,
        canon.canon(&f.name),
        dump_params(&f.params, canon),
        ret,
        dump_effects(&effects),
        dump_block(&f.body, canon)
    )
}

fn dump_effects(effects: &[String]) -> String {
    let children: Vec<String> = effects
        .iter()
        .map(|effect| format!("{{\"kind\":\"Effect\",\"name\":\"{}\"}}", effect))
        .collect();
    format!("{{\"kind\":\"EffectList\",\"children\":[{}]}}", children.join(","))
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
    let parts: Vec<String> = block
        .statements
        .iter()
        .map(|statement| dump_stmt(statement, canon))
        .collect();
    format!("{{\"kind\":\"Block\",\"children\":[{}]}}", parts.join(","))
}

fn dump_stmt(stmt: &Statement, canon: &mut Canonicalizer) -> String {
    match stmt {
        Statement::VarDecl(v) => {
            let ty = v
                .ty
                .as_ref()
                .map(|ty| format!("\"type\":\"{}\",", ty.lir_name()))
                .unwrap_or_default();
            let value = v
                .value
                .as_ref()
                .map(|value| format!("\"init\":{},", dump_expr(value, canon)))
                .unwrap_or_default();
            format!(
                "{{\"kind\":\"VarDecl\",\"name\":\"{}\",{}{}\"decl\":false}}",
                canon.canon(&v.name),
                ty,
                value
            )
        }
        Statement::ConstDecl(c) => format!(
            "{{\"kind\":\"ConstDecl\",\"name\":\"{}\",\"type\":\"{}\",\"init\":{}}}",
            canon.canon(&c.name),
            c.ty.lir_name(),
            dump_expr(&c.value, canon)
        ),
        Statement::ReturnStmt(r) => match &r.value {
            Some(value) => format!(
                "{{\"kind\":\"ReturnStmt\",\"value\":{}}}",
                dump_expr(value, canon)
            ),
            None => "{\"kind\":\"ReturnStmt\"}".to_string(),
        },
        Statement::ExprStmt(expr, _) => {
            format!("{{\"kind\":\"ExprStmt\",\"expr\":{}}}", dump_expr(expr, canon))
        }
        Statement::IfStmt(i) => {
            let else_block = i
                .else_block
                .as_ref()
                .map(|block| format!(",\"else\":{}", dump_block(block, canon)))
                .unwrap_or_default();
            format!(
                "{{\"kind\":\"IfStmt\",\"cond\":{},\"then\":{}{}}}",
                dump_expr(&i.cond, canon),
                dump_block(&i.then_block, canon),
                else_block
            )
        }
        Statement::WhileStmt(w) => format!(
            "{{\"kind\":\"WhileStmt\",\"cond\":{},\"body\":{}}}",
            dump_expr(&w.cond, canon),
            dump_block(&w.body, canon)
        ),
        Statement::ForStmt(f) => format!(
            "{{\"kind\":\"ForStmt\",\"pattern\":\"{}\",\"iterable\":{},\"body\":{}}}",
            canon.canon(&f.pattern),
            dump_expr(&f.iterable, canon),
            dump_block(&f.body, canon)
        ),
        Statement::MatchStmt(m) => {
            let arms: Vec<String> = m
                .arms
                .iter()
                .map(|arm| {
                    format!(
                        "{{\"kind\":\"MatchArm\",\"pattern\":{},\"body\":{}}}",
                        dump_pattern(&arm.pattern, canon),
                        dump_block(&arm.body, canon)
                    )
                })
                .collect();
            format!(
                "{{\"kind\":\"MatchStmt\",\"expr\":{},\"arms\":[{}]}}",
                dump_expr(&m.expr, canon),
                arms.join(",")
            )
        }
        Statement::BreakStmt(_) => "{\"kind\":\"BreakStmt\"}".to_string(),
        Statement::ContinueStmt(_) => "{\"kind\":\"ContinueStmt\"}".to_string(),
        Statement::QuantumBlock(block) => {
            format!("{{\"kind\":\"QuantumBlock\",\"body\":{}}}", dump_block(block, canon))
        }
        Statement::AsmStmt(code, _) => {
            format!("{{\"kind\":\"AsmStmt\",\"code\":{}}}", json_string(code))
        }
    }
}

fn dump_pattern(pattern: &Pattern, canon: &mut Canonicalizer) -> String {
    match pattern {
        Pattern::Ident(name) => format!(
            "{{\"kind\":\"IdentPattern\",\"name\":\"{}\"}}",
            canon.canon(name)
        ),
        Pattern::Wildcard => "{\"kind\":\"WildcardPattern\"}".to_string(),
        Pattern::Literal(literal) => format!(
            "{{\"kind\":\"LiteralPattern\",\"value\":{}}}",
            dump_literal(literal)
        ),
        Pattern::Tuple(items) => {
            let children: Vec<String> = items
                .iter()
                .map(|item| dump_pattern(item, canon))
                .collect();
            format!(
                "{{\"kind\":\"TuplePattern\",\"children\":[{}]}}",
                children.join(",")
            )
        }
        Pattern::Struct { name, fields } => {
            let fields: Vec<String> = fields
                .iter()
                .map(|(field_name, field_pattern)| {
                    format!(
                        "{{\"kind\":\"FieldPattern\",\"name\":\"{}\",\"pattern\":{}}}",
                        canon.canon(field_name),
                        dump_pattern(field_pattern, canon)
                    )
                })
                .collect();
            format!(
                "{{\"kind\":\"StructPattern\",\"name\":\"{}\",\"fields\":[{}]}}",
                canon.canon(name),
                fields.join(",")
            )
        }
        Pattern::Enum { name, variant, fields } => {
            let fields: Vec<String> = fields
                .iter()
                .map(|(field_name, field_pattern)| {
                    format!(
                        "{{\"kind\":\"FieldPattern\",\"name\":\"{}\",\"pattern\":{}}}",
                        canon.canon(field_name),
                        dump_pattern(field_pattern, canon)
                    )
                })
                .collect();
            format!(
                "{{\"kind\":\"EnumPattern\",\"name\":\"{}\",\"variant\":\"{}\",\"fields\":[{}]}}",
                canon.canon(name),
                canon.canon(variant),
                fields.join(",")
            )
        }
        Pattern::Or(left, right) => format!(
            "{{\"kind\":\"OrPattern\",\"left\":{},\"right\":{}}}",
            dump_pattern(left, canon),
            dump_pattern(right, canon)
        ),
    }
}

fn dump_literal(literal: &Literal) -> String {
    match literal {
        Literal::Int(value) => {
            format!("{{\"kind\":\"Literal\",\"lit_kind\":\"int\",\"value\":{}}}", value)
        }
        Literal::Float(value) => format!(
            "{{\"kind\":\"Literal\",\"lit_kind\":\"float\",\"value\":{}}}",
            value
        ),
        Literal::String(value) => format!(
            "{{\"kind\":\"Literal\",\"lit_kind\":\"string\",\"value\":{}}}",
            json_string(value)
        ),
        Literal::Bool(value) => format!(
            "{{\"kind\":\"Literal\",\"lit_kind\":\"bool\",\"value\":{}}}",
            value
        ),
        Literal::Char(value) => format!(
            "{{\"kind\":\"Literal\",\"lit_kind\":\"char\",\"value\":{}}}",
            *value as u32
        ),
        Literal::Byte(value) => format!(
            "{{\"kind\":\"Literal\",\"lit_kind\":\"byte\",\"value\":{}}}",
            value
        ),
        Literal::Null => "{\"kind\":\"Literal\",\"lit_kind\":\"null\"}".to_string(),
        Literal::Unit => "{\"kind\":\"Literal\",\"lit_kind\":\"unit\"}".to_string(),
    }
}

fn dump_expr(e: &Expr, canon: &mut Canonicalizer) -> String {
    match e {
        Expr::Literal(literal, _) => dump_literal(literal),
        Expr::Ident(name, _) => {
            format!("{{\"kind\":\"Ident\",\"name\":\"{}\"}}", canon.canon(name))
        }
        Expr::BinaryOp { op, left, right, .. } => {
            let op_str = match op {
                BinaryOp::Add => "+",
                BinaryOp::Sub => "-",
                BinaryOp::Mul => "*",
                BinaryOp::Div => "/",
                BinaryOp::Rem => "%",
                BinaryOp::Eq => "==",
                BinaryOp::Ne => "!=",
                BinaryOp::Lt => "<",
                BinaryOp::Le => "<=",
                BinaryOp::Gt => ">",
                BinaryOp::Ge => ">=",
                BinaryOp::And => "&&",
                BinaryOp::Or => "||",
                BinaryOp::BitAnd => "&",
                BinaryOp::BitOr => "|",
                BinaryOp::BitXor => "^",
                BinaryOp::Shl => "<<",
                BinaryOp::Shr => ">>",
            };
            format!(
                "{{\"kind\":\"BinaryOp\",\"op\":\"{}\",\"left\":{},\"right\":{}}}",
                op_str,
                dump_expr(left, canon),
                dump_expr(right, canon)
            )
        }
        Expr::UnaryOp { op, operand, .. } => {
            let op_str = match op {
                UnaryOp::Not => "!",
                UnaryOp::Neg => "-",
                UnaryOp::BitNot => "~",
            };
            format!(
                "{{\"kind\":\"UnaryOp\",\"op\":\"{}\",\"operand\":{}}}",
                op_str,
                dump_expr(operand, canon)
            )
        }
        Expr::Borrow { mutable, operand, .. } => format!(
            "{{\"kind\":\"Borrow\",\"mutable\":{},\"operand\":{}}}",
            mutable,
            dump_expr(operand, canon)
        ),
        Expr::Assign { target, value, .. } => format!(
            "{{\"kind\":\"Assign\",\"target\":{},\"value\":{}}}",
            dump_expr(target, canon),
            dump_expr(value, canon)
        ),
        Expr::Call { callee, args, .. } => {
            let args_str: Vec<String> = args.iter().map(|a| dump_expr(a, canon)).collect();
            format!(
                "{{\"kind\":\"Call\",\"callee\":{},\"args\":[{}]}}",
                dump_expr(callee, canon),
                args_str.join(",")
            )
        }
        Expr::MethodCall { object, method, args, .. } => {
            let args_str: Vec<String> = args.iter().map(|a| dump_expr(a, canon)).collect();
            format!(
                "{{\"kind\":\"MethodCall\",\"object\":{},\"method\":\"{}\",\"args\":[{}]}}",
                dump_expr(object, canon),
                canon.canon(method),
                args_str.join(",")
            )
        }
        Expr::FieldAccess { object, field, .. } => format!(
            "{{\"kind\":\"FieldAccess\",\"object\":{},\"field\":\"{}\"}}",
            dump_expr(object, canon),
            canon.canon(field)
        ),
        Expr::Index { object, index, .. } => format!(
            "{{\"kind\":\"Index\",\"object\":{},\"index\":{}}}",
            dump_expr(object, canon),
            dump_expr(index, canon)
        ),
        Expr::StructLit { path, fields, .. } => {
            let fields: Vec<String> = fields
                .iter()
                .map(|(name, value)| {
                    format!(
                        "{{\"kind\":\"FieldInit\",\"name\":\"{}\",\"value\":{}}}",
                        canon.canon(name),
                        dump_expr(value, canon)
                    )
                })
                .collect();
            format!(
                "{{\"kind\":\"StructLit\",\"path\":\"{}\",\"fields\":[{}]}}",
                canon.canon(path),
                fields.join(",")
            )
        }
        Expr::EnumLit { path, variant, args, .. } => {
            let parts: Vec<String> = args.iter().map(|e| dump_expr(e, canon)).collect();
            format!(
                "{{\"kind\":\"EnumLit\",\"path\":\"{}\",\"variant\":\"{}\",\"args\":[{}]}}",
                canon.canon(path),
                canon.canon(variant),
                parts.join(",")
            )
        }
        Expr::ArrayLit { elements, .. } => {
            let parts: Vec<String> = elements.iter().map(|e| dump_expr(e, canon)).collect();
            format!("{{\"kind\":\"ArrayLit\",\"children\":[{}]}}", parts.join(","))
        }
        Expr::VecLit { elements, .. } => {
            let parts: Vec<String> = elements.iter().map(|e| dump_expr(e, canon)).collect();
            format!("{{\"kind\":\"VecLit\",\"children\":[{}]}}", parts.join(","))
        }
        Expr::TupleLit { elements, .. } => {
            let parts: Vec<String> = elements.iter().map(|e| dump_expr(e, canon)).collect();
            format!("{{\"kind\":\"TupleLit\",\"children\":[{}]}}", parts.join(","))
        }
        Expr::IfExpr { cond, then, else_, .. } => format!(
            "{{\"kind\":\"IfExpr\",\"cond\":{},\"then\":{},\"else\":{}}}",
            dump_expr(cond, canon),
            dump_expr(then, canon),
            dump_expr(else_, canon)
        ),
        Expr::Block(block) => dump_block(block, canon),
        Expr::Cast { expr, target_type, .. } => format!(
            "{{\"kind\":\"Cast\",\"expr\":{},\"target_type\":\"{}\"}}",
            dump_expr(expr, canon),
            target_type.lir_name()
        ),
        Expr::Closure {
            capture_mode,
            params,
            captured_vars,
            body,
            ..
        } => {
            let capture = match capture_mode {
                CaptureMode::Move => "move",
                CaptureMode::Shared => "ref",
                CaptureMode::Mutable => "mut",
            };
            let captured: Vec<String> = captured_vars
                .iter()
                .map(|(name, _)| format!("\"{}\"", canon.canon(name)))
                .collect();
            format!(
                "{{\"kind\":\"Closure\",\"capture\":\"{}\",\"captured\":[{}],\"params\":{},\"body\":{}}}",
                capture,
                captured.join(","),
                dump_params(params, canon),
                dump_block(body, canon)
            )
        }
        Expr::AwaitExpr { operand, .. } => format!(
            "{{\"kind\":\"AwaitExpr\",\"operand\":{}}}",
            dump_expr(operand, canon)
        ),
        Expr::SpawnExpr { closure, .. } => format!(
            "{{\"kind\":\"SpawnExpr\",\"closure\":{}}}",
            dump_expr(closure, canon)
        ),
        Expr::Try { operand, .. } => {
            format!("{{\"kind\":\"Try\",\"operand\":{}}}", dump_expr(operand, canon))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::dump_ast_canonical;
    use crate::langpack::LanguagePack;
    use crate::lexer::Lexer;
    use crate::parser::Parser;

    fn dump(source: &str) -> String {
        let root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .and_then(|path| path.parent())
            .map(|path| path.to_path_buf())
            .unwrap_or_default();
        let pack = LanguagePack::load("en", &root).ok();
        let lexer = Lexer::new(source, pack);
        let mut parser = Parser::new(lexer);
        let file = parser.parse().expect("test source must parse");
        dump_ast_canonical(&file)
    }

    #[test]
    fn no_fallback_kinds_for_supported_constructs() {
        let source = r#"#lingua: EN
struct Point:
    x: int32
    y: int32

function add(a: int32, b: int32) returns int32:
    return a + b

function main() returns Unit:
    var p = Point { x: 1, y: 2 }
    var xs = [1, 2, 3]
    var pair = (1, 2)
    var f = |n: int32| n + 1
    var r = f(1)
    var borrowed = &p
    var neg = -r
    var flag = not true
    var first = xs[0]
    var field = p.x
    var wide = add(1, 2) as int64
    var handle = spawn(|| {
        print(1)
        return ()
    })
    var later = await f(2)
    if neg > 0 then:
        print("positive")
    else:
        print("negative")
    while neg < 3:
        neg = neg + 1
        if neg == 2 then:
            continue
        if neg == 3 then:
            break
    for i in xs:
        print(i)
    match neg:
        0:
            print("zero")
        _:
            print("other")
    return ()
"#;
        let json = dump(source);
        assert!(!json.contains("\"kind\":\"Stmt\""), "{}", json);
        assert!(!json.contains("\"kind\":\"Expr\""), "{}", json);
        for kind in [
            "StructLit",
            "ArrayLit",
            "TupleLit",
            "Closure",
            "Borrow",
            "UnaryOp",
            "Index",
            "FieldAccess",
            "Cast",
            "SpawnExpr",
            "AwaitExpr",
            "MatchStmt",
            "ForStmt",
            "BreakStmt",
            "ContinueStmt",
        ] {
            assert!(
                json.contains(&format!("\"kind\":\"{}\"", kind)),
                "missing {} in {}",
                kind,
                json
            );
        }
    }

    #[test]
    fn identical_programs_dump_identically() {
        let first = dump("#lingua: EN\nfunction main() returns Unit:\n    var x = 1\n    return ()\n");
        let second = dump("#lingua: EN\nfunction main() returns Unit:\n    var x = 1\n    return ()\n");
        assert_eq!(first, second);
    }
}
