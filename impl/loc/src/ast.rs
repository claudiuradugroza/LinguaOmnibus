
/// Source location for error reporting.
#[derive(Debug, Clone, Default)]
pub struct Span {
    pub byte_offset: usize,
    pub line: usize,
    pub column: usize,
}

/// Canonical identifier for a keyword slot (`KW_DB` -> "db").
pub fn keyword_ident(slot: &str) -> String {
    slot.strip_prefix("KW_").unwrap_or(slot).to_lowercase()
}

/// A .lo source file.
#[derive(Debug, Clone)]
pub struct File {
    pub lingua: Option<String>,          // ISO code from #lingua: directive
    pub items: Vec<Item>,
}

/// Top-level declaration.
#[derive(Debug, Clone)]
pub enum Item {
    FunctionDecl(FunctionDecl),
    StructDecl(StructDecl),
    EnumDecl(EnumDecl),
    ConstDecl(ConstDecl),
    VarDecl(VarDecl),
    InterfaceDecl(InterfaceDecl),
    ImplDecl(ImplDecl),
    Import(Import),
    MacroDecl(MacroDecl),
}

/// A macro declaration (`macro name(params): block`).
/// Spec-0.1 hardening: expression + statement-block macros, syntax expansion
/// before type checking; not hygienic; no compile-time evaluation.
#[derive(Debug, Clone)]
pub struct MacroDecl {
    pub name: String,
    pub params: Vec<String>,
    pub body: Block,
    pub span: Span,
}

/// An interface (trait) declaration.
#[derive(Debug, Clone)]
pub struct InterfaceDecl {
    pub name: String,
    pub methods: Vec<FunctionDecl>,
    pub span: Span,
}

/// An impl block.
#[derive(Debug, Clone)]
pub struct ImplDecl {
    pub target: String,
    pub interface: Option<String>,
    pub methods: Vec<FunctionDecl>,
    pub span: Span,
}

/// A module import.
#[derive(Debug, Clone)]
pub struct Import {
    pub path: String,
    pub alias: Option<String>,
    pub span: Span,
}

/// Function declaration.
#[derive(Debug, Clone)]
pub struct FunctionDecl {
    pub name: String,
    pub type_params: Vec<TypeParam>,
    pub params: Vec<Param>,
    pub return_type: Option<Type>,
    pub effects: Vec<Effect>,
    pub body: Block,
    pub is_extern: bool,
    pub is_async: bool,
    pub span: Span,
}

/// Function parameter.
#[derive(Debug, Clone)]
pub struct Param {
    pub name: String,
    pub ty: Type,
    pub span: Span,
}

/// Effect (KW_IO, KW_DATABASE, etc.).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Effect {
    Io,
    Database,
    Network,
    Filesystem,
    Quantum,
    Custom(String),
}

/// Struct declaration.
#[derive(Debug, Clone)]
pub struct StructDecl {
    pub name: String,
    pub type_params: Vec<TypeParam>,
    pub fields: Vec<Field>,
    pub span: Span,
}

/// A generic type parameter with optional interface bounds
/// (TYPE-018: `<IDENT : Bound?>`).
#[derive(Debug, Clone, PartialEq)]
pub struct TypeParam {
    pub name: String,
    pub bounds: Vec<String>,
}

/// Struct field.
#[derive(Debug, Clone)]
pub struct Field {
    pub name: String,
    pub ty: Type,
    pub span: Span,
}

/// Enum declaration.
#[derive(Debug, Clone)]
pub struct EnumDecl {
    pub name: String,
    pub variants: Vec<Variant>,
    pub span: Span,
}

/// Enum variant.
#[derive(Debug, Clone)]
pub struct Variant {
    pub name: String,
    pub args: Vec<Type>,
    pub span: Span,
}

/// Constant declaration.
#[derive(Debug, Clone)]
pub struct ConstDecl {
    pub name: String,
    pub ty: Type,
    pub value: Expr,
    pub span: Span,
}

/// Variable declaration.
#[derive(Debug, Clone)]
pub struct VarDecl {
    pub name: String,
    pub ty: Option<Type>,
    pub value: Option<Expr>,
    pub span: Span,
}

