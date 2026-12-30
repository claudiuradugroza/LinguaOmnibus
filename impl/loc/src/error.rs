use crate::ast::Span;
use std::fmt;

/// Compiler error codes matching SPEC-01/02/03/04/05 error identifiers.
#[derive(Debug)]
pub enum LocError {
    // LEX-001/002
    BomForbidden { offset: usize },
    // LEX-003
    InvalidUtf8 { byte_offset: usize },
    // LEX-005
    NulByte { offset: usize },
    // LEX-008
    ShebangOnlyFirstLine,
    // LEX-033
    BidiInIdentifier { offset: usize },
    // LEX-061/063/064
    BadDigitSeparator { offset: usize },
    IntegerOverflow { literal: String },
    BadEscape { offset: usize },
    InvalidUtf8InString { offset: usize },
    // LEX-0500/0501
    UnterminatedComment { offset: usize },
    CommentNestingLimit,
    // LEX-0600/0602/0603
    UnknownLangpack { code: String },
    BadDirective { offset: usize },
    MissingPragmaArg,
    // LEX-0700
    AmbiguousLingua { packs: Vec<String> },
    // LEX-0510/0511/0512
    TabOrUnicodeIndent { line: usize },
    UnexpectedIndent { line: usize },
    InconsistentDedent { line: usize },
    // LEX-0520/0521
    ChainedComparison,
    MisplacedTry,
    // LEX-0530/0531/0532
    MissingThen,
    OnelineBlock,
    EffectsPosition,
    // GRAM-072/073/0002/0003
    BadGrammarJson { reason: String },
    KeywordPrefixConflict { phrase1: String, phrase2: String },
    MultiphraseNotDeclared,
    // MEM errors
    UseAfterMove { binding: String },
    PartialMoveCopy,
    BorrowConflict,
    ReborrowConflict { binding: String },
    DanglingReference,
    ReturnLocalRef,
    LifetimeMismatch,
    LifetimeTransitivity,
    StackOverflow,
    DoubleDrop,
    PanicInDrop,
    QubitNotReleased,
    QubitAlias,
    QubitConsumedByMeasure,
    EscapingClosure { binding: String },
    // TYPE errors
    CannotInferGeneric,
    BoundNotSatisfied,
    InferenceFailed,
    ReturnTypeMismatch { span: Span },
    LiteralTypeMismatch,
    NegateUnsigned,
    NullOnNonOption,
    ConditionNotBool,
    BranchTypeMismatch,
    // Declaration conflicts (replaces ReturnTypeMismatch reused as "declaration conflict")
    DuplicateField { name: String, span: Span },
    DuplicateVariant { name: String, span: Span },
    MissingInterfaceMethod { method: String, span: Span },
    // Type mismatches with location
    TypeMismatch { expected: String, found: String, span: Span },
    // Question operator
    QuestionOnNonOptionResult { span: Span },
    QuestionReturnTypeMismatch { span: Span },
    // Generic inference
    GenericArgumentMismatch { expected: String, found: String, span: Span },
    UndeclaredEffect,
    EffectMismatch,
    AwaitOutsideAsync,
    AwaitOnNonHandle,
    InvalidCast,
    QubitNotCopy,
    QuantumNoClone,
    UnsupportedPattern { kind: String },
    MissingCapability,
    UnknownCapability { name: String },
    NonStaticSpawn { binding: String },
    /// `--target` value that this tool cannot produce output for.
    UnsupportedTarget { target: String },
    // General
    IoError(String),
    Io(std::io::Error),
    SerdeJson(serde_json::Error),
    Unicode(String),
    Internal(String),
    // Conformance
    TestFailure { test: String, reason: String },
}

