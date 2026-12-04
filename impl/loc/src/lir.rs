use crate::ast::*;

/// Emit LIR text from an AST (SPEC-06).
/// Uses canonical register names (%r1, %r2, ...) for byte-identical output across languages.
pub struct LirEmitter {
    output: String,
    reg_counter: usize,
    label_counter: usize,
    /// Map from source variable name to canonical register name.
    var_map: std::collections::HashMap<String, String>,
    var_types: std::collections::HashMap<String, Type>,
    fn_returns: std::collections::HashMap<String, String>,
}

impl LirEmitter {
    pub fn new() -> Self {
        LirEmitter {
            output: String::new(),
            reg_counter: 0,
            label_counter: 0,
            var_map: std::collections::HashMap::new(),
            var_types: std::collections::HashMap::new(),
            fn_returns: std::collections::HashMap::new(),
        }
    }

    pub fn emit(&mut self, file: &File) -> String {
        // Collect function return types
        for item in &file.items {
            match item {
                Item::FunctionDecl(f) => {
                    let ret = f.return_type.as_ref().map(|t| t.lir_name()).unwrap_or_else(|| "unit".into());
                    self.fn_returns.insert(f.name.clone(), ret);
                }
                Item::ImplDecl(im) => {
                    for m in &im.methods {
                        let ret = m.return_type.as_ref().map(|t| t.lir_name()).unwrap_or_else(|| "unit".into());
                        self.fn_returns.insert(format!("{}_{}", im.target, m.name), ret);
                    }
                }
                _ => {}
            }
        }
        self.output.push_str("lir 1.2.0\n");
        self.output.push_str(&format!("module {} {{\n", "main"));
        for item in &file.items {
            self.emit_item(item);
        }
        self.output.push_str("}\n");
        self.output.clone()
    }

    fn emit_item(&mut self, item: &Item) {
        match item {
            Item::FunctionDecl(f) => self.emit_function(f),
            Item::InterfaceDecl(_i) => {
                // Interface is a declaration only; no codegen
            }
            Item::ImplDecl(im) => {
                // Emit impl methods as prefixed functions to avoid name collisions.
                for m in &im.methods {
                    self.emit_function_prefixed(m, &im.target);
                }
            }
            _ => {}
        }
    }

    fn emit_function(&mut self, f: &FunctionDecl) {
        if f.is_extern {
            let params_str = f.params.iter()
                .map(|p| format!("{} {}", p.ty.lir_name(), p.name))
                .collect::<Vec<_>>()
                .join(", ");
            let ret_str = f.return_type.as_ref()
                .map(|t| t.lir_name())
                .unwrap_or_else(|| "unit".into());
            self.output.push_str(&format!("  extern fn {} : ({}) -> {}\n", f.name, params_str, ret_str));
            return;
        }
        let params_str = f.params.iter()
            .map(|p| format!("{} {}", p.ty.lir_name(), p.name))
            .collect::<Vec<_>>()
            .join(", ");
        let ret_str = f.return_type.as_ref()
            .map(|t| t.lir_name())
            .unwrap_or_else(|| "unit".into());

        self.output.push_str(&format!("  fn {} : ({}) -> {}\n", f.name, params_str, ret_str));
        self.output.push_str("  entry:\n");
        // Reset register counter for each function to ensure canonical LIR
        self.reg_counter = 0;
        let has_return = self.block_has_return(&f.body);
        self.emit_block(&f.body);
        if !has_return {
            self.output.push_str("    ret unit\n");
        }
        self.output.push_str("  }\n");
    }