/// A block of statements (NEWLINE INDENT ... DEDENT).
#[derive(Debug, Clone)]
pub struct Block {
    pub statements: Vec<Statement>,
    pub span: Span,
}

/// A statement.
#[derive(Debug, Clone)]
pub enum Statement {
    VarDecl(VarDecl),
    ConstDecl(ConstDecl),
    IfStmt(IfStmt),
    WhileStmt(WhileStmt),
    ForStmt(ForStmt),
    MatchStmt(MatchStmt),
    ReturnStmt(ReturnStmt),
    BreakStmt(Span),
    ContinueStmt(Span),
    QuantumBlock(Block),
    ExprStmt(Expr, Span),
    AsmStmt(String, Span),
}

/// An if statement (KW_IF cond KW_THEN ":" block (KW_ELSE ":" block)?).
#[derive(Debug, Clone)]
pub struct IfStmt {
    pub cond: Expr,
    pub then_block: Block,
    pub else_block: Option<Block>,
    pub span: Span,
}

/// A while statement.
#[derive(Debug, Clone)]
pub struct WhileStmt {
    pub cond: Expr,
    pub body: Block,
    pub span: Span,
}

/// A for statement (KW_FOR pattern KW_IN expr ":" block).
#[derive(Debug, Clone)]
pub struct ForStmt {
    pub pattern: String,
    pub iterable: Expr,
    pub body: Block,
    pub span: Span,
}

/// A match statement.
#[derive(Debug, Clone)]
pub struct MatchStmt {
    pub expr: Expr,
    pub arms: Vec<MatchArm>,
    pub span: Span,
}

/// A match arm.
#[derive(Debug, Clone)]
pub struct MatchArm {
    pub pattern: Pattern,
    pub body: Block,
    pub span: Span,
}

/// A return statement.
#[derive(Debug, Clone)]
pub struct ReturnStmt {
    pub value: Option<Expr>,
    pub span: Span,
}

/// A pattern.
#[derive(Debug, Clone)]
pub enum Pattern {
    Wildcard,
    Ident(String),
    Literal(Literal),
    Tuple(Vec<Pattern>),
    Struct { name: String, fields: Vec<(String, Pattern)> },
    Enum { name: String, variant: String, fields: Vec<(String, Pattern)> },
    Or(Box<Pattern>, Box<Pattern>),
}

/// An expression.
#[derive(Debug, Clone)]
pub enum Expr {
    Ident(String, Span),
    Literal(Literal, Span),
    BinaryOp { op: BinaryOp, left: Box<Expr>, right: Box<Expr>, span: Span },
    UnaryOp { op: UnaryOp, operand: Box<Expr>, span: Span },
    /// Borrow: &expr (shared) or &mut expr (mutable) — SPEC-04 MEM-010/011
    Borrow { mutable: bool, operand: Box<Expr>, span: Span },
    Assign { target: Box<Expr>, value: Box<Expr>, span: Span },
    Call { callee: Box<Expr>, args: Vec<Expr>, type_args: Vec<Type>, span: Span },
    MethodCall { object: Box<Expr>, method: String, args: Vec<Expr>, span: Span },
    FieldAccess { object: Box<Expr>, field: String, span: Span },
    Index { object: Box<Expr>, index: Box<Expr>, span: Span },
    StructLit { path: String, fields: Vec<(String, Expr)>, span: Span },
    /// Enum variant literal: `VariantName { field: expr, ... }` or `VariantName(arg1, arg2)`.
    /// The `path` is the enum type name; `variant` is the variant name; `args` are
    /// the payload expressions (empty for unit variants).
    EnumLit { path: String, variant: String, args: Vec<Expr>, span: Span },
    ArrayLit { elements: Vec<Expr>, span: Span },
    VecLit { elements: Vec<Expr>, span: Span },
    TupleLit { elements: Vec<Expr>, span: Span },
    IfExpr { cond: Box<Expr>, then: Box<Expr>, else_: Box<Expr>, span: Span },
    Block(Block),
    Cast { expr: Box<Expr>, target_type: Type, span: Span },
    /// Closure expression: default capture mode + params + body + captured
    /// variables with their per-variable capture mode.
    /// SPEC-04: Closure capture modes — by move (default non-Copy), by shared ref, by mut ref
    Closure {
        capture_mode: CaptureMode,
        params: Vec<Param>,
        captured_vars: Vec<(String, CaptureMode)>,
        body: Block,
        span: Span,
    },
    /// Await expression: await future — only valid inside async functions (SPEC-05 EFF-021).
    AwaitExpr { operand: Box<Expr>, span: Span },
    /// Spawn expression: spawn closure — returns JoinHandle<T> (SPEC-05 EFF-030).
    SpawnExpr { closure: Box<Expr>, span: Span },
    /// Postfix ? operator (GRAM-024, TYPE-035): statement-tail only.
    Try { operand: Box<Expr>, span: Span },
}

