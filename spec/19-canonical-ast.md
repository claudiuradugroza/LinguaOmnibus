SPEC-19: Canonical AST
=====================

Version: 0.1 (Draft)
Status: Draft â€” open for RFC review
Dependencies: spec/00-conventions.md (spec-0.1), spec/02-lexical.md (spec-0.1), spec/03-grammar.md (spec-0.1), spec/06-types.md (spec-0.1)
Applies to: every `.lo` source file, every `loc` implementation (notably `loc dump-ast --canonical`), every `lolsp`/`lofmt`/`lodoc` consumer of the AST, every language pack under `langpacks/`

## 1. Motivation

The core multilingual promise of Lingua Omnibus is that the same program written in different natural languages produces **byte-identical canonical AST** (after stripping `lingua_meta` and normalizing identifiers). This makes `loc dump-ast --canonical` a CI artefact usable for:

* cross-language equivalence checks (GRAM-053),
* reproducible builds (CONV-042),
* tool interoperability (lolsp hover, lofmt formatting, lodoc documentation).

Without a dedicated specification, the shape of the canonical JSON is implementation-defined in `impl/loc/src/main.rs` (`dump_ast_canonical`), which is partial and uses `Stmt`/`Expr` fallback kinds. This document makes the canonical AST normative, complete, and testable.

## 2. Normative specification

### 2.1 Canonical tree model

AST-001. A canonical AST is a rooted, ordered tree whose root is a `File` node. Every node carries a `kind` field and an ordered `children` array. Leaf nodes carry value fields directly; interior nodes carry child nodes in `children`.

AST-002. The child order inside `children` is fixed and language-independent. It reflects source order (declaration order, statement order, operand order, field order, variant order, parameter order). Any two conforming implementations MUST emit identical child order for the same source program.

AST-003. Source locations (`Span`: `byte_offset`, `line`, `column`) are part of the in-memory AST but MUST NOT appear in canonical JSON output. Canonical JSON is source-location-free.

AST-004. The `lingua` field of `File` (ISO code from the `#lingua:` directive) and any pack-specific metadata (`lingua_meta`) MUST be stripped from canonical output. See Â§2.4.

AST-005. Every node kind emitted by a conforming implementation MUST be drawn from the closed list in Â§2.6. Emitting a node kind outside this list is non-conforming (GRAM-050).

### 2.2 JSON serialization rules (GRAM-054)

AST-010. `loc dump-ast --canonical` MUST emit UTF-8 JSON without BOM.

AST-011. JSON object keys MUST be sorted lexicographically (byte order).

AST-012. There MUST be no insignificant whitespace: no spaces after `{`, `:`, `,`, or `]`. Arrays and objects are compact.

AST-013. The output MUST end with exactly one trailing newline (`\n`).

AST-014. Numbers are emitted as their canonical decimal/integer representation (no leading zeros except `0`, floats use `.` as decimal separator, no exponent unless required). Integer literals are emitted as unsigned decimal values; float literals preserve the source value (round-trippable through `f64`).

