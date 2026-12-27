use crate::ast::*;
use crate::error::{LocError, LocResult};
use std::collections::HashMap;

/// Type checker implementing SPEC-03 / SPEC-04 rules with NLL (Non-Lexical Lifetimes).
pub struct TypeChecker {
    /// Capability profile (SPEC-11). Permissive unless sandboxed.
    capabilities: crate::capabilities::Capabilities,
    errors: Vec<LocError>,
    /// Scoped variable environments: name -> (type, ownership state)
    env: Vec<std::collections::HashMap<String, (Type, Ownership)>>,
    /// Active borrows per scope: borrow_var_name -> BorrowEntry.
    /// Borrow entries are keyed by the borrow variable (e.g. r1 in `var r1 = &x`).
    /// Borrows are released at their last use (NLL) or at scope end (safety net).
    borrow_stack: Vec<std::collections::HashMap<String, BorrowEntry>>,
    /// Last-use statement index per variable, per scope level.
    last_use_stack: Vec<std::collections::HashMap<String, usize>>,
    /// Current statement index within the innermost block.
    stmt_idx: usize,
    /// Function name -> (param types, return type, effects)
    functions: std::collections::HashMap<String, (Vec<Type>, Type, Vec<Effect>)>,
    /// Struct name -> field (name, type) list
    structs: std::collections::HashMap<String, Vec<(String, Type)>>,
    /// Enum name -> variant (name, arg types) list
    enums: std::collections::HashMap<String, Vec<(String, Vec<Type>)>>,
    /// Current function return type
    current_return_type: Option<Type>,
    /// Current effects
    current_effects: Vec<Effect>,
    /// Whether we are inside an async function (EFF-021)
    in_async: bool,
    /// Moved variables tracking
    moved: std::collections::HashSet<String>,
    /// Current function parameter names (for return-local-ref check)
    current_params: Vec<String>,
    /// Generic function name -> type parameters with their bounds (TYPE-018).
    generic_params: std::collections::HashMap<String, Vec<crate::ast::TypeParam>>,
    /// Type name -> interfaces it implements (TYPE-020).
    implemented: std::collections::HashMap<String, Vec<String>>,
    /// Variable name -> variables captured by the closure it holds.
    /// Used to detect escaping closures (closures that outlive their captured
    /// variables by reference).
    closure_vars: std::collections::HashMap<String, Vec<String>>,
    /// Variable name -> all captures (name, mode) of the closure it holds.
    closure_captures: std::collections::HashMap<String, Vec<(String, CaptureMode)>>,
    /// Function name -> declaration (for call-only parameter analysis).
    function_bodies: std::collections::HashMap<String, FunctionDecl>,
    /// Memoized "parameter is only called, never stored/returned".
    call_only_cache: std::collections::HashMap<(String, usize), bool>,
    call_only_visiting: std::collections::HashSet<(String, usize)>,
}

/// Kind of an active borrow on a variable.
#[derive(Debug, Clone, PartialEq)]
enum BorrowKind {
    Shared,
    Mutable,
}

/// An active borrow with NLL tracking information.
/// Keyed by borrow variable name; tracks which variable is borrowed.
#[derive(Debug, Clone, PartialEq)]
struct BorrowEntry {
    borrowed_var: String,
    kind: BorrowKind,
}

/// Ownership state of a variable.
#[derive(Debug, Clone, PartialEq)]
enum Ownership {
    Owned,
    Moved,
    /// Shared borrow(s) active; count tracks number of live shared borrows
    /// (SPEC-04 MEM-010: multiple shared borrows may coexist).
    Borrowed(usize),
    /// Mutable borrow active (SPEC-04 MEM-011: exclusive).
    MutBorrowed,
    /// Variable is frozen because it has been reborrowed.
    /// Stores the previous ownership state to restore when the reborrow ends.
    Reborrowed(Box<Ownership>),
}

impl TypeChecker {
    pub fn new() -> Self {
        TypeChecker {
            capabilities: crate::capabilities::Capabilities::permissive(),
            errors: Vec::new(),
            env: vec![std::collections::HashMap::new()],
            borrow_stack: vec![std::collections::HashMap::new()],
            last_use_stack: vec![std::collections::HashMap::new()],
            stmt_idx: 0,
            functions: std::collections::HashMap::new(),
            structs: std::collections::HashMap::new(),
            enums: std::collections::HashMap::new(),
            current_return_type: None,
            current_effects: Vec::new(),
            in_async: false,
            moved: std::collections::HashSet::new(),
            current_params: Vec::new(),
            generic_params: std::collections::HashMap::new(),
            implemented: std::collections::HashMap::new(),
            closure_vars: std::collections::HashMap::new(),
            closure_captures: std::collections::HashMap::new(),
            function_bodies: std::collections::HashMap::new(),
            call_only_cache: std::collections::HashMap::new(),
            call_only_visiting: std::collections::HashSet::new(),
        }
    }

    /// Set the capability profile (SPEC-11). Default: permissive.
    pub fn set_capabilities(&mut self, capabilities: crate::capabilities::Capabilities) {
        self.capabilities = capabilities;
    }

    pub fn check(&mut self, file: &File) -> LocResult<()> {
        // Pass 1: collect declarations
        for item in &file.items {
            self.collect_item(item);
        }
        // Pass 2: type check
        for item in &file.items {
            self.check_item(item)?;
        }
        if !self.errors.is_empty() {
            return Err(self.errors.remove(0));
        }
        Ok(())
    }

    fn collect_item(&mut self, item: &Item) {
        match item {
            Item::FunctionDecl(f) => {
                let params: Vec<Type> = f.params.iter().map(|p| p.ty.clone()).collect();
                let ret = f.return_type.clone().unwrap_or(Type::Unit);
                self.functions.insert(f.name.clone(), (params, ret, f.effects.clone()));
                self.function_bodies.insert(f.name.clone(), f.clone());
                if !f.type_params.is_empty() {
                    self.generic_params.insert(f.name.clone(), f.type_params.clone());
                }
            }
            Item::StructDecl(s) => {
                let fields: Vec<(String, Type)> = s.fields.iter()
                    .map(|f| (f.name.clone(), f.ty.clone()))
                    .collect();
                self.structs.insert(s.name.clone(), fields);
            }
            Item::EnumDecl(e) => {
                self.enums.insert(
                    e.name.clone(),
                    e.variants
                        .iter()
                        .map(|v| (v.name.clone(), v.args.clone()))
                        .collect(),
                );
            }
            Item::InterfaceDecl(i) => {
                for m in &i.methods {
                    let params: Vec<Type> = m.params.iter().map(|p| p.ty.clone()).collect();
                    let ret = m.return_type.clone().unwrap_or(Type::Unit);
                    self.functions.insert(format!("{}_{}", i.name, m.name), (params, ret, m.effects.clone()));
                }
            }
            Item::ImplDecl(im) => {
                // Record implemented interfaces for bound checking (TYPE-020).
                if let Some(iface) = &im.interface {
                    self.implemented
                        .entry(im.target.clone())
                        .or_default()
                        .push(iface.clone());
                }
                for m in &im.methods {
                    let params: Vec<Type> = m.params.iter().map(|p| p.ty.clone()).collect();
                    let ret = m.return_type.clone().unwrap_or(Type::Unit);
                    // Register only under the prefixed name to avoid collisions
                    // between impl blocks for different types that share method names.
                    self.functions.insert(format!("{}_{}", im.target, m.name), (params, ret, m.effects.clone()));
                }
            }
            _ => {}
        }
    }

    fn check_item(&mut self, item: &Item) -> LocResult<()> {
        match item {
            Item::FunctionDecl(f) => self.check_function(f),
            Item::InterfaceDecl(i) => {
                for m in &i.methods { self.check_function(m)?; }
                Ok(())
            }
            Item::ImplDecl(im) => {
                for m in &im.methods { self.check_function(m)?; }
                // Conformance: verify all interface methods are present
                if let Some(iface) = &im.interface {
                    let prefix = format!("{}_", iface);
                    let iface_methods: Vec<String> = self.functions.keys()
                        .filter(|k| k.starts_with(&prefix))
                        .map(|k| k.strip_prefix(&prefix).unwrap_or("").to_string())
                        .collect();
                    for method_name in &iface_methods {
                        if !method_name.is_empty() && !im.methods.iter().any(|m| m.name == *method_name) {
                            self.errors.push(LocError::ReturnTypeMismatch);
                        }
                    }
                }
                Ok(())
            }
            Item::StructDecl(s) => self.check_struct(s),
            Item::EnumDecl(e) => self.check_enum(e),
            Item::ConstDecl(c) => self.check_const(c),
            Item::VarDecl(v) => self.check_var(v),
            Item::Import(_) => Ok(()),
            Item::MacroDecl(_) => Ok(()),   // expanded pre-check
        }
    }

    fn check_function(&mut self, f: &FunctionDecl) -> LocResult<()> {
        let ret_ty = f.return_type.clone().unwrap_or(Type::Unit);
        let prev_return = self.current_return_type.replace(ret_ty.clone());
        let prev_effects = self.current_effects.clone();
        let prev_async = self.in_async;
        self.in_async = f.is_async;
        let mut effects = f.effects.clone();
        // EFF-022: async functions automatically carry the KW_IO effect.
        if f.is_async && !effects.contains(&Effect::Io) {
            effects.push(Effect::Io);
        }
        self.current_effects = effects;

        // Pre-compute last-use indices for NLL across the whole function body.
        let mut last_use: std::collections::HashMap<String, usize> = std::collections::HashMap::new();
        let mut idx = 0usize;
        for stmt in &f.body.statements {
            self.collect_stmt_uses(stmt, &mut last_use, idx);
            idx += 1;
        }

        self.env.push(std::collections::HashMap::new());
        self.borrow_stack.push(std::collections::HashMap::new());
        self.last_use_stack.push(last_use);
        self.stmt_idx = 0;
        let prev_params = std::mem::take(&mut self.current_params);
        for p in &f.params {
            self.env.last_mut().unwrap().insert(p.name.clone(), (p.ty.clone(), Ownership::Owned));
            self.current_params.push(p.name.clone());
        }

        self.check_block(&f.body)?;

        self.env.pop();
        self.borrow_stack.pop();
        self.last_use_stack.pop();
        self.current_return_type = prev_return;
        self.current_effects = prev_effects;
        self.in_async = prev_async;
        self.current_params = prev_params;
        Ok(())
    }

    /// Check capability for `name`, reporting `MissingCapability` if denied.
    fn require_capability(&mut self, capability: &str) {
        if !self.capabilities.check(capability) {
            self.errors.push(LocError::MissingCapability);
        }
    }

    /// Does `ty` satisfy interface `bound` (TYPE-020)? Primitive types have
    /// no declared implementations; generic placeholders are deferred to
    /// the outer instantiation.
    fn satisfies_bound(&self, ty: &Type, bound: &str) -> bool {
        match ty {
            Type::Generic(_) => true,
            Type::Unknown => true,
            Type::Path(name) => {
                name == bound
                    || self
                        .implemented
                        .get(name)
                        .map_or(false, |ifaces| ifaces.iter().any(|i| i == bound))
            }
            _ => false,
        }
    }

    fn check_struct(&mut self, s: &StructDecl) -> LocResult<()> {
        let mut seen: std::collections::HashSet<String> = std::collections::HashSet::new();
        for field in &s.fields {
            if !seen.insert(field.name.clone()) {
                self.errors.push(LocError::ReturnTypeMismatch); // reused as generic "declaration conflict"
            }
            // Field type must be a known user type (struct/enum) or a primitive.
            if !self.is_known_type(&field.ty) {
                self.errors.push(LocError::InferenceFailed);
            }
        }
        Ok(())
    }

    fn check_enum(&mut self, e: &EnumDecl) -> LocResult<()> {
        let mut seen: std::collections::HashSet<String> = std::collections::HashSet::new();
        for variant in &e.variants {
            if !seen.insert(variant.name.clone()) {
                self.errors.push(LocError::ReturnTypeMismatch); // reused as generic "declaration conflict"
            }
            for arg_ty in &variant.args {
                if !self.is_known_type(arg_ty) {
                    self.errors.push(LocError::InferenceFailed);
                }
            }
        }
        Ok(())
    }

