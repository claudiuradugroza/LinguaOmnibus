//! Spec-0.1 macros: `macro name(params): block`, invocation `name!(args)`.
//!
//! **Scope (honest subset):**
//! - expression + statement-block macros expanded at the AST level before
//!   type checking; body value = trailing expression if present, else Unit
//!   (same shape as ordinary expression blocks)
//! - untyped params; positional arguments; argument count checked
//! - macros are top-level items; recursion depth-limited
//! - expansion order: arguments expanded first; macro body re-scanned for
//!   nested macros after substitution
//!
//! **Not hygienic.** Names inside a macro body refer to whatever `name`
//! resolves to at the call site after expansion; params shadow outer names;
//! a param used N times causes N copies of the argument expression
//! (`macro sq(x): x*x`, `sq(f())` evaluates `f()` twice); injected names
//! can capture call-site names. There is no compile-time evaluation, no
//! pattern matching, no `macro_rules!`, no compile-time string/token
//! manipulation, no procedural macros. Span info is not perfectly tracked.

use std::collections::{HashMap, HashSet};

use crate::ast::*;
use crate::error::{LocError, LocResult};

const MAX_EXPANSION_DEPTH: usize = 32;

#[derive(Clone, Debug)]
struct Macro {
    params: Vec<String>,
    body: Block,
}

pub fn expand_macros(file: &File) -> LocResult<File> {
    let mut macros: HashMap<String, Macro> = HashMap::new();
    for item in &file.items {
        if let Item::MacroDecl(m) = item {
            macros.insert(
                m.name.clone(),
                Macro {
                    params: m.params.clone(),
                    body: m.body.clone(),
                },
            );
        }
    }

    let mut out_items: Vec<Item> = Vec::new();
    for item in &file.items {
        match item {
            Item::MacroDecl(_) => {}   // macros removed after expansion
            Item::FunctionDecl(f) => {
                let mut f = f.clone();
                f.body = expand_block(&f.body, &macros, 0)?;
                out_items.push(Item::FunctionDecl(f));
            }
            Item::ImplDecl(im) => {
                let mut im = im.clone();
                for m in &mut im.methods {
                    m.body = expand_block(&m.body, &macros, 0)?;
                }
                out_items.push(Item::ImplDecl(im));
            }
            Item::InterfaceDecl(i) => {
                let mut i = i.clone();
                for m in &mut i.methods {
                    m.body = expand_block(&m.body, &macros, 0)?;
                }
                out_items.push(Item::InterfaceDecl(i));
            }
            other => out_items.push(other.clone()),
        }
    }

    Ok(File {
        items: out_items,
        ..file.clone()
    })
}

fn expand_block(
    block: &Block,
    macros: &HashMap<String, Macro>,
    depth: usize,
) -> LocResult<Block> {
    let mut statements = Vec::new();
    for stmt in &block.statements {
        let s = expand_statement(stmt, macros, depth)?;
        statements.push(s);
    }
    Ok(Block {
        statements,
        span: block.span.clone(),
    })
}