AST-015. String values are JSON-escaped per RFC 8259 (U+0000â€“U+001F escaped as `\u00XX`, `"` and `\` escaped, Unicode kept as UTF-8).

AST-016. Boolean values are the JSON literals `true` and `false`.

AST-017. The `null` JSON value is used only where a field is explicitly optional and absent (omitted key rather than `null`, unless the schema says otherwise â€” see Â§2.6).

AST-018. The top-level object is the `File` node; its children are the `items` array.

### 2.3 Node kind schema

Each node kind below lists its fields and where they appear in canonical JSON.

#### Declarations

**File** (root)
* `kind` = `"File"`
* `children` = [`Item` â€¦] â€” top-level declarations in source order
* Canonical example: `{"children":[...],"kind":"File"}`

**FunctionDecl**
* `kind` = `"FunctionDecl"`
* `children` = [`name`, `type_params`?, `Params`, `ReturnType`?, `EffectList`?, `Block`] (optional containers omitted when empty/absent)
* Fields emitted directly: `name` (string)

**StructDecl**
* `kind` = `"StructDecl"`
* `children` = [`name`, `type_params`?, `Field` â€¦]
* Fields emitted directly: `name` (string)

**EnumDecl**
* `kind` = `"EnumDecl"`
* `children` = [`name`, `Variant` â€¦]
* Fields emitted directly: `name` (string)

**ConstDecl**
* `kind` = `"ConstDecl"`
* `children` = [`name`, `Type`, `Expr`]
* Fields emitted directly: `name` (string)

**VarDecl**
* `kind` = `"VarDecl"`
* `children` = [`name`, `Type`?, `Expr`?] â€” `Type` omitted if no annotation, `Expr` omitted if no initializer
* Fields emitted directly: `name` (string)

**InterfaceDecl**
* `kind` = `"InterfaceDecl"`
* `children` = [`name`, `FunctionDecl` â€¦ (methods)]
* Fields emitted directly: `name` (string)

**ImplDecl**
* `kind` = `"ImplDecl"`
* `children` = [`target`, `interface`?, `FunctionDecl` â€¦ (methods)]
* Fields emitted directly: `target` (string), `interface` (string, optional)

**Import**
* `kind` = `"Import"`
* `children` = []
* Fields emitted directly: `path` (string), `alias` (string, optional)

**MacroDecl**
* `kind` = `"MacroDecl"`
* `children` = [`name`, `Block`]
* Fields emitted directly: `name` (string)

#### Statements

**Block**
* `kind` = `"Block"`
* `children` = [`Statement` â€¦]

**VarDecl (statement form)**
* Same node kind as declaration VarDecl; `kind` = `"VarDecl"`, `children` = [`name`, `Type`?, `Expr`?]

**ReturnStmt**
* `kind` = `"ReturnStmt"`
* `children` = [`Expr`?] â€” omitted when no value

**ExprStmt**
* `kind` = `"ExprStmt"`
* `children` = [`Expr`]

**IfStmt**
* `kind` = `"IfStmt"`
* `children` = [`Expr` (cond), `Block` (then), `Block`? (else)] â€” else omitted when absent

**WhileStmt**
* `kind` = `"WhileStmt"`
* `children` = [`Expr` (cond), `Block` (body)]

**MatchStmt**
* `kind` = `"MatchStmt"`
* `children` = [`Expr` (scrutinee), `MatchArm` â€¦]

**BreakStmt**
* `kind` = `"BreakStmt"`
* `children` = []

**ContinueStmt**
* `kind` = `"ContinueStmt"`
* `children` = []

**AsmStmt**
* `kind` = `"AsmStmt"`
* `children` = []
* Fields emitted directly: `code` (string)

**PassStmt**
* `kind` = `"PassStmt"`
* `children` = []

#### Expressions

**Literal**
* `kind` = `"Literal"`
* `children` = []
* Fields emitted directly: `lit_kind` (one of `int`, `float`, `string`, `bool`, `char`, `byte`), `value` (JSON-appropriate)

**Ident**
* `kind` = `"Ident"`
* `children` = []
* Fields emitted directly: `name` (string â€” the raw identifier text, NOT the keyword slot)

**BinaryOp**
* `kind` = `"BinaryOp"`
* `children` = [`Expr` (left), `Expr` (right)]
* Fields emitted directly: `op` (string â€” canonical ASCII operator: `+`, `-`, `*`, `/`, `%`, `==`, `!=`, `<`, `>`, `<=`, `>=`, `&&`, `||`, `&`, `|`, `^`, `<<`, `>>`)

**UnaryOp**
* `kind` = `"UnaryOp"`
* `children` = [`Expr` (operand)]
* Fields emitted directly: `op` (string â€” `-`, `!`, `~`)

**Call**
* `kind` = `"Call"`
* `children` = [`Expr` (callee), `Expr` â€¦ (args)]

**Cast**
* `kind` = `"Cast"`
* `children` = [`Expr`, `Type`]
* Fields emitted directly: `target_type` (string â€” LIR type name, see `Type::lir_name`)

**Index**
* `kind` = `"Index"`
* `children` = [`Expr` (object), `Expr` (index)]

**FieldAccess**
* `kind` = `"FieldAccess"`
* `children` = [`Expr` (object)]
* Fields emitted directly: `field` (string)

**MethodCall**
* `kind` = `"MethodCall"`
* `children` = [`Expr` (receiver), `Expr` â€¦ (args)]
* Fields emitted directly: `method` (string)

**IfExpr**
* `kind` = `"IfExpr"`
* `children` = [`Expr` (cond), `Expr` (then), `Expr` (else)]

**MatchExpr**
* `kind` = `"MatchExpr"`
* `children` = [`Expr` (scrutinee), `MatchArm` â€¦]

**ArrayLit**
* `kind` = `"ArrayLit"`
* `children` = [`Expr` â€¦]

**MapLit**
* `kind` = `"MapLit"`
* `children` = [`Expr` (key), `Expr` (value)] pairs â€” even number of children, key then value

**TupleLit**
* `kind` = `"TupleLit"`
* `children` = [`Expr` â€¦]

**StructLit**
* `kind` = `"StructLit"`
* `children` = [`FieldInit` â€¦]

**Closure**
* `kind` = `"Closure"`
* `children` = [`Param` â€¦, `Block` or `Expr` (body)]

**AwaitExpr**
* `kind` = `"AwaitExpr"`
* `children` = [`Expr`]

**SpawnExpr**
* `kind` = `"SpawnExpr"`
* `children` = [`Block` or `Closure`]


#### Types

**PrimType**
* `kind` = `"PrimType"`
* `children` = []
* Fields emitted directly: `name` (string â€” canonical type name: `i8`, `i16`, `i32`, `i64`, `i128`, `u8`â€¦`u128`, `f32`, `f64`, `bool`, `char`, `byte`, `unit`, `string`, `qubit`, `qreg`, `qcircuit`, `qstate`, `vec_f32x4`, â€¦)

**OptionT**
* `kind` = `"OptionT"`
* `children` = [`Type`]

**ResultT**
* `kind` = `"ResultT"`
* `children` = [`Type` (ok), `Type` (err)]

**MapT**
* `kind` = `"MapT"`
* `children` = [`Type` (key), `Type` (value)]

**ArrayT**
* `kind` = `"ArrayT"`
* `children` = [`Type`]

**TupleT**
* `kind` = `"TupleT"`
* `children` = [`Type` â€¦]

**FunctionT**
* `kind` = `"FunctionT"`
* `children` = [`Type` â€¦ (args), `Type` (ret)]

**PathT**
* `kind` = `"PathT"`
* `children` = []
* Fields emitted directly: `name` (string â€” user type path)

**GenericT**
* `kind` = `"GenericT"`
* `children` = []
* Fields emitted directly: `name` (string â€” type parameter name)

**RefT**
* `kind` = `"RefT"`
* `children` = [`Type`]

**MutRefT**
* `kind` = `"MutRefT"`
* `children` = [`Type`]

#### Patterns

**IdentPattern**
* `kind` = `"IdentPattern"`
* `children` = []
* Fields emitted directly: `name` (string)

**LiteralPattern**
* `kind` = `"LiteralPattern"`
* `children` = []
* Fields emitted directly: `lit_kind` (string), `value` (JSON-appropriate)

**StructPattern**
* `kind` = `"StructPattern"`
* `children` = [`FieldPattern` â€¦]

**TuplePattern**
* `kind` = `"TuplePattern"`
* `children` = [`Pattern` â€¦]

**WildcardPattern**
* `kind` = `"WildcardPattern"`
* `children` = []

#### Supporting nodes (not first-class, but required by schema)

**Param**
* `kind` = `"Param"`
* `children` = [`Type`]
* Fields emitted directly: `name` (string)

**Params** (container)
* `kind` = `"Params"`
* `children` = [`Param` â€¦]

**Field**
* `kind` = `"Field"`
* `children` = [`Type`]
* Fields emitted directly: `name` (string)

**Variant**
* `kind` = `"Variant"`
* `children` = [`Type` â€¦ (args)]
* Fields emitted directly: `name` (string)

**ReturnType** (container)
* `kind` = `"ReturnType"`
* `children` = [`Type`]

**EffectList** (container)
* `kind` = `"EffectList"`
* `children` = [`Effect` â€¦]

**Effect**
* `kind` = `"Effect"`
* `children` = []
* Fields emitted directly: `name` (string â€” `io`, `database`, `network`, `filesystem`, `quantum`, or custom)

**TypeParams** (container)
* `kind` = `"TypeParams"`
* `children` = [`GenericParam` â€¦]

**GenericParam**
* `kind` = `"GenericParam"`
* `children` = []
* Fields emitted directly: `name` (string), `bound` (string, optional)

**MatchArm**
* `kind` = `"MatchArm"`
* `children` = [`Pattern`, `Expr` (body)]

**FieldInit**
* `kind` = `"FieldInit"`
* `children` = [`Expr`]
* Fields emitted directly: `name` (string)

**FieldPattern**
* `kind` = `"FieldPattern"`
* `children` = [`Pattern`]
* Fields emitted directly: `name` (string)

### 2.4 lingua_meta stripping (GRAM-053)

AST-020. Before serialization, the implementation MUST strip from the `File` node:
* the `lingua` field;
* any `span` / source-location fields on every node;
* any pack-specific annotations (e.g. original keyword text used for a slot).

AST-021. After stripping, two `.lo` files `A` and `B` that differ only in their `#lingua:` directive and in the pack that produced them MUST produce structurally identical canonical ASTs: same node kinds, same children, same order, same field values (identifiers and literals normalized per Â§2.5).

AST-022. The canonical JSON of `A` and `B` MUST be byte-identical (GRAM-054 serialization).

### 2.5 Identifier and literal normalization

AST-030. Identifiers are emitted as their raw source text (e.g. `variabilÄƒ`, `é–¢æ•°`, `myVar`). The compiler does NOT translate identifiers to English in the canonical AST; language-neutrality is achieved because the structure and keyword slots are pack-independent.

AST-031. Keywords are canonicalized to keyword slots by the lexer (SPEC-01 Â§2.5) before parsing, so the AST never contains natural-language keyword words â€” only node kinds derived from slots (e.g. `KW_FUNCTION` â†’ `FunctionDecl`, `KW_IF` â†’ `IfStmt`).

AST-032. Unicode operator surface forms (â‰¤, â‰¥, â‰ , â€¦) are canonicalized to ASCII tokens (LEX-051 / GRAM-004) before parsing, so `BinaryOp.op` is always the ASCII form (e.g. `<=`, not `â‰¤`).

AST-033. Numeric literals are emitted in canonical form: integers as decimal digits, floats with `.` decimal separator. Digit separators (`1_000`) are removed (LEX-060).

AST-034. String and char literals are emitted with their Unicode content preserved (UTF-8), JSON-escaped per AST-015.

### 2.6 Closed node-kind list (normative)

AST-040. The complete, closed list of node kinds permitted at spec-0.1 is:

| Category | Kinds |
|----------|-------|
| Root | `File` |
| Declarations | `FunctionDecl`, `StructDecl`, `EnumDecl`, `ConstDecl`, `VarDecl`, `InterfaceDecl`, `ImplDecl`, `Import`, `MacroDecl` |
| Statements | `Block`, `ReturnStmt`, `ExprStmt`, `IfStmt`, `WhileStmt`, `MatchStmt`, `BreakStmt`, `ContinueStmt`, `AsmStmt`, `PassStmt` |
| Expressions | `Literal`, `Ident`, `BinaryOp`, `UnaryOp`, `Call`, `Cast`, `Index`, `FieldAccess`, `MethodCall`, `IfExpr`, `MatchExpr`, `ArrayLit`, `MapLit`, `TupleLit`, `StructLit`, `Closure`, `AwaitExpr`, `SpawnExpr` |
| Types | `PrimType`, `OptionT`, `ResultT`, `MapT`, `ArrayT`, `TupleT`, `FunctionT`, `PathT`, `GenericT`, `RefT`, `MutRefT` |
| Patterns | `IdentPattern`, `LiteralPattern`, `StructPattern`, `TuplePattern`, `WildcardPattern` |
| Supporting | `Param`, `Params`, `Field`, `Variant`, `ReturnType`, `EffectList`, `Effect`, `TypeParams`, `GenericParam`, `MatchArm`, `FieldInit`, `FieldPattern` |

AST-041. The fallback kinds `Stmt` and `Expr` used by early drafts of `dump_ast_canonical` are **not** canonical node kinds and MUST NOT be emitted by a conforming implementation.

### 2.7 Canonical output example

For all three of the following (EN, RO, JA) â€” differing only in `#lingua:` and keyword words â€” the canonical JSON (lingua_meta stripped) is byte-identical:

```
#lingua: EN
function fib(n: int32) returns int32:
    if n <= 1 then:
        return n
    else:
        return fib(n - 1) + fib(n - 2)
```

Canonical output:

```json
{"children":[{"children":[{"children":[{"children":[{"kind":"Literal","lit_kind":"int","value":1}],"kind":"Ident","name":"n"}],"kind":"ReturnType"}],"kind":"FunctionDecl","name":"fib","children_body":[]}]
```

*(The full tree follows the schema in Â§2.6: `IfStmt` â†’ `BinaryOp`(`<=`) â†’ then/else blocks, etc.)*

The Japanese and Romanian variants produce the same tree because the reference grammar is over slots (Â§2.4 of SPEC-02), and the pack only substitutes strings for slots.

## 3. Conformance tests

Minimum required at spec-0.1. Every file carries a `# covers: AST-NNN` header per CONV-013.

| Rule | Test path |
|------|-----------|
| AST-001 â€¦ AST-005 (tree model, root, stripping) | conformance/ast/001/file_shape.lo |
| AST-010 â€¦ AST-018 (JSON serialization) | conformance/ast/002/json_format.lo |
| AST-020 â€¦ AST-022 (lingua_meta stripping) | conformance/ast/003/en_ro_ja_parity.lo |
| AST-030 â€¦ AST-034 (normalization) | conformance/ast/004/operators_literals.lo |
| AST-040 â€¦ AST-041 (closed kind list) | conformance/ast/005/closed_kinds.lo |
| All (end-to-end canonical dump) | conformance/ast/006/dump_canonical.lo |

Each test file MUST compile with `loc check` and `loc dump-ast --canonical` MUST produce byte-identical output across EN/RO/FR/AR/ZH/RU/JA variants.

## 4. Interactions with other sections

SPEC-00: AST rules reify the `AST` prefix (CONV-020). AST-041's closed-kind list is testable and versioned.

SPEC-01: LEX-051 (operator canonicalization) feeds AST-032. LEX-060 (numeric literals) feeds AST-033.

SPEC-02: GRAM-053 (AST identity) and GRAM-054 (canonical JSON) are operationalized here. GRAM-050 (closed kinds) references AST-040/AST-041.

SPEC-03: Type nodes (`PrimType`, `OptionT`, â€¦) mirror SPEC-03's `Type` enum exactly.

SPEC-15 (LIR): LIR is generated from the canonical AST; type annotations in LIR MUST match SPEC-14 type nodes exactly.

SPEC-09 (TOOL): `loc dump-ast --canonical` (TOOL-006) implements this spec. lolsp hover/definition consume the canonical AST structure; lofmt consumes it for formatting; lodoc consumes it for documentation.

## 5. Open questions

Q1. Should `Span` survive into canonical JSON under a `--keep-spans` flag for IDE tooling? Proposal: no at spec-0.1; spans are implementation-internal.

Q2. Should `MapLit` children be ordered keyâ†’value always, or should the implementation sort keys? Proposal: always source order (key then value), no sorting â€” sorting would break round-trip fidelity.

Q3. Are `Closure` and `SpawnExpr` stable at spec-0.1 given async lowering is synchronous? Proposal: keep in the kind list but mark as "may be lowered away by backends"; canonical AST still emits them.

Q4. `int128`/`uint128` PrimType names (`i128`, `u128`) â€” target-dependent availability. Proposal: keep in the kind list; backends may reject with explicit error.

## 6. Change log

| Version | Date | Summary |
|---------|------|---------|
| 0.1 | 2026-12-08 | Initial draft. Defines canonical tree model, JSON serialization (GRAM-054), closed node-kind list, lingua_meta stripping (GRAM-053), normalization rules, conformance test mapping. |

End of SPEC-14 (spec-0.1).