    /// True if `ty` is a primitive type or a user-declared struct/enum.
    fn is_known_type(&self, ty: &Type) -> bool {
        match ty {
            Type::Int8 | Type::Int16 | Type::Int32 | Type::Int64 | Type::Int128
            | Type::Uint8 | Type::Uint16 | Type::Uint32 | Type::Uint64 | Type::Uint128
            | Type::F32 | Type::F64 | Type::Bool | Type::Char | Type::Byte
            | Type::String | Type::Unit | Type::Option(_) | Type::Result(_, _)
            | Type::Map(_, _) | Type::Array(_) | Type::Generic(_) => true,
            Type::Path(name) => self.structs.contains_key(name) || self.enums.contains_key(name),
            Type::Function(_, _, _) => true,
            Type::Ref(_) | Type::MutRef(_) => true,
            Type::VecF32x4 | Type::VecF32x8 | Type::VecF64x2
            | Type::VecI32x4 | Type::VecI32x8 | Type::VecI64x2 => true,
            // Quantum and aggregate types are known user/system types.
            _ => true,
        }
    }

    fn check_const(&mut self, c: &ConstDecl) -> LocResult<()> {
        let val_ty = self.infer_expr(&c.value);
        let ok = val_ty == c.ty || matches!(val_ty, Type::Unknown);
        if !ok {
            self.errors.push(LocError::ReturnTypeMismatch);
        } else {
            if let Some(scope) = self.env.last_mut() {
                scope.insert(c.name.clone(), (c.ty.clone(), Ownership::Owned));
            }
        }
        Ok(())
    }