impl fmt::Display for LocError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            LocError::BomForbidden { offset } => write!(f, "L0001_bom_forbidden: BOM at byte offset {}", offset),
            LocError::InvalidUtf8 { byte_offset } => write!(f, "L0002_invalid_utf8: invalid UTF-8 at byte offset {}", byte_offset),
            LocError::NulByte { offset } => write!(f, "L0003_nul_byte: NUL byte at offset {}", offset),
            LocError::ShebangOnlyFirstLine => write!(f, "only the first line may be a shebang"),
            LocError::BidiInIdentifier { offset } => write!(f, "L0200_bidi_in_identifier: bidi control character in identifier at offset {}", offset),
            LocError::BadDigitSeparator { offset } => write!(f, "L0310_bad_digit_separator: invalid digit grouping at offset {}", offset),
            LocError::IntegerOverflow { literal } => write!(f, "L0311_integer_overflow: integer literal {} exceeds width", literal),
            LocError::BadEscape { offset } => write!(f, "L0400_bad_escape: invalid escape sequence at offset {}", offset),
            LocError::InvalidUtf8InString { offset } => write!(f, "L0401_invalid_utf8_in_string: invalid UTF-8 in string at offset {}", offset),
            LocError::UnterminatedComment { offset } => write!(f, "L0500_unterminated_comment: unterminated block comment at offset {}", offset),
            LocError::CommentNestingLimit => write!(f, "L0501_comment_nesting_limit: block comment nesting exceeded"),
            LocError::UnknownLangpack { code } => write!(f, "L0600_unknown_langpack: language pack '{}' not found", code),
            LocError::BadDirective { offset } => write!(f, "L0602_bad_directive: directive must be lowercase at offset {}", offset),
            LocError::MissingPragmaArg => write!(f, "L0603_missing_pragma_arg: pragma missing required argument"),
            LocError::AmbiguousLingua { packs } => write!(f, "L0700_ambiguous_lingua: multiple packs match: {:?}", packs),
            LocError::TabOrUnicodeIndent { line } => write!(f, "L0510_tab_or_unicode_indent: line {} uses non-space indentation", line),
            LocError::UnexpectedIndent { line } => write!(f, "L0511_unexpected_indent: unexpected indent at line {}", line),
            LocError::InconsistentDedent { line } => write!(f, "L0512_inconsistent_dedent: inconsistent dedent at line {}", line),
            LocError::ChainedComparison => write!(f, "L0520_chained_comparison: chained comparisons not allowed"),
            LocError::MisplacedTry => write!(f, "L0521_misplaced_try: ? operator only at statement tail"),
            LocError::MissingThen => write!(f, "L0530_missing_then: then-keyword required after condition"),
            LocError::OnelineBlock => write!(f, "L0531_oneline_block: one-liner bodies not allowed"),
            LocError::EffectsPosition => write!(f, "L0532_effects_position: effects clause in wrong position"),
            LocError::BadGrammarJson { reason } => write!(f, "G0002_bad_grammar_json: {}", reason),
            LocError::KeywordPrefixConflict { phrase1, phrase2 } => write!(f, "G0003_keyword_prefix_conflict: '{}' is prefix of '{}'", phrase1, phrase2),
            LocError::MultiphraseNotDeclared => write!(f, "G0004_multiphrase_not_declared: multiphrasal keyword not declared"),
            LocError::UseAfterMove { binding } => write!(f, "M0101_use_after_move: use of moved binding '{}'", binding),
            LocError::PartialMoveCopy => write!(f, "M0102_partial_move_copy: partial move out of Copy type"),
            LocError::BorrowConflict => write!(f, "M0201/M0202_borrow_conflict: conflicting borrows"),
            LocError::ReborrowConflict { binding } => write!(f, "M0205_reborrow_conflict: cannot use reborrowed variable '{}'", binding),
            LocError::DanglingReference => write!(f, "M0203_dangling_reference: dangling reference"),
            LocError::ReturnLocalRef => write!(f, "M0204_return_local_ref: returning reference to local"),
            LocError::LifetimeMismatch => write!(f, "M0301_lifetime_mismatch: lifetime annotation inconsistent"),
            LocError::LifetimeTransitivity => write!(f, "M0302_lifetime_transitivity: lifetime transitivity violation"),
            LocError::StackOverflow => write!(f, "M0304_stack_overflow: stack overflow"),
            LocError::DoubleDrop => write!(f, "M0401_double_drop: double drop of non-Copy value"),
            LocError::PanicInDrop => write!(f, "M0402_panic_in_drop: panic in drop function"),
            LocError::QubitNotReleased => write!(f, "M0601_qubit_not_released: qubit not measured or released"),
            LocError::QubitAlias => write!(f, "M0602_qubit_alias: qubit aliasing not allowed"),
            LocError::QubitConsumedByMeasure => write!(f, "M0603_qubit_consumed_by_measure: qubit consumed by measure"),
            LocError::EscapingClosure { binding } => write!(f, "M0206_escaping_closure: closure '{}' escapes with borrowed capture", binding),
            LocError::CannotInferGeneric => write!(f, "T0201_cannot_infer_generic: cannot infer generic argument"),
            LocError::BoundNotSatisfied => write!(f, "T0202_bound_not_satisfied: generic bound not satisfied"),
            LocError::InferenceFailed => write!(f, "T0203_inference_failed: type inference failed"),
            LocError::ReturnTypeMismatch { span } => write!(f, "T0204_return_type_mismatch: return type mismatch at {}:{}", span.line, span.column),
            LocError::LiteralTypeMismatch => write!(f, "T0205_literal_type_mismatch: literal type mismatch"),
            LocError::NegateUnsigned => write!(f, "T0206_negate_unsigned: cannot negate unsigned integer"),
            LocError::NullOnNonOption => write!(f, "T0401_null_on_non_option: null on non-Option type"),
            LocError::ConditionNotBool => write!(f, "T0207_condition_not_bool: if condition must be Bool"),
            LocError::BranchTypeMismatch => write!(f, "T0208_branch_type_mismatch: if branches have different types"),
            LocError::DuplicateField { name, span } => write!(f, "T0209_duplicate_field: duplicate field '{}' at {}:{}", name, span.line, span.column),
            LocError::DuplicateVariant { name, span } => write!(f, "T0210_duplicate_variant: duplicate variant '{}' at {}:{}", name, span.line, span.column),
            LocError::MissingInterfaceMethod { method, span } => write!(f, "T0211_missing_interface_method: interface method '{}' not implemented at {}:{}", method, span.line, span.column),
            LocError::TypeMismatch { expected, found, span } => write!(f, "T0212_type_mismatch: expected {}, found {} at {}:{}", expected, found, span.line, span.column),
            LocError::QuestionOnNonOptionResult { span } => write!(f, "T0213_question_on_non_option_result: '?' applied to non-Option/Result at {}:{}", span.line, span.column),
            LocError::QuestionReturnTypeMismatch { span } => write!(f, "T0214_question_return_type_mismatch: '?' return type mismatch at {}:{}", span.line, span.column),
            LocError::GenericArgumentMismatch { expected, found, span } => write!(f, "T0215_generic_argument_mismatch: expected {}, found {} at {}:{}", expected, found, span.line, span.column),
            LocError::UndeclaredEffect => write!(f, "E0501_undeclared_effect: effect not declared in enclosing context"),
            LocError::EffectMismatch => write!(f, "E0101_effect_mismatch: effect mismatch in subtyping"),
            LocError::AwaitOutsideAsync => write!(f, "E0201_await_outside_async: await outside async function"),
            LocError::AwaitOnNonHandle => write!(f, "E0202_await_on_non_handle: await on a value that is not a JoinHandle"),
            LocError::MissingCapability => write!(f, "E0401_missing_capability: capability not granted"),
            LocError::UnknownCapability { name } => write!(f, "E0402_unknown_capability: unknown capability '{}'", name),
            LocError::NonStaticSpawn { binding } => write!(f, "E0301_non_static_spawn: spawned binding '{}' does not live long enough", binding),
            LocError::InvalidCast => write!(f, "T0601_invalid_cast: invalid cast"),
            LocError::QubitNotCopy => write!(f, "T0101_qubit_not_copy: qubit is not Copy"),
            LocError::QuantumNoClone => write!(f, "T0303_quantum_no_clone: quantum type cannot be cloned"),
            LocError::UnsupportedPattern { kind } => {
                write!(f, "T0701_unsupported_pattern: pattern kind '{}' not yet implemented", kind)
            }
            LocError::UnsupportedTarget { target } => {
                write!(f, "unsupported target '{}': loc build/run emits x86_64 only; use the `backends` tool for ARM64, RISC-V or PowerPC, and `wasm` for WebAssembly", target)
            }
            LocError::IoError(msg) => write!(f, "IO error: {}", msg),
            LocError::Io(e) => write!(f, "IO error: {}", e),
            LocError::SerdeJson(e) => write!(f, "JSON error: {}", e),
            LocError::Unicode(msg) => write!(f, "Unicode error: {}", msg),
            LocError::Internal(msg) => write!(f, "internal error: {}", msg),
            LocError::TestFailure { test, reason } => write!(f, "test failure '{}': {}", test, reason),
        }
    }
}