impl Expr {
    /// Source span of this expression, for error reporting.
    pub fn span(&self) -> Span {
        match self {
            Expr::Ident(_, span) => span.clone(),
            Expr::Literal(_, span) => span.clone(),
            Expr::BinaryOp { span, .. } => span.clone(),
            Expr::UnaryOp { span, .. } => span.clone(),
            Expr::Borrow { span, .. } => span.clone(),
            Expr::Assign { span, .. } => span.clone(),
            Expr::Call { span, .. } => span.clone(),
            Expr::MethodCall { span, .. } => span.clone(),
            Expr::FieldAccess { span, .. } => span.clone(),
            Expr::Index { span, .. } => span.clone(),
            Expr::StructLit { span, .. } => span.clone(),
            Expr::ArrayLit { span, .. } => span.clone(),
            Expr::VecLit { span, .. } => span.clone(),
            Expr::TupleLit { span, .. } => span.clone(),
            Expr::IfExpr { span, .. } => span.clone(),
            Expr::Block(block) => block.span.clone(),
            Expr::Cast { span, .. } => span.clone(),
            Expr::Closure { span, .. } => span.clone(),
            Expr::AwaitExpr { span, .. } => span.clone(),
            Expr::SpawnExpr { span, .. } => span.clone(),
            Expr::Try { span, .. } => span.clone(),
            Expr::EnumLit { span, .. } => span.clone(),
        }
    }
}

impl Statement {
    /// Source span of this statement, for error reporting.
    pub fn span(&self) -> Span {
        match self {
            Statement::VarDecl(v) => v.span.clone(),
            Statement::ConstDecl(c) => c.span.clone(),
            Statement::IfStmt(i) => i.span.clone(),
            Statement::WhileStmt(w) => w.span.clone(),
            Statement::ForStmt(f) => f.span.clone(),
            Statement::MatchStmt(m) => m.span.clone(),
            Statement::ReturnStmt(r) => r.span.clone(),
            Statement::BreakStmt(span) | Statement::ContinueStmt(span) => span.clone(),
            Statement::QuantumBlock(b) => b.span.clone(),
            Statement::ExprStmt(_, span) => span.clone(),
            Statement::AsmStmt(_, span) => span.clone(),
        }
    }
}

/// Capture mode for closures (SPEC-04).
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum CaptureMode {
    /// Capture by move — takes ownership (default for non-Copy types).
    Move,
    /// Capture by shared reference — &T.
    Shared,
    /// Capture by mutable reference — &mut T.
    Mutable,
}

/// A literal value.
#[derive(Debug, Clone)]
pub enum Literal {
    Int(i128),
    Float(f64),
    Bool(bool),
    Char(char),
    String(String),
    Byte(u8),
    Null,
    Unit,
}

/// Binary operator.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum BinaryOp {
    Add, Sub, Mul, Div, Rem,
    Eq, Ne, Lt, Le, Gt, Ge,
    And, Or,
    BitAnd, BitOr, BitXor, Shl, Shr,
}

/// Unary operator.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum UnaryOp {
    Not, Neg, BitNot,
}