    fn check_var(&mut self, v: &VarDecl) -> LocResult<()> {
        if let Some(ref val) = v.value {
            let val_ty = self.infer_expr(val);
            let declared = v.ty.clone().unwrap_or(val_ty.clone());
            let ok = declared == val_ty
                // int32 literal → any int type
                || (matches!(declared, Type::Int8 | Type::Int16 | Type::Int32 | Type::Int64 | Type::Int128 | Type::Uint8 | Type::Uint16 | Type::Uint32 | Type::Uint64 | Type::Uint128) && matches!(val_ty, Type::Int32))
                // any int → int32
                || (matches!(declared, Type::Int32) && matches!(val_ty, Type::Int8 | Type::Int16 | Type::Int64 | Type::Int128 | Type::Uint8 | Type::Uint16 | Type::Uint32 | Type::Uint64 | Type::Uint128))
                // f32 → f32|f64, f64 → f64
                || (matches!(declared, Type::F32 | Type::F64) && matches!(val_ty, Type::F32 | Type::F64))
                || (matches!(declared, Type::VecF32x4 | Type::VecF32x8 | Type::VecF64x2 | Type::VecI32x4 | Type::VecI32x8 | Type::VecI64x2) && matches!(val_ty, Type::Int32))
                // Ok(v)/Err(e) carry only one known parameter; the other is
                // inferred from the declaration (TYPE-016).
                || matches!((&declared, &val_ty), (Type::Result(d_ok, _), Type::Result(v_ok, _)) if d_ok == v_ok)
                // Maps share one untyped runtime representation.
                || matches!((&declared, &val_ty), (Type::Map(_, _), Type::Map(_, _)))
                // Unresolved calls carry no information.
                || matches!(val_ty, Type::Unknown)
                || matches!(declared, Type::Unknown);
            if !ok && v.ty.is_some() {
                self.errors.push(LocError::ReturnTypeMismatch);
            } else {
                if let Some(scope) = self.env.last_mut() {
                    scope.insert(v.name.clone(), (declared, Ownership::Owned));
                }
                // NLL: Register this borrow in borrow_stack keyed by borrow variable name.
                // This allows tracking the borrow variable's lifetime for early release.
                if let Expr::Borrow { mutable, operand, .. } = val {
                    // Detect reborrow: operand is a variable holding Ref/MutRef type,
                    // e.g. `&mut r1` where r1: &mut T (mutable reborrow) or `& r1`
                    // where r1: &mut T or r1: &T (shared reborrow).
                    let is_reborrow = if let Expr::Ident(name, _) = &**operand {
                        self.env.iter().rev().find_map(|scope| scope.get(name))
                            .map(|(ty, _)| matches!(ty, Type::Ref(_) | Type::MutRef(_)))
                            .unwrap_or(false)
                    } else {
                        false
                    };

                    if is_reborrow {
                        if let Expr::Ident(name, _) = &**operand {
                            // --- Reborrow checks ---
                            // 1. Source variable must be usable (not moved, not already reborrowed)
                            for scope in self.env.iter().rev() {
                                if let Some((_, own)) = scope.get(name) {
                                    match own {
                                        Ownership::Moved => {
                                            self.errors.push(LocError::UseAfterMove { binding: name.clone() });
                                        }
                                        Ownership::Reborrowed(_) => {
                                            self.errors.push(LocError::ReborrowConflict { binding: name.clone() });
                                        }
                                        _ => {}
                                    }
                                    break;
                                }
                            }
                            // 2. Mutable reborrow (&mut r1) requires r1: MutRef
                            if *mutable {
                                let is_mut_ref = self.env.iter().rev().find_map(|scope| scope.get(name))
                                    .map(|(ty, _)| matches!(ty, Type::MutRef(_)))
                                    .unwrap_or(false);
                                if !is_mut_ref {
                                    self.errors.push(LocError::ReborrowConflict { binding: name.clone() });
                                }
                            }
                            // 3. Aliasing: &mut reborrow conflicts with any existing borrow of source;
                            //    & reborrow conflicts only with existing &mut of source.
                            for borrow_scope in self.borrow_stack.iter() {
                                for entry in borrow_scope.values() {
                                    if entry.borrowed_var == *name {
                                        if *mutable {
                                            self.errors.push(LocError::BorrowConflict);
                                        } else {
                                            if matches!(entry.kind, BorrowKind::Mutable) {
                                                self.errors.push(LocError::BorrowConflict);
                                            }
                                        }
                                    }
                                }
                            }
                            // 4. Freeze the source variable: save previous state, mark Reborrowed
                            if let Some(scope) = self.env.last_mut() {
                                if let Some((ty, own)) = scope.get(name) {
                                    let prev = own.clone();
                                    scope.insert(name.clone(), (ty.clone(), Ownership::Reborrowed(Box::new(prev))));
                                }
                            }
                            // 5. Register the borrow entry keyed by the new variable.
                            // Record the ROOT of the borrow chain (not just the
                            // immediate source) so NLL release keeps the original
                            // variable borrowed while any transitive reborrow is live.
                            let root = self.find_root_borrowed(name);
                            if let Some(current) = self.borrow_stack.last_mut() {
                                current.insert(
                                    v.name.clone(),
                                    BorrowEntry {
                                        borrowed_var: root,
                                        kind: if *mutable {
                                            BorrowKind::Mutable
                                        } else {
                                            BorrowKind::Shared
                                        },
                                    },
                                );
                            }
                        }
                    } else {
                        // --- Regular borrow (operand is a non-reference variable) ---
                        if let Expr::Ident(borrowed_var, _) = &**operand {
                            // Check aliasing rules against ALL active borrows (NLL-aware)
                            for borrow_scope in self.borrow_stack.iter() {
                                for entry in borrow_scope.values() {
                                    if entry.borrowed_var == *borrowed_var {
                                        if *mutable {
                                            // &mut requires exclusive access: conflicts with ANY existing borrow
                                            self.errors.push(LocError::BorrowConflict);
                                        } else {
                                            // & conflicts only with an active &mut
                                            if matches!(entry.kind, BorrowKind::Mutable) {
                                                self.errors.push(LocError::BorrowConflict);
                                            }
                                        }
                                    }
                                }
                            }
                            if let Some(current) = self.borrow_stack.last_mut() {
                                current.insert(
                                    v.name.clone(),
                                    BorrowEntry {
                                        borrowed_var: borrowed_var.clone(),
                                        kind: if *mutable {
                                            BorrowKind::Mutable
                                        } else {
                                            BorrowKind::Shared
                                        },
                                    },
                                );
                            }
                            // Mark the borrowed variable as borrowed in env
                            if let Some(scope) = self.env.last_mut() {
                                if let Some((ty, _)) = scope.get(borrowed_var) {
                                    let ty = ty.clone();
                                    if *mutable {
                                        scope.insert(borrowed_var.clone(), (ty, Ownership::MutBorrowed));
                                    } else {
                                        match scope.get(borrowed_var) {
                                            Some((_, Ownership::Borrowed(n))) => {
                                                scope.insert(borrowed_var.clone(), (ty, Ownership::Borrowed(n + 1)));
                                            }
                                            _ => {
                                                scope.insert(borrowed_var.clone(), (ty, Ownership::Borrowed(1)));
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                }
                // NLL: Register closure captures in borrow_stack.
                // When a closure captures variables by ref/mut, those variables
                // are borrowed for the lifetime of the closure variable.
                if let Expr::Closure { params, captured_vars, capture_mode, body, .. } = val {
                    // Explicit captures carry their own mode; implicit ones
                    // are derived from the body by scope-aware free-var
                    // analysis (same analysis as the LIR emitter) and a
                    // mutation scan: assigned or `&mut`-borrowed variables
                    // capture mutably, the rest shared; a `move` closure
                    // captures everything by move.
                    let captures = self.closure_capture_modes(params, captured_vars, capture_mode, body);
                    if let Some(current) = self.borrow_stack.last_mut() {
                        for (var_name, mode) in &captures {
                            current.insert(
                                v.name.clone(),
                                BorrowEntry {
                                    borrowed_var: var_name.clone(),
                                    kind: match mode {
                                        CaptureMode::Move => BorrowKind::Mutable,
                                        CaptureMode::Shared => BorrowKind::Shared,
                                        CaptureMode::Mutable => BorrowKind::Mutable,
                                    },
                                },
                            );
                        }
                        // Mark captured variables as borrowed in env
                        if let Some(scope) = self.env.last_mut() {
                            for (var_name, mode) in &captures {
                                if let Some((ty, _)) = scope.get(var_name) {
                                    let ty = ty.clone();
                                    match mode {
                                        CaptureMode::Mutable => {
                                            scope.insert(var_name.clone(), (ty, Ownership::MutBorrowed));
                                        }
                                        CaptureMode::Shared => {
                                            match scope.get(var_name) {
                                                Some((_, Ownership::Borrowed(n))) => {
                                                    scope.insert(var_name.clone(), (ty, Ownership::Borrowed(n + 1)));
                                                }
                                                _ => {
                                                    scope.insert(var_name.clone(), (ty, Ownership::Borrowed(1)));
                                                }
                                            }
                                        }
                                        CaptureMode::Move => {
                                            // Move capture: mark as moved
                                            scope.insert(var_name.clone(), (ty, Ownership::Moved));
                                        }
                                    }
                                }
                            }
                        }
                    }
                    // Register closure variable for escape checking:
                    // if a closure captures variables by reference and the
                    // closure variable escapes its scope, it's a dangling
                    // reference error.
                    let borrowed: Vec<String> = captures
                        .iter()
                        .filter(|(_, mode)| *mode != CaptureMode::Move)
                        .map(|(name, _)| name.clone())
                        .collect();
                    if !borrowed.is_empty() {
                        self.closure_vars.insert(v.name.clone(), borrowed);
                    }
                    self.closure_captures.insert(v.name.clone(), captures);
                }
            }
        } else if let Some(ref ty) = v.ty {
            if let Some(scope) = self.env.last_mut() {
                scope.insert(v.name.clone(), (ty.clone(), Ownership::Owned));
            }
        }
        Ok(())
    }

    fn check_block(&mut self, block: &Block) -> LocResult<()> {
        self.env.push(std::collections::HashMap::new());
        self.borrow_stack.push(std::collections::HashMap::new());

        // Pre-compute last-use indices for NLL within this block.
        let mut last_use: std::collections::HashMap<String, usize> = std::collections::HashMap::new();
        let mut idx = 0usize;
        for stmt in &block.statements {
            self.collect_stmt_uses(stmt, &mut last_use, idx);
            idx += 1;
        }
        self.last_use_stack.push(last_use);
        self.stmt_idx = 0;

        for stmt in &block.statements {
            self.check_statement(stmt)?;
            self.release_expired_borrows();
            self.stmt_idx += 1;
        }

        self.env.pop();
        self.borrow_stack.pop();
        self.last_use_stack.pop();
        Ok(())
    }

    fn check_statement(&mut self, stmt: &Statement) -> LocResult<()> {
        match stmt {
            Statement::VarDecl(v) => self.check_var(v),
            Statement::ConstDecl(c) => self.check_const(c),
            Statement::IfStmt(i) => {
                let _ = self.infer_expr(&i.cond);
                self.check_block(&i.then_block)?;
                if let Some(eb) = &i.else_block {
                    self.check_block(eb)?;
                }
                Ok(())
            }
            Statement::WhileStmt(w) => {
                let _ = self.infer_expr(&w.cond);
                self.check_block(&w.body)
            }
            Statement::ForStmt(f) => {
                let _ = self.infer_expr(&f.iterable);
                self.env.push(std::collections::HashMap::new());
                self.borrow_stack.push(std::collections::HashMap::new());
                self.last_use_stack.push(std::collections::HashMap::new());
                self.stmt_idx = 0;
                if let Some(scope) = self.env.last_mut() {
                    scope.insert(f.pattern.clone(), (Type::Int32, Ownership::Owned));
                }
                self.check_block(&f.body)?;
                self.env.pop();
                self.borrow_stack.pop();
                self.last_use_stack.pop();
                Ok(())
            }
            Statement::MatchStmt(m) => {
                let scrutinee_ty = self.infer_expr(&m.expr);
                for arm in &m.arms {
                    // Reject unsupported pattern kinds explicitly (no silent wrong paths)
                    let mut pattern_supported = true;
                    match &arm.pattern {
                        Pattern::Tuple(items) => {
                            // Tuple patterns are supported: validate that the
                            // scrutinee is a tuple of the same arity. A
                            // `Type::Unknown` scrutinee (unresolved call in a
                            // partial compilation) is accepted leniently.
                            if let Type::Tuple(elem_types) = &scrutinee_ty {
                                if elem_types.len() != items.len() {
                                    self.errors.push(LocError::UnsupportedPattern {
                                        kind: format!("tuple arity {}", items.len()),
                                    });
                                    pattern_supported = false;
                                }
                            }
                        }
                        Pattern::Struct { name, .. } => {
                            // Struct patterns are supported: validate that the
                            // scrutinee is of the declared struct type and the
                            // struct exists. A `Type::Unknown` scrutinee
                            // (unresolved call in a partial compilation) is
                            // accepted leniently.
                            if let Type::Path(s) = &scrutinee_ty {
                                if s != name || !self.structs.contains_key(name) {
                                    self.errors.push(LocError::UnsupportedPattern {
                                        kind: format!("struct {}", name),
                                    });
                                    pattern_supported = false;
                                }
                            }
                        }
                        Pattern::Enum { name, variant, .. } => {
                            // Enum patterns are supported: validate that the
                            // scrutinee is of the declared enum type and the
                            // variant exists. A `Type::Unknown` scrutinee is
                            // accepted leniently.
                            if let Type::Path(s) = &scrutinee_ty {
                                if s != name || !self.enums.contains_key(name) {
                                    self.errors.push(LocError::UnsupportedPattern {
                                        kind: format!("enum {}::{}", name, variant),
                                    });
                                    pattern_supported = false;
                                } else if let Some(variants) = self.enums.get(name) {
                                    if !variants.iter().any(|(vname, _)| vname == variant) {
                                        self.errors.push(LocError::UnsupportedPattern {
                                            kind: format!("enum {}::{}", name, variant),
                                        });
                                        pattern_supported = false;
                                    }
                                }
                            }
                        }
                        Pattern::Or(left, right)
                            if pattern_has_bindings(left) || pattern_has_bindings(right) =>
                        {
                            // Bindings inside or-patterns would need
                            // same-names-on-both-sides checks and per-branch
                            // binding assignment; LIR cannot lower them
                            // correctly, so reject instead of matching false.
                            self.errors.push(LocError::UnsupportedPattern {
                                kind: "or-pattern with bindings".into(),
                            });
                            pattern_supported = false;
                        }
                        _ => {}
                    }
                    if pattern_supported {
                        // Bindings introduced by patterns are scoped to the arm.
                        let mut scope = std::collections::HashMap::new();
                        insert_pattern_bindings(
                            &arm.pattern,
                            &scrutinee_ty,
                            &self.structs,
                            &self.enums,
                            &mut scope,
                        );
                        self.env.push(scope);
                        self.borrow_stack.push(std::collections::HashMap::new());
                        self.last_use_stack.push(std::collections::HashMap::new());
                        self.check_block(&arm.body)?;
                        self.borrow_stack.pop();
                        self.last_use_stack.pop();
                        self.env.pop();
                    } else {
                        // Still check the body for errors, but without bindings
                        self.env.push(std::collections::HashMap::new());
                        self.borrow_stack.push(std::collections::HashMap::new());
                        self.last_use_stack.push(std::collections::HashMap::new());
                        self.check_block(&arm.body)?;
                        self.borrow_stack.pop();
                        self.last_use_stack.pop();
                        self.env.pop();
                    }
                }
                Ok(())
            }
            Statement::ReturnStmt(r) => {
                if let Some(v) = &r.value {
                    // MEM-015: returning a borrow of a local stack value is dangling.
                    // Case 1: direct return &x or return &mut x
                    if let Expr::Borrow { operand, .. } = v {
                        if let Expr::Ident(name, _) = operand.as_ref() {
                            if !self.current_params.contains(name) {
                                self.errors.push(LocError::ReturnLocalRef);
                            }
                        }
                    }
                    // Case 2: return r where r holds a borrow type (Ref or MutRef)
                    if let Expr::Ident(name, _) = v {
                        if !self.current_params.contains(name) {
                            for scope in self.env.iter().rev() {
                                if let Some((ty, _)) = scope.get(name.as_str()) {
                                    match ty {
                                        Type::Ref(_) | Type::MutRef(_) => {
                                            self.errors.push(LocError::ReturnLocalRef);
                                            break;
                                        }
                                        _ => {}
                                    }
                                    break;
                                }
                            }
                        }
                    }
                    // Case 3: returning a closure. Every capture that outlives
                    // the return must be 'static (owned data, not a reference
                    // to a local); borrowing captures are rejected too.
                    if let Expr::Closure { params, captured_vars, capture_mode, body, .. } = v {
                        let captures = self.closure_capture_modes(params, captured_vars, capture_mode, body);
                        self.check_escaping_captures(&captures);
                    }
                    // Case 4: return closure variable that captures local borrows
                    // (e.g., `var r = |x| x + y; return r;` where y is local)
                    if let Expr::Ident(name, _) = v {
                        if let Some(captures) = self.closure_captures.get(name).cloned() {
                            self.check_escaping_captures(&captures);
                        }
                    }
                    let vt = self.infer_expr(v);
                    let expected = self.current_return_type.clone().unwrap_or(Type::Unit);
                    // A generic return type is resolved at instantiation time.
                    let ok = vt == expected
                        || expected == Type::Unit
                        || matches!(expected, Type::Generic(_))
                        || matches!(vt, Type::Generic(_))
                        || matches!(vt, Type::Unknown);
                    if !ok {
                        self.errors.push(LocError::ReturnTypeMismatch);
                    }
                }
                Ok(())
            }
            Statement::BreakStmt(_) | Statement::ContinueStmt(_) => Ok(()),
            Statement::AsmStmt(_, _) => Ok(()),
            Statement::QuantumBlock(b) => {
                if !self.current_effects.contains(&Effect::Quantum) {
                    self.errors.push(LocError::UndeclaredEffect);
                }
                self.require_capability("quantum");
                self.check_block(b)
            }
            Statement::ExprStmt(e, _) => {
                let _ = self.check_expr(e);
                Ok(())
            }
        }
    }

    /// Check all statements in a block for type errors without returning a
    /// value. Used for blocks where intermediate statements may contain type
    /// errors that would otherwise be silently ignored (only the last
    /// statement's type was previously checked).
    fn check_stmt_for_errors(&mut self, stmt: &Statement) {
        match stmt {
            Statement::VarDecl(v) => {
                if let Some(val) = &v.value {
                    let _ = self.infer_expr(val);
                }
            }
            Statement::ConstDecl(c) => {
                let _ = self.infer_expr(&c.value);
            }
            Statement::IfStmt(i) => {
                let _ = self.infer_expr(&i.cond);
                let _ = self.check_block(&i.then_block);
                if let Some(eb) = &i.else_block {
                    let _ = self.check_block(eb);
                }
            }
            Statement::WhileStmt(w) => {
                let _ = self.infer_expr(&w.cond);
                let _ = self.check_block(&w.body);
            }
            Statement::ForStmt(f) => {
                let _ = self.infer_expr(&f.iterable);
                let _ = self.check_block(&f.body);
            }
            Statement::MatchStmt(m) => {
                let _ = self.infer_expr(&m.expr);
                for arm in &m.arms {
                    let _ = self.check_block(&arm.body);
                }
            }
            Statement::ReturnStmt(r) => {
                if let Some(v) = &r.value {
                    let _ = self.infer_expr(v);
                }
            }
            Statement::BreakStmt(_) | Statement::ContinueStmt(_) => {}
            Statement::AsmStmt(_, _) => {}
            Statement::QuantumBlock(b) => {
                let _ = self.check_block(b);
            }
            Statement::ExprStmt(e, _) => {
                let _ = self.infer_expr(e);
            }
        }
    }

    /// Free variables of a closure body: names used in the body that are
    /// not parameters or locally bound and that resolve to a binding in an
    /// enclosing scope. These are the values the closure captures implicitly.
    /// Scope-aware: a shadowing declaration inside a nested block hides an
    /// outer name only after the declaration point (same analysis as LIR).
    /// Sorted for determinism (matches the LIR capture order).
    fn closure_free_vars(&self, params: &[Param], body: &Block) -> Vec<String> {
        let param_names: Vec<String> = params.iter().map(|p| p.name.clone()).collect();
        let mut free: Vec<String> = Vec::new();
        crate::lir::collect_free_vars_block(body, &param_names, &mut free);
        let mut seen = std::collections::HashSet::new();
        let mut captured: Vec<String> = Vec::new();
        for name in free {
            if !seen.insert(name.clone()) {
                continue;
            }
            if self.env.iter().rev().any(|s| s.contains_key(&name)) {
                captured.push(name);
            }
        }
        captured.sort();
        captured
    }

    /// Capture modes for a closure: explicit entries keep their mode; implicit
    /// captures are Move in a move closure, Mutable when the body mutates
    /// them, Shared otherwise.
    fn closure_capture_modes(
        &self,
        params: &[Param],
        captured_vars: &[(String, CaptureMode)],
        capture_mode: &CaptureMode,
        body: &Block,
    ) -> Vec<(String, CaptureMode)> {
        let mut captures = captured_vars.to_vec();
        for name in self.closure_free_vars(params, body) {
            if captures.iter().any(|(n, _)| *n == name) {
                continue;
            }
            let mode = if *capture_mode == CaptureMode::Move {
                CaptureMode::Move
            } else if closure_mutates_var(body, &name) {
                CaptureMode::Mutable
            } else {
                CaptureMode::Shared
            };
            captures.push((name, mode));
        }
        captures
    }

    /// Return type of a closure body, inferred in a scope containing its
    /// parameters. Used for first-class closures.
    fn infer_closure_return(&mut self, params: &[Param], body: &Block) -> Type {
        self.env.push(std::collections::HashMap::new());
        if let Some(scope) = self.env.last_mut() {
            for param in params {
                scope.insert(param.name.clone(), (param.ty.clone(), Ownership::Owned));
            }
        }
        let mut result = Type::Unit;
        for stmt in &body.statements {
            match stmt {
                Statement::VarDecl(v) => {
                    let ty = match &v.ty {
                        Some(ty) => ty.clone(),
                        None => v
                            .value
                            .as_ref()
                            .map(|value| self.infer_expr(value))
                            .unwrap_or(Type::Int32),
                    };
                    if let Some(scope) = self.env.last_mut() {
                        scope.insert(v.name.clone(), (ty, Ownership::Owned));
                    }
                }
                Statement::ReturnStmt(r) => {
                    if let Some(value) = &r.value {
                        result = self.infer_expr(value);
                    } else {
                        result = Type::Unit;
                    }
                    break;
                }
                Statement::ExprStmt(expr, _) => {
                    result = self.infer_expr(expr);
                }
                Statement::IfStmt(i) => {
                    let _ = self.infer_expr(&i.cond);
                }
                _ => {}
            }
        }
        self.env.pop();
        result
    }

    /// True when the function's parameter `index` is only ever used as the
    /// callee of a direct call inside the body (so a borrowed closure passed
    /// there cannot outlive the call).
    fn param_is_call_only(&mut self, fn_name: &str, index: usize) -> bool {
        let key = (fn_name.to_string(), index);
        if let Some(value) = self.call_only_cache.get(&key) {
            return *value;
        }
        if !self.call_only_visiting.insert(key.clone()) {
            return false; // recursive use: not provably call-only
        }
        let result = self
            .function_bodies
            .get(fn_name)
            .cloned()
            .and_then(|decl| {
                decl.params
                    .get(index)
                    .map(|param| (decl.body, param.name.clone()))
            })
            .map(|(body, name)| !self.block_escapes_param(&body, &name))
            .unwrap_or(false);
        self.call_only_visiting.remove(&key);
        self.call_only_cache.insert(key, result);
        result
    }

    fn block_escapes_param(&self, block: &Block, param: &str) -> bool {
        block
            .statements
            .iter()
            .any(|stmt| self.stmt_escapes_param(stmt, param))
    }

    fn stmt_escapes_param(&self, stmt: &Statement, param: &str) -> bool {
        match stmt {
            Statement::VarDecl(v) => v
                .value
                .as_ref()
                .map_or(false, |e| self.expr_escapes_param(e, param)),
            Statement::ConstDecl(c) => self.expr_escapes_param(&c.value, param),
            Statement::ExprStmt(e, _) => self.expr_escapes_param(e, param),
            Statement::ReturnStmt(r) => r
                .value
                .as_ref()
                .map_or(false, |e| self.expr_escapes_param(e, param)),
            Statement::IfStmt(i) => {
                self.expr_escapes_param(&i.cond, param)
                    || self.block_escapes_param(&i.then_block, param)
                    || i.else_block
                        .as_ref()
                        .map_or(false, |b| self.block_escapes_param(b, param))
            }
            Statement::WhileStmt(w) => {
                self.expr_escapes_param(&w.cond, param)
                    || self.block_escapes_param(&w.body, param)
            }
            Statement::ForStmt(f) => {
                self.expr_escapes_param(&f.iterable, param)
                    || self.block_escapes_param(&f.body, param)
            }
            Statement::MatchStmt(m) => {
                self.expr_escapes_param(&m.expr, param)
                    || m.arms
                        .iter()
                        .any(|arm| self.block_escapes_param(&arm.body, param))
            }
            Statement::QuantumBlock(b) => self.block_escapes_param(b, param),
            Statement::BreakStmt(_) | Statement::ContinueStmt(_) | Statement::AsmStmt(_, _) => {
                false
            }
        }
    }

    /// Any use of the parameter other than as a directly-called callee is an
    /// escape (returned, stored, passed as an argument, captured, ...).
    fn expr_escapes_param(&self, expr: &Expr, param: &str) -> bool {
        match expr {
            Expr::Ident(name, _) => name == param,
            Expr::Literal(_, _) => false,
            Expr::BinaryOp { left, right, .. } => {
                self.expr_escapes_param(left, param) || self.expr_escapes_param(right, param)
            }
            Expr::UnaryOp { operand, .. } => self.expr_escapes_param(operand, param),
            Expr::Borrow { operand, .. } => self.expr_escapes_param(operand, param),
            Expr::Assign { target, value, .. } => {
                self.expr_escapes_param(target, param) || self.expr_escapes_param(value, param)
            }
            Expr::Call { callee, args, .. } => {
                let callee_is_param =
                    matches!(callee.as_ref(), Expr::Ident(name, _) if name == param);
                (!callee_is_param && self.expr_escapes_param(callee, param))
                    || args.iter().any(|arg| self.expr_escapes_param(arg, param))
            }
            Expr::MethodCall { object, args, .. } => {
                self.expr_escapes_param(object, param)
                    || args.iter().any(|a| self.expr_escapes_param(a, param))
            }
            Expr::FieldAccess { object, .. } => self.expr_escapes_param(object, param),
            Expr::Index { object, index, .. } => {
                self.expr_escapes_param(object, param) || self.expr_escapes_param(index, param)
            }
            Expr::StructLit { fields, .. } => fields
                .iter()
                .any(|(_, value)| self.expr_escapes_param(value, param)),
            Expr::EnumLit { args, .. } => args
                .iter()
                .any(|element| self.expr_escapes_param(element, param)),
            Expr::ArrayLit { elements, .. }
            | Expr::VecLit { elements, .. }
            | Expr::TupleLit { elements, .. } => elements
                .iter()
                .any(|element| self.expr_escapes_param(element, param)),
            Expr::IfExpr { cond, then, else_, .. } => {
                self.expr_escapes_param(cond, param)
                    || self.expr_escapes_param(then, param)
                    || self.expr_escapes_param(else_, param)
            }
            Expr::Block(block) => self.block_escapes_param(block, param),
            Expr::Cast { expr, .. } => self.expr_escapes_param(expr, param),
            // Capturing the parameter in another closure is an escape.
            Expr::Closure { body, .. } => self.block_escapes_param(body, param),
            Expr::AwaitExpr { operand, .. } => self.expr_escapes_param(operand, param),
            Expr::SpawnExpr { closure, .. } => self.expr_escapes_param(closure, param),
            Expr::Try { operand, .. } => self.expr_escapes_param(operand, param),
        }
    }

    /// Captures stored in a closure that escapes its scope: borrowing a local
    /// is always invalid, and a moved value must be `'static`.
    fn check_escaping_captures(&mut self, captures: &[(String, CaptureMode)]) {
        for (var_name, mode) in captures {
            if self.current_params.iter().any(|p| p == var_name) {
                continue;
            }
            let Some((ty, _, is_global)) = self.lookup_binding(var_name) else {
                continue;
            };
            if is_global {
                continue;
            }
            let escapes = match mode {
                CaptureMode::Move => !is_static_type(&ty, &self.structs),
                CaptureMode::Shared | CaptureMode::Mutable => true,
            };
            if escapes {
                self.errors
                    .push(LocError::EscapingClosure { binding: var_name.clone() });
            }
        }
    }

    /// Find a binding in the scoped environment. The third value is true when
    /// the binding comes from the global scope (constants and top-level vars),
    /// which outlive any spawned thread.
    fn lookup_binding(&self, name: &str) -> Option<(Type, Ownership, bool)> {
        for (index, scope) in self.env.iter().enumerate().rev() {
            if let Some((ty, own)) = scope.get(name) {
                return Some((ty.clone(), own.clone(), index == 0));
            }
        }
        None
    }

    /// EFF-031/EFF-032: check the values a spawn closure captures.
    fn check_spawn_captures(
        &mut self,
        params: &[Param],
        captured_vars: &[(String, CaptureMode)],
        capture_mode: &CaptureMode,
        body: &Block,
    ) {
        let mut captures: Vec<(String, CaptureMode)> = captured_vars.to_vec();
        for name in self.closure_free_vars(params, body) {
            if captures.iter().any(|(n, _)| *n == name) {
                continue;
            }
            let mode = if *capture_mode == CaptureMode::Move {
                CaptureMode::Move
            } else if closure_mutates_var(body, &name) {
                CaptureMode::Mutable
            } else {
                CaptureMode::Shared
            };
            captures.push((name, mode));
        }

        for (name, mode) in captures {
            let Some((ty, _, is_global)) = self.lookup_binding(&name) else {
                continue;
            };
            if is_global {
                // Globals outlive the thread; moving a non-Send global is
                // still rejected.
                if mode == CaptureMode::Move && !is_send_type(&ty, &self.structs) {
                    self.errors.push(LocError::NonSendSpawn { binding: name });
                }
                continue;
            }
            match mode {
                CaptureMode::Move => {
                    if !is_static_type(&ty, &self.structs) {
                        self.errors.push(LocError::NonStaticSpawn { binding: name.clone() });
                    } else if !is_send_type(&ty, &self.structs) {
                        self.errors.push(LocError::NonSendSpawn { binding: name });
                    }
                }
                CaptureMode::Shared | CaptureMode::Mutable => {
                    // The closure would hold a reference into the current
                    // stack frame, which may end before the thread does.
                    self.errors.push(LocError::NonStaticSpawn { binding: name });
                }
            }
        }
    }

    /// Find the ultimate source variable of a borrow chain.
    /// E.g. if `r1` borrows `x` and `r2` reborrows `r1`, then root of `r2` is `x`.
    /// Returns `name` itself if it is not an active borrow.
    /// Used so that NLL release keeps the root variable borrowed while any
    /// transitive reborrow of it is still live.
    fn find_root_borrowed(&self, name: &str) -> String {
        let mut current = name.to_string();
        let mut seen = std::collections::HashSet::new();
        while seen.insert(current.clone()) {
            let found = self
                .borrow_stack
                .iter()
                .rev()
                .find_map(|scope| scope.get(&current).map(|e| e.borrowed_var.clone()));
            match found {
                Some(bv) if bv != current => current = bv,
                _ => break,
            }
        }
        current
    }

    /// Release borrows in the current scope whose variable's last use has passed.
    /// This is the core NLL rule: a borrow dies at its last use, not at scope end.
    fn release_expired_borrows(&mut self) {
        let current_idx = self.stmt_idx;
        let last_use = match self.last_use_stack.last() {
            Some(l) => l,
            None => return,
        };
        if let Some(current) = self.borrow_stack.last_mut() {
            let to_release: Vec<String> = current
                .iter()
                .filter(|(name, _)| {
                    last_use.get(name.as_str()).map_or(false, |&lu| current_idx >= lu)
                })
                .map(|(name, _)| name.clone())
                .collect();
            for borrow_var_name in to_release {
                // Find the borrowed variable that this borrow refers to, before removing.
                let borrowed_var = current.get(&borrow_var_name).map(|e| e.borrowed_var.clone());
                current.remove(&borrow_var_name);

                // Faza 1: NLL multi-capture release. borrow_stack keeps a
                // single entry per closure (keyed by the closure variable
                // name), but a closure may capture several variables. When
                // the closure variable's last use has passed, restore
                // ownership for every captured variable of that closure
                // whose last use has also passed (not just the one stored
                // in borrow_stack).
                if let Some(captured_vars) = self.closure_vars.get(&borrow_var_name) {
                    let captured_vars = captured_vars.clone();
                    for captured_var in captured_vars {
                        // The borrow lives as long as the closure does: once
                        // the closure's last use has passed, all its captures
                        // are dead unless another borrow still references them.
                        let still_borrowed =
                            current.values().any(|e| e.borrowed_var == captured_var);
                        if still_borrowed {
                            continue;
                        }
                        if let Some(scope) = self.env.last_mut() {
                            if let Some((ty, current_own)) = scope.get(&captured_var) {
                                let ty = ty.clone();
                                let restored = match current_own {
                                    Ownership::Reborrowed(prev) => prev.as_ref().clone(),
                                    _ => Ownership::Owned,
                                };
                                scope.insert(captured_var, (ty, restored));
                            }
                        }
                    }
                }

                // Count remaining active borrows on the borrowed variable.
                let remaining_borrows: Vec<&BorrowEntry> = current
                    .values()
                    .filter(|e| {
                        if let Some(ref bv) = borrowed_var {
                            e.borrowed_var == *bv
                        } else {
                            false
                        }
                    })
                    .collect();
                if let Some(borrowed_var) = borrowed_var {
                    if let Some(scope) = self.env.last_mut() {
                        if let Some((ty, current_own)) = scope.get(&borrowed_var) {
                            let ty = ty.clone();
                            if remaining_borrows.is_empty() {
                                // No more borrows on this variable.
                                // If it was reborrowed (frozen), restore to previous state.
                                let restored = match current_own {
                                    Ownership::Reborrowed(prev) => prev.as_ref().clone(),
                                    _ => Ownership::Owned,
                                };
                                scope.insert(borrowed_var, (ty, restored));
                            } else if remaining_borrows.iter().all(|e| matches!(e.kind, BorrowKind::Shared)) {
                                // Only shared borrows remain - count them
                                let count = remaining_borrows.len();
                                scope.insert(borrowed_var, (ty, Ownership::Borrowed(count)));
                            }
                            // If any MutBorrowed remains, stay as MutBorrowed (already set)
                        }
                    }
                }
            }
        }
    }

    /// Walk a statement and record the statement index of every variable use.
    fn collect_stmt_uses(
        &self,
        stmt: &Statement,
        uses: &mut std::collections::HashMap<String, usize>,
        idx: usize,
    ) {
        match stmt {
            Statement::VarDecl(v) => {
                if let Some(val) = &v.value {
                    self.collect_var_uses(val, uses, idx);
                }
            }
            Statement::ConstDecl(c) => {
                self.collect_var_uses(&c.value, uses, idx);
            }
            Statement::IfStmt(i) => {
                self.collect_var_uses(&i.cond, uses, idx);
                for s in &i.then_block.statements {
                    self.collect_stmt_uses(s, uses, idx);
                }
                if let Some(eb) = &i.else_block {
                    for s in &eb.statements {
                        self.collect_stmt_uses(s, uses, idx);
                    }
                }
            }
            Statement::WhileStmt(w) => {
                self.collect_var_uses(&w.cond, uses, idx);
                for s in &w.body.statements {
                    self.collect_stmt_uses(s, uses, idx);
                }
            }
            Statement::ForStmt(f) => {
                self.collect_var_uses(&f.iterable, uses, idx);
                for s in &f.body.statements {
                    self.collect_stmt_uses(s, uses, idx);
                }
            }
            Statement::MatchStmt(m) => {
                self.collect_var_uses(&m.expr, uses, idx);
                for arm in &m.arms {
                    for s in &arm.body.statements {
                        self.collect_stmt_uses(s, uses, idx);
                    }
                }
            }
            Statement::ReturnStmt(r) => {
                if let Some(v) = &r.value {
                    self.collect_var_uses(v, uses, idx);
                }
            }
            Statement::ExprStmt(e, _) => {
                self.collect_var_uses(e, uses, idx);
            }
            _ => {}
        }
    }

    /// Walk an expression and record the statement index of every variable use.
    fn collect_var_uses(
        &self,
        e: &Expr,
        uses: &mut std::collections::HashMap<String, usize>,
        idx: usize,
    ) {
        match e {
            Expr::Ident(name, _) => {
                let entry = uses.entry(name.clone()).or_insert(idx);
                *entry = (*entry).max(idx);
            }
            Expr::BinaryOp { left, right, .. } => {
                self.collect_var_uses(left, uses, idx);
                self.collect_var_uses(right, uses, idx);
            }
            Expr::UnaryOp { operand, .. } => {
                self.collect_var_uses(operand, uses, idx);
            }
            Expr::Borrow { operand, .. } => {
                self.collect_var_uses(operand, uses, idx);
            }
            Expr::Assign { target, value, .. } => {
                self.collect_var_uses(target, uses, idx);
                self.collect_var_uses(value, uses, idx);
            }
            Expr::Call { callee, args, .. } => {
                self.collect_var_uses(callee, uses, idx);
                for arg in args {
                    self.collect_var_uses(arg, uses, idx);
                }
            }
            Expr::MethodCall { object, args, .. } => {
                self.collect_var_uses(object, uses, idx);
                for arg in args {
                    self.collect_var_uses(arg, uses, idx);
                }
            }
            Expr::FieldAccess { object, .. } => {
                self.collect_var_uses(object, uses, idx);
            }
            Expr::Index { object, index, .. } => {
                self.collect_var_uses(object, uses, idx);
                self.collect_var_uses(index, uses, idx);
            }
            Expr::ArrayLit { elements, .. } => {
                for elem in elements {
                    self.collect_var_uses(elem, uses, idx);
                }
            }
            Expr::VecLit { elements, .. } => {
                for elem in elements {
                    self.collect_var_uses(elem, uses, idx);
                }
            }
            Expr::StructLit { fields, .. } => {
                for (_, val) in fields {
                    self.collect_var_uses(val, uses, idx);
                }
            }
            Expr::IfExpr { then, else_, .. } => {
                self.collect_var_uses(then, uses, idx);
                self.collect_var_uses(else_, uses, idx);
            }
            Expr::Block(b) => {
                for s in &b.statements {
                    self.collect_stmt_uses(s, uses, idx);
                }
            }
            Expr::Cast { expr, .. } => {
                self.collect_var_uses(expr, uses, idx);
            }
            _ => {}
        }
    }

    fn check_expr(&mut self, e: &Expr) -> LocResult<Type> {
        let ty = self.infer_expr(e);
        Ok(ty)
    }

    /// Check that all effects used in `expr` are declared in the current
    /// effect context. Used for `spawn` closure verification.
    fn check_effects_in_expr(&mut self, expr: &Expr) -> LocResult<()> {
        match expr {
            Expr::Call { callee, args, .. } => {
                if let Expr::Ident(name, _) = callee.as_ref() {
                    if let Some((_params, _ret, effects)) = self.functions.get(name) {
                        let effects: Vec<_> = effects.clone();
                        for eff in &effects {
                            if !self.current_effects.contains(eff) {
                                self.errors.push(LocError::UndeclaredEffect);
                            }
                            if let Some(cap) = capability_for_effect(eff) {
                                self.require_capability(cap);
                            }
                        }
                    }
                }
                for arg in args {
                    self.check_effects_in_expr(arg)?;
                }
                Ok(())
            }
            Expr::Block(b) => self.check_effects_in_block(b),
            Expr::IfExpr { cond, then, else_, .. } => {
                self.check_effects_in_expr(cond)?;
                self.check_effects_in_expr(then)?;
                self.check_effects_in_expr(else_)?;
                Ok(())
            }
            _ => Ok(())
        }
    }

    fn check_effects_in_block(&mut self, block: &Block) -> LocResult<()> {
        for stmt in &block.statements {
            self.check_effects_in_statement(stmt)?;
        }
        Ok(())
    }

    fn check_effects_in_statement(&mut self, stmt: &Statement) -> LocResult<()> {
        match stmt {
            Statement::ExprStmt(e, _) => self.check_effects_in_expr(e),
            Statement::VarDecl(v) => {
                if let Some(val) = &v.value {
                    self.check_effects_in_expr(val)?;
                }
                Ok(())
            }
            Statement::ReturnStmt(r) => {
                if let Some(v) = &r.value {
                    self.check_effects_in_expr(v)?;
                }
                Ok(())
            }
            Statement::IfStmt(i) => {
                self.check_effects_in_expr(&i.cond)?;
                self.check_effects_in_block(&i.then_block)?;
                if let Some(eb) = &i.else_block {
                    self.check_effects_in_block(eb)?;
                }
                Ok(())
            }
            Statement::WhileStmt(w) => {
                self.check_effects_in_expr(&w.cond)?;
                self.check_effects_in_block(&w.body)?;
                Ok(())
            }
            _ => Ok(()),
        }
    }

    fn infer_expr(&mut self, e: &Expr) -> Type {
        match e {
            Expr::Literal(Literal::Int(_), _) => Type::Int32,
            Expr::Literal(Literal::Float(_), _) => Type::F64,
            Expr::Literal(Literal::Bool(_), _) => Type::Bool,
            Expr::Literal(Literal::Char(_), _) => Type::Char,
            Expr::Literal(Literal::Byte(_), _) => Type::Byte,
            Expr::Literal(Literal::String(_), _) => Type::String,
            Expr::Literal(Literal::Null, _) => Type::Option(Box::new(Type::Int32)),
            Expr::Literal(Literal::Unit, _) => Type::Unit,
            Expr::Ident(name, _) => {
                for scope in self.env.iter().rev() {
                    if let Some((ty, ownership)) = scope.get(name) {
                        // Ownership: report use of moved variables
                        if *ownership == Ownership::Moved {
                            self.errors.push(LocError::UseAfterMove { binding: name.clone() });
                        }
                        // Ownership: cannot use a mutably borrowed variable directly
                        if *ownership == Ownership::MutBorrowed {
                            self.errors.push(LocError::BorrowConflict);
                        }
                        // Ownership: cannot use a reborrowed (frozen) variable directly
                        if matches!(ownership, Ownership::Reborrowed(_)) {
                            self.errors.push(LocError::ReborrowConflict { binding: name.clone() });
                        }
                        return ty.clone();
                    }
                }
                // Check if it's a function name
                if let Some((params, ret, effects)) = self.functions.get(name).cloned() {
                    return Type::Function(params, Box::new(ret), effects);
                }
                // Option constructor without a payload (STD-007).
                if name == "None" {
                    return Type::Option(Box::new(Type::Int32));
                }
                // Unknown identifier - report error
                self.errors.push(LocError::InferenceFailed);
                Type::Int32
            }
            Expr::BinaryOp { op, left, right, .. } => {
                let lt = self.infer_expr(left);
                let rt = self.infer_expr(right);
                match op {
                    BinaryOp::Eq | BinaryOp::Ne | BinaryOp::Lt | BinaryOp::Le | BinaryOp::Gt | BinaryOp::Ge
                    | BinaryOp::And | BinaryOp::Or => Type::Bool,
                    BinaryOp::Add | BinaryOp::Sub | BinaryOp::Mul | BinaryOp::Div | BinaryOp::Rem => {
                        // Vector propagation
                        if matches!(lt, Type::VecF32x4 | Type::VecF32x8 | Type::VecF64x2 | Type::VecI32x4 | Type::VecI32x8 | Type::VecI64x2) {
                            return lt.clone();
                        }
                        if matches!(rt, Type::VecF32x4 | Type::VecF32x8 | Type::VecF64x2 | Type::VecI32x4 | Type::VecI32x8 | Type::VecI64x2) {
                            return rt.clone();
                        }
                        // Float propagation
                        if lt == Type::F64 || rt == Type::F64 || lt == Type::F32 || rt == Type::F32 {
                            Type::F64
                        } else if lt == Type::Int64 || rt == Type::Int64 {
                            // Keep 64-bit arithmetic 64-bit (e.g. timestamps).
                            Type::Int64
                        } else if lt == Type::Uint64 || rt == Type::Uint64 {
                            Type::Uint64
                        } else {
                            Type::Int32
                        }
                    }
                    _ => Type::Int32,
                }
            }
            Expr::UnaryOp { op, operand, .. } => {
                let ot = self.infer_expr(operand);
                match op {
                    UnaryOp::Not => Type::Bool,
                    UnaryOp::Neg => {
                        // TYPE-026: negating an unsigned integer is rejected.
                        if matches!(
                            ot,
                            Type::Uint8
                                | Type::Uint16
                                | Type::Uint32
                                | Type::Uint64
                                | Type::Uint128
                        ) {
                            self.errors.push(LocError::NegateUnsigned);
                        }
                        ot
                    }
                    _ => Type::Int32,
                }
            }
            Expr::Borrow { mutable, operand, .. } => {
                let ot = self.infer_expr(operand);
                // Detect reborrow: operand is a variable holding Ref/MutRef type.
                let is_reborrow = if let Expr::Ident(name, _) = &**operand {
                    self.env.iter().rev().find_map(|scope| scope.get(name))
                        .map(|(ty, _)| matches!(ty, Type::Ref(_) | Type::MutRef(_)))
                        .unwrap_or(false)
                } else {
                    false
                };
                if is_reborrow {
                    // Reborrow: result type derives from the source reference's inner type.
                    if *mutable {
                        // &mut r1 where r1: MutRef(T) → MutRef(T) (= ot)
                        ot
                    } else {
                        // & r1 where r1: MutRef(T) → Ref(T); & r1 where r1: Ref(T) → Ref(T) (= ot)
                        match &ot {
                            Type::MutRef(inner) => Type::Ref(inner.clone()),
                            _ => ot,
                        }
                    }
                } else {
                    if *mutable {
                        Type::MutRef(Box::new(ot))
                    } else {
                        Type::Ref(Box::new(ot))
                    }
                }
            }
            Expr::Assign { target, value, .. } => {
                let _ = self.infer_expr(target);
                let val_ty = self.infer_expr(value);
                // Check if target variable is actively borrowed (can't assign through borrow).
                // Field/element assignment roots at the base variable: p.x = 5
                // writes p, so it conflicts with any borrow of p.
                if let Some(name) = root_ident(target) {
                    let mut conflict = false;
                    for borrow_scope in self.borrow_stack.iter() {
                        for entry in borrow_scope.values() {
                            if entry.borrowed_var == name {
                                conflict = true;
                                break;
                            }
                        }
                    }
                    // borrow_stack keeps a single entry per closure (keyed by
                    // the closure name), so a closure with several captures
                    // only exposes its last one there. The environment records
                    // ownership for every capture, so consult it too.
                    if let Some((_, own)) = self
                        .env
                        .iter()
                        .rev()
                        .find_map(|scope| scope.get(&name))
                    {
                        if matches!(own, Ownership::Borrowed(_) | Ownership::MutBorrowed) {
                            conflict = true;
                        }
                    }
                    if conflict {
                        self.errors.push(LocError::BorrowConflict);
                    }
                    // Ownership: if assigning a non-Copy value, mark target as owned.
                    // Keep the borrow state when the assignment is illegal, so
                    // later statements still see the outstanding borrow.
                    if !conflict {
                        if let Some(scope) = self.env.last_mut() {
                            if let Some((ty, _)) = scope.get(&name) {
                                let ty = ty.clone();
                                scope.insert(name.clone(), (ty, Ownership::Owned));
                            }
                        }
                    }
                }
                val_ty
            }
            Expr::Call { callee, args, type_args, .. } => {
                // JoinHandle.join(): return the spawned result.
                if let Expr::FieldAccess { object, field, .. } = callee.as_ref() {
                    if field == "join" && args.is_empty() {
                        let obj_ty = self.infer_expr(object);
                        if let Type::JoinHandle(inner) = obj_ty {
                            return *inner;
                        }
                        return Type::Int32;
                    }
                }
                // Map::new() and Map methods on variables.
                if let Expr::FieldAccess { object, field, .. } = callee.as_ref() {
                    if field == "new"
                        && matches!(object.as_ref(), Expr::Ident(n, _) if n == "Map")
                    {
                        return Type::Map(Box::new(Type::String), Box::new(Type::String));
                    }
                    if let Expr::Ident(obj_name, _) = object.as_ref() {
                        let object_ty = self
                            .env
                            .iter()
                            .rev()
                            .find_map(|scope| scope.get(obj_name))
                            .map(|(ty, _)| ty.clone());
                        if let Some(Type::Map(_, value_ty)) = object_ty {
                            for arg in args {
                                let _ = self.infer_expr(arg);
                            }
                            return match field.as_str() {
                                "insert" => Type::Unit,
                                "get" => *value_ty,
                                "contains" | "has" => Type::Bool,
                                "len" => Type::Int32,
                                "key_at" => Type::String,
                                "remove" => Type::Bool,
                                _ => Type::Int32,
                            };
                        }
                    }
                }
                let name = match callee.as_ref() {
                    Expr::Ident(n, _) => n.clone(),
                    // A dotted call on a module marker resolves to the merged
                    // top-level function.
                    Expr::FieldAccess { object, field, .. } => match object.as_ref() {
                        Expr::Ident(obj, _)
                            if obj.starts_with("KW_")
                                || !self.env.iter().rev().any(|scope| scope.contains_key(obj)) =>
                        {
                            field.clone()
                        }
                        _ => String::new(),
                    },
                    _ => String::new(),
                };

                // Builtin SIMD intrinsics
                let simd_ty = match name.as_str() {
                    "simd_load_f32x4" | "simd_add_f32x4" | "simd_mul_f32x4" | "simd_sub_f32x4" => Some(Type::VecF32x4),
                    "simd_load_f64x2" | "simd_add_f64x2" | "simd_mul_f64x2" => Some(Type::VecF64x2),
                    "simd_load_i32x4" | "simd_add_i32x4" | "simd_mul_i32x4" => Some(Type::VecI32x4),
                    "simd_store_f32x4" | "simd_store_i32x4" => Some(Type::Unit),
                    "simd_broadcast_f32" => Some(Type::VecF32x4),
                    "f32x4" | "f32x8" => Some(Type::VecF32x4),
                    "f64x2" => Some(Type::VecF64x2),
                    "i32x4" | "i32x8" => Some(Type::VecI32x4),
                    "i64x2" => Some(Type::VecI64x2),
                    _ => None,
                };
                if let Some(ty) = simd_ty {
                    for arg in args {
                        let _ = self.infer_expr(arg);
                    }
                    return ty;
                }
                // Check function signature
                if let Some((params, ret, effects)) = self.functions.get(&name).cloned() {
                    // Effect checking: verify caller declares required effects
                    for eff in &effects {
                        if !self.current_effects.contains(eff) {
                            self.errors.push(LocError::UndeclaredEffect);
                        }
                        // EFF-040 / SEC-001: program must hold capability.
                        if let Some(cap) = capability_for_effect(eff) {
                            self.require_capability(cap);
                        }
                    }
                    let arg_types: Vec<Type> = args.iter().map(|a| self.infer_expr(a)).collect();
                    if args.len() != params.len() {
                        self.errors.push(LocError::ReturnTypeMismatch);
                    }
                    let mut subst: HashMap<String, Type> = HashMap::new();
                    // Explicit type arguments take precedence over inference.
                    if !type_args.is_empty() {
                        if let Some(tps) = self.generic_params.get(&name) {
                            if type_args.len() != tps.len() {
                                self.errors.push(LocError::ReturnTypeMismatch);
                            }
                            for (tp, concrete) in tps.iter().zip(type_args.iter()) {
                                subst.insert(tp.name.clone(), concrete.clone());
                                for bound in &tp.bounds {
                                    if !self.satisfies_bound(concrete, bound) {
                                        self.errors.push(LocError::BoundNotSatisfied);
                                    }
                                }
                            }
                        }
                    } else {
                        // TYPE-019: infer generic arguments from argument types.
                        for (i, arg_ty) in arg_types.iter().enumerate() {
                            if let Some(param) = params.get(i) {
                                    if !unify_type(param, arg_ty, &mut subst) {
                                        self.errors.push(LocError::ReturnTypeMismatch);
                                    }
                                }
                        }
                        // TYPE-019/020: every declared generic must be inferred
                        // and satisfy its bounds.
                        if let Some(tps) = self.generic_params.get(&name).cloned() {
                            for tp in &tps {
                                match subst.get(&tp.name) {
                                    Some(concrete) => {
                                        for bound in &tp.bounds {
                                            if !self.satisfies_bound(concrete, bound) {
                                                self.errors.push(LocError::BoundNotSatisfied);
                                            }
                                        }
                                    }
                                    None => self.errors.push(LocError::CannotInferGeneric),
                                }
                            }
                        }
                    }
                    // Check args and ownership using substituted param types.
                    let substituted_params: Vec<Type> = params
                        .iter()
                        .map(|p| substitute_type(p, &subst))
                        .collect();
                    for (i, arg) in args.iter().enumerate() {
                        if i < substituted_params.len() {
                            // Scalar argument types are checked exactly;
                            // Unknown and richer types are skipped.
                            if is_scalar_type(&substituted_params[i])
                                && is_scalar_type(&arg_types[i])
                                && !scalar_compatible(&substituted_params[i], &arg_types[i])
                            {
                                self.errors.push(LocError::ReturnTypeMismatch);
                            }
                            // A borrowing closure may only be passed where the
                            // callee uses the parameter as a call and never
                            // stores or returns it.
                            if matches!(substituted_params[i], Type::Function(_, _, _))
                                && matches!(&arg_types[i], Type::Path(p) if p == "closure")
                                && !self.param_is_call_only(&name, i)
                            {
                                self.errors
                                    .push(LocError::EscapingClosure { binding: name.clone() });
                            }
                            // Ownership: if arg is a variable passed by value to a non-Copy type, mark as moved
                            if let Expr::Ident(var_name, _) = arg {
                                if !is_copy_type(&substituted_params[i]) {
                                    // Can't move a borrowed value
                                    for borrow_scope in self.borrow_stack.iter() {
                                        for entry in borrow_scope.values() {
                                            if entry.borrowed_var == *var_name {
                                                self.errors.push(LocError::BorrowConflict);
                                            }
                                        }
                                    }
                                    if let Some(scope) = self.env.last_mut() {
                                        if let Some((ty, own)) = scope.get(var_name) {
                                            if *own == Ownership::Owned {
                                                scope.insert(var_name.clone(), (ty.clone(), Ownership::Moved));
                                                self.moved.insert(var_name.clone());
                                            }
                                        }
                                    }
                                }
                            }
                        }
                    }
                    return substitute_type(&ret, &subst);
                }
                // TYPE-017: calling a value of function type (higher-order).
                if !name.is_empty() {
                    let indirect = self
                        .env
                        .iter()
                        .rev()
                        .find_map(|scope| scope.get(&name))
                        .map(|(ty, _)| ty.clone());
                    if let Some(Type::Function(params, ret, effects)) = indirect {
                        if args.len() != params.len() {
                            self.errors.push(LocError::ReturnTypeMismatch);
                        }
                        for effect in &effects {
                            if !self.current_effects.contains(effect) {
                                self.errors.push(LocError::UndeclaredEffect);
                            }
                            if let Some(cap) = capability_for_effect(effect) {
                                self.require_capability(cap);
                            }
                        }
                        for (i, arg) in args.iter().enumerate() {
                            let arg_ty = self.infer_expr(arg);
                            if let Some(param) = params.get(i) {
                                if is_scalar_type(param)
                                    && is_scalar_type(&arg_ty)
                                    && !scalar_compatible(param, &arg_ty)
                                {
                                    self.errors.push(LocError::ReturnTypeMismatch);
                                }
                            }
                        }
                        return *ret;
                    }
                }
                // Extern/builtin/stdlib known functions
                let arg_types: Vec<Type> = args.iter().map(|a| self.infer_expr(a)).collect();
                // Effect checking for builtins with known effects
                match name.as_str() {
                    "print" | "stdout" | "c_puts" => {
                        // print capability checked only when sandbox enabled (SPEC-11);
                        // denial reports E0401_missing_capability, not E0501.
                        if self.capabilities.sandbox {
                            self.require_capability("io");
                        }
                    }
                    "read_file" | "c_read_file" | "write_file" | "c_write_file" => {
                        if !self.current_effects.contains(&Effect::Filesystem) {
                            self.errors.push(LocError::UndeclaredEffect);
                        }
                        self.require_capability("filesystem");
                    }
                    "alloc_qubit" | "KW_MEASURE" | "measure" | "H" | "CNOT" => {
                        if !self.current_effects.contains(&Effect::Quantum) {
                            self.errors.push(LocError::UndeclaredEffect);
                        }
                        self.require_capability("quantum");
                    }
                    // std.db
                    "db_create_table" | "db_insert" | "db_select" | "db_update" | "db_delete" => {
                        if !self.current_effects.contains(&Effect::Database) {
                            self.errors.push(LocError::UndeclaredEffect);
                        }
                        self.require_capability("database");
                    }
                    _ => {}
                }
                match name.as_str() {
                    "sqrt" | "exp" | "log" | "sin" | "cos" | "pow" | "abs" | "floor" | "ceil" => Type::F64,
                    "min" | "max" | "clamp" => Type::Int32,
                    // Quantum builtins (SPEC-06): a qubit is its own type, so
                    // it cannot be confused with an integer when sent across
                    // threads (EFF-032).
                    "alloc_qubit" => Type::Qubit,
                    "measure" | "KW_MEASURE" => Type::Int32,
                    "H" | "CNOT" => Type::Unit,
                    "print" | "stdout" | "c_puts" => Type::Unit,
                    "read_file" | "c_read_file" => Type::String,
                    "write_file" | "c_write_file" => Type::Unit,
                    "file_size" | "file_exists" => Type::Int32,
                    // std.string
                    "len" | "index_of" | "parse_int" => Type::Int32,
                    "concat" | "trim" | "substring" | "repeat" | "to_string" => Type::String,
                    "contains" => Type::Bool,
                    "char_at" => Type::Char,
                    "to_upper" | "to_lower" => Type::String,
                    // Option/Result constructors (STD-007)
                    "Some" => Type::Option(Box::new(
                        arg_types.first().cloned().unwrap_or(Type::Int32),
                    )),
                    "Ok" => Type::Result(
                        Box::new(arg_types.first().cloned().unwrap_or(Type::Int32)),
                        Box::new(Type::Int32),
                    ),
                    "Err" => Type::Result(
                        Box::new(Type::Int32),
                        Box::new(arg_types.first().cloned().unwrap_or(Type::Int32)),
                    ),
                    // std.db
                    "db_create_table" | "db_insert" | "db_update" | "db_delete" => Type::Bool,
                    "db_select" => Type::String,
                    "dot" | "dot4" => Type::F64,
                    "scale4" => Type::VecF32x4,
                    "make_f32x4" => Type::VecF32x4,
                    "new_mutex" | "create_mutex" => Type::Int64,
                    "cpu_count" => Type::Int32,
                    "now_ms" => Type::Int64,
                    _ => Type::Unknown,
                }
            },
            Expr::MethodCall { object, method, args, .. } => {
                let obj_ty = self.infer_expr(object);
                for arg in args {
                    let _ = self.infer_expr(arg);
                }
                // JoinHandle.join(): wait for the spawned thread and return its result.
                if method == "join" && args.is_empty() {
                    if let Type::JoinHandle(inner) = obj_ty {
                        return *inner;
                    }
                    return Type::Int32;
                }
                let type_name = match &obj_ty {
                    Type::Path(n) => n.clone(),
                    _ => String::new(),
                };
                let prefixed = format!("{}_{}", type_name, method);
                if let Some((_, ret, _)) = self.functions.get(&prefixed) {
                    return ret.clone();
                }
                if let Some((_, ret, _)) = self.functions.get(method) {
                    return ret.clone();
                }
                Type::Int32
            },
            Expr::FieldAccess { object, field, .. } => {
                // A dotted reference to a module function used as a value:
                // `pons.with_logging`.
                if let Expr::Ident(obj_name, _) = object.as_ref() {
                    let is_local = self
                        .env
                        .iter()
                        .rev()
                        .any(|scope| scope.contains_key(obj_name));
                    if obj_name.starts_with("KW_") || !is_local {
                        if let Some((params, ret, effects)) = self.functions.get(field).cloned() {
                            return Type::Function(params, Box::new(ret), effects);
                        }
                    }
                }
                let obj_ty = self.infer_expr(object);
                if let Type::Path(name) = &obj_ty {
                    if let Some(fields) = self.structs.get(name) {
                        for (fname, fty) in fields {
                            if fname == field {
                                return fty.clone();
                            }
                        }
                    }
                }
                Type::Int32
            }
            Expr::Index { object, index, .. } => {
                let _ = self.infer_expr(index);
                // Return the element type of the array, if known.
                if let Type::Array(inner) = self.infer_expr(object) {
                    *inner
                } else {
                    Type::Int32
                }
            }
            Expr::ArrayLit { elements, .. } => {
                if elements.is_empty() {
                    Type::Array(Box::new(Type::Int32))
                } else {
                    let elem_ty = self.infer_expr(&elements[0]);
                    Type::Array(Box::new(elem_ty))
                }
            }
            Expr::VecLit { elements, .. } => {
                let n = elements.len();
                let elem_ty = if !elements.is_empty() {
                    self.infer_expr(&elements[0])
                } else {
                    Type::F32
                };
                match (elem_ty, n) {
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
            Expr::TupleLit { elements, .. } => {
                Type::Tuple(elements.iter().map(|e| self.infer_expr(e)).collect())
            }
            Expr::StructLit { path, fields, .. } => {
                for (fname, val) in fields {
                    let val_ty = self.infer_expr(val);
                    if let Some(field_list) = self.structs.get(path) {
                        if let Some((_, field_ty)) = field_list.iter().find(|(name, _)| name == fname) {
                            let field_ty = field_ty.clone();
                            let ok = scalar_compatible(&field_ty, &val_ty)
                                || matches!((&field_ty, &val_ty), (Type::Unknown, _) | (_, Type::Unknown));
                            if !ok {
                                self.errors.push(LocError::ReturnTypeMismatch);
                            }
                        }
                    }
                }
                Type::Path(path.clone())
            },
            Expr::EnumLit { path, variant, args, .. } => {
                // Validate that the enum and variant exist and arg types match.
                if let Some(variants) = self.enums.get(path) {
                    if let Some((_, variant_args)) =
                        variants.iter().find(|(vname, _)| vname == variant)
                    {
                        let variant_args = variant_args.clone();
                        if variant_args.len() != args.len() {
                            self.errors.push(LocError::ReturnTypeMismatch);
                        }
                        for (arg_ty, arg_expr) in variant_args.iter().zip(args.iter()) {
                            let arg_val_ty = self.infer_expr(arg_expr);
                            let ok = arg_val_ty == *arg_ty || matches!(arg_val_ty, Type::Unknown);
                            if !ok {
                                self.errors.push(LocError::ReturnTypeMismatch);
                            }
                        }
                    } else {
                        self.errors.push(LocError::ReturnTypeMismatch);
                    }
                } else {
                    self.errors.push(LocError::ReturnTypeMismatch);
                }
                Type::Path(path.clone())
            }
            Expr::IfExpr { cond, then, else_, .. } => {
                let cond_ty = self.infer_expr(cond);
                if cond_ty != Type::Bool && cond_ty != Type::Unknown {
                    self.errors.push(LocError::ReturnTypeMismatch);
                }
                let then_ty = self.infer_expr(then);
                let else_ty = self.infer_expr(else_);
                if then_ty != else_ty && then_ty != Type::Unknown && else_ty != Type::Unknown {
                    self.errors.push(LocError::ReturnTypeMismatch);
                }
                then_ty
            }
            Expr::Block(b) => {
                // Check every statement in the block, not just the last one.
                for stmt in &b.statements {
                    self.check_stmt_for_errors(stmt);
                }
                if let Some(Statement::ExprStmt(e, _)) = b.statements.last() {
                    self.infer_expr(e)
                } else {
                    Type::Unit
                }
            }
            Expr::Cast { expr, target_type, .. } => {
                // TYPE-042: only scalar conversions and the TYPE-041
                // coercions (T -> Option<T>, T -> Result<T, E>) are valid
                // casts. This also infers the source expression, so an
                // unknown identifier inside a cast is reported.
                let src_ty = self.infer_expr(expr);
                if !is_valid_cast(&src_ty, target_type) {
                    self.errors.push(LocError::InvalidCast);
                }
                target_type.clone()
            }
            Expr::AwaitExpr { operand, .. } => {
                // EFF-021: await MAY only appear inside an async function or
                // an async block. Using await outside async → E0201.
                if !self.in_async {
                    self.errors.push(LocError::AwaitOutsideAsync);
                }
                let inner = self.infer_expr(operand);
                // Unwrap JoinHandle<T> -> T if awaited on a handle.
                if let Type::JoinHandle(h) = inner {
                    *h
                } else {
                    self.errors.push(LocError::ReturnTypeMismatch);
                    inner
                }
            }
            Expr::SpawnExpr { closure, .. } => {
                // EFF-030: spawn creates an OS thread running the closure
                // concurrently and returns a JoinHandle<T>. `join()` waits for
                // the thread and yields its result.
                // Check closure effects: any effect used in the closure must be
                // declared in the current context.
                let closure_ty = if let Expr::Closure {
                    params,
                    captured_vars,
                    capture_mode,
                    body,
                    ..
                } = closure.as_ref()
                {
                    let _ = self.check_effects_in_block(body);
                    // EFF-031/EFF-032: the closure must be 'static and every
                    // captured value must be Send.
                    self.check_spawn_captures(params, captured_vars, capture_mode, body);
                    // Closure return type inference is limited: closure-local
                    // variables are not in the type checker's environment, so
                    // we default to Int32. Full closure type inference is Faza 2+.
                    Type::Int32
                } else {
                    let _ = self.infer_expr(closure);
                    Type::Unit
                };
                Type::JoinHandle(Box::new(closure_ty))
            }
            Expr::Try { operand, .. } => {
                // TYPE-035: ? on Option<T> extracts Some(v) or propagates
                // None; on Result<T, E> extracts Ok(T) or propagates Err(E).
                // The enclosing function must return a matching type.
                let ot = self.infer_expr(operand);
                match ot {
                    Type::Option(inner) => {
                        if !matches!(self.current_return_type, Some(Type::Option(_))) {
                            self.errors.push(LocError::ReturnTypeMismatch);
                        }
                        *inner
                    }
                    Type::Result(ok, _err) => {
                        if !matches!(self.current_return_type, Some(Type::Result(_, _))) {
                            self.errors.push(LocError::ReturnTypeMismatch);
                        }
                        *ok
                    }
                    _ => {
                        // ? applied to something that is not Option/Result.
                        self.errors.push(LocError::ReturnTypeMismatch);
                        Type::Int32
                    }
                }
            }
            Expr::Closure { params, captured_vars, capture_mode, body, .. } => {
                // Closure type inference:
                // - Check that captured variables exist and are not moved
                for (var_name, _) in captured_vars {
                    let mut found = false;
                    for scope in self.env.iter().rev() {
                        if let Some((_, own)) = scope.get(var_name) {
                            found = true;
                            if *own == Ownership::Moved {
                                self.errors.push(LocError::UseAfterMove { binding: var_name.clone() });
                            }
                            break;
                        }
                    }
                    if !found {
                        self.errors.push(LocError::InferenceFailed);
                    }
                }
                // A closure that owns all of its captures (or captures
                // nothing) is a first-class function value (TYPE-017).
                // Borrowing closures, or closures holding a non-'static
                // reference, stay in the non-escaping direct-call subset.
                let captures = self.closure_capture_modes(params, captured_vars, capture_mode, body);
                let owns_all = captures
                    .iter()
                    .all(|(_, mode)| *mode == CaptureMode::Move);
                let all_static = captures.iter().all(|(name, mode)| {
                    if *mode != CaptureMode::Move {
                        return false;
                    }
                    self.lookup_binding(name).map_or(true, |(ty, _, is_global)| {
                        is_global || is_static_type(&ty, &self.structs)
                    })
                });
                if owns_all && all_static {
                    let param_types: Vec<Type> = params.iter().map(|p| p.ty.clone()).collect();
                    let ret = self.infer_closure_return(params, body);
                    Type::Function(param_types, Box::new(ret), self.current_effects.clone())
                } else {
                    Type::Path("closure".into())
                }
            }
        }
    }
}

/// Helper: is a type Copy (can be used multiple times without move).
fn capability_for_effect(eff: &Effect) -> Option<&'static str> {
    match eff {
        Effect::Io => Some("io"),
        Effect::Database => Some("database"),
        Effect::Network => Some("network"),
        Effect::Filesystem => Some("filesystem"),
        Effect::Quantum => Some("quantum"),
        Effect::Custom(_) => None,
    }
}

fn insert_pattern_bindings(
    pattern: &Pattern,
    scrutinee_ty: &Type,
    structs: &std::collections::HashMap<String, Vec<(String, Type)>>,
    enums: &std::collections::HashMap<String, Vec<(String, Vec<Type>)>>,
    scope: &mut std::collections::HashMap<String, (Type, Ownership)>,
) {
    match pattern {
        Pattern::Ident(name) => {
            scope.insert(name.clone(), (scrutinee_ty.clone(), Ownership::Owned));
        }
        Pattern::Wildcard | Pattern::Literal(_) => {}
        Pattern::Tuple(items) => {
            if let Type::Tuple(ts) = scrutinee_ty {
                for (item, ty) in items.iter().zip(ts.iter()) {
                    insert_pattern_bindings(item, ty, structs, enums, scope);
                }
            } else {
                for item in items {
                    insert_pattern_bindings(item, scrutinee_ty, structs, enums, scope);
                }
            }
        }
        Pattern::Struct { name, fields } => {
            if let Type::Path(s) = scrutinee_ty {
                if s == name {
                    if let Some(struct_fields) = structs.get(name) {
                        for (fname, pat) in fields {
                            if let Some((_, field_ty)) =
                                struct_fields.iter().find(|(fn_, _)| fn_ == fname)
                            {
                                insert_pattern_bindings(pat, field_ty, structs, enums, scope);
                            }
                        }
                    }
                }
            }
        }
        Pattern::Enum { name, variant, fields } => {
            if let Type::Path(s) = scrutinee_ty {
                if s == name {
                    if let Some(variants) = enums.get(name) {
                        if let Some((_, variant_args)) =
                            variants.iter().find(|(vname, _)| vname == variant)
                        {
                            for ((_, pat), arg_ty) in fields.iter().zip(variant_args.iter()) {
                                insert_pattern_bindings(pat, arg_ty, structs, enums, scope);
                            }
                        }
                    }
                }
            }
        }
        Pattern::Or(left, right) => {
            insert_pattern_bindings(left, scrutinee_ty, structs, enums, scope);
            insert_pattern_bindings(right, scrutinee_ty, structs, enums, scope);
        }
    }
}

/// Does a pattern introduce any binding (Ident, incl. nested)?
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

/// Is `name` mutated inside a block? A variable is mutated when it is
/// assigned, mutably borrowed (`&mut name`), or a field/element of it is
/// assigned. Conservative: ignores shadowing, which can only
/// over-approximate (capture mutably), never under-approximate.
fn closure_mutates_var(block: &Block, name: &str) -> bool {
    let mut mutated = std::collections::HashSet::new();
    collect_mutated_names_block(block, &mut mutated);
    mutated.contains(name)
}

fn collect_mutated_names_block(block: &Block, out: &mut std::collections::HashSet<String>) {
    for stmt in &block.statements {
        match stmt {
            Statement::VarDecl(v) => {
                if let Some(value) = &v.value {
                    collect_mutated_expr(value, out);
                }
            }
            Statement::ConstDecl(c) => collect_mutated_expr(&c.value, out),
            Statement::IfStmt(i) => {
                collect_mutated_expr(&i.cond, out);
                collect_mutated_names_block(&i.then_block, out);
                if let Some(eb) = &i.else_block {
                    collect_mutated_names_block(eb, out);
                }
            }
            Statement::WhileStmt(w) => {
                collect_mutated_expr(&w.cond, out);
                collect_mutated_names_block(&w.body, out);
            }
            Statement::ForStmt(f) => {
                collect_mutated_expr(&f.iterable, out);
                collect_mutated_names_block(&f.body, out);
            }
            Statement::MatchStmt(m) => {
                collect_mutated_expr(&m.expr, out);
                for arm in &m.arms {
                    collect_mutated_names_block(&arm.body, out);
                }
            }
            Statement::ReturnStmt(r) => {
                if let Some(value) = &r.value {
                    collect_mutated_expr(value, out);
                }
            }
            Statement::QuantumBlock(b) => collect_mutated_names_block(b, out),
            Statement::ExprStmt(e, _) => collect_mutated_expr(e, out),
            Statement::BreakStmt(_) | Statement::ContinueStmt(_) | Statement::AsmStmt(_, _) => {}
        }
    }
}

/// Root identifier of an lvalue: `x`, `x.f`, `x[i]` all mutate `x`.
fn root_ident(expr: &Expr) -> Option<String> {
    match expr {
        Expr::Ident(name, _) => Some(name.clone()),
        Expr::FieldAccess { object, .. } => root_ident(object),
        Expr::Index { object, .. } => root_ident(object),
        _ => None,
    }
}

fn collect_mutated_expr(expr: &Expr, out: &mut std::collections::HashSet<String>) {
    match expr {
        Expr::Assign { target, value, .. } => {
            if let Some(root) = root_ident(target) {
                out.insert(root);
            }
            collect_mutated_expr(value, out);
        }
        Expr::Borrow { mutable: true, operand, .. } => {
            if let Some(root) = root_ident(operand) {
                out.insert(root);
            }
            collect_mutated_expr(operand, out);
        }
        Expr::Borrow { operand, .. } | Expr::UnaryOp { operand, .. } | Expr::Try { operand, .. } => {
            collect_mutated_expr(operand, out)
        }
        Expr::BinaryOp { left, right, .. } => {
            collect_mutated_expr(left, out);
            collect_mutated_expr(right, out);
        }
        Expr::Call { callee, args, .. } => {
            collect_mutated_expr(callee, out);
            for arg in args {
                collect_mutated_expr(arg, out);
            }
        }
        Expr::MethodCall { object, args, .. } => {
            collect_mutated_expr(object, out);
            for arg in args {
                collect_mutated_expr(arg, out);
            }
        }
        Expr::FieldAccess { object, .. } => collect_mutated_expr(object, out),
        Expr::Index { object, index, .. } => {
            collect_mutated_expr(object, out);
            collect_mutated_expr(index, out);
        }
        Expr::StructLit { fields, .. } => {
            for (_, value) in fields {
                collect_mutated_expr(value, out);
            }
        }
        Expr::EnumLit { args, .. } => {
            for arg in args {
                collect_mutated_expr(arg, out);
            }
        }
        Expr::ArrayLit { elements, .. }
        | Expr::VecLit { elements, .. }
        | Expr::TupleLit { elements, .. } => {
            for element in elements {
                collect_mutated_expr(element, out);
            }
        }
        Expr::IfExpr { cond, then, else_, .. } => {
            collect_mutated_expr(cond, out);
            collect_mutated_expr(then, out);
            collect_mutated_expr(else_, out);
        }
        Expr::Block(b) => collect_mutated_names_block(b, out),
        Expr::Cast { expr, .. } => collect_mutated_expr(expr, out),
        Expr::Closure { body, .. } => collect_mutated_names_block(body, out),
        Expr::AwaitExpr { operand, .. } => collect_mutated_expr(operand, out),
        Expr::SpawnExpr { closure, .. } => collect_mutated_expr(closure, out),
        Expr::Ident(_, _) | Expr::Literal(_, _) => {}
    }
}

/// Helper: is a type Copy (can be used multiple times without move).
/// A concrete scalar type: no inference variable involved.
fn is_scalar_type(ty: &Type) -> bool {
    matches!(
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
            | Type::String
            | Type::Unit
    )
}

/// Scalar compatibility: identical types, or widening (same sign, declared
/// wider than actual). Narrowing (Int32 → Int8) and sign changes (Int32 →
/// Uint32) are errors.
fn int_category(ty: &Type) -> Option<(bool, u32)> { // (is_signed, width)
    match ty {
        Type::Int8 => Some((true, 8)),
        Type::Int16 => Some((true, 16)),
        Type::Int32 => Some((true, 32)),
        Type::Int64 => Some((true, 64)),
        Type::Int128 => Some((true, 128)),
        Type::Uint8 => Some((false, 8)),
        Type::Uint16 => Some((false, 16)),
        Type::Uint32 => Some((false, 32)),
        Type::Uint64 => Some((false, 64)),
        Type::Uint128 => Some((false, 128)),
        _ => None,
    }
}

fn scalar_compatible(declared: &Type, actual: &Type) -> bool {
    if declared == actual {
        return true;
    }
    // F32 → F64 is widening (F32 fits in F64).
    if matches!(declared, Type::F64) && matches!(actual, Type::F32) {
        return true;
    }
    // Widening only: same sign category, declared wider than actual.
    match (int_category(declared), int_category(actual)) {
        (Some((d_signed, d_width)), Some((a_signed, a_width))) => {
            d_signed == a_signed && d_width > a_width
        }
        _ => false,
    }
}

fn is_copy_type(ty: &Type) -> bool {
    match ty {
        // Scalar types are Copy (trivially duplicable).
        Type::Int8 | Type::Int16 | Type::Int32 | Type::Int64 | Type::Int128
        | Type::Uint8 | Type::Uint16 | Type::Uint32 | Type::Uint64 | Type::Uint128
        | Type::F32 | Type::F64
        | Type::Bool | Type::Char | Type::Byte | Type::Unit => true,
        // References are Copy (copying a reference copies the pointer, not the referent).
        Type::Ref(_) | Type::MutRef(_) => true,
        // Fixed-size vector types are Copy.
        Type::VecF32x4 | Type::VecF32x8 | Type::VecF64x2 | Type::VecI32x4 | Type::VecI32x8 | Type::VecI64x2 => true,
        // String is non-Copy (move-only) per spec.
        Type::String => false,
        // Unknown is not Copy: we don't know what it is, so conservatively
        // treat it as non-Copy to avoid missing move errors.
        Type::Unknown => false,
        // Path, Array, Option, Result, Map, etc. are not Copy.
        _ => false,
    }
}

/// Is `src as dst` a valid explicit cast?
///
/// Scalar-to-scalar casts must be widening (`scalar_compatible`).
/// T → Option<T> requires src compatible with T.
/// T → Result<T, E> requires src compatible with T.
/// Is `src as dst` a valid explicit cast?
///
/// Any scalar-to-scalar cast is allowed (explicit narrowing/widening).
/// T → Option<T> requires src scalar. T → Result<T, E> requires src scalar.
fn is_valid_cast(src: &Type, dst: &Type) -> bool {
    if is_scalar_cast(src) && is_scalar_cast(dst) {
        return true;
    }
    if is_scalar_cast(src) {
        match dst {
            Type::Option(inner) => is_scalar_cast(inner),
            Type::Result(ok, _) => is_scalar_cast(ok),
            _ => false,
        }
    } else {
        false
    }
}

/// Scalar types that may participate in an explicit `as` cast (TYPE-042).
fn is_scalar_cast(ty: &Type) -> bool {
    matches!(
        ty,
        Type::Int8 | Type::Int16 | Type::Int32 | Type::Int64 | Type::Int128
            | Type::Uint8 | Type::Uint16 | Type::Uint32 | Type::Uint64 | Type::Uint128
            | Type::F32 | Type::F64
            | Type::Bool | Type::Char | Type::Byte
    )
}

/// Unify a declared parameter type with an argument type to infer generic
/// arguments (TYPE-019). Returns `false` if the same type parameter is bound
/// to two incompatible types (e.g. `foo<T>(1, "abc")` where T would be both
/// Int32 and String). First binding wins; subsequent bindings must match.
fn unify_type(param: &Type, arg: &Type, subst: &mut HashMap<String, Type>) -> bool {
    match param {
        Type::Generic(n) => {
            match subst.get(n) {
                Some(existing) => {
                    // Already bound: argument must match existing binding.
                    types_equal(existing, arg)
                }
                None => {
                    subst.insert(n.clone(), arg.clone());
                    true
                }
            }
        }
        Type::Option(inner) => {
            if let Type::Option(arg_inner) = arg {
                unify_type(inner, arg_inner, subst)
            } else {
                false
            }
        }
        Type::Result(ok, err) => {
            if let Type::Result(arg_ok, arg_err) = arg {
                unify_type(ok, arg_ok, subst) && unify_type(err, arg_err, subst)
            } else {
                false
            }
        }
        Type::Array(inner) => {
            if let Type::Array(arg_inner) = arg {
                unify_type(inner, arg_inner, subst)
            } else {
                false
            }
        }
        Type::Map(k, v) => {
            if let Type::Map(arg_k, arg_v) = arg {
                unify_type(k, arg_k, subst) && unify_type(v, arg_v, subst)
            } else {
                false
            }
        }
        _ => param == arg,
    }
}

/// Check type equality (structural, ignoring Unknown which matches anything).
fn types_equal(a: &Type, b: &Type) -> bool {
    if a == b {
        return true;
    }
    if matches!(a, Type::Unknown) || matches!(b, Type::Unknown) {
        return true;
    }
    false
}

/// Substitute inferred generic arguments in a type (TYPE-019).
fn substitute_type(ty: &Type, subst: &HashMap<String, Type>) -> Type {
    match ty {
        Type::Generic(n) => subst.get(n).cloned().unwrap_or_else(|| ty.clone()),
        Type::Option(inner) => Type::Option(Box::new(substitute_type(inner, subst))),
        Type::Result(ok, err) => Type::Result(
            Box::new(substitute_type(ok, subst)),
            Box::new(substitute_type(err, subst)),
        ),
        Type::Array(inner) => Type::Array(Box::new(substitute_type(inner, subst))),
        Type::Map(k, v) => Type::Map(
            Box::new(substitute_type(k, subst)),
            Box::new(substitute_type(v, subst)),
        ),
        Type::Ref(inner) => Type::Ref(Box::new(substitute_type(inner, subst))),
        Type::MutRef(inner) => Type::MutRef(Box::new(substitute_type(inner, subst))),
        Type::Function(params, ret, effects) => Type::Function(
            params.iter().map(|p| substitute_type(p, subst)).collect(),
            Box::new(substitute_type(ret, subst)),
            effects.clone(),
        ),
        other => other.clone(),
    }
}

/// EFF-031: a type is 'static when it contains no references to stack data.
/// `Type::Path` is expanded through the struct table.
fn is_static_type(ty: &Type, structs: &HashMap<String, Vec<(String, Type)>>) -> bool {
    match ty {
        Type::Ref(_) | Type::MutRef(_) => false,
        Type::Option(inner) | Type::Array(inner) | Type::JoinHandle(inner) => {
            is_static_type(inner, structs)
        }
        Type::Result(ok, err) | Type::Map(ok, err) => {
            is_static_type(ok, structs) && is_static_type(err, structs)
        }
        Type::Tuple(items) => items.iter().all(|item| is_static_type(item, structs)),
        Type::Path(name) => structs
            .get(name)
            .map(|fields| fields.iter().all(|(_, field)| is_static_type(field, structs)))
            .unwrap_or(true),
        _ => true,
    }
}

/// EFF-032: Send is structural. Quantum state is tied to its runtime and is
/// never Send; `&T` requires `T: Sync` (approximated by Send here), `&mut T`
/// and owned aggregates require their contents to be Send.
fn is_send_type(ty: &Type, structs: &HashMap<String, Vec<(String, Type)>>) -> bool {
    match ty {
        Type::Qubit | Type::QReg | Type::QCircuit | Type::QState => false,
        Type::Ref(inner) | Type::MutRef(inner) => is_send_type(inner, structs),
        Type::Option(inner) | Type::Array(inner) | Type::JoinHandle(inner) => {
            is_send_type(inner, structs)
        }
        Type::Result(ok, err) | Type::Map(ok, err) => {
            is_send_type(ok, structs) && is_send_type(err, structs)
        }
        Type::Tuple(items) => items.iter().all(|item| is_send_type(item, structs)),
        Type::Path(name) => structs
            .get(name)
            .map(|fields| fields.iter().all(|(_, field)| is_send_type(field, structs)))
            .unwrap_or(true),
        _ => true,
    }
}