impl LocError {
    /// Short stable error code (e.g. "T0204", "L0001", "G0003").
    /// Returns "E0000" for errors without a dedicated code.
    pub fn code(&self) -> &'static str {
        match self {
            LocError::BomForbidden { .. } => "L0001",
            LocError::InvalidUtf8 { .. } => "L0002",
            LocError::NulByte { .. } => "L0003",
            LocError::ShebangOnlyFirstLine => "L0004",
            LocError::BidiInIdentifier { .. } => "L0200",
            LocError::BadDigitSeparator { .. } => "L0310",
            LocError::IntegerOverflow { .. } => "L0311",
            LocError::BadEscape { .. } => "L0400",
            LocError::InvalidUtf8InString { .. } => "L0401",
            LocError::UnterminatedComment { .. } => "L0500",
            LocError::CommentNestingLimit => "L0501",
            LocError::UnknownLangpack { .. } => "L0600",
            LocError::BadDirective { .. } => "L0602",
            LocError::MissingPragmaArg => "L0603",
            LocError::AmbiguousLingua { .. } => "L0700",
            LocError::TabOrUnicodeIndent { .. } => "L0510",
            LocError::UnexpectedIndent { .. } => "L0511",
            LocError::InconsistentDedent { .. } => "L0512",
            LocError::ChainedComparison => "L0520",
            LocError::MisplacedTry => "L0521",
            LocError::MissingThen => "L0530",
            LocError::OnelineBlock => "L0531",
            LocError::EffectsPosition => "L0532",
            LocError::BadGrammarJson { .. } => "G0002",
            LocError::KeywordPrefixConflict { .. } => "G0003",
            LocError::MultiphraseNotDeclared => "G0004",
            LocError::UseAfterMove { .. } => "M0101",
            LocError::PartialMoveCopy => "M0102",
            LocError::BorrowConflict => "M0201",
            LocError::ReborrowConflict { .. } => "M0205",
            LocError::DanglingReference => "M0203",
            LocError::ReturnLocalRef => "M0204",
            LocError::LifetimeMismatch => "M0301",
            LocError::LifetimeTransitivity => "M0302",
            LocError::StackOverflow => "M0304",
            LocError::DoubleDrop => "M0401",
            LocError::PanicInDrop => "M0402",
            LocError::QubitNotReleased => "M0601",
            LocError::QubitAlias => "M0602",
            LocError::QubitConsumedByMeasure => "M0603",
            LocError::EscapingClosure { .. } => "M0206",
            LocError::CannotInferGeneric => "T0201",
            LocError::BoundNotSatisfied => "T0202",
            LocError::InferenceFailed => "T0203",
            LocError::ReturnTypeMismatch { .. } => "T0204",
            LocError::LiteralTypeMismatch => "T0205",
            LocError::NegateUnsigned => "T0206",
            LocError::NullOnNonOption => "T0401",
            LocError::ConditionNotBool => "T0207",
            LocError::BranchTypeMismatch => "T0208",
            LocError::DuplicateField { .. } => "T0209",
            LocError::DuplicateVariant { .. } => "T0210",
            LocError::MissingInterfaceMethod { .. } => "T0211",
            LocError::TypeMismatch { .. } => "T0212",
            LocError::QuestionOnNonOptionResult { .. } => "T0213",
            LocError::QuestionReturnTypeMismatch { .. } => "T0214",
            LocError::GenericArgumentMismatch { .. } => "T0215",
            LocError::UndeclaredEffect => "E0501",
            LocError::EffectMismatch => "E0101",
            LocError::AwaitOutsideAsync => "E0201",
            LocError::AwaitOnNonHandle => "E0202",
            LocError::MissingCapability => "E0401",
            LocError::UnknownCapability { .. } => "E0402",
            LocError::NonStaticSpawn { .. } => "E0301",
            LocError::InvalidCast => "T0601",
            LocError::QubitNotCopy => "T0101",
            LocError::QuantumNoClone => "T0303",
            LocError::UnsupportedPattern { .. } => "T0701",
            _ => "E0000",
        }
    }

    /// Documentation URL for this error code.
    pub fn docs_url(&self) -> String {
        format!("https://lingua-omnibus.dev/errors/{}", self.code())
    }

    /// Named placeholders for localized error messages (e.g. `{binding}`).
    /// Returns an empty iterator for variants without named fields.
    pub fn params(&self) -> Vec<(String, String)> {
        match self {
            LocError::NonStaticSpawn { binding } => vec![("binding".to_string(), binding.clone())],
            _ => vec![],
        }
    }
}

impl std::error::Error for LocError {}

impl From<std::io::Error> for LocError {
    fn from(e: std::io::Error) -> Self {
        LocError::Io(e)
    }
}

impl From<serde_json::Error> for LocError {
    fn from(e: serde_json::Error) -> Self {
        LocError::SerdeJson(e)
    }
}

pub type LocResult<T> = Result<T, LocError>;