    fn emit_function_prefixed(&mut self, f: &FunctionDecl, prefix: &str) {
        let name = format!("{}_{}", prefix, f.name);
        if f.is_extern {
            let params_str = f.params.iter()
                .map(|p| format!("{} {}", p.ty.lir_name(), p.name))
                .collect::<Vec<_>>()
                .join(", ");
            let ret_str = f.return_type.as_ref()
                .map(|t| t.lir_name())
                .unwrap_or_else(|| "unit".into());
            self.output.push_str(&format!("  extern fn {} : ({}) -> {}\n", name, params_str, ret_str));
            return;
        }
        let params_str = f.params.iter()
            .map(|p| format!("{} {}", p.ty.lir_name(), p.name))
            .collect::<Vec<_>>()
            .join(", ");
        let ret_str = f.return_type.as_ref()
            .map(|t| t.lir_name())
            .unwrap_or_else(|| "unit".into());

        self.output.push_str(&format!("  fn {} : ({}) -> {}\n", name, params_str, ret_str));
        self.output.push_str("  entry:\n");
        let has_return = self.block_has_return(&f.body);
        self.emit_block(&f.body);
        if !has_return {
            self.output.push_str("    ret unit\n");
        }
        self.output.push_str("  }\n");
    }

    fn emit_block(&mut self, block: &Block) {
        for stmt in &block.statements {
            self.emit_statement(stmt);
        }
    }

    fn block_has_return(&self, block: &Block) -> bool {
        // A block is considered to "return" only if its LAST statement
        // unconditionally returns on all paths. This avoids emitting a
        // dangling `ret` after a partial branch or skipping a needed
        // terminator when only one arm of an if returns.
        let last = match block.statements.last() {
            Some(s) => s,
            None => return false,
        };
        match last {
            Statement::ReturnStmt(_) => true,
            Statement::IfStmt(i) => {
                // Both arms must return for the if to be a guaranteed return.
                let then_ret = self.block_has_return(&i.then_block);
                let else_ret = i.else_block.as_ref().map(|eb| self.block_has_return(eb)).unwrap_or(false);
                // If there is no else, the if does not guarantee a return.
                then_ret && i.else_block.is_some() && else_ret
            }
            Statement::QuantumBlock(b) => self.block_has_return(b),
            _ => false,
        }
    }