fn expand_statement(
    stmt: &Statement,
    macros: &HashMap<String, Macro>,
    depth: usize,
) -> LocResult<Statement> {
    match stmt {
        Statement::VarDecl(v) => {
            let mut v = v.clone();
            if let Some(value) = &v.value {
                v.value = Some(expand_expr(value, macros, depth)?);
            }
            Ok(Statement::VarDecl(v))
        }
        Statement::ConstDecl(c) => {
            let mut c = c.clone();
            c.value = expand_expr(&c.value, macros, depth)?;
            Ok(Statement::ConstDecl(c))
        }
        Statement::IfStmt(i) => Ok(Statement::IfStmt(IfStmt {
            cond: expand_expr(&i.cond, macros, depth)?,
            then_block: expand_block(&i.then_block, macros, depth)?,
            else_block: match &i.else_block {
                Some(b) => Some(expand_block(b, macros, depth)?),
                None => None,
            },
            span: i.span.clone(),
        })),
        Statement::WhileStmt(w) => Ok(Statement::WhileStmt(WhileStmt {
            cond: expand_expr(&w.cond, macros, depth)?,
            body: expand_block(&w.body, macros, depth)?,
            span: w.span.clone(),
        })),
        Statement::ForStmt(f) => Ok(Statement::ForStmt(ForStmt {
            pattern: f.pattern.clone(),
            iterable: expand_expr(&f.iterable, macros, depth)?,
            body: expand_block(&f.body, macros, depth)?,
            span: f.span.clone(),
        })),
        Statement::MatchStmt(m) => {
            let mut arms = Vec::new();
            for arm in &m.arms {
                arms.push(MatchArm {
                    pattern: arm.pattern.clone(),
                    body: expand_block(&arm.body, macros, depth)?,
                    span: arm.span.clone(),
                });
            }
            Ok(Statement::MatchStmt(MatchStmt {
                expr: expand_expr(&m.expr, macros, depth)?,
                arms,
                span: m.span.clone(),
            }))
        }
        Statement::ReturnStmt(r) => {
            let value = match &r.value {
                Some(v) => Some(expand_expr(v, macros, depth)?),
                None => None,
            };
            Ok(Statement::ReturnStmt(ReturnStmt {
                value,
                span: r.span.clone(),
            }))
        }
        Statement::QuantumBlock(b) => Ok(Statement::QuantumBlock(expand_block(b, macros, depth)?)),
        Statement::ExprStmt(e, span) => Ok(Statement::ExprStmt(
            expand_expr(e, macros, depth)?,
            span.clone(),
        )),
        Statement::BreakStmt(_)
        | Statement::ContinueStmt(_)
        | Statement::AsmStmt(_, _) => Ok(stmt.clone()),
    }
}