/// A type.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Type {
    Int8, Int16, Int32, Int64, Int128,
    Uint8, Uint16, Uint32, Uint64, Uint128,
    F32, F64,
    // SIMD vector types
    VecF32x4, VecF32x8, VecF64x2, VecI32x4, VecI32x8, VecI64x2,
    Bool, Char, Byte, Unit,
    /// No type information yet (unresolved call in a partial compilation).
    /// Compatible with anything; never emitted to LIR.
    Unknown,
    String,
    Qubit, QReg, QCircuit, QState,
    Option(Box<Type>),
    Result(Box<Type>, Box<Type>),
    Map(Box<Type>, Box<Type>),
    Array(Box<Type>),
    Tuple(Vec<Type>),
    Function(Vec<Type>, Box<Type>, Vec<Effect>),
    Path(String),
    Generic(String),
    /// Shared reference &T (SPEC-04 MEM-010)
    Ref(Box<Type>),
    /// Mutable reference &mut T (SPEC-04 MEM-011)
    MutRef(Box<Type>),
    /// JoinHandle<T> returned by spawn() — handle to a concurrently-running task.
    JoinHandle(Box<Type>),
}

impl Type {
    pub fn is_copy(&self) -> bool {
        match self {
            Type::Int8 | Type::Int16 | Type::Int32 | Type::Int64 | Type::Int128
            | Type::Uint8 | Type::Uint16 | Type::Uint32 | Type::Uint64 | Type::Uint128
            | Type::F32 | Type::F64
            | Type::VecF32x4 | Type::VecF32x8 | Type::VecF64x2
            | Type::VecI32x4 | Type::VecI32x8 | Type::VecI64x2
            | Type::Bool | Type::Char | Type::Byte | Type::Unit
            | Type::String => true,
            Type::Qubit | Type::QReg | Type::QCircuit | Type::QState => false,
            Type::Option(_) | Type::Result(_, _) | Type::Map(_, _) | Type::Array(_) | Type::Generic(_) | Type::Path(_) => true,
            Type::Ref(_) | Type::MutRef(_) => true,
            Type::Tuple(ts) => ts.iter().all(|t| t.is_copy()),
            Type::Function(_, _, _) => true,
            Type::Path(_) => true, // conservative: user types assumed Copy unless derived otherwise
            Type::Unknown => true,
            Type::JoinHandle(_) => false, // JoinHandle is a unique thread handle — not Copy
        }
    }
}

/// Convert a Type to its LIR type name.
impl Type {
    pub fn lir_name(&self) -> String {
        match self {
            Type::Int8 => "i8".into(), Type::Int16 => "i16".into(), Type::Int32 => "i32".into(),
            Type::Int64 => "i64".into(), Type::Int128 => "i128".into(),
            Type::Uint8 => "u8".into(), Type::Uint16 => "u16".into(), Type::Uint32 => "u32".into(),
            Type::Uint64 => "u64".into(), Type::Uint128 => "u128".into(),
            Type::F32 => "f32".into(), Type::F64 => "f64".into(),
            Type::VecF32x4 => "v4f32".into(), Type::VecF32x8 => "v8f32".into(),
            Type::VecF64x2 => "v2f64".into(), Type::VecI32x4 => "v4i32".into(),
            Type::VecI32x8 => "v8i32".into(), Type::VecI64x2 => "v2i64".into(),
            Type::Bool => "bool".into(), Type::Char => "char".into(), Type::Byte => "byte".into(),
            Type::Unit => "unit".into(),
            Type::String => "string".into(),
            Type::Qubit => "qubit".into(), Type::QReg => "qreg".into(),
            Type::QCircuit => "qcircuit".into(), Type::QState => "qstate".into(),
            Type::Option(t) => format!("option<{}>", t.lir_name()),
            Type::Result(t, e) => format!("result<{}, {}>", t.lir_name(), e.lir_name()),
            Type::Map(k, v) => format!("map<{}, {}>", k.lir_name(), v.lir_name()),
            Type::Array(t) => format!("[{}]", t.lir_name()),
            Type::Tuple(ts) => format!("({})", ts.iter().map(|t| t.lir_name()).collect::<Vec<_>>().join(", ")),
            Type::Function(args, ret, _effects) => format!("fn({}) -> {}", args.iter().map(|a| a.lir_name()).collect::<Vec<_>>().join(", "), ret.lir_name()),
            Type::Path(p) => p.clone(),
            Type::Generic(g) => g.clone(),
            Type::Ref(t) => format!("&{}", t.lir_name()),
            Type::MutRef(t) => format!("&mut {}", t.lir_name()),
            Type::JoinHandle(t) => format!("joinhandle<{}>", t.lir_name()),
            Type::Unknown => "unknown".into(),
        }
    }
}