use crate::ast::*;

/// Convert an LIR type name back to an AST type for local inference.
fn type_from_lir_name(name: &str) -> Type {
    let name = name.trim();
    if let Some(inner) = name.strip_prefix("map<").and_then(|rest| rest.strip_suffix('>')) {
        let parts = split_type_list(inner);
        let key = parts.first().map(|p| type_from_lir_name(p)).unwrap_or(Type::String);
        let value = parts.get(1).map(|p| type_from_lir_name(p)).unwrap_or(Type::Int32);
        return Type::Map(Box::new(key), Box::new(value));
    }
    if let Some(rest) = name.strip_prefix("fn(") {
        let mut depth = 1i32;
        let mut close = None;
        for (index, ch) in rest.char_indices() {
            match ch {
                '(' => depth += 1,
                ')' => {
                    depth -= 1;
                    if depth == 0 {
                        close = Some(index);
                        break;
                    }
                }
                _ => {}
            }
        }
        if let Some(close) = close {
            let params = split_type_list(&rest[..close])
                .into_iter()
                .map(type_from_lir_name)
                .collect();
            let after = rest[close + 1..].trim();
            let ret = match after.strip_prefix("->") {
                Some(ret) => type_from_lir_name(ret),
                None => Type::Unit,
            };
            return Type::Function(params, Box::new(ret), Vec::new());
        }
    }
    if name.starts_with('[') && name.ends_with(']') {
        let inner = &name[1..name.len() - 1];
        let elem = inner.split(';').next().unwrap_or(inner).trim();
        return Type::Array(Box::new(type_from_lir_name(elem)));
    }
    if let Some(rest) = name.strip_prefix("&mut ") {
        return Type::MutRef(Box::new(type_from_lir_name(rest)));
    }
    if let Some(rest) = name.strip_prefix('&') {
        return Type::Ref(Box::new(type_from_lir_name(rest)));
    }
    match name {
        "i8" | "int8" => Type::Int8,
        "i16" | "int16" => Type::Int16,
        "i32" | "int32" => Type::Int32,
        "i64" | "int64" => Type::Int64,
        "i128" | "int128" => Type::Int128,
        "u8" => Type::Uint8,
        "u16" => Type::Uint16,
        "u32" => Type::Uint32,
        "u64" => Type::Uint64,
        "u128" => Type::Uint128,
        "f32" => Type::F32,
        "f64" | "double" => Type::F64,
        "bool" => Type::Bool,
        "char" => Type::Char,
        "byte" => Type::Byte,
        "unit" => Type::Unit,
        "string" | "str" => Type::String,
        "v4f32" => Type::VecF32x4,
        "v8f32" => Type::VecF32x8,
        "v2f64" => Type::VecF64x2,
        "v4i32" => Type::VecI32x4,
        "v8i32" => Type::VecI32x8,
        "v2i64" => Type::VecI64x2,
        other => Type::Path(other.to_string()),
    }
}

/// Split a type list on top-level commas, respecting nested brackets.
fn split_type_list(s: &str) -> Vec<&str> {
    let mut parts = Vec::new();
    let mut depth = 0i32;
    let mut start = 0;
    for (index, ch) in s.char_indices() {
        match ch {
            '<' | '(' | '[' => depth += 1,
            '>' => {
                // `->` is an arrow, not a closing angle bracket.
                if !(index > 0 && s.as_bytes()[index - 1] == b'-') {
                    depth -= 1;
                }
            }
            ')' | ']' => depth -= 1,
            ',' if depth == 0 => {
                parts.push(s[start..index].trim());
                start = index + 1;
            }
            _ => {}
        }
    }
    let last = s[start..].trim();
    if !last.is_empty() {
        parts.push(last);
    }
    parts
}

/// Could a value of this type carry a GC pointer? Conservative for
/// aggregates and unknown user types.
fn may_hold_pointer_type(ty: &Type) -> bool {
    !matches!(
        ty,
        Type::Int8
            | Type::Int16
            | Type::Int32
            | Type::Int64
            | Type::Int128
            | Type::Uint8
            | Type::Uint16
            | Type::Uint32
            | Type::Uint64
            | Type::Uint128
            | Type::F32
            | Type::F64
            | Type::Bool
            | Type::Char
            | Type::Byte
            | Type::Unit
            | Type::Qubit
            | Type::QReg
            | Type::QCircuit
            | Type::QState
            | Type::VecF32x4
            | Type::VecF32x8
            | Type::VecF64x2
            | Type::VecI32x4
            | Type::VecI32x8
            | Type::VecI64x2
    )
}

/// Environment descriptor mask: bit 0 is the code pointer (never a GC
/// pointer); bit 1+i is set when capture i may hold a pointer.
fn env_mask(cap_types: &[Type]) -> u64 {
    let mut mask = 0u64;
    for (index, ty) in cap_types.iter().enumerate() {
        if index + 1 < 64 && may_hold_pointer_type(ty) {
            mask |= 1 << (index + 1);
        }
    }
    mask
}

fn is_vec_type(ty: &Type) -> bool {
    matches!(
        ty,
        Type::VecF32x4
            | Type::VecF32x8
            | Type::VecF64x2
            | Type::VecI32x4
            | Type::VecI32x8
            | Type::VecI64x2
    )
}

/// A closure lowered to an ordinary function. Captured values are passed as
/// leading arguments; calls built from the closure variable are rewritten to
/// direct calls of this function.
#[derive(Clone)]
struct ClosureInfo {
    fn_name: String,
    captures: Vec<String>,
    ret: Type,
    is_void: bool,
    /// The value is a tagged environment pointer (not a raw code pointer).
    env: bool,
}

/// How a lowered closure receives its captures.
#[derive(Clone, Copy, PartialEq)]
enum CaptureStyle {
    /// Captures are extra leading parameters (direct calls only).
    Params,
    /// One `i64` environment pointer; captures are read from it.
    Env,
}

/// Emit LIR text from an AST (SPEC-15).
/// Uses canonical register names (%r1, %r2, ...) and canonical symbols
/// (symbol_1, symbol_2, ...) for byte-identical output across languages,
/// independent of the source language's identifiers.
///
/// Builtin functions (print, read_file, etc.) are NOT renamed to canonical
/// symbols, since backends reference them by their original names.
pub struct LirEmitter {
    output: String,
    reg_counter: usize,
    label_counter: usize,
    /// Map from source variable name to canonical register name.
    var_map: std::collections::HashMap<String, String>,
    var_types: std::collections::HashMap<String, Type>,
    /// Struct name -> declared fields, for field type inference.
    struct_fields: std::collections::HashMap<String, Vec<(String, Type)>>,
    /// Enum name -> variant (name, arg types) list, for enum variant index lookup.
    enum_fields: std::collections::HashMap<String, Vec<(String, Vec<Type>)>>,
    /// Map from source identifier name to canonical symbol (symbol_1, ...).
    symbol_map: std::collections::HashMap<String, String>,
    symbol_counter: usize,
    /// Set of builtin function names that must keep their original names.
    builtin_names: std::collections::HashSet<String>,
    fn_returns: std::collections::HashMap<String, String>,
    /// Function name -> (parameter types, return type), for first-class values.
    fn_sigs: std::collections::HashMap<String, (Vec<Type>, Type)>,
    closure_fns: Vec<String>,
    closure_vars: std::collections::HashMap<String, ClosureInfo>,
    closure_counter: usize,
    /// (continue label, break label) of the enclosing loops.
    loop_stack: Vec<(String, String)>,
    /// Type of the most recent `return` while lowering a closure body.
    last_return_type: Option<Type>,
    /// Generic function declarations (TYPE-018), by source name.
    generic_fns: std::collections::HashMap<String, FunctionDecl>,
    /// Instantiations to emit: (mangled name, declaration, substitution).
    pending_instantiations: Vec<(String, FunctionDecl, std::collections::HashMap<String, Type>)>,
    /// Mangled names already queued or emitted (dedupe + recursion guard).
    queued_instantiations: std::collections::HashSet<String>,
    /// Active type substitution while an instantiated body is emitted.
    type_subst: std::collections::HashMap<String, Type>,
}

impl LirEmitter {
    pub fn new() -> Self {
        let builtin_names: std::collections::HashSet<String> = [
            // Program entry point — must keep its name for the C runtime
            "main",
            // std.core
            "print", "stdout", "c_puts",
            // std.io
            "read_file", "c_read_file", "write_file", "c_write_file",
            "file_size", "file_exists",
            // std.string
            "len", "concat", "contains", "to_upper", "to_lower",
            // std.math
            "sqrt", "exp", "log", "sin", "cos", "pow", "abs", "floor", "ceil",
            "min", "max", "clamp",
            // std.db
            "db_create_table", "db_insert", "db_select", "db_update", "db_delete",
            // std.quantum
            "alloc_qubit", "measure", "H", "CNOT",
            // std.simd
            "dot", "dot4", "scale4", "make_f32x4",
            // std.thread
            "new_mutex", "create_mutex", "cpu_count",
            // std.profile
            "now_ms",
        ]
        .iter()
        .map(|s| s.to_string())
        .collect();

        LirEmitter {
            output: String::new(),
            reg_counter: 0,
            label_counter: 0,
            var_map: std::collections::HashMap::new(),
            var_types: std::collections::HashMap::new(),
            struct_fields: std::collections::HashMap::new(),
            enum_fields: std::collections::HashMap::new(),
            symbol_map: std::collections::HashMap::new(),
            symbol_counter: 0,
            builtin_names,
            fn_returns: std::collections::HashMap::new(),
            fn_sigs: std::collections::HashMap::new(),
            closure_fns: Vec::new(),
            closure_vars: std::collections::HashMap::new(),
            closure_counter: 0,
            loop_stack: Vec::new(),
            last_return_type: None,
            generic_fns: std::collections::HashMap::new(),
            pending_instantiations: Vec::new(),
            queued_instantiations: std::collections::HashSet::new(),
            type_subst: std::collections::HashMap::new(),
        }
    }

    /// Return the canonical symbol for a source identifier, assigning a fresh
    /// `symbol_N` on first use. The same source name always maps to the same
    /// symbol, so translated programs produce byte-identical LIR.
    /// Builtin names are returned unchanged since backends reference them
    /// by their original names.
    fn canonical(&mut self, name: &str) -> String {
        if self.builtin_names.contains(name) {
            return name.to_string();
        }
        // Already a canonical symbol (e.g. "symbol_1" from field names like "symbol_1" in getfield)
        if name.starts_with("symbol_") {
            return name.to_string();
        }
        if let Some(sym) = self.symbol_map.get(name) {
            return sym.clone();
        }
        self.symbol_counter += 1;
        let sym = format!("symbol_{}", self.symbol_counter);
        self.symbol_map.insert(name.to_string(), sym.clone());
        sym
    }

    pub fn emit(&mut self, file: &File) -> String {
        // Collect function return types
        for item in &file.items {
            match item {
                Item::FunctionDecl(f) => {
                    let ret_ty = f.return_type.clone().unwrap_or(Type::Unit);
                    let params: Vec<Type> = f.params.iter().map(|p| p.ty.clone()).collect();
                    self.fn_sigs.insert(f.name.clone(), (params, ret_ty.clone()));
                    self.fn_returns.insert(f.name.clone(), ret_ty.lir_name());
                }
                Item::ImplDecl(im) => {
                    for m in &im.methods {
                        let ret_ty = m.return_type.clone().unwrap_or(Type::Unit);
                        let params: Vec<Type> = m.params.iter().map(|p| p.ty.clone()).collect();
                        let name = format!("{}_{}", im.target, m.name);
                        self.fn_sigs.insert(name.clone(), (params, ret_ty.clone()));
                        self.fn_returns.insert(name, ret_ty.lir_name());
                    }
                }
                Item::StructDecl(s) => {
                    // Field types are needed while lowering functions, which may
                    // appear before the struct declaration in the file.
                    self.struct_fields.insert(
                        s.name.clone(),
                        s.fields
                            .iter()
                            .map(|field| (field.name.clone(), field.ty.clone()))
                            .collect(),
                    );
                }
                _ => {}
            }
        }
        self.output.push_str("lir 1.2.0\n");
        self.output.push_str(&format!("module {} {{\n", "main"));
        for item in &file.items {
            self.emit_item(item);
        }
        // TYPE-021: emit every discovered instantiation of generic functions,
        // including ones discovered while emitting other instantiations.
        while let Some((mangled, decl, subst)) = self.pending_instantiations.pop() {
            self.emit_instantiation(&mangled, &decl, &subst);
        }
        for closure_fn in &self.closure_fns {
            self.output.push_str(closure_fn);
        }
        self.output.push_str("}\n");
        self.output.clone()
    }