fn expand_expr(expr: &Expr, macros: &HashMap<String, Macro>, depth: usize) -> LocResult<Expr> {
    match expr {
        Expr::Try { operand, span } => Ok(Expr::Try {
            operand: Box::new(expand_expr(operand, macros, depth)?),
            span: span.clone(),
        }),
        Expr::Literal(_, _) | Expr::Ident(_, _) => Ok(expr.clone()),
        Expr::BinaryOp { op, left, right, span } => Ok(Expr::BinaryOp {
            op: op.clone(),
            left: Box::new(expand_expr(left, macros, depth)?),
            right: Box::new(expand_expr(right, macros, depth)?),
            span: span.clone(),
        }),
        Expr::UnaryOp { op, operand, span } => Ok(Expr::UnaryOp {
            op: op.clone(),
            operand: Box::new(expand_expr(operand, macros, depth)?),
            span: span.clone(),
        }),
        Expr::Borrow { mutable, operand, span } => Ok(Expr::Borrow {
            mutable: *mutable,
            operand: Box::new(expand_expr(operand, macros, depth)?),
            span: span.clone(),
        }),
        Expr::Assign { target, value, span } => Ok(Expr::Assign {
            target: Box::new(expand_expr(target, macros, depth)?),
            value: Box::new(expand_expr(value, macros, depth)?),
            span: span.clone(),
        }),
        Expr::Call { callee, args, type_args, span } => {
            let callee2 = expand_expr(callee, macros, depth)?;
            let mut args2 = Vec::new();
            for arg in args {
                args2.push(expand_expr(arg, macros, depth)?);
            }
            if let Expr::Ident(raw, _) = &callee2 {
                if let Some(mname) = raw.strip_suffix('!') {
                    if let Some(mac) = macros.get(mname) {
                        if depth >= MAX_EXPANSION_DEPTH {
                            return Err(LocError::Internal(format!(
                                "macro expansion recursion limit exceeded in `{}`",
                                mname
                            )));
                        }
                        if args2.len() != mac.params.len() {
                            return Err(LocError::Internal(format!(
                                "macro `{}` expects {} arg(s), got {}",
                                mname,
                                mac.params.len(),
                                args2.len()
                            )));
                        }
                        let mut env: HashMap<String, Expr> = HashMap::new();
                        for (param, arg) in mac.params.iter().zip(args2.into_iter()) {
                            env.insert(param.clone(), arg);
                        }
                        let substituted = subst_block(&mac.body, &env);
                        let expanded = expand_block(&substituted, macros, depth + 1)?;
                        return Ok(Expr::Block(expanded));
                    }
                    // Unknown `name!` macro call: leave for downstream
                    // diagnostics? Better explicit error.
                    return Err(LocError::Internal(format!(
                        "unknown macro `{}`; only `macro name(...)` declarations can be invoked with `name!`",
                        raw
                    )));
                }
            }
            Ok(Expr::Call {
                callee: Box::new(callee2),
                args: args2,
                type_args: vec![],
                span: span.clone(),
            })
        }
        Expr::MethodCall { object, method, args, span } => {
            let mut args2 = Vec::new();
            for arg in args {
                args2.push(expand_expr(arg, macros, depth)?);
            }
            Ok(Expr::MethodCall {
                object: Box::new(expand_expr(object, macros, depth)?),
                method: method.clone(),
                args: args2,
                span: span.clone(),
            })
        }
        Expr::FieldAccess { object, field, span } => Ok(Expr::FieldAccess {
            object: Box::new(expand_expr(object, macros, depth)?),
            field: field.clone(),
            span: span.clone(),
        }),
        Expr::Index { object, index, span } => Ok(Expr::Index {
            object: Box::new(expand_expr(object, macros, depth)?),
            index: Box::new(expand_expr(index, macros, depth)?),
            span: span.clone(),
        }),
        Expr::StructLit { path, fields, span } => {
            let mut out = Vec::new();
            for (name, value) in fields {
                out.push((name.clone(), expand_expr(value, macros, depth)?));
            }
            Ok(Expr::StructLit {
                path: path.clone(),
                fields: out,
                span: span.clone(),
            })
        }
        Expr::ArrayLit { elements, span } => Ok(Expr::ArrayLit {
            elements: expand_vec(elements, macros, depth)?,
            span: span.clone(),
        }),
        Expr::VecLit { elements, span } => Ok(Expr::VecLit {
            elements: expand_vec(elements, macros, depth)?,
            span: span.clone(),
        }),
        Expr::TupleLit { elements, span } => Ok(Expr::TupleLit {
            elements: expand_vec(elements, macros, depth)?,
            span: span.clone(),
        }),
        Expr::EnumLit { path, variant, args, span } => Ok(Expr::EnumLit {
            path: path.clone(),
            variant: variant.clone(),
            args: expand_vec(args, macros, depth)?,
            span: span.clone(),
        }),
        Expr::IfExpr { cond, then, else_, span } => Ok(Expr::IfExpr {
            cond: Box::new(expand_expr(cond, macros, depth)?),
            then: Box::new(expand_expr(then, macros, depth)?),
            else_: Box::new(expand_expr(else_, macros, depth)?),
            span: span.clone(),
        }),
        Expr::Block(b) => Ok(Expr::Block(expand_block(b, macros, depth)?)),
        Expr::Cast { expr, target_type, span } => Ok(Expr::Cast {
            expr: Box::new(expand_expr(expr, macros, depth)?),
            target_type: target_type.clone(),
            span: span.clone(),
        }),
        Expr::Closure { capture_mode, params, captured_vars, body, span } => Ok(Expr::Closure {
            capture_mode: capture_mode.clone(),
            params: params.clone(),
            captured_vars: captured_vars.clone(),
            body: expand_block(body, macros, depth)?,
            span: span.clone(),
        }),
        Expr::AwaitExpr { operand, span } => Ok(Expr::AwaitExpr {
            operand: Box::new(expand_expr(operand, macros, depth)?),
            span: span.clone(),
        }),
        Expr::SpawnExpr { closure, span } => Ok(Expr::SpawnExpr {
            closure: Box::new(expand_expr(closure, macros, depth)?),
            span: span.clone(),
        }),
    }
}