    fn emit_statement(&mut self, stmt: &Statement) {
        match stmt {
            Statement::VarDecl(v) => {
                let slot = self.new_reg();
                let ty_name = v.ty.as_ref().map(|t| t.lir_name()).unwrap_or_else(|| {
                    // infer from value
                    if let Some(val) = &v.value {
                        match val {
                            Expr::VecLit { elements, .. } => {
                                let n = elements.len();
                                if n == 4 { "v4f32".to_string() }
                                else if n == 8 { "v8f32".to_string() }
                                else if n == 2 { "v2f64".to_string() }
                                else { "i32".to_string() }
                            }
                            Expr::BinaryOp { left, right, .. } => {
                                // Check if either operand is a vector
                                let left_vec = if let Expr::Ident(name, _) = left.as_ref() {
                                    self.var_types.get(name).map(|t| matches!(t, Type::VecF32x4 | Type::VecF32x8 | Type::VecF64x2 | Type::VecI32x4 | Type::VecI32x8 | Type::VecI64x2)).unwrap_or(false)
                                } else if matches!(left.as_ref(), Expr::VecLit { .. }) {
                                    true
                                } else { false };
                                let right_vec = if let Expr::Ident(name, _) = right.as_ref() {
                                    self.var_types.get(name).map(|t| matches!(t, Type::VecF32x4 | Type::VecF32x8 | Type::VecF64x2 | Type::VecI32x4 | Type::VecI32x8 | Type::VecI64x2)).unwrap_or(false)
                                } else if matches!(right.as_ref(), Expr::VecLit { .. }) {
                                    true
                                } else { false };
                                if left_vec || right_vec {
                                    "v4f32".to_string()
                                } else {
                                    "i32".to_string()
                                }
                            }
                            Expr::Ident(name, _) => {
                                self.var_types.get(name).map(|t| t.lir_name()).unwrap_or_else(|| "i32".to_string())
                            }
                            Expr::Call { callee, .. } => {
                                if let Expr::Ident(name, _) = callee.as_ref() {
                                    match name.as_str() {
                                        "read_file" | "c_read_file" | "generate" | "generate_text" => "string".to_string(),
                                        "create_mutex" | "new_mutex" => "i64".to_string(),
                                        "cpu_count" => "i32".to_string(),
                                        _ => "i32".to_string(),
                                    }
                                } else {
                                    "i32".to_string()
                                }
                            }
                            _ => "i32".to_string(),
                        }
                    } else {
                        "i32".to_string()
                    }
                });
                self.output.push_str(&format!("    {} = alloca {}\n", slot, ty_name));
                if let Some(val) = &v.value {
                    let val_reg = self.emit_expr(val);
                    self.output.push_str(&format!("    store {}, {}\n", slot, val_reg));
                }
                self.var_map.insert(v.name.clone(), slot);
                let ty = if let Some(ty) = &v.ty {
                    ty.clone()
                } else if let Some(val) = &v.value {
                    match val {
                        Expr::VecLit { elements, .. } => {
                            let n = elements.len();
                            if n == 2 { Type::VecF64x2 }
                            else if n == 8 { Type::VecF32x8 }
                            else { Type::VecF32x4 }
                        }
                        Expr::BinaryOp { left, right, .. } => {
                            let left_vec = if let Expr::Ident(name, _) = left.as_ref() {
                                self.var_types.get(name).map(|t| matches!(t, Type::VecF32x4 | Type::VecF32x8 | Type::VecF64x2 | Type::VecI32x4 | Type::VecI32x8 | Type::VecI64x2)).unwrap_or(false)
                            } else if matches!(left.as_ref(), Expr::VecLit { .. }) {
                                true
                            } else { false };
                            let right_vec = if let Expr::Ident(name, _) = right.as_ref() {
                                self.var_types.get(name).map(|t| matches!(t, Type::VecF32x4 | Type::VecF32x8 | Type::VecF64x2 | Type::VecI32x4 | Type::VecI32x8 | Type::VecI64x2)).unwrap_or(false)
                            } else if matches!(right.as_ref(), Expr::VecLit { .. }) {
                                true
                            } else { false };
                            if left_vec || right_vec {
                                Type::VecF32x4
                            } else {
                                Type::Int32
                            }
                        }
                        Expr::Ident(name, _) => {
                            self.var_types.get(name).cloned().unwrap_or(Type::Int32)
                        }
                        Expr::Call { callee, .. } => {
                            if let Expr::Ident(name, _) = callee.as_ref() {
                                match name.as_str() {
                                    "create_mutex" | "new_mutex" => Type::Int64,
                                    "read_file" | "c_read_file" | "generate" | "generate_text" => Type::String,
                                    _ => Type::Int32,
                                }
                            } else {
                                Type::Int32
                            }
                        }
                        _ => Type::Int32,
                    }
                } else {
                    Type::Int32
                };
                self.var_types.insert(v.name.clone(), ty);
            }
            Statement::ConstDecl(c) => {
                let slot = self.new_reg();
                let ty_name = c.ty.lir_name();
                self.output.push_str(&format!("    {} = alloca {}\n", slot, ty_name));
                let val_reg = self.emit_expr(&c.value);
                self.output.push_str(&format!("    store {}, {}\n", slot, val_reg));
                self.var_map.insert(c.name.clone(), slot);
                self.var_types.insert(c.name.clone(), c.ty.clone());
            }
            Statement::ExprStmt(e, _) => {
                let _ = self.emit_expr(e);
            }
            Statement::AsmStmt(code, _) => {
                self.output.push_str(&format!("    asm \"{}\"\n", code.replace('"', "\\\"")));
            }
            Statement::ReturnStmt(r) => {
                if let Some(v) = &r.value {
                    match v {
                        Expr::Literal(Literal::Unit, _) => {
                            self.output.push_str("    ret unit\n");
                        }
                        _ => {
                            let reg = self.emit_expr(v);
                            self.output.push_str(&format!("    ret {}\n", reg));
                        }
                    }
                } else {
                    self.output.push_str("    ret unit\n");
                }
            }
            Statement::IfStmt(i) => {
                let cond_reg = self.emit_expr(&i.cond);
                let then_label = self.new_label();
                let else_label = self.new_label();
                let end_label = self.new_label();
                // if cond then goto then_label else goto else_label
                self.output.push_str(&format!("    br.cond {} {}, {}\n", cond_reg, then_label, else_label));
                self.output.push_str(&format!("  {}:\n", then_label));
                self.emit_block(&i.then_block);
                self.output.push_str(&format!("    br {}\n", end_label));
                self.output.push_str(&format!("  {}:\n", else_label));
                if let Some(eb) = &i.else_block {
                    self.emit_block(eb);
                    self.output.push_str(&format!("    br {}\n", end_label));
                }
                self.output.push_str(&format!("  {}:\n", end_label));
            }
            Statement::WhileStmt(w) => {
                let start_label = self.new_label();
                let body_label = self.new_label();
                let end_label = self.new_label();
                self.output.push_str(&format!("  {}:\n", start_label));
                let cond_reg = self.emit_expr(&w.cond);
                self.output.push_str(&format!("    br.cond {} {}, {}\n", cond_reg, body_label, end_label));
                self.output.push_str(&format!("  {}:\n", body_label));
                self.emit_block(&w.body);
                self.output.push_str(&format!("    br {}\n", start_label));
                self.output.push_str(&format!("  {}:\n", end_label));
            }
            Statement::QuantumBlock(b) => {
                self.output.push_str("    effect.enter quantum\n");
                self.emit_block(b);
                self.output.push_str("    effect.exit quantum\n");
            }
            _ => {}
        }
    }