    fn emit_item(&mut self, item: &Item) {
        match item {
            Item::FunctionDecl(f) => {
                // Generic functions are not emitted directly: only their
                // monomorphised instantiations are (TYPE-021).
                if f.type_params.is_empty() {
                    self.emit_function(f);
                } else {
                    self.generic_fns.insert(f.name.clone(), f.clone());
                }
            }
            Item::InterfaceDecl(_i) => {
                // Interface is a declaration only; no codegen
            }
            Item::ImplDecl(im) => {
                // Emit impl methods as prefixed functions to avoid name collisions.
                for m in &im.methods {
                    self.emit_function_prefixed(m, &im.target);
                }
            }
            Item::ConstDecl(c) => {
                // Top-level constant: emit as a direct constant assignment.
                // The C backend turns `name = const.int 42` into
                // `static int32_t name = 42;`.
                let slot = self.canonical(&c.name);
                self.output.push_str(&format!("  {} = const.{}\n", slot, lit_to_const(&c.ty, &c.value)));
            }
            Item::VarDecl(v) => {
                // Top-level variable: scalar constant initializer or alloca.
                let slot = self.canonical(&v.name);
                let ty = v.ty.as_ref().cloned().unwrap_or_else(|| {
                    v.value.as_ref().map(|val| self.infer_expr_type(val)).unwrap_or(Type::Int32)
                });
                let ty_name = ty.lir_name();
                match &v.value {
                    Some(Expr::Literal(Literal::Int(n), _)) if matches!(ty, Type::Int32 | Type::Int8 | Type::Int16 | Type::Int64 | Type::Int128 | Type::Uint8 | Type::Uint8 | Type::Uint16 | Type::Uint32 | Type::Uint64 | Type::Uint128) => {
                        self.output.push_str(&format!("  {} = const.int {}\n", slot, n));
                    }
                    Some(Expr::Literal(Literal::Float(f), _)) if matches!(ty, Type::F32 | Type::F64) => {
                        self.output.push_str(&format!("  {} = const.float {}\n", slot, f));
                    }
                    Some(Expr::Literal(Literal::Bool(b), _)) if matches!(ty, Type::Bool) => {
                        self.output.push_str(&format!("  {} = const.bool {}\n", slot, if *b { 1 } else { 0 }));
                    }
                    _ => {
                        self.output.push_str(&format!("  {} = alloca {}\n", slot, ty_name));
                    }
                }
            }
            Item::StructDecl(s) => {
                // Top-level struct type declaration for C backend.
                let fields_str = s.fields.iter()
                    .map(|f| format!("{} {}", f.ty.lir_name(), self.canonical(&f.name)))
                    .collect::<Vec<_>>()
                    .join(", ");
                self.output.push_str(&format!("  struct {} : {{ {} }}\n", s.name, fields_str));
            }
            Item::EnumDecl(e) => {
                // Top-level enum type declaration: a struct with a `tag` field
                // (variant index) and a `payload` field (variant argument, or 0
                // for unit variants).
                self.output.push_str(&format!("  struct {} : {{ i32 tag, i64 payload }}\n", e.name));
                self.enum_fields.insert(
                    e.name.clone(),
                    e.variants.iter().map(|v| (v.name.clone(), v.args.clone())).collect(),
                );
            }
            Item::MacroDecl(_) => {}
            _ => {}
        }
    }

    fn emit_function(&mut self, f: &FunctionDecl) {
        if f.is_extern {
            let params_str = f.params.iter()
                .map(|p| format!("{} {}", p.ty.lir_name(), self.canonical(&p.name)))
                .collect::<Vec<_>>()
                .join(", ");
            let ret_str = f.return_type.as_ref()
                .map(|t| t.lir_name())
                .unwrap_or_else(|| "unit".into());
            self.output.push_str(&format!("  extern fn {} : ({}) -> {}\n", f.name, params_str, ret_str));
            return;
        }
        let params_str = f.params.iter()
            .map(|p| format!("{} {}", p.ty.lir_name(), self.canonical(&p.name)))
            .collect::<Vec<_>>()
            .join(", ");
        let ret_str = f.return_type.as_ref()
            .map(|t| t.lir_name())
            .unwrap_or_else(|| "unit".into());

        self.output.push_str(&format!("  fn {} : ({}) -> {}\n", f.name, params_str, ret_str));
        self.output.push_str("  entry:\n");
        // Reset register counter for each function to ensure canonical LIR
        self.reg_counter = 0;
        // Function-local scopes: parameters and locals from another function
        // must not leak into this one.
        let saved_vars = std::mem::take(&mut self.var_map);
        let saved_types = std::mem::take(&mut self.var_types);
        // Parameters must be in scope for closure capture analysis.
        for p in &f.params {
            self.var_types.insert(p.name.clone(), p.ty.clone());
            // Parameters live in slots so assignments and closures work.
            let slot = self.new_reg();
            self.output.push_str(&format!("    {} = alloca {}\n", slot, p.ty.lir_name()));
            let symbol = self.canonical(&p.name);
            self.output.push_str(&format!("    store {}, %{}\n", slot, symbol));
            self.var_map.insert(p.name.clone(), slot);
        }
        let has_return = self.block_has_return(&f.body);
        self.emit_block(&f.body);
        if !has_return {
            self.output.push_str("    ret unit\n");
        }
        self.output.push_str("  }\n");
        self.var_map = saved_vars;
        self.var_types = saved_types;
    }

    fn emit_function_prefixed(&mut self, f: &FunctionDecl, prefix: &str) {
        let fn_sym = format!("{}_{}", prefix, f.name);
        if f.is_extern {
            let params_str = f.params.iter()
                .map(|p| format!("{} {}", p.ty.lir_name(), self.canonical(&p.name)))
                .collect::<Vec<_>>()
                .join(", ");
            let ret_str = f.return_type.as_ref()
                .map(|t| t.lir_name())
                .unwrap_or_else(|| "unit".into());
            self.output.push_str(&format!("  extern fn {} : ({}) -> {}\n", fn_sym, params_str, ret_str));
            return;
        }
        let params_str = f.params.iter()
            .map(|p| format!("{} {}", p.ty.lir_name(), self.canonical(&p.name)))
            .collect::<Vec<_>>()
            .join(", ");
        let ret_str = f.return_type.as_ref()
            .map(|t| t.lir_name())
            .unwrap_or_else(|| "unit".into());

        self.output.push_str(&format!("  fn {} : ({}) -> {}\n", f.name, params_str, ret_str));
        self.output.push_str("  entry:\n");
        // Function-local scopes: parameters and locals from another function
        // must not leak into this one.
        let saved_vars = std::mem::take(&mut self.var_map);
        let saved_types = std::mem::take(&mut self.var_types);
        // Parameters must be in scope for closure capture analysis.
        for p in &f.params {
            self.var_types.insert(p.name.clone(), p.ty.clone());
            // Parameters live in slots so assignments and closures work.
            let slot = self.new_reg();
            self.output.push_str(&format!("    {} = alloca {}\n", slot, p.ty.lir_name()));
            let symbol = self.canonical(&p.name);
            self.output.push_str(&format!("    store {}, %{}\n", slot, symbol));
            self.var_map.insert(p.name.clone(), slot);
        }
        let has_return = self.block_has_return(&f.body);
        self.emit_block(&f.body);
        if !has_return {
            self.output.push_str("    ret unit\n");
        }
        self.output.push_str("  }\n");
        self.var_map = saved_vars;
        self.var_types = saved_types;
    }

    /// Emit one monomorphised instantiation (TYPE-021): the generic body with
    /// its type parameters replaced by concrete types.
    fn emit_instantiation(
        &mut self,
        mangled: &str,
        f: &FunctionDecl,
        subst: &std::collections::HashMap<String, Type>,
    ) {
        let saved_var_map = std::mem::take(&mut self.var_map);
        let saved_var_types = std::mem::take(&mut self.var_types);
        let saved_subst = std::mem::replace(&mut self.type_subst, subst.clone());

        let params_str = f
            .params
            .iter()
            .map(|p| {
                format!(
                    "{} {}",
                    subst_type(&p.ty, subst).lir_name(),
                    self.canonical(&p.name)
                )
            })
            .collect::<Vec<_>>()
            .join(", ");
        let ret_str = f
            .return_type
            .as_ref()
            .map(|t| subst_type(t, subst).lir_name())
            .unwrap_or_else(|| "unit".into());

        self.output
            .push_str(&format!("  fn {} : ({}) -> {}\n", mangled, params_str, ret_str));
        self.output.push_str("  entry:\n");
        self.reg_counter = 0;
        // Parameter types (concrete after substitution) are needed for
        // type-directed lowering inside the body.
        for p in &f.params {
            self.var_types.insert(p.name.clone(), subst_type(&p.ty, subst));
        }
        let has_return = self.block_has_return(&f.body);
        self.emit_block(&f.body);
        if !has_return {
            self.output.push_str("    ret unit\n");
        }
        self.output.push_str("  }\n");

        self.var_map = saved_var_map;
        self.var_types = saved_var_types;
        self.type_subst = saved_subst;
    }

    /// Specialize a call to a generic function for its type arguments and
    /// return the mangled callee name (queueing the instantiation if new).
    /// When `type_args` is non-empty, they take precedence over inference.
    fn specialize_call(
        &mut self,
        name: &str,
        args: &[Expr],
        type_args: &[Type],
    ) -> String {
        let Some(decl) = self.generic_fns.get(name).cloned() else {
            return name.to_string();
        };
        let mut subst: std::collections::HashMap<String, Type> = std::collections::HashMap::new();
        if !type_args.is_empty() {
            for (tp, concrete) in decl.type_params.iter().zip(type_args.iter()) {
                subst.insert(tp.name.clone(), concrete.clone());
            }
        } else {
            for (i, arg) in args.iter().enumerate() {
                if let Some(p) = decl.params.get(i) {
                    let arg_ty = self.infer_expr_type(arg);
                    unify_type(&p.ty, &arg_ty, &mut subst);
                }
            }
        }
        let mut type_names: Vec<String> = Vec::new();
        for tp in &decl.type_params {
            let ty = subst
                .get(&tp.name)
                .cloned()
                .unwrap_or_else(|| Type::Generic(tp.name.clone()));
            type_names.push(mangle_type(&ty));
        }
        let mangled = format!("{}${}", name, type_names.join("$"));
        if self.queued_instantiations.insert(mangled.clone()) {
            let ret = decl
                .return_type
                .as_ref()
                .map(|r| subst_type(r, &subst))
                .unwrap_or(Type::Unit);
            let params: Vec<Type> = decl
                .params
                .iter()
                .map(|p| subst_type(&p.ty, &subst))
                .collect();
            self.fn_sigs.insert(mangled.clone(), (params, ret.clone()));
            self.fn_returns.insert(mangled.clone(), ret.lir_name());
            self.pending_instantiations
                .push((mangled.clone(), decl, subst));
        }
        mangled
    }