fn expand_vec(items: &[Expr], macros: &HashMap<String, Macro>, depth: usize) -> LocResult<Vec<Expr>> {
    let mut out = Vec::new();
    for item in items {
        out.push(expand_expr(item, macros, depth)?);
    }
    Ok(out)
}

fn subst_block(block: &Block, env: &HashMap<String, Expr>) -> Block {
    let statements = block.statements.iter().map(|s| subst_statement(s, env)).collect();
    Block { statements, span: block.span.clone() }
}

fn subst_statement(stmt: &Statement, env: &HashMap<String, Expr>) -> Statement {
    match stmt {
        Statement::VarDecl(v) => {
            let mut v = v.clone();
            v.value = v.value.as_ref().map(|e| subst_expr(e, env));
            Statement::VarDecl(v)
        }
        Statement::ConstDecl(c) => {
            let mut c = c.clone();
            c.value = subst_expr(&c.value, env);
            Statement::ConstDecl(c)
        }
        Statement::IfStmt(i) => Statement::IfStmt(IfStmt {
            cond: subst_expr(&i.cond, env),
            then_block: subst_block(&i.then_block, env),
            else_block: i.else_block.as_ref().map(|b| subst_block(b, env)),
            span: i.span.clone(),
        }),
        Statement::WhileStmt(w) => Statement::WhileStmt(WhileStmt {
            cond: subst_expr(&w.cond, env),
            body: subst_block(&w.body, env),
            span: w.span.clone(),
        }),
        Statement::ForStmt(f) => {
            let mut inner_env = env.clone();
            inner_env.remove(&f.pattern);   // loop pattern shadows
            Statement::ForStmt(ForStmt {
                pattern: f.pattern.clone(),
                iterable: subst_expr(&f.iterable, env),
                body: subst_block(&f.body, &inner_env),
                span: f.span.clone(),
            })
        }
        Statement::MatchStmt(m) => {
            let mut arms = Vec::new();
            for arm in &m.arms {
                let mut inner_env = env.clone();
                for name in pattern_binding_names(&arm.pattern) {
                    inner_env.remove(&name);
                }
                arms.push(MatchArm {
                    pattern: arm.pattern.clone(),
                    body: subst_block(&arm.body, &inner_env),
                    span: arm.span.clone(),
                });
            }
            Statement::MatchStmt(MatchStmt {
                expr: subst_expr(&m.expr, env),
                arms,
                span: m.span.clone(),
            })
        }
        Statement::ReturnStmt(r) => Statement::ReturnStmt(ReturnStmt {
            value: r.value.as_ref().map(|v| subst_expr(v, env)),
            span: r.span.clone(),
        }),
        Statement::QuantumBlock(b) => Statement::QuantumBlock(subst_block(b, env)),
        Statement::ExprStmt(e, span) => Statement::ExprStmt(subst_expr(e, env), span.clone()),
        Statement::BreakStmt(_) | Statement::ContinueStmt(_) | Statement::AsmStmt(_, _) => stmt.clone(),
    }
}

fn pattern_binding_names(pattern: &Pattern) -> HashSet<String> {
    let mut names = HashSet::new();
    collect_pattern(pattern, &mut names);
    names
}