    fn emit_expr(&mut self, e: &Expr) -> String {
        match e {
            Expr::Literal(Literal::Int(v), _) => {
                let reg = self.new_reg();
                self.output.push_str(&format!("    {} = const.int {}\n", reg, v));
                reg
            }
            Expr::Literal(Literal::Float(v), _) => {
                let reg = self.new_reg();
                self.output.push_str(&format!("    {} = const.float {}\n", reg, v));
                reg
            }
            Expr::Literal(Literal::Bool(b), _) => {
                let reg = self.new_reg();
                self.output.push_str(&format!("    {} = const.bool {}\n", reg, if *b { 1 } else { 0 }));
                reg
            }
            Expr::Literal(Literal::String(s), _) => {
                let reg = self.new_reg();
                // Escape special characters for LIR (LEX-079: bidi controls → \\u{XXXX})
                let escaped = s.chars().map(|c| {
                    match c {
                        '"' => "\\\"".to_string(),
                        '\\' => "\\\\".to_string(),
                        '\n' => "\\n".to_string(),
                        '\t' => "\\t".to_string(),
                        '\r' => "\\r".to_string(),
                        '\0' => "\\0".to_string(),
                        c if (c as u32) >= 0x200E && (c as u32) <= 0x200F => format!("\\u{{{:04X}}}", c as u32),
                        c if (c as u32) >= 0x202A && (c as u32) <= 0x202E => format!("\\u{{{:04X}}}", c as u32),
                        c if (c as u32) >= 0x2066 && (c as u32) <= 0x2069 => format!("\\u{{{:04X}}}", c as u32),
                        c if (c as u32) == 0x2028 || (c as u32) == 0x2029 => format!("\\u{{{:04X}}}", c as u32),
                        c => c.to_string(),
                    }
                }).collect::<String>();
                self.output.push_str(&format!("    {} = const.str \"{}\"\n", reg, escaped));
                reg
            }
            Expr::Literal(Literal::Char(c), _) => {
                let reg = self.new_reg();
                self.output.push_str(&format!("    {} = const.char '{}'\n", reg, c));
                reg
            }
            Expr::Literal(Literal::Byte(b), _) => {
                let reg = self.new_reg();
                self.output.push_str(&format!("    {} = const.byte {}\n", reg, b));
                reg
            }
            Expr::Literal(Literal::Null, _) => {
                let reg = self.new_reg();
                self.output.push_str(&format!("    {} = const.null\n", reg));
                reg
            }
            Expr::Literal(Literal::Unit, _) => {
                let reg = self.new_reg();
                self.output.push_str(&format!("    {} = const.unit\n", reg));
                reg
            }
            Expr::VecLit { elements, .. } => {
                let reg = self.new_reg();
                let elems: Vec<String> = elements.iter().map(|e| self.emit_expr(e)).collect();
                self.output.push_str(&format!("    {} = vconst {}\n", reg, elems.join(", ")));
                reg
            }
            Expr::Ident(name, _) => {
                // Use canonical register from var_map if available
                if let Some(slot) = self.var_map.get(name).cloned() {
                    // Slot-based variable: load from slot
                    let reg = self.new_reg();
                    self.output.push_str(&format!("    {} = load {}\n", reg, slot));
                    reg
                } else {
                    // Unknown identifier — create a new register reference
                    format!("%{}", name)
                }
            }
            Expr::Assign { target, value, .. } => {
                let val_reg = self.emit_expr(value);
                match target.as_ref() {
                    Expr::Ident(name, _) => {
                        if let Some(slot) = self.var_map.get(name).cloned() {
                            self.output.push_str(&format!("    store {}, {}\n", slot, val_reg));
                        }
                        val_reg
                    }
                    Expr::Index { object, index, .. } => {
                        let obj_reg = self.emit_expr(object);
                        let idx_reg = self.emit_expr(index);
                        let reg = self.new_reg();
                        self.output.push_str(&format!("    {} = store {}, {}, {}\n", reg, obj_reg, idx_reg, val_reg));
                        reg
                    }
                    _ => {
                        let _ = self.emit_expr(target);
                        val_reg
                    }
                }
            }
            Expr::BinaryOp { op, left, right, .. } => {
                let is_vec = matches!(left.as_ref(), Expr::VecLit { .. }) || matches!(right.as_ref(), Expr::VecLit { .. })
                    || (if let Expr::Ident(name, _) = left.as_ref() { self.var_types.get(name).map(|t| matches!(t, Type::VecF32x4 | Type::VecF32x8 | Type::VecF64x2 | Type::VecI32x4 | Type::VecI32x8 | Type::VecI64x2)).unwrap_or(false) } else { false })
                    || (if let Expr::Ident(name, _) = right.as_ref() { self.var_types.get(name).map(|t| matches!(t, Type::VecF32x4 | Type::VecF32x8 | Type::VecF64x2 | Type::VecI32x4 | Type::VecI32x8 | Type::VecI64x2)).unwrap_or(false) } else { false });
                let l = self.emit_expr(left);
                let r = self.emit_expr(right);
                let reg = self.new_reg();
                let op_str = if is_vec {
                    match op {
                        BinaryOp::Add => "vadd",
                        BinaryOp::Sub => "vsub",
                        BinaryOp::Mul => "vmul",
                        BinaryOp::Div => "vdiv",
                        _ => "add",
                    }
                } else {
                    match op {
                        BinaryOp::Add => "add",
                        BinaryOp::Sub => "sub",
                        BinaryOp::Mul => "mul",
                        BinaryOp::Div => "div",
                        BinaryOp::Rem => "rem",
                        BinaryOp::Eq => "eq",
                        BinaryOp::Ne => "ne",
                        BinaryOp::Lt => "lt",
                        BinaryOp::Le => "le",
                        BinaryOp::Gt => "gt",
                        BinaryOp::Ge => "ge",
                        BinaryOp::And => "and",
                        BinaryOp::Or => "or",
                        BinaryOp::BitAnd => "bitand",
                        BinaryOp::BitOr => "bitor",
                        BinaryOp::BitXor => "bitxor",
                        BinaryOp::Shl => "shl",
                        BinaryOp::Shr => "shr",
                    }
                };
                self.output.push_str(&format!("    {} = {} {}, {}\n", reg, op_str, l, r));
                reg
            }
            Expr::UnaryOp { op, operand, .. } => {
                let o = self.emit_expr(operand);
                let reg = self.new_reg();
                let op_str = match op {
                    UnaryOp::Not => "not",
                    UnaryOp::Neg => "neg",
                    UnaryOp::BitNot => "bitnot",
                };
                self.output.push_str(&format!("    {} = {} {}\n", reg, op_str, o));
                reg
            }
            Expr::Borrow { operand, .. } => {
                // A borrow is a non-owning reference: in LIR it aliases the
                // borrowed value's register (no copy, no move).
                self.emit_expr(operand)
            }
            Expr::MethodCall { object, method, args, .. } => {
                // Resolve to function call: method(args...) or obj_method(obj, args...)
                let _ = self.emit_expr(object);
                let arg_strs: Vec<String> = args.iter().map(|a| self.emit_expr(a)).collect();
                let reg = self.new_reg();
                self.output.push_str(&format!("    {} = call %{}({})\n", reg, method, arg_strs.join(", ")));
                reg
            }
            Expr::Call { callee, args, .. } => {
                let callee_name = if let Expr::Ident(n, _) = callee.as_ref() { n.clone() } else { String::new() };
                let callee_str = self.emit_expr(callee);
                let arg_strs: Vec<String> = args.iter().map(|a| self.emit_expr(a)).collect();
                let is_void = self.fn_returns.get(&callee_name).map(|r| r == "unit").unwrap_or(false)
                    || matches!(callee_name.as_str(), "train_model" | "train_from_file" | "write_file" | "c_write_file" | "stdout" | "c_puts" | "reset_model");
                if is_void {
                    self.output.push_str(&format!("    call {}({})\n", callee_str, arg_strs.join(", ")));
                    // Return a dummy register
                    let reg = self.new_reg();
                    self.output.push_str(&format!("    {} = const.int 0\n", reg));
                    reg
                } else {
                    let reg = self.new_reg();
                    self.output.push_str(&format!("    {} = call {}({})\n", reg, callee_str, arg_strs.join(", ")));
                    reg
                }
            }
            Expr::FieldAccess { object, field, .. } => {
                let obj = self.emit_expr(object);
                let reg = self.new_reg();
                self.output.push_str(&format!("    {} = getfield {}, {}\n", reg, obj, field));
                reg
            }
            Expr::Index { object, index, .. } => {
                let obj = self.emit_expr(object);
                let idx = self.emit_expr(index);
                let reg = self.new_reg();
                self.output.push_str(&format!("    {} = index {}, {}\n", reg, obj, idx));
                reg
            }
            Expr::Cast { expr, target_type, .. } => {
                let e = self.emit_expr(expr);
                let reg = self.new_reg();
                self.output.push_str(&format!("    {} = cast {} as {}\n", reg, e, target_type.lir_name()));
                reg
            }
            Expr::Closure { capture_mode, params, captured_vars, body, .. } => {
                // Emit closure as an anonymous function with captured environment
                let closure_reg = self.new_reg();
                let cap_str = match capture_mode {
                    CaptureMode::Move => "move",
                    CaptureMode::Shared => "ref",
                    CaptureMode::Mutable => "mut",
                };
                self.output.push_str(&format!(
                    "    {} = closure {} ({}) {{\n",
                    closure_reg, cap_str, params.len()
                ));
                // Emit captured variables
                for var in captured_vars {
                    let e = if let Some(slot) = self.var_map.get(var) {
                        format!("load {}", slot)
                    } else {
                        format!("%{}", var)
                    };
                    self.output.push_str(&format!("      capture {} as {}\n", var, e));
                }
                // Emit body (save current output, emit body, restore)
                let saved_output = self.output.clone();
                self.output = String::new();
                self.output.push_str("      body:\n");
                self.emit_block(&body);
                let body_lir = self.output.clone();
                self.output = saved_output;
                self.output.push_str(&body_lir);
                self.output.push_str("    }\n");
                closure_reg
            }
            _ => {
                let reg = self.new_reg();
                self.output.push_str(&format!("    {} = const.unit\n", reg));
                reg
            }
        }
    }

    fn new_reg(&mut self) -> String {
        self.reg_counter += 1;
        format!("%r{}", self.reg_counter)
    }

    fn new_label(&mut self) -> String {
        self.label_counter += 1;
        format!("L{}", self.label_counter)
    }
}