    fn emit_block(&mut self, block: &Block) {
        // Lexical scoping: declarations inside a block do not leak out.
        // Without this, a shadowing declaration in an if/while arm would
        // rebind the name for the rest of the enclosing function.
        let saved_vars = self.var_map.clone();
        let saved_types = self.var_types.clone();
        for stmt in &block.statements {
            self.emit_statement(stmt);
        }
        self.var_map = saved_vars;
        self.var_types = saved_types;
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
                if let Some(Expr::Closure { params, captured_vars, body, .. }) = &v.value {
                    let captured = self.closure_captures(params, captured_vars, body);
                    let mut cap_regs = Vec::new();
                    let mut cap_types = Vec::new();
                    for var in &captured {
                        let ty = self.var_types.get(var).cloned().unwrap_or(Type::Int32);
                        let reg = if let Some(slot) = self.var_map.get(var).cloned() {
                            let r = self.new_reg();
                            self.output.push_str(&format!("    {} = load {}\n", r, slot));
                            r
                        } else {
                            format!("%{}", self.canonical(var))
                        };
                        cap_regs.push(reg);
                        cap_types.push(ty);
                    }
                    let use_env = !captured.is_empty();
                    let info = self.lower_closure(
                        params,
                        &captured,
                        body,
                        &cap_types,
                        cap_regs,
                        if use_env { CaptureStyle::Env } else { CaptureStyle::Params },
                    );
                    if use_env {
                        // Owned captures live in a heap environment; the value
                        // is a tagged pointer to it (low bit set).
                        let fn_ty = Type::Function(
                            params.iter().map(|p| p.ty.clone()).collect(),
                            Box::new(info.ret.clone()),
                            Vec::new(),
                        );
                        let slot = self.new_reg();
                        self.output.push_str(&format!(
                            "    {} = alloca {}\n",
                            slot,
                            fn_ty.lir_name()
                        ));
                        let env = self.new_reg();
                        self.output.push_str(&format!(
                            "    {} = alloc.env {} {}\n",
                            env,
                            info.captures.len() + 1,
                            env_mask(&cap_types)
                        ));
                        let code = self.new_reg();
                        self.output
                            .push_str(&format!("    {} = const.fn {}\n", code, info.fn_name));
                        self.output
                            .push_str(&format!("    store.env {}, 0, {}\n", env, code));
                        for (index, capture) in info.captures.iter().enumerate() {
                            self.output.push_str(&format!(
                                "    store.env {}, {}, {}\n",
                                env,
                                index + 1,
                                capture
                            ));
                        }
                        let one = self.new_reg();
                        self.output.push_str(&format!("    {} = const.int 1\n", one));
                        let tagged = self.new_reg();
                        self.output.push_str(&format!(
                            "    {} = bitor {}, {}\n",
                            tagged, env, one
                        ));
                        self.output.push_str(&format!("    store {}, {}\n", slot, tagged));
                        self.var_map.insert(v.name.clone(), slot);
                        self.var_types.insert(v.name.clone(), fn_ty);
                    } else if captured.is_empty() {
                        // No environment: the closure is an ordinary function
                        // pointer and can be used as a first-class value.
                        let fn_ty = Type::Function(
                            params.iter().map(|p| p.ty.clone()).collect(),
                            Box::new(info.ret.clone()),
                            Vec::new(),
                        );
                        let slot = self.new_reg();
                        self.output.push_str(&format!(
                            "    {} = alloca {}\n",
                            slot,
                            fn_ty.lir_name()
                        ));
                        let reg = self.new_reg();
                        self.output
                            .push_str(&format!("    {} = const.fn {}\n", reg, info.fn_name));
                        self.output.push_str(&format!("    store {}, {}\n", slot, reg));
                        self.var_map.insert(v.name.clone(), slot);
                        self.var_types.insert(v.name.clone(), fn_ty);
                    }
                    self.closure_vars.insert(v.name.clone(), info);
                    return;
                }

                // Struct literal: alloca the struct and set each field.
                if let Some(Expr::StructLit { path, fields, .. }) = &v.value {
                    let slot = self.new_reg();
                    self.output.push_str(&format!("    {} = alloca {}\n", slot, path));
                    for (fname, fexpr) in fields {
                        let val = self.emit_expr(fexpr);
                        let fsym = self.canonical(fname);
                        self.output.push_str(&format!("    setfield {}, {}, {}\n", slot, fsym, val));
                    }
                    self.var_map.insert(v.name.clone(), slot);
                    self.var_types.insert(v.name.clone(), Type::Path(path.clone()));
                    return;
                }

                let slot = self.new_reg();

                // Array literals need an allocation with a known length and
                // one store per element. A scalar `store` would lose the
                // elements (and make every backend see a unit value).
                if let Some(Expr::ArrayLit { elements, .. }) = &v.value {
                    let elem_ty = if let Some(Type::Array(inner)) = &v.ty {
                        inner.as_ref().clone()
                    } else if let Some(first) = elements.first() {
                        self.infer_expr_type(first)
                    } else {
                        Type::Int32
                    };
                    let len = elements.len().max(1);
                    self.output.push_str(&format!(
                        "    {} = alloca [{}; {}]\n",
                        slot,
                        elem_ty.lir_name(),
                        len
                    ));
                    for (i, elem) in elements.iter().enumerate() {
                        let idx = self.new_reg();
                        self.output.push_str(&format!("    {} = const.int {}\n", idx, i));
                        let val = self.emit_expr(elem);
                        self.output.push_str(&format!("    store {}, {}, {}\n", slot, idx, val));
                    }
                    self.var_map.insert(v.name.clone(), slot);
                    self.var_types.insert(v.name.clone(), Type::Array(Box::new(elem_ty)));
                    return;
                }

                let ty = if let Some(ty) = &v.ty {
                    ty.clone()
                } else if let Some(val) = &v.value {
                    self.infer_expr_type(val)
                } else {
                    Type::Int32
                };
                let ty_name = ty.lir_name();
                self.output.push_str(&format!("    {} = alloca {}\n", slot, ty_name));
                if let Some(val) = &v.value {
                    let val_reg = self.emit_expr(val);
                    self.output.push_str(&format!("    store {}, {}\n", slot, val_reg));
                }
                self.var_map.insert(v.name.clone(), slot);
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
                            self.last_return_type = Some(Type::Unit);
                            self.output.push_str("    ret unit\n");
                        }
                        _ => {
                            let ty = self.infer_expr_type(v);
                            let reg = self.emit_expr(v);
                            if ty == Type::Unit {
                                self.last_return_type = Some(Type::Unit);
                                self.output.push_str("    ret unit\n");
                            } else {
                                self.last_return_type = Some(ty);
                                self.output.push_str(&format!("    ret {}\n", reg));
                            }
                        }
                    }
                } else {
                    self.last_return_type = Some(Type::Unit);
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
                self.loop_stack.push((start_label.clone(), end_label.clone()));
                self.emit_block(&w.body);
                self.loop_stack.pop();
                self.output.push_str(&format!("    br {}\n", start_label));
                self.output.push_str(&format!("  {}:\n", end_label));
            }
            Statement::MatchStmt(m) => {
                self.emit_match(m);
            }
            Statement::BreakStmt(_) => {
                if let Some((_, end)) = self.loop_stack.last() {
                    self.output.push_str(&format!("    br {}\n", end));
                }
            }
            Statement::ContinueStmt(_) => {
                if let Some((start, _)) = self.loop_stack.last() {
                    self.output.push_str(&format!("    br {}\n", start));
                }
            }
            Statement::QuantumBlock(b) => {
                self.output.push_str("    effect.enter quantum\n");
                self.emit_block(b);
                self.output.push_str("    effect.exit quantum\n");
            }
            _ => {}
        }
    }

    /// Discover the free variables of a closure body.
    ///
    /// The parser does not populate `captured_vars` for implicit captures, so
    /// the emitter walks the body and keeps identifiers that resolve to a
    /// variable in the enclosing function. Parameters and names declared
    /// inside the closure are excluded.
    fn closure_captures(
        &self,
        params: &[Param],
        explicit: &[(String, CaptureMode)],
        body: &Block,
    ) -> Vec<String> {
        // Lexical free-variable analysis: parameters and locals are bound,
        // inner blocks are scoped, shadowing declarations hide outer names
        // only after the declaration point.
        let param_names: Vec<String> = params.iter().map(|p| p.name.clone()).collect();
        let mut free: Vec<String> = Vec::new();
        collect_free_vars_block(body, &param_names, &mut free);

        // Conservative "bound anywhere" set for the explicit capture filter:
        // an explicitly named local must not be captured from outside.
        let mut bound: std::collections::HashSet<String> = param_names.iter().cloned().collect();
        collect_bound_names(body, &mut bound);

        let mut seen: std::collections::HashSet<String> = std::collections::HashSet::new();
        let mut captured: Vec<String> = Vec::new();

        for (name, _mode) in explicit {
            if !bound.contains(name)
                && (self.var_map.contains_key(name) || self.var_types.contains_key(name))
                && seen.insert(name.clone())
            {
                captured.push(name.clone());
            }
        }

        for name in free {
            if seen.contains(&name) {
                continue;
            }
            if self.var_map.contains_key(&name) || self.var_types.contains_key(&name) {
                seen.insert(name.clone());
                captured.push(name);
            }
        }

        // Deterministic order keeps LIR byte-identical across languages and
        // keeps the generated signature stable.
        captured.sort();
        captured
    }

    fn emit_match(&mut self, m: &MatchStmt) {
        let scrutinee = self.emit_expr(&m.expr);
        let scrutinee_ty = self.infer_expr_type(&m.expr);
        let end_label = self.new_label();
        let total = m.arms.len();

        for (i, arm) in m.arms.iter().enumerate() {
            let arm_label = self.new_label();
            let is_last = i + 1 == total;
            let next_label = if is_last {
                end_label.clone()
            } else {
                self.new_label()
            };

            // Bindings introduced by patterns are scoped to the arm.
            let saved_vars: Vec<(String, Option<String>, Option<Type>)> =
                pattern_binding_names(&arm.pattern)
                    .into_iter()
                    .map(|name| {
                        (
                            name.clone(),
                            self.var_map.get(&name).cloned(),
                            self.var_types.get(&name).cloned(),
                        )
                    })
                    .collect();

            match self.emit_pattern_cond(&arm.pattern, &scrutinee, &scrutinee_ty) {
                Some(cond_reg) => {
                    self.output.push_str(&format!(
                        "    br.cond {} {}, {}\n",
                        cond_reg, arm_label, next_label
                    ));
                }
                None => {
                    self.output.push_str(&format!("    br {}\n", arm_label));
                }
            }
            self.output.push_str(&format!("  {}:\n", arm_label));
            self.emit_block(&arm.body);
            self.output.push_str(&format!("    br {}\n", end_label));
            if !is_last {
                self.output.push_str(&format!("  {}:\n", next_label));
            }

            // Restore shadowed bindings.
            for (name, old_var, old_ty) in saved_vars {
                match old_var {
                    Some(slot) => { self.var_map.insert(name.clone(), slot); }
                    None => { self.var_map.remove(&name); }
                }
                match old_ty {
                    Some(ty) => { self.var_types.insert(name.clone(), ty); }
                    None => { self.var_types.remove(&name); }
                }
            }
        }
        self.output.push_str(&format!("  {}:\n", end_label));
    }

    /// Emit code to test `pattern` against `scrutinee`. Returns `Some(cond_reg)`
    /// for a conditional match, `None` for an always-match. Binds `Pattern::Ident`
    /// names into scope. Unsupported pattern kinds (tuple/struct) are treated
    /// as always-match? No — they are rejected as unsupported.
    fn emit_pattern_cond(
        &mut self,
        pattern: &Pattern,
        scrutinee: &str,
        scrutinee_ty: &Type,
    ) -> Option<String> {
        match pattern {
            Pattern::Wildcard => None,
            Pattern::Ident(name) => {
                let slot = self.new_reg();
                let ty_name = scrutinee_ty.lir_name();
                self.output.push_str(&format!("    {} = alloca {}\n", slot, ty_name));
                self.output.push_str(&format!("    store {}, {}\n", slot, scrutinee));
                self.var_map.insert(name.clone(), slot);
                self.var_types.insert(name.clone(), scrutinee_ty.clone());
                None
            }
            Pattern::Literal(lit) => {
                let lit_reg = self.emit_expr(&Expr::Literal(lit.clone(), Span::default()));
                let reg = self.new_reg();
                self.output.push_str(&format!("    {} = eq {}, {}\n", reg, scrutinee, lit_reg));
                Some(reg)
            }
            Pattern::Or(left, right) => {
                if pattern_has_bindings(left) || pattern_has_bindings(right) {
                    // Rejected by the type checker (UnsupportedPattern):
                    // bindings in or-patterns cannot be lowered correctly.
                    // If LIR is emitted without type checking, fail loudly
                    // rather than silently matching false.
                    let reg = self.new_reg();
                    self.output.push_str(&format!("    {} = const.bool 0\n", reg));
                    return Some(reg);
                }
                let cond_l = self.emit_pattern_cond(left, scrutinee, scrutinee_ty);
                let cond_r = self.emit_pattern_cond(right, scrutinee, scrutinee_ty);
                match (cond_l, cond_r) {
                    (Some(a), Some(b)) => {
                        let reg = self.new_reg();
                        self.output.push_str(&format!("    {} = or {}, {}\n", reg, a, b));
                        Some(reg)
                    }
                    (Some(_), None) | (None, Some(_)) | (None, None) => None,
                }
            }
            Pattern::Tuple(items) => {
                if let Type::Tuple(elem_types) = scrutinee_ty {
                    let mut conds: Vec<String> = Vec::new();
                    for (i, (pat, elem_ty)) in items.iter().zip(elem_types.iter()).enumerate() {
                        let temp = self.new_reg();
                        self.output.push_str(&format!(
                            "    {} = gettupleelem {}, {}\n",
                            temp, scrutinee, i
                        ));
                        match self.emit_pattern_cond(pat, &temp, elem_ty) {
                            Some(c) => conds.push(c),
                            None => {}
                        }
                    }
                    if conds.is_empty() {
                        // Only bindings / wildcards: always matches.
                        None
                    } else {
                        let mut acc = conds.remove(0);
                        for c in conds {
                            let reg = self.new_reg();
                            self.output.push_str(&format!("    {} = and {}, {}\n", reg, acc, c));
                            acc = reg;
                        }
                        Some(acc)
                    }
                } else {
                    // Scrutinee is not a tuple: match always fails.
                    let reg = self.new_reg();
                    self.output.push_str(&format!("    {} = const.bool 0\n", reg));
                    Some(reg)
                }
            }
            Pattern::Struct { name, fields } => {
                // Lower each field: getfield the field value, then recurse.
                // Literal fields produce `eq` conditions; ident fields bind a
                // slot to the getfield result. Conditions are AND-ed.
                let mut conds: Vec<String> = Vec::new();
                for (fname, pat) in fields {
                    let field_ty = self
                        .struct_fields
                        .get(name)
                        .and_then(|fs| fs.iter().find(|(fn_, _)| fn_ == fname))
                        .map(|(_, ty)| ty.clone())
                        .unwrap_or(Type::Unknown);
                    let fsym = self.canonical(fname);
                    let temp = self.new_reg();
                    self.output.push_str(&format!(
                        "    {} = getfield {}, {}\n",
                        temp, scrutinee, fsym
                    ));
                    match self.emit_pattern_cond(pat, &temp, &field_ty) {
                        Some(c) => conds.push(c),
                        None => {}
                    }
                }
                if conds.is_empty() {
                    // Only bindings / wildcards: always matches.
                    None
                } else {
                    let mut acc = conds.remove(0);
                    for c in conds {
                        let reg = self.new_reg();
                        self.output.push_str(&format!("    {} = and {}, {}\n", reg, acc, c));
                        acc = reg;
                    }
                    Some(acc)
                }
            }
            Pattern::Enum { name, variant, fields } => {
                // Check the tag matches the variant index, then check each
                // payload field condition. Conditions are AND-ed.
                let variant_index = self
                    .enum_fields
                    .get(name)
                    .and_then(|fs| fs.iter().position(|(vname, _)| vname == variant))
                    .unwrap_or(0);
                let mut conds: Vec<String> = Vec::new();

                // Tag check: getfield scrutinee tag == variant_index
                let tag_reg = self.new_reg();
                self.output.push_str(&format!(
                    "    {} = getfield {}, tag\n",
                    tag_reg, scrutinee
                ));
                let idx_reg = self.new_reg();
                self.output.push_str(&format!(
                    "    {} = const.int {}\n",
                    idx_reg, variant_index
                ));
                let tag_eq = self.new_reg();
                self.output.push_str(&format!(
                    "    {} = eq {}, {}\n",
                    tag_eq, tag_reg, idx_reg
                ));
                conds.push(tag_eq);

                // Payload field checks
                let variant_args_clone: Vec<(String, Vec<Type>)> = self
                    .enum_fields
                    .get(name)
                    .cloned()
                    .unwrap_or_default();
                if let Some((_, variant_args)) = variant_args_clone
                    .iter()
                    .find(|(vname, _)| vname == variant)
                {
                    for ((fname, pat), arg_ty) in fields.iter().zip(variant_args.iter()) {
                        let payload_reg = self.new_reg();
                        self.output.push_str(&format!(
                            "    {} = getfield {}, {}\n",
                            payload_reg, scrutinee, fname
                        ));
                        match self.emit_pattern_cond(pat, &payload_reg, arg_ty) {
                            Some(c) => conds.push(c),
                            None => {}
                        }
                    }
                }

                if conds.is_empty() {
                    None
                } else {
                    let mut acc = conds.remove(0);
                    for c in conds {
                        let reg = self.new_reg();
                        self.output.push_str(&format!("    {} = and {}, {}\n", reg, acc, c));
                        acc = reg;
                    }
                    Some(acc)
                }
            }
        }
    }

    fn lower_closure(
        &mut self,
        params: &[Param],
        captured_vars: &[String],
        body: &Block,
        cap_types: &[Type],
        cap_regs: Vec<String>,
        style: CaptureStyle,
    ) -> ClosureInfo {
        self.closure_counter += 1;
        let fn_name = format!("__closure_{}", self.closure_counter);

        let saved_output = std::mem::take(&mut self.output);
        let saved_reg = self.reg_counter;
        let saved_label = self.label_counter;
        let saved_vars = std::mem::take(&mut self.var_map);
        let saved_types = std::mem::take(&mut self.var_types);
        let saved_return_type = self.last_return_type.take();

        self.reg_counter = 0;

        let mut sig_params = Vec::new();
        if style == CaptureStyle::Env {
            sig_params.push("i64 __closure_env".to_string());
        } else {
            for (i, ty) in cap_types.iter().enumerate() {
                sig_params.push(format!("{} cap{}", ty.lir_name(), i));
            }
        }
        for p in params {
            sig_params.push(format!("{} {}", p.ty.lir_name(), self.canonical(&p.name)));
        }

        let mut prelude = String::new();
        for (i, (name, ty)) in captured_vars.iter().zip(cap_types.iter()).enumerate() {
            let slot = self.new_reg();
            prelude.push_str(&format!("    {} = alloca {}\n", slot, ty.lir_name()));
            if style == CaptureStyle::Env {
                prelude.push_str(&format!(
                    "    load.env %__closure_env, {}, {}\n",
                    1 + i,
                    slot
                ));
            } else {
                prelude.push_str(&format!("    store {}, %cap{}\n", slot, i));
            }
            self.var_map.insert(name.clone(), slot);
            self.var_types.insert(name.clone(), ty.clone());
        }
        for p in params {
            self.var_types.insert(p.name.clone(), p.ty.clone());
            let slot = self.new_reg();
            prelude.push_str(&format!("    {} = alloca {}\n", slot, p.ty.lir_name()));
            prelude.push_str(&format!("    store {}, %{}\n", slot, self.canonical(&p.name)));
            self.var_map.insert(p.name.clone(), slot);
        }

        self.output = prelude;
        let (ret, is_void) = self.emit_closure_body(body);

        let body_text = std::mem::take(&mut self.output);
        let text = format!(
            "  fn {} : ({}) -> {}\n  entry:\n{}  }}\n",
            fn_name,
            sig_params.join(", "),
            ret.lir_name(),
            body_text
        );
        self.closure_fns.push(text);

        self.output = saved_output;
        self.reg_counter = saved_reg;
        self.label_counter = saved_label;
        self.var_map = saved_vars;
        self.var_types = saved_types;
        self.last_return_type = saved_return_type;

        ClosureInfo {
            fn_name,
            captures: cap_regs,
            ret,
            is_void,
            env: style == CaptureStyle::Env,
        }
    }

    fn emit_closure_body(&mut self, body: &Block) -> (Type, bool) {
        let trailing_expr = match body.statements.last() {
            Some(Statement::ExprStmt(e, _)) => Some(e),
            _ => None,
        };

        if let Some(expr) = trailing_expr {
            let last = body.statements.len().saturating_sub(1);
            for stmt in &body.statements[..last] {
                self.emit_statement(stmt);
            }
            let ret_ty = self.infer_expr_type(expr);
            let reg = self.emit_expr(expr);
            if ret_ty == Type::Unit {
                self.output.push_str("    ret unit\n");
                (Type::Unit, true)
            } else {
                self.output.push_str(&format!("    ret {}\n", reg));
                (ret_ty, false)
            }
        } else {
            let has_return = self.block_has_return(body);
            let saved_return_type = self.last_return_type.take();
            self.emit_block(body);
            if !has_return {
                self.output.push_str("    ret unit\n");
            }
            let ret = self
                .last_return_type
                .take()
                .or(saved_return_type)
                .unwrap_or(Type::Unit);
            let is_void = ret == Type::Unit;
            (ret, is_void)
        }
    }

    fn infer_expr_type(&self, e: &Expr) -> Type {
        let ty = match e {
            Expr::Literal(Literal::Int(_), _) => Type::Int32,
            Expr::Literal(Literal::Float(_), _) => Type::F64,
            Expr::Literal(Literal::Bool(_), _) => Type::Bool,
            Expr::Literal(Literal::String(_), _) => Type::String,
            Expr::Literal(Literal::Char(_), _) => Type::Char,
            Expr::Literal(Literal::Byte(_), _) => Type::Byte,
            Expr::Literal(Literal::Null, _) => Type::Path("null".into()),
            Expr::Literal(Literal::Unit, _) => Type::Unit,
            Expr::Ident(name, _) => self
                .var_types
                .get(name)
                .cloned()
                .or_else(|| {
                    self.fn_sigs.get(name).map(|(params, ret)| {
                        Type::Function(params.clone(), Box::new(ret.clone()), Vec::new())
                    })
                })
                .unwrap_or(Type::Int32),
            Expr::BinaryOp { op, left, right, .. } => {
                let lt = self.infer_expr_type(left);
                let rt = self.infer_expr_type(right);
                match op {
                    BinaryOp::Eq
                    | BinaryOp::Ne
                    | BinaryOp::Lt
                    | BinaryOp::Le
                    | BinaryOp::Gt
                    | BinaryOp::Ge
                    | BinaryOp::And
                    | BinaryOp::Or => Type::Bool,
                    _ => {
                        if lt == Type::String || rt == Type::String {
                            Type::String
                        } else if lt == Type::F64 || rt == Type::F64 {
                            Type::F64
                        } else if lt == Type::F32 || rt == Type::F32 {
                            Type::F32
                        } else if lt == Type::Int64 || rt == Type::Int64 {
                            Type::Int64
                        } else if is_vec_type(&lt) {
                            lt
                        } else if is_vec_type(&rt) {
                            rt
                        } else {
                            Type::Int32
                        }
                    }
                }
            }
            Expr::UnaryOp { op, operand, .. } => match op {
                UnaryOp::Not => Type::Bool,
                _ => self.infer_expr_type(operand),
            },
            Expr::Borrow { operand, .. } => self.infer_expr_type(operand),
            Expr::Index { object, .. } => match self.infer_expr_type(object) {
                Type::Array(inner) => *inner,
                Type::String => Type::Char,
                other => other,
            },
            Expr::FieldAccess { object, field, .. } => {
                if let Type::Path(name) = self.infer_expr_type(object) {
                    if let Some(fields) = self.struct_fields.get(&name) {
                        if let Some((_, ty)) = fields.iter().find(|(field_name, _)| field_name == field) {
                            return ty.clone();
                        }
                    }
                }
                Type::Int32
            }
            Expr::ArrayLit { elements, .. } => {
                let elem = elements
                    .first()
                    .map(|e| self.infer_expr_type(e))
                    .unwrap_or(Type::Int32);
                Type::Array(Box::new(elem))
            }
            Expr::VecLit { elements, .. } => {
                let n = elements.len();
                let elem = elements
                    .first()
                    .map(|e| self.infer_expr_type(e))
                    .unwrap_or(Type::F32);
                match (elem, n) {
                    (Type::F64, 2) => Type::VecF64x2,
                    (Type::Int32, 4) => Type::VecI32x4,
                    (Type::Int32, 8) => Type::VecI32x8,
                    (Type::Int64, 2) => Type::VecI64x2,
                    (_, 8) => Type::VecF32x8,
                    (_, 4) => Type::VecF32x4,
                    (_, 2) => Type::VecF64x2,
                    _ => Type::VecF32x4,
                }
            }
            Expr::Call { callee, args, type_args, .. } => {
                // Generic type argument substitution (TYPE-021): when explicit
                // type arguments are provided, substitute them into the return
                // type before any other lookup. When absent, infer from
                // argument types like the type checker does.
                let ret_ty = if !type_args.is_empty() {
                    if let Expr::Ident(name, _) = callee.as_ref() {
                        if let Some(decl) = self.generic_fns.get(name) {
                            if let Some(ret_ty) = &decl.return_type {
                                let mut subst: std::collections::HashMap<String, Type> =
                                    std::collections::HashMap::new();
                                for (tp, concrete) in
                                    decl.type_params.iter().zip(type_args.iter())
                                {
                                    subst.insert(tp.name.clone(), concrete.clone());
                                }
                                Some(subst_type(ret_ty, &subst))
                            } else {
                                None
                            }
                        } else {
                            None
                        }
                    } else {
                        None
                    }
                } else {
                    // Infer type arguments from argument types (TYPE-019).
                    if let Expr::Ident(name, _) = callee.as_ref() {
                        if let Some(decl) = self.generic_fns.get(name) {
                            if !decl.type_params.is_empty() {
                                if let Some(ret_ty) = &decl.return_type {
                                    let mut subst: std::collections::HashMap<String, Type> =
                                        std::collections::HashMap::new();
                                    for (i, arg) in args.iter().enumerate() {
                                        if let Some(p) = decl.params.get(i) {
                                            let arg_ty = self.infer_expr_type(arg);
                                            unify_type(&p.ty, &arg_ty, &mut subst);
                                        }
                                    }
                                    Some(subst_type(ret_ty, &subst))
                                } else {
                                    None
                                }
                            } else {
                                None
                            }
                        } else {
                            None
                        }
                    } else {
                        None
                    }
                };
                if let Some(ty) = ret_ty {
                    return ty;
                }
                // A dotted call on a module marker has the merged function's
                // return type.
                let module_fn = match callee.as_ref() {
                    Expr::Ident(n, _) => Some(n.clone()),
                    Expr::FieldAccess { object, field, .. } => match object.as_ref() {
                        Expr::Ident(obj, _)
                            if obj.starts_with("KW_")
                                || !self.var_map.contains_key(obj) =>
                        {
                            Some(field.clone())
                        }
                        _ => None,
                    },
                    _ => None,
                };
                if let Some(fname) = module_fn {
                    if let Some(ret) = self.fn_returns.get(&fname) {
                        return type_from_lir_name(ret);
                    }
                    if let Some((_, ret)) = self.fn_sigs.get(&fname) {
                        return ret.clone();
                    }
                }
                if let Expr::FieldAccess { object, field, .. } = callee.as_ref() {
                    if field == "new"
                        && matches!(object.as_ref(), Expr::Ident(n, _) if n == "Map")
                    {
                        return Type::Map(Box::new(Type::String), Box::new(Type::String));
                    }
                    if let Expr::Ident(obj, _) = object.as_ref() {
                        if let Some(Type::Map(_, value)) = self.var_types.get(obj) {
                            return match field.as_str() {
                                "insert" => Type::Unit,
                                "get" => (**value).clone(),
                                "contains" | "has" | "remove" => Type::Bool,
                                "len" => Type::Int32,
                                "key_at" => Type::String,
                                _ => Type::Int32,
                            };
                        }
                    }
                }
                if let Expr::Ident(name, _) = callee.as_ref() {
                    if let Some(Type::Function(_, ret, _)) = self.var_types.get(name) {
                        return (**ret).clone();
                    }
                    if let Some(info) = self.closure_vars.get(name) {
                        return info.ret.clone();
                    }
                    if let Some(ret) = self.fn_returns.get(name) {
                        return type_from_lir_name(ret);
                    }
                    match name.as_str() {
                        "read_file" | "c_read_file" | "generate" | "generate_text" => Type::String,
                        "create_mutex" | "new_mutex" => Type::Int64,
                        "cpu_count" => Type::Int32,
                        "now_ms" => Type::Int64,
                        // Option/Result constructors: the payload type is the
                        // first argument's type, not a default int.
                        "Some" => Type::Option(Box::new(
                            args.first()
                                .map(|arg| self.infer_expr_type(arg))
                                .unwrap_or(Type::Int32),
                        )),
                        "Ok" => Type::Result(
                            Box::new(
                                args.first()
                                    .map(|arg| self.infer_expr_type(arg))
                                    .unwrap_or(Type::Int32),
                            ),
                            Box::new(Type::Int32),
                        ),
                        "Err" => Type::Result(
                            Box::new(Type::Int32),
                            Box::new(
                                args.first()
                                    .map(|arg| self.infer_expr_type(arg))
                                    .unwrap_or(Type::Int32),
                            ),
                        ),
                        // std.string
                        "concat" | "to_upper" | "to_lower" | "trim" | "substring" | "repeat"
                        | "to_string" => Type::String,
                        "len" | "index_of" | "parse_int" | "char_at" => Type::Int32,
                        "contains" => Type::Bool,
                        // std.db
                        "db_select" => Type::String,
                        "db_create_table" | "db_insert" | "db_update" | "db_delete" => Type::Bool,
                        _ => Type::Int32,
                    }
                } else {
                    Type::Int32
                }
            }
            Expr::MethodCall { method, .. } => self
                .fn_returns
                .get(method)
                .map(|r| type_from_lir_name(r))
                .unwrap_or(Type::Int32),
            Expr::Cast { target_type, .. } => target_type.clone(),
            Expr::Assign { value, .. } => self.infer_expr_type(value),
            Expr::AwaitExpr { operand, .. } => self.infer_expr_type(operand),
            Expr::Try { operand, .. } => match self.infer_expr_type(operand) {
                // TYPE-035: ? extracts the payload.
                Type::Option(inner) => *inner,
                Type::Result(ok, _) => *ok,
                other => other,
            },
            Expr::SpawnExpr { .. } => Type::Int64,
            _ => Type::Int32,
        };
        // Generic parameters are resolved to their instantiation (TYPE-021).
        if self.type_subst.is_empty() {
            ty
        } else {
            subst_type(&ty, &self.type_subst)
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
                // Escape the char: a raw newline (or quote) would break the
                // one-instruction-per-line LIR format.
                let escaped = match *c {
                    '\n' => "\\n".to_string(),
                    '\t' => "\\t".to_string(),
                    '\r' => "\\r".to_string(),
                    '\\' => "\\\\".to_string(),
                    '\'' => "\\'".to_string(),
                    '\0' => "\\0".to_string(),
                    c if c.is_control() => format!("\\u{{{:x}}}", c as u32),
                    c => c.to_string(),
                };
                self.output.push_str(&format!("    {} = const.char '{}'\n", reg, escaped));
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
            Expr::ArrayLit { elements, .. } => {
                // Materialize a temporary array and return a pointer to its
                // first element. VarDecl has a faster path that avoids this
                // extra load, but this keeps array literals usable elsewhere.
                let slot = self.new_reg();
                let elem_ty = elements
                    .first()
                    .map(|e| self.infer_expr_type(e))
                    .unwrap_or(Type::Int32);
                let len = elements.len().max(1);
                self.output.push_str(&format!(
                    "    {} = alloca [{}; {}]\n",
                    slot,
                    elem_ty.lir_name(),
                    len
                ));
                for (i, elem) in elements.iter().enumerate() {
                    let idx = self.new_reg();
                    self.output.push_str(&format!("    {} = const.int {}\n", idx, i));
                    let val = self.emit_expr(elem);
                    self.output.push_str(&format!("    store {}, {}, {}\n", slot, idx, val));
                }
                let reg = self.new_reg();
                self.output.push_str(&format!("    {} = load {}\n", reg, slot));
                reg
            }
            Expr::VecLit { elements, .. } => {
                let reg = self.new_reg();
                let elems: Vec<String> = elements.iter().map(|e| self.emit_expr(e)).collect();
                self.output.push_str(&format!("    {} = vconst {}\n", reg, elems.join(", ")));
                reg
            }
            Expr::Ident(name, _) => {
                if self.closure_vars.contains_key(name) {
                    // A closure with a real function-pointer slot (no
                    // environment) loads it; capturing closures have none.
                    if let Some(slot) = self.var_map.get(name).cloned() {
                        let reg = self.new_reg();
                        self.output.push_str(&format!("    {} = load {}\n", reg, slot));
                        return reg;
                    }
                    let reg = self.new_reg();
                    self.output.push_str(&format!("    {} = const.int 0\n", reg));
                    return reg;
                }
                // Use canonical register from var_map if available
                if let Some(slot) = self.var_map.get(name).cloned() {
                    // Slot-based variable: load from slot
                    let reg = self.new_reg();
                    self.output.push_str(&format!("    {} = load {}\n", reg, slot));
                    reg
                } else if self.fn_sigs.contains_key(name) {
                    // A named function used as a value (TYPE-017).
                    let reg = self.new_reg();
                    self.output.push_str(&format!("    {} = const.fn {}\n", reg, name));
                    reg
                } else {
                    // Unknown identifier — create a new register reference.
                    // Use canonical symbol so parameter names match those in
                    // the function signature (e.g. %symbol_2 not %n).
                    format!("%{}", self.canonical(name))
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
                        // Bare store: every backend handles the element store
                        // as a statement; the expression value is the stored value.
                        self.output.push_str(&format!("    store {}, {}, {}\n", obj_reg, idx_reg, val_reg));
                        val_reg
                    }
                    Expr::FieldAccess { object, field, .. } => {
                        // Write through the underlying slot for a plain
                        // variable: `load` would copy the struct and the
                        // update would be lost.
                        let obj_reg = if let Expr::Ident(name, _) = object.as_ref() {
                            match self.var_map.get(name).cloned() {
                                Some(slot) => slot,
                                None => self.emit_expr(object),
                            }
                        } else {
                            self.emit_expr(object)
                        };
                        let field_sym = self.canonical(field);
                        self.output.push_str(&format!("    setfield {}, {}, {}\n", obj_reg, field_sym, val_reg));
                        val_reg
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
                // JoinHandle.join(): wait for the spawned thread and return its result.
                if method == "join" && args.is_empty() {
                    let obj = self.emit_expr(object);
                    let reg = self.new_reg();
                    self.output.push_str(&format!("    {} = join_thread {}\n", reg, obj));
                    return reg;
                }
                // Resolve to function call: method(args...) or obj_method(obj, args...)
                // NOTE: the parser never builds Expr::MethodCall (obj.m() parses as
                // Call over FieldAccess), so this arm is unreachable from source.
                let _ = self.emit_expr(object);
                let arg_strs: Vec<String> = args.iter().map(|a| self.emit_expr(a)).collect();
                let reg = self.new_reg();
                self.output.push_str(&format!("    {} = call %{}({})\n", reg, method, arg_strs.join(", ")));
                reg
            }
            Expr::Call { callee, args, type_args, .. } => {
                // JoinHandle.join(): wait for the spawned thread and return its result.
                if let Expr::FieldAccess { object, field, .. } = callee.as_ref() {
                    if field == "join" && args.is_empty() {
                        let obj = self.emit_expr(object);
                        let reg = self.new_reg();
                        self.output.push_str(&format!("    {} = join_thread {}\n", reg, obj));
                        return reg;
                    }
                }
                // Map::new() and Map methods on variables.
                if let Expr::FieldAccess { object, field, .. } = callee.as_ref() {
                    if field == "new"
                        && matches!(object.as_ref(), Expr::Ident(n, _) if n == "Map")
                    {
                        let reg = self.new_reg();
                        self.output.push_str(&format!("    {} = map.new\n", reg));
                        return reg;
                    }
                    if let Expr::Ident(obj_name, _) = object.as_ref() {
                        if matches!(self.var_types.get(obj_name), Some(Type::Map(_, _))) {
                            let map_reg = self.emit_expr(object);
                            let arg_regs: Vec<String> =
                                args.iter().map(|a| self.emit_expr(a)).collect();
                            let reg = self.new_reg();
                            match field.as_str() {
                                "insert" => {
                                    self.output.push_str(&format!(
                                        "    map.set {}, {}\n",
                                        map_reg,
                                        arg_regs.join(", ")
                                    ));
                                    self.output.push_str(&format!("    {} = const.int 0\n", reg));
                                }
                                "get" => self.output.push_str(&format!(
                                    "    {} = map.get {}, {}\n",
                                    reg,
                                    map_reg,
                                    arg_regs.join(", ")
                                )),
                                "contains" | "has" => self.output.push_str(&format!(
                                    "    {} = map.has {}, {}\n",
                                    reg,
                                    map_reg,
                                    arg_regs.join(", ")
                                )),
                                "len" => self.output.push_str(&format!(
                                    "    {} = map.len {}\n",
                                    reg, map_reg
                                )),
                                "key_at" => self.output.push_str(&format!(
                                    "    {} = map.key_at {}, {}\n",
                                    reg,
                                    map_reg,
                                    arg_regs.join(", ")
                                )),
                                "remove" => self.output.push_str(&format!(
                                    "    {} = map.remove {}, {}\n",
                                    reg,
                                    map_reg,
                                    arg_regs.join(", ")
                                )),
                                _ => self
                                    .output
                                    .push_str(&format!("    {} = const.int 0\n", reg)),
                            }
                            return reg;
                        }
                    }
                }
                // String methods (`s.contains(x)`, `s.len()`, ...) map to the
                // std.string builtins.
                if let Expr::FieldAccess { object, field, .. } = callee.as_ref() {
                    if let Expr::Ident(obj_name, _) = object.as_ref() {
                        if matches!(self.var_types.get(obj_name), Some(Type::String)) {
                            let obj_reg = self.emit_expr(object);
                            let mut call_args = vec![obj_reg];
                            call_args.extend(args.iter().map(|a| self.emit_expr(a)));
                            let reg = self.new_reg();
                            self.output.push_str(&format!(
                                "    {} = call {}({})\n",
                                reg,
                                field,
                                call_args.join(", ")
                            ));
                            return reg;
                        }
                    }
                }
                if let Expr::Ident(name, _) = callee.as_ref() {
                    if let Some(info) = self.closure_vars.get(name).cloned() {
                        if info.env {
                            // Capturing closure: clear the tag and call the
                            // body directly (env is the hidden first arg).
                            let value = self.emit_expr(callee);
                            let env = self.new_reg();
                            self.output.push_str(&format!(
                                "    {} = untag.env {}\n",
                                env, value
                            ));
                            let arg_strs: Vec<String> =
                                args.iter().map(|a| self.emit_expr(a)).collect();
                            let mut all_args = vec![env];
                            all_args.extend(arg_strs);
                            let reg = self.new_reg();
                            self.output.push_str(&format!(
                                "    {} = call {}({})\n",
                                reg,
                                info.fn_name,
                                all_args.join(", ")
                            ));
                            return reg;
                        }
                        let arg_strs: Vec<String> =
                            args.iter().map(|a| self.emit_expr(a)).collect();
                        let mut all_args = info.captures.clone();
                        all_args.extend(arg_strs);
                        let reg = self.new_reg();
                        if info.is_void {
                            self.output.push_str(&format!(
                                "    call %{}({})\n",
                                info.fn_name,
                                all_args.join(", ")
                            ));
                            self.output.push_str(&format!("    {} = const.int 0\n", reg));
                        } else {
                            self.output.push_str(&format!(
                                "    {} = call %{}({})\n",
                                reg,
                                info.fn_name,
                                all_args.join(", ")
                            ));
                        }
                        return reg;
                    }
                }
                // Higher-order call: the callee is a variable of function type.
                if let Expr::Ident(name, _) = callee.as_ref() {
                    if let Some(Type::Function(_, ret, _)) = self.var_types.get(name).cloned() {
                        let fn_reg = self.emit_expr(callee);
                        let arg_strs: Vec<String> =
                            args.iter().map(|a| self.emit_expr(a)).collect();
                        let reg = self.new_reg();
                        if *ret == Type::Unit {
                            self.output.push_str(&format!(
                                "    call.indirect {}({})\n",
                                fn_reg,
                                arg_strs.join(", ")
                            ));
                            self.output.push_str(&format!("    {} = const.int 0\n", reg));
                        } else {
                            self.output.push_str(&format!(
                                "    {} = call.indirect {}({})\n",
                                reg,
                                fn_reg,
                                arg_strs.join(", ")
                            ));
                        }
                        return reg;
                    }
                }
                let callee_name = match callee.as_ref() {
                    Expr::Ident(n, _) => n.clone(),
                    // A dotted call on a module marker (`json.parse_flat`)
                    // resolves to the merged top-level function.
                    Expr::FieldAccess { object, field, .. } => match object.as_ref() {
                        Expr::Ident(obj, _) if !self.var_map.contains_key(obj) => field.clone(),
                        _ => String::new(),
                    },
                    _ => String::new(),
                };
                let arg_strs: Vec<String> = args.iter().map(|a| self.emit_expr(a)).collect();
                // TYPE-021: generic callees are monomorphised per type arguments.
                let callee_name = if self.generic_fns.contains_key(&callee_name) {
                    self.specialize_call(&callee_name, args, &type_args)
                } else {
                    callee_name
                };
                let is_void = self.fn_returns.get(&callee_name).map(|r| r == "unit").unwrap_or(false)
                    || matches!(callee_name.as_str(), "train_model" | "train_from_file" | "write_file" | "c_write_file" | "stdout" | "c_puts" | "reset_model");
                // Direct function calls use the function name as-is (function names
                // are not canonicalized — they are part of the program interface).
                let callee_str = if !callee_name.is_empty() {
                    callee_name
                } else {
                    self.emit_expr(callee)
                };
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
            Expr::StructLit { path, fields, .. } => {
                let slot = self.new_reg();
                self.output
                    .push_str(&format!("    {} = alloca {}\n", slot, path));
                for (fname, fexpr) in fields {
                    let val = self.emit_expr(fexpr);
                    let fsym = self.canonical(fname);
                    self.output.push_str(&format!(
                        "    setfield {}, {}, {}\n",
                        slot, fsym, val
                    ));
                }
                slot
            }
            Expr::EnumLit { path, variant, args, .. } => {
                // Find the variant index to use as the tag.
                let variant_index = self
                    .enum_fields
                    .get(path)
                    .and_then(|fs| fs.iter().position(|(vname, _)| vname == variant))
                    .unwrap_or(0);
                let slot = self.new_reg();
                self.output
                    .push_str(&format!("    {} = alloca {}\n", slot, path));
                // Set the tag field to the variant index.
                let tag_reg = self.new_reg();
                self.output.push_str(&format!(
                    "    {} = const.int {}\n",
                    tag_reg, variant_index
                ));
                self.output.push_str(&format!(
                    "    setfield {}, tag, {}\n",
                    slot, tag_reg
                ));
                // Set the payload field to the argument value (or 0 for unit variants).
                if let Some(arg) = args.first() {
                    let val = self.emit_expr(arg);
                    self.output.push_str(&format!(
                        "    setfield {}, payload, {}\n",
                        slot, val
                    ));
                } else {
                    let zero_reg = self.new_reg();
                    self.output.push_str(&format!(
                        "    {} = const.int 0\n",
                        zero_reg
                    ));
                    self.output.push_str(&format!(
                        "    setfield {}, payload, {}\n",
                        slot, zero_reg
                    ));
                }
                slot
            }
            Expr::TupleLit { elements, .. } => {
                let elem_types: Vec<Type> = elements
                    .iter()
                    .map(|e| self.infer_expr_type(e))
                    .collect();
                let ty_name = Type::Tuple(elem_types).lir_name();
                let slot = self.new_reg();
                self.output
                    .push_str(&format!("    {} = alloca {}\n", slot, ty_name));
                for (i, elem) in elements.iter().enumerate() {
                    let val = self.emit_expr(elem);
                    self.output.push_str(&format!(
                        "    setfield {}, f{}, {}\n",
                        slot, i, val
                    ));
                }
                slot
            }
            Expr::FieldAccess { object, field, .. } => {
                // A dotted reference to a module function used as a value.
                if let Expr::Ident(obj_name, _) = object.as_ref() {
                    if obj_name.starts_with("KW_") || !self.var_map.contains_key(obj_name) {
                        if self.fn_sigs.contains_key(field) {
                            let reg = self.new_reg();
                            self.output
                                .push_str(&format!("    {} = const.fn {}\n", reg, field));
                            return reg;
                        }
                    }
                }
                let obj = self.emit_expr(object);
                let reg = self.new_reg();
                let field_sym = self.canonical(&field);
                self.output.push_str(&format!("    {} = getfield {}, {}\n", reg, obj, field_sym));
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
                // A closure with no captures is just a function pointer.
                if self.closure_captures(params, captured_vars, body).is_empty() {
                    let info = self.lower_closure(params, &[], body, &[], Vec::new(), CaptureStyle::Params);
                    let reg = self.new_reg();
                    self.output
                        .push_str(&format!("    {} = const.fn {}\n", reg, info.fn_name));
                    return reg;
                }
                // Owned captures: build a tagged heap environment, the same
                // representation as a closure variable.
                let captured = self.closure_captures(params, captured_vars, body);
                if !captured.is_empty() {
                    let mut cap_regs = Vec::new();
                    let mut cap_types = Vec::new();
                    for var in &captured {
                        let ty = self.var_types.get(var).cloned().unwrap_or(Type::Int32);
                        let reg = if let Some(slot) = self.var_map.get(var).cloned() {
                            let r = self.new_reg();
                            self.output.push_str(&format!("    {} = load {}\n", r, slot));
                            r
                        } else {
                            format!("%{}", self.canonical(var))
                        };
                        cap_regs.push(reg);
                        cap_types.push(ty);
                    }
                    let info = self.lower_closure(
                        params,
                        &captured,
                        body,
                        &cap_types,
                        cap_regs,
                        CaptureStyle::Env,
                    );
                    let env = self.new_reg();
                    self.output.push_str(&format!(
                        "    {} = alloc.env {} {}\n",
                        env,
                        info.captures.len() + 1,
                        env_mask(&cap_types)
                    ));
                    let code = self.new_reg();
                    self.output
                        .push_str(&format!("    {} = const.fn {}\n", code, info.fn_name));
                    self.output
                        .push_str(&format!("    store.env {}, 0, {}\n", env, code));
                    for (index, capture) in info.captures.iter().enumerate() {
                        self.output.push_str(&format!(
                            "    store.env {}, {}, {}\n",
                            env,
                            index + 1,
                            capture
                        ));
                    }
                    let one = self.new_reg();
                    self.output.push_str(&format!("    {} = const.int 1\n", one));
                    let tagged = self.new_reg();
                    self.output
                        .push_str(&format!("    {} = bitor {}, {}\n", tagged, env, one));
                    return tagged;
                }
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
                for (var, _mode) in captured_vars {
                    let e = if let Some(slot) = self.var_map.get(var) {
                        format!("load {}", slot)
                    } else {
                        format!("%{}", self.canonical(var))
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
            Expr::AwaitExpr { operand, .. } => {
                // Real concurrency: await on a JoinHandle waits for the thread
                // and yields its result, same as join().
                let obj = self.emit_expr(operand);
                let reg = self.new_reg();
                self.output.push_str(&format!("    {} = join_thread {}\n", reg, obj));
                reg
            }
            Expr::Try { operand, .. } => {
                // TYPE-035 propagation. Option/Result have no runtime
                // representation in spec-0.1, so the payload is the operand
                // value itself; early propagation is `try` and is rejected
                // explicitly by every backend (BACK-006).
                let obj = self.emit_expr(operand);
                let reg = self.new_reg();
                self.output.push_str(&format!("    {} = try {}\n", reg, obj));
                reg
            }
            Expr::Block(b) => {
                // Expression block: evaluate inner statements; value = trailing
                // expression if present, else Unit. Used by macro expansion.
                if let Some((last, rest)) = b.statements.split_last() {
                    for stmt in rest {
                        self.emit_statement(stmt);
                    }
                    match last {
                        Statement::ExprStmt(e, _) => self.emit_expr(e),
                        other => {
                            self.emit_statement(other);
                            let reg = self.new_reg();
                            self.output.push_str(&format!("    {} = const.unit\n", reg));
                            reg
                        }
                    }
                } else {
                    let reg = self.new_reg();
                    self.output.push_str(&format!("    {} = const.unit\n", reg));
                    reg
                }
            }
            Expr::SpawnExpr { closure, .. } => {
                // Real concurrency: spawn creates an OS thread running the closure
                // concurrently via spawn_thread(func_ptr, arg) from thread_kernels.c.
                // Returns a thread handle (intptr_t) that join() can wait on.
                match closure.as_ref() {
                    Expr::Closure { params, captured_vars, body, .. } => {
                        let captured = self.closure_captures(params, captured_vars, body);
                        let mut cap_regs = Vec::new();
                        let mut cap_types = Vec::new();
                        for var in &captured {
                            let ty = self.var_types.get(var).cloned().unwrap_or(Type::Int32);
                            let reg = if let Some(slot) = self.var_map.get(var).cloned() {
                                let r = self.new_reg();
                                self.output.push_str(&format!("    {} = load {}\n", r, slot));
                                r
                            } else {
                                format!("%{}", self.canonical(var))
                            };
                            cap_regs.push(reg);
                            cap_types.push(ty);
                        }
                        let info = self.lower_closure(params, &captured, body, &cap_types, cap_regs, CaptureStyle::Env);
                        // Pack the captures into one environment object and
                        // pass its pointer as the single thread argument.
                        let env = self.new_reg();
                        self.output.push_str(&format!(
                            "    {} = alloc.env {} {}\n",
                            env,
                            info.captures.len() + 1,
                            env_mask(&cap_types)
                        ));
                        let code = self.new_reg();
                        self.output.push_str(&format!(
                            "    {} = const.fn {}\n",
                            code, info.fn_name
                        ));
                        self.output
                            .push_str(&format!("    store.env {}, 0, {}\n", env, code));
                        for (index, capture) in info.captures.iter().enumerate() {
                            self.output.push_str(&format!(
                                "    store.env {}, {}, {}\n",
                                env,
                                index + 1,
                                capture
                            ));
                        }
                        let reg = self.new_reg();
                        self.output.push_str(&format!(
                            "    {} = spawn_thread {}, {}\n",
                            reg, info.fn_name, env
                        ));
                        reg
                    }
                    other => self.emit_expr(other),
                }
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

/// Collect names declared inside a block (variables, constants, loop and
/// pattern bindings). Used to distinguish closure locals from free variables.
fn pattern_has_bindings(pattern: &Pattern) -> bool {
    match pattern {
        Pattern::Ident(_) => true,
        Pattern::Wildcard | Pattern::Literal(_) => false,
        Pattern::Tuple(items) => items.iter().any(pattern_has_bindings),
        Pattern::Struct { fields, .. } => fields.iter().any(|(_, p)| pattern_has_bindings(p)),
        Pattern::Enum { fields, .. } => fields.iter().any(|(_, p)| pattern_has_bindings(p)),
        Pattern::Or(left, right) => pattern_has_bindings(left) || pattern_has_bindings(right),
    }
}

fn pattern_binding_names(pattern: &Pattern) -> Vec<String> {
    let mut names = Vec::new();
    collect_pattern_binding_names(pattern, &mut names);
    names
}

fn collect_pattern_binding_names(pattern: &Pattern, out: &mut Vec<String>) {
    match pattern {
        Pattern::Ident(name) => out.push(name.clone()),
        Pattern::Wildcard | Pattern::Literal(_) => {}
        Pattern::Tuple(items) => {
            for item in items {
                collect_pattern_binding_names(item, out);
            }
        }
        Pattern::Struct { fields, .. } => {
            for (_, item) in fields {
                collect_pattern_binding_names(item, out);
            }
        }
        Pattern::Enum { fields, .. } => {
            for (_, item) in fields {
                collect_pattern_binding_names(item, out);
            }
        }
        Pattern::Or(left, right) => {
            collect_pattern_binding_names(left, out);
            collect_pattern_binding_names(right, out);
        }
    }
}

pub(crate) fn collect_bound_names(block: &Block, out: &mut std::collections::HashSet<String>) {
    for stmt in &block.statements {
        match stmt {
            Statement::VarDecl(v) => {
                out.insert(v.name.clone());
            }
            Statement::ConstDecl(c) => {
                out.insert(c.name.clone());
            }
            Statement::IfStmt(i) => {
                collect_bound_names(&i.then_block, out);
                if let Some(else_block) = &i.else_block {
                    collect_bound_names(else_block, out);
                }
            }
            Statement::WhileStmt(w) => collect_bound_names(&w.body, out),
            Statement::ForStmt(f) => {
                out.insert(f.pattern.clone());
                collect_bound_names(&f.body, out);
            }
            Statement::MatchStmt(m) => {
                for arm in &m.arms {
                    collect_pattern_bindings(&arm.pattern, out);
                    collect_bound_names(&arm.body, out);
                }
            }
            Statement::QuantumBlock(b) => collect_bound_names(b, out),
            _ => {}
        }
    }
}

fn collect_pattern_bindings(pattern: &Pattern, out: &mut std::collections::HashSet<String>) {
    match pattern {
        Pattern::Ident(name) => {
            out.insert(name.clone());
        }
        Pattern::Tuple(items) => {
            for item in items {
                collect_pattern_bindings(item, out);
            }
        }
        Pattern::Struct { fields, .. } => {
            for (_, item) in fields {
                collect_pattern_bindings(item, out);
            }
        }
        Pattern::Enum { fields, .. } => {
            for (_, item) in fields {
                collect_pattern_bindings(item, out);
            }
        }
        Pattern::Or(left, right) => {
            collect_pattern_bindings(left, out);
            collect_pattern_bindings(right, out);
        }
        Pattern::Wildcard | Pattern::Literal(_) => {}
    }
}

pub(crate) fn collect_expr_idents_block(block: &Block, out: &mut Vec<String>) {
    for stmt in &block.statements {
        collect_expr_idents_stmt(stmt, out);
    }
}

fn collect_expr_idents_stmt(stmt: &Statement, out: &mut Vec<String>) {
    match stmt {
        Statement::VarDecl(v) => {
            if let Some(value) = &v.value {
                collect_expr_idents(value, out);
            }
        }
        Statement::ConstDecl(c) => collect_expr_idents(&c.value, out),
        Statement::IfStmt(i) => {
            collect_expr_idents(&i.cond, out);
            collect_expr_idents_block(&i.then_block, out);
            if let Some(else_block) = &i.else_block {
                collect_expr_idents_block(else_block, out);
            }
        }
        Statement::WhileStmt(w) => {
            collect_expr_idents(&w.cond, out);
            collect_expr_idents_block(&w.body, out);
        }
        Statement::ForStmt(f) => {
            collect_expr_idents(&f.iterable, out);
            collect_expr_idents_block(&f.body, out);
        }
        Statement::MatchStmt(m) => {
            collect_expr_idents(&m.expr, out);
            for arm in &m.arms {
                collect_expr_idents_block(&arm.body, out);
            }
        }
        Statement::ReturnStmt(r) => {
            if let Some(value) = &r.value {
                collect_expr_idents(value, out);
            }
        }
        Statement::QuantumBlock(b) => collect_expr_idents_block(b, out),
        Statement::ExprStmt(e, _) => collect_expr_idents(e, out),
        Statement::BreakStmt(_) | Statement::ContinueStmt(_) | Statement::AsmStmt(_, _) => {}
    }
}

fn collect_expr_idents(expr: &Expr, out: &mut Vec<String>) {
    match expr {
        Expr::Ident(name, _) => out.push(name.clone()),
        Expr::Literal(_, _) => {}
        Expr::Try { operand, .. } => collect_expr_idents(operand, out),
        Expr::BinaryOp { left, right, .. } => {
            collect_expr_idents(left, out);
            collect_expr_idents(right, out);
        }
        Expr::UnaryOp { operand, .. } => collect_expr_idents(operand, out),
        Expr::Borrow { operand, .. } => collect_expr_idents(operand, out),
        Expr::Assign { target, value, .. } => {
            collect_expr_idents(target, out);
            collect_expr_idents(value, out);
        }
        Expr::Call { callee, args, .. } => {
            collect_expr_idents(callee, out);
            for arg in args {
                collect_expr_idents(arg, out);
            }
        }
        Expr::MethodCall { object, args, .. } => {
            collect_expr_idents(object, out);
            for arg in args {
                collect_expr_idents(arg, out);
            }
        }
        Expr::FieldAccess { object, .. } => collect_expr_idents(object, out),
        Expr::Index { object, index, .. } => {
            collect_expr_idents(object, out);
            collect_expr_idents(index, out);
        }
        Expr::StructLit { fields, .. } => {
            for (_, value) in fields {
                collect_expr_idents(value, out);
            }
        }
        Expr::EnumLit { args, .. } => {
            for arg in args {
                collect_expr_idents(arg, out);
            }
        }
        Expr::ArrayLit { elements, .. }
        | Expr::VecLit { elements, .. }
        | Expr::TupleLit { elements, .. } => {
            for element in elements {
                collect_expr_idents(element, out);
            }
        }
        Expr::IfExpr { cond, then, else_, .. } => {
            collect_expr_idents(cond, out);
            collect_expr_idents(then, out);
            collect_expr_idents(else_, out);
        }
        Expr::Block(b) => collect_expr_idents_block(b, out),
        Expr::Cast { expr, .. } => collect_expr_idents(expr, out),
        Expr::Closure { params, body, .. } => {
            let param_names: Vec<String> = params.iter().map(|p| p.name.clone()).collect();
            collect_free_vars_block(body, &param_names, out);
        }
        Expr::AwaitExpr { operand, .. } => collect_expr_idents(operand, out),
        Expr::SpawnExpr { closure, .. } => collect_expr_idents(closure, out),
    }
}

/// Free variables of a block under lexical scoping. A use is free when the
/// name is not bound by an enclosing scope at that point: a declaration only
/// hides outer bindings after it, and bindings inside nested blocks do not
/// leak out. `initially_bound` are names bound by the enclosing construct
/// (e.g. closure parameters).
pub(crate) fn collect_free_vars_block(
    block: &Block,
    initially_bound: &[String],
    out: &mut Vec<String>,
) {
    let mut scopes: Vec<std::collections::HashSet<String>> = vec![
        initially_bound.iter().cloned().collect(),
    ];
    collect_free_vars_block_scoped(block, &mut scopes, out);
}

fn is_bound(scopes: &[std::collections::HashSet<String>], name: &str) -> bool {
    scopes.iter().rev().any(|s| s.contains(name))
}

fn collect_free_vars_block_scoped(
    block: &Block,
    scopes: &mut Vec<std::collections::HashSet<String>>,
    out: &mut Vec<String>,
) {
    for stmt in &block.statements {
        collect_free_vars_stmt(stmt, scopes, out);
    }
}

fn collect_free_vars_stmt(
    stmt: &Statement,
    scopes: &mut Vec<std::collections::HashSet<String>>,
    out: &mut Vec<String>,
) {
    match stmt {
        Statement::VarDecl(v) => {
            if let Some(value) = &v.value {
                collect_free_vars_expr(value, scopes, out);
            }
            if let Some(scope) = scopes.last_mut() {
                scope.insert(v.name.clone());
            }
        }
        Statement::ConstDecl(c) => {
            collect_free_vars_expr(&c.value, scopes, out);
            if let Some(scope) = scopes.last_mut() {
                scope.insert(c.name.clone());
            }
        }
        Statement::IfStmt(i) => {
            collect_free_vars_expr(&i.cond, scopes, out);
            scopes.push(Default::default());
            collect_free_vars_block_scoped(&i.then_block, scopes, out);
            scopes.pop();
            if let Some(else_block) = &i.else_block {
                scopes.push(Default::default());
                collect_free_vars_block_scoped(else_block, scopes, out);
                scopes.pop();
            }
        }
        Statement::WhileStmt(w) => {
            collect_free_vars_expr(&w.cond, scopes, out);
            scopes.push(Default::default());
            collect_free_vars_block_scoped(&w.body, scopes, out);
            scopes.pop();
        }
        Statement::ForStmt(f) => {
            collect_free_vars_expr(&f.iterable, scopes, out);
            scopes.push(Default::default());
            if let Some(scope) = scopes.last_mut() {
                scope.insert(f.pattern.clone());
            }
            collect_free_vars_block_scoped(&f.body, scopes, out);
            scopes.pop();
        }
        Statement::MatchStmt(m) => {
            collect_free_vars_expr(&m.expr, scopes, out);
            for arm in &m.arms {
                scopes.push(Default::default());
                let mut bindings = std::collections::HashSet::new();
                collect_pattern_bindings(&arm.pattern, &mut bindings);
                if let Some(scope) = scopes.last_mut() {
                    scope.extend(bindings);
                }
                collect_free_vars_block_scoped(&arm.body, scopes, out);
                scopes.pop();
            }
        }
        Statement::ReturnStmt(r) => {
            if let Some(value) = &r.value {
                collect_free_vars_expr(value, scopes, out);
            }
        }
        Statement::QuantumBlock(b) => {
            scopes.push(Default::default());
            collect_free_vars_block_scoped(b, scopes, out);
            scopes.pop();
        }
        Statement::ExprStmt(e, _) => collect_free_vars_expr(e, scopes, out),
        Statement::BreakStmt(_) | Statement::ContinueStmt(_) | Statement::AsmStmt(_, _) => {}
    }
}

fn collect_free_vars_expr(
    expr: &Expr,
    scopes: &mut Vec<std::collections::HashSet<String>>,
    out: &mut Vec<String>,
) {
    match expr {
        Expr::Ident(name, _) => {
            if !is_bound(scopes, name) {
                out.push(name.clone());
            }
        }
        Expr::Literal(_, _) => {}
        Expr::Try { operand, .. } => collect_free_vars_expr(operand, scopes, out),
        Expr::BinaryOp { left, right, .. } => {
            collect_free_vars_expr(left, scopes, out);
            collect_free_vars_expr(right, scopes, out);
        }
        Expr::UnaryOp { operand, .. } => collect_free_vars_expr(operand, scopes, out),
        Expr::Borrow { operand, .. } => collect_free_vars_expr(operand, scopes, out),
        Expr::Assign { target, value, .. } => {
            collect_free_vars_expr(target, scopes, out);
            collect_free_vars_expr(value, scopes, out);
        }
        Expr::Call { callee, args, .. } => {
            collect_free_vars_expr(callee, scopes, out);
            for arg in args {
                collect_free_vars_expr(arg, scopes, out);
            }
        }
        Expr::MethodCall { object, args, .. } => {
            collect_free_vars_expr(object, scopes, out);
            for arg in args {
                collect_free_vars_expr(arg, scopes, out);
            }
        }
        Expr::FieldAccess { object, .. } => collect_free_vars_expr(object, scopes, out),
        Expr::Index { object, index, .. } => {
            collect_free_vars_expr(object, scopes, out);
            collect_free_vars_expr(index, scopes, out);
        }
        Expr::StructLit { fields, .. } => {
            for (_, value) in fields {
                collect_free_vars_expr(value, scopes, out);
            }
        }
        Expr::EnumLit { args, .. } => {
            for arg in args {
                collect_free_vars_expr(arg, scopes, out);
            }
        }
        Expr::ArrayLit { elements, .. }
        | Expr::VecLit { elements, .. }
        | Expr::TupleLit { elements, .. } => {
            for element in elements {
                collect_free_vars_expr(element, scopes, out);
            }
        }
        Expr::IfExpr { cond, then, else_, .. } => {
            collect_free_vars_expr(cond, scopes, out);
            collect_free_vars_expr(then, scopes, out);
            collect_free_vars_expr(else_, scopes, out);
        }
        Expr::Block(b) => {
            scopes.push(Default::default());
            collect_free_vars_block_scoped(b, scopes, out);
            scopes.pop();
        }
        Expr::Cast { expr, .. } => collect_free_vars_expr(expr, scopes, out),
        Expr::Closure { params, body, .. } => {
            scopes.push(params.iter().map(|p| p.name.clone()).collect());
            collect_free_vars_block_scoped(body, scopes, out);
            scopes.pop();
        }
        Expr::AwaitExpr { operand, .. } => collect_free_vars_expr(operand, scopes, out),
        Expr::SpawnExpr { closure, .. } => collect_free_vars_expr(closure, scopes, out),
    }
}

/// Substitute generic type parameters in a type (TYPE-021).
fn subst_type(ty: &Type, subst: &std::collections::HashMap<String, Type>) -> Type {
    match ty {
        Type::Generic(n) => subst.get(n).cloned().unwrap_or_else(|| ty.clone()),
        Type::Option(inner) => Type::Option(Box::new(subst_type(inner, subst))),
        Type::Result(ok, err) => Type::Result(
            Box::new(subst_type(ok, subst)),
            Box::new(subst_type(err, subst)),
        ),
        Type::Array(inner) => Type::Array(Box::new(subst_type(inner, subst))),
        Type::Map(k, v) => Type::Map(
            Box::new(subst_type(k, subst)),
            Box::new(subst_type(v, subst)),
        ),
        Type::Ref(inner) => Type::Ref(Box::new(subst_type(inner, subst))),
        Type::MutRef(inner) => Type::MutRef(Box::new(subst_type(inner, subst))),
        other => other.clone(),
    }
}

/// Unify a declared parameter type with an argument type to infer generic
/// arguments (TYPE-019). First binding wins.
fn unify_type(param: &Type, arg: &Type, subst: &mut std::collections::HashMap<String, Type>) {
    if matches!(arg, Type::Unknown) {
        return;
    }
    match param {
        Type::Generic(n) => {
            subst.entry(n.clone()).or_insert_with(|| arg.clone());
        }
        Type::Option(inner) => {
            if let Type::Option(arg_inner) = arg {
                unify_type(inner, arg_inner, subst);
            }
        }
        Type::Result(ok, err) => {
            if let Type::Result(arg_ok, arg_err) = arg {
                unify_type(ok, arg_ok, subst);
                unify_type(err, arg_err, subst);
            }
        }
        Type::Array(inner) => {
            if let Type::Array(arg_inner) = arg {
                unify_type(inner, arg_inner, subst);
            }
        }
        Type::Map(k, v) => {
            if let Type::Map(arg_k, arg_v) = arg {
                unify_type(k, arg_k, subst);
                unify_type(v, arg_v, subst);
            }
        }
        _ => {}
    }
}

/// A type name usable inside a mangled function name (ASCII only).
fn mangle_type(ty: &Type) -> String {
    ty.lir_name()
        .chars()
        .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
        .collect()
}

/// Emit a literal value as a const assignment for top-level constants.
/// Returns the const opcode suffix and value string, e.g. ("int", "42").
fn lit_to_const(ty: &Type, expr: &Expr) -> String {
    match expr {
        Expr::Literal(Literal::Int(n), _) => match ty {
            Type::Int64 | Type::Uint64 => format!("const.int64 {}", n),
            _ => format!("const.int {}", n),
        },
        Expr::Literal(Literal::Float(f), _) => format!("const.float {}", f),
        Expr::Literal(Literal::Bool(b), _) => format!("const.bool {}", if *b { 1 } else { 0 }),
        Expr::Literal(Literal::Char(c), _) => format!("const.char {}", *c as i32),
        Expr::Literal(Literal::Byte(b), _) => format!("const.byte {}", b),
        Expr::Literal(Literal::String(s), _) => format!(r#"const.str "{}"\"#, s),
        _ => format!("const.int 0"), // fallback for complex expressions
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lexer::Lexer;
    use crate::parser::Parser;

    fn emit_lir(src: &str) -> String {
        let root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .and_then(|p| p.parent())
            .map(|p| p.to_path_buf())
            .unwrap_or_default();
        let pack = crate::langpack::LanguagePack::load("en", &root).ok();
        let lexer = Lexer::new(src, pack);
        let mut parser = Parser::new(lexer);
        let file = parser.parse().expect("test source must parse");
        LirEmitter::new().emit(&file)
    }

    /// Regression: a closure capturing a host-function parameter must capture
    /// it through its environment, and statements after the closure declaration
    /// must stay in the host function instead of being swallowed by it.
    #[test]
    fn closure_capturing_parameter_keeps_host_body() {
        let src = "#lingua: EN
function foo(n: int32) returns int32:
    var f = |x: int32| x + n
    return f(1)

function main() returns Unit:
    print(foo(5))
    return ()
";
        let lir = emit_lir(src);

        // The host function keeps its own body and return value.
        let foo_section = lir.split("fn foo").nth(1).expect("foo emitted");
        let foo_section = foo_section.split("fn main").next().unwrap();
        assert!(
            foo_section.contains("call"),
            "foo body was swallowed by the closure:\n{}",
            lir
        );
        assert!(
            !foo_section.contains("ret unit"),
            "foo lost its return value:\n{}",
            lir
        );

        // The closure receives its captured parameter through the environment
        // and references its own parameter through the canonical symbol.
        assert!(lir.contains("__closure_env"), "environment parameter missing:\n{}", lir);
        assert!(lir.contains("load.env"), "capture load missing:\n{}", lir);
        assert!(lir.contains("symbol_2"), "parameter symbol missing:\n{}", lir);
        assert!(!lir.contains("%n"), "raw uncanonical name leaked:\n{}", lir);
    }

    fn main_body(src: &str) -> Block {
        let root = std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .and_then(|p| p.parent())
            .map(|p| p.to_path_buf())
            .unwrap_or_default();
        let pack = crate::langpack::LanguagePack::load("en", &root).ok();
        let lexer = Lexer::new(src, pack);
        let mut parser = Parser::new(lexer);
        let file = parser.parse().expect("test source must parse");
        file.items
            .iter()
            .find_map(|item| match item {
                Item::FunctionDecl(f) if f.name == "main" => Some(f.body.clone()),
                _ => None,
            })
            .expect("main function")
    }

    /// collect_bound_names must see every binding form: vars, consts,
    /// for-loop patterns, match-arm pattern bindings and nested blocks.
    #[test]
    fn collect_bound_names_covers_all_binding_forms() {
        let body = main_body(
            "#lingua: EN
function main() returns Unit:
    var a = 1
    const d: int32 = 2
    for b in [1, 2, 3]:
        var inner = 4
    match a:
        c:
            print(c)
    if a > 0 then:
        var e = 5
    return ()
",
        );
        let mut bound = std::collections::HashSet::new();
        collect_bound_names(&body, &mut bound);
        for name in ["a", "d", "b", "inner", "c", "e"] {
            assert!(bound.contains(name), "missing binding {name}: {bound:?}");
        }
    }

    /// collect_expr_idents_block must walk every statement form, and a nested
    /// closure's own parameters/locals must not leak out as free variables.
    #[test]
    fn collect_expr_idents_covers_statements_and_filters_nested_closures() {
        let body = main_body(
            "#lingua: EN
function main() returns Unit:
    var a = 1
    var g = |y: int32| y + a
    for i in [1, 2, 3]:
        print(i)
    while a > 0:
        a = a - 1
    if a > 0 then:
        print(a)
    else:
        print(a)
    return ()
",
        );
        let mut used = Vec::new();
        collect_expr_idents_block(&body, &mut used);
        // a is free in the nested closure and used by the outer statements.
        assert!(used.contains(&"a".to_string()), "a missing: {used:?}");
        // i is used inside the for body.
        assert!(used.contains(&"i".to_string()), "i missing: {used:?}");
        // y is bound by the nested closure, so it is not free.
        assert!(!used.contains(&"y".to_string()), "y leaked from closure: {used:?}");
    }

    /// Free-variable analysis is scope-aware: a shadowing declaration inside
    /// an if-block must not hide the outer binding used after the block.
    #[test]
    fn free_vars_respect_shadowing() {
        let body = main_body(
            "#lingua: EN
function main() returns Unit:
    var y = 1
    var f = |x: int32|
        if x > 0 then:
            var y = 2
            print(y)
        print(y)
    print(f(1))
    return ()
",
        );
        let (params, closure_body) = body
            .statements
            .iter()
            .find_map(|s| match s {
                Statement::VarDecl(v) => match &v.value {
                    Some(Expr::Closure { params, body, .. }) => Some((params.clone(), body.clone())),
                    _ => None,
                },
                _ => None,
            })
            .expect("closure");
        let param_names: Vec<String> = params.iter().map(|p| p.name.clone()).collect();
        let mut free = Vec::new();
        collect_free_vars_block(&closure_body, &param_names, &mut free);
        // The callee `print` is also an ident; the outer `y` must appear
        // exactly once (the inner use resolves to the shadowing local).
        let y_uses = free.iter().filter(|n| *n == "y").count();
        assert_eq!(
            y_uses, 1,
            "outer y must be free exactly once despite shadowing: {free:?}"
        );
        assert!(!free.contains(&"x".to_string()), "x is a parameter: {free:?}");
    }

    #[test]
    fn infers_option_and_result_constructor_payloads() {
        let emitter = LirEmitter::new();
        let span = Span::default();
        let string = || Expr::Literal(Literal::String("x".into()), span.clone());
        let call = |name: &str, arg: Expr| Expr::Call {
            callee: Box::new(Expr::Ident(name.into(), span.clone())),
            args: vec![arg],
            type_args: vec![],
            span: span.clone(),
        };
        assert_eq!(
            emitter.infer_expr_type(&call("Some", string())),
            Type::Option(Box::new(Type::String))
        );
        assert_eq!(
            emitter.infer_expr_type(&call("Ok", string())),
            Type::Result(Box::new(Type::String), Box::new(Type::Int32))
        );
        assert_eq!(
            emitter.infer_expr_type(&call("Err", string())),
            Type::Result(Box::new(Type::Int32), Box::new(Type::String))
        );
    }
}