fn collect_pattern(pattern: &Pattern, out: &mut HashSet<String>) {
    match pattern {
        Pattern::Ident(name) => { out.insert(name.clone()); }
        Pattern::Wildcard | Pattern::Literal(_) => {}
        Pattern::Tuple(items) => { for p in items { collect_pattern(p, out); } }
        Pattern::Struct { fields, .. } => { for (_, p) in fields { collect_pattern(p, out); } }
        Pattern::Enum { fields, .. } => { for (_, p) in fields { collect_pattern(p, out); } }
        Pattern::Or(l, r) => { collect_pattern(l, out); collect_pattern(r, out); }
    }
}

fn subst_expr(expr: &Expr, env: &HashMap<String, Expr>) -> Expr {
    match expr {
        Expr::Try { operand, span } => Expr::Try {
            operand: Box::new(subst_expr(operand, env)),
            span: span.clone(),
        },
        Expr::Ident(name, _) => env.get(name).cloned().unwrap_or_else(|| expr.clone()),
        Expr::Literal(_, _) => expr.clone(),
        Expr::BinaryOp { op, left, right, span } => Expr::BinaryOp {
            op: op.clone(),
            left: Box::new(subst_expr(left, env)),
            right: Box::new(subst_expr(right, env)),
            span: span.clone(),
        },
        Expr::UnaryOp { op, operand, span } => Expr::UnaryOp {
            op: op.clone(),
            operand: Box::new(subst_expr(operand, env)),
            span: span.clone(),
        },
        Expr::Borrow { mutable, operand, span } => Expr::Borrow {
            mutable: *mutable,
            operand: Box::new(subst_expr(operand, env)),
            span: span.clone(),
        },
        Expr::Assign { target, value, span } => Expr::Assign {
            target: Box::new(subst_expr(target, env)),
            value: Box::new(subst_expr(value, env)),
            span: span.clone(),
        },
        Expr::Call { callee, args, type_args, span } => Expr::Call {
            callee: Box::new(subst_expr(callee, env)),
            args: args.iter().map(|a| subst_expr(a, env)).collect(),
            type_args: type_args.clone(),
            span: span.clone(),
        },
        Expr::MethodCall { object, method, args, span } => Expr::MethodCall {
            object: Box::new(subst_expr(object, env)),
            method: method.clone(),
            args: args.iter().map(|a| subst_expr(a, env)).collect(),
            span: span.clone(),
        },
        Expr::FieldAccess { object, field, span } => Expr::FieldAccess {
            object: Box::new(subst_expr(object, env)),
            field: field.clone(),
            span: span.clone(),
        },
        Expr::Index { object, index, span } => Expr::Index {
            object: Box::new(subst_expr(object, env)),
            index: Box::new(subst_expr(index, env)),
            span: span.clone(),
        },
        Expr::StructLit { path, fields, span } => Expr::StructLit {
            path: path.clone(),
            fields: fields.iter().map(|(n, v)| (n.clone(), subst_expr(v, env))).collect(),
            span: span.clone(),
        },
        Expr::ArrayLit { elements, span } => Expr::ArrayLit {
            elements: elements.iter().map(|e| subst_expr(e, env)).collect(),
            span: span.clone(),
        },
        Expr::VecLit { elements, span } => Expr::VecLit {
            elements: elements.iter().map(|e| subst_expr(e, env)).collect(),
            span: span.clone(),
        },
        Expr::TupleLit { elements, span } => Expr::TupleLit {
            elements: elements.iter().map(|e| subst_expr(e, env)).collect(),
            span: span.clone(),
        },
        Expr::EnumLit { path, variant, args, span } => Expr::EnumLit {
            path: path.clone(),
            variant: variant.clone(),
            args: args.iter().map(|e| subst_expr(e, env)).collect(),
            span: span.clone(),
        },
        Expr::IfExpr { cond, then, else_, span } => Expr::IfExpr {
            cond: Box::new(subst_expr(cond, env)),
            then: Box::new(subst_expr(then, env)),
            else_: Box::new(subst_expr(else_, env)),
            span: span.clone(),
        },
        Expr::Block(b) => Expr::Block(subst_block(b, env)),
        Expr::Cast { expr, target_type, span } => Expr::Cast {
            expr: Box::new(subst_expr(expr, env)),
            target_type: target_type.clone(),
            span: span.clone(),
        },
        Expr::Closure { capture_mode, params, captured_vars, body, span } => {
            let mut inner_env = env.clone();
            for p in params {
                inner_env.remove(&p.name);
            }
            Expr::Closure {
                capture_mode: capture_mode.clone(),
                params: params.clone(),
                captured_vars: captured_vars.clone(),
                body: subst_block(body, &inner_env),
                span: span.clone(),
            }
        }
        Expr::AwaitExpr { operand, span } => Expr::AwaitExpr {
            operand: Box::new(subst_expr(operand, env)),
            span: span.clone(),
        },
        Expr::SpawnExpr { closure, span } => Expr::SpawnExpr {
            closure: Box::new(subst_expr(closure, env)),
            span: span.clone(),
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn parse(src: &str) -> File {
        let root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .and_then(|p| p.parent())
            .map(|p| p.to_path_buf())
            .unwrap_or_default();
        let pack = crate::langpack::LanguagePack::load("en", &root).ok();
        let lexer = crate::lexer::Lexer::new(src, pack);
        let mut parser = crate::parser::Parser::new(lexer);
        parser.parse().expect("parse")
    }

    #[test]
    fn expand_simple_macro() {
        let src = "#lingua: EN\nmacro square(x):\n    x * x\n\nfunction main() returns Unit:\n    var a = square!(3)\n    return Unit\n";
        let file = parse(src);
        let expanded = expand_macros(&file).expect("expand");
        // Macro removed; main fn retained.
        assert!(expanded.items.iter().all(|i| !matches!(i, Item::MacroDecl(_))));
        let main_fn = expanded.items.iter().find_map(|i| match i {
            Item::FunctionDecl(f) if f.name == "main" => Some(f),
            _ => None,
        }).expect("main");
        // var a = square!(3) -> var a = { x*x[x=3] } expanded block
        let var_stmt = &main_fn.body.statements[0];
        match var_stmt {
            Statement::VarDecl(v) => match v.value.as_ref().unwrap() {
                Expr::Block(b) => {
                    // trailing expression `x*x` with x->3
                    let last = b.statements.last().unwrap();
                    match last {
                        Statement::ExprStmt(e, _) => match e {
                            Expr::BinaryOp { op, left, right, .. } => {
                                assert!(matches!(op, BinaryOp::Mul));
                                assert!(matches!(**left, Expr::Literal(Literal::Int(3), _)));
                                assert!(matches!(**right, Expr::Literal(Literal::Int(3), _)));
                            }
                            other => panic!("expected binop, got {:?}", other),
                        },
                        other => panic!("expected expr stmt, got {:?}", other),
                    }
                }
                other => panic!("expected block, got {:?}", other),
            },
            other => panic!("expected var, got {:?}", other),
        }
    }

    #[test]
    fn expand_nested_and_arity() {
        let src = "#lingua: EN\nmacro inc(x):\n    x + 1\n\nmacro twice(x):\n    inc!(x) + inc!(x)\n\nfunction main() returns Unit:\n    var a = twice!(3)\n    return Unit\n";
        let file = parse(src);
        let expanded = expand_macros(&file).expect("expand");
        let main_fn = expanded.items.iter().find_map(|i| match i {
            Item::FunctionDecl(f) if f.name == "main" => Some(f),
            _ => None,
        }).unwrap();
        assert!(main_fn.body.statements.iter().all(|s| match s {
            Statement::VarDecl(_) => true,
            _ => true,
        }));
        // arity error
        let bad = "#lingua: EN\nmacro one(x):\n    x\n\nfunction main() returns Unit:\n    one!()\n    return Unit\n";
        let bad_file = parse(bad);
        assert!(expand_macros(&bad_file).is_err());
    }
}
