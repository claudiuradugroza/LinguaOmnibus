# SPEC-01: Canonical AST (Abstract Syntax Tree)

Version: 0.1 (Draft)
Status: Draft â€” open for RFC review
Dependencies: spec/00-conventions.md (spec-0.1), spec/02-lexical.md (spec-0.1)
Applies to: every `.lo` source file, every `loc` implementation (notably `loc dump-ast --canonical`), every `lolsp`/`lofmt`/`lodoc` consumer of the AST, every language pack under `langpacks/`

## 1. Motivation

The core multilingual promise of Lingua Omnibus is that the same program written in different natural languages produces the **same canonical AST structure**, regardless of which keywords are used. `fn main() returns Unit:` in English and `funcÈ›ie main() returneazÄƒ Unit:` in Romanian must produce byte-identical canonical AST JSON (after normalizing string literals and stripping language-pack metadata).

Without a dedicated specification, the shape of the canonical AST is implementation-defined in `impl/loc/src/main.rs` (`dump_ast_canonical`), which is partial and uses `Stmt`/`Expr` fallback variants. This document makes the canonical AST **normative, complete, and testable**.

## 2. Normative specification

### AST-001. Canonical tree model

A canonical AST is a rooted, ordered tree whose root is a `File` node. Every node carries a `kind` field and an ordered `children` array. Leaf nodes carry value fields directly; interior nodes carry child nodes in `children`.

### AST-002. Child order

The child order inside `children` is **fixed and language-independent**. It reflects source order: declaration order, statement order, operand order, field order, variant order, parameter order. Any two conforming implementations MUST emit identical child order for the same source program.

### AST-003. Source locations

Source locations (`Span`: `byte_offset`, `line`, `column`) are part of the in-memory AST but **MUST NOT** appear in canonical JSON output. Canonical JSON is source-location-free.

### AST-004. Language metadata stripping

The `lingua` field of `File` (ISO code from the `#lingua:` directive) and any pack-specific metadata (`lingua_meta`) **MUST be stripped** from canonical output. See Â§2.4.

### AST-005. Node kind enumeration

Every node kind emitted by a conforming implementation MUST be drawn from the closed list in Â§2.6. Emitting a node kind outside this list is non-conforming (GRAM-050).

### AST-006. JSON serialization (GRAM-054)

`loc dump-ast --canonical` MUST emit UTF-8 JSON without BOM.

### AST-007. JSON object keys

JSON object keys MUST be sorted lexicographically (byte order).

### AST-008. JSON whitespace

There MUST be no insignificant whitespace: no spaces after `{`, `:`, `,`, or `]`. Arrays and objects are compact.

### AST-009. Final newline

The output MUST end with exactly one trailing newline (`\n`).

### AST-010. Number representation

Numbers are emitted as their canonical decimal/integer representation:
- No leading zeros except `0`.
- Floats use `.` as decimal separator.
- Integer literals are emitted as unsigned decimal values.
- Float literals preserve the source value (round-trippable through `f64`).

### AST-011. String escaping

String values are JSON-escaped per RFC 8259 (U+0000â€“U+001F escaped as `\u00XX`, `"` and `\` escaped, Unicode kept as UTF-8).

### AST-012. Booleans

Boolean values are the JSON literals `true` and `false`.

### AST-013. Null

The `null` JSON value is used only where a field is explicitly optional and absent (omitted key rather than `null`, unless the schema says otherwise â€” see Â§2.6).

### AST-014. Root structure

The top-level object is the `File` node; its children are the `items` array.

## 2.6 Node kind schema

Each node kind below lists its fields and where they appear in canonical JSON.

### Declarations

#### `File` (root)

| Field | Type | Description |
|-------|------|-------------|
| `kind` | `"File"` | |
| `items` | `Item[]` | Top-level items: `FnDecl`, `StructDecl`, `EnumDecl`, `InterfaceDecl`, `ImplDecl`, `ConstDecl`, `VarDecl`, `Import`, `MacroDecl` |

#### `FunctionDecl`

| Field | Type | Description |
|-------|------|-------------|
| `kind` | `"FunctionDecl"` | |
| `name` | `String` | Function name |
| `params` | `Param[]` | Ordered parameters |
| `ret` | `Type` | Return type |
| `effects` | `Effect[]` | Declared effects (`[IO]`, `[DATABASE]`, etc.) |
| `body` | `Block` | Function body |

#### `StructDecl`

| Field | Type | Description |
|-------|------|-------------|
| `kind` | `"StructDecl"` | |
| `name` | `String` | Struct name |
| `fields` | `Field[]` | Ordered fields |

#### `EnumDecl`

| Field | Type | Description |
|-------|------|-------------|
| `kind` | `"EnumDecl"` | |
| `name` | `String` | Enum name |
| `variants` | `Variant[]` | Ordered variants |

#### `InterfaceDecl`

| Field | Type | Description |
|-------|------|-------------|
| `kind` | `"InterfaceDecl"` | |
| `name` | `String` | Interface name |
| `methods` | `FnDecl[]` | Method declarations |

#### `ImplDecl`

| Field | Type | Description |
|-------|------|-------------|
| `kind` | `"ImplDecl"` | |
| `target` | `String` | Target type name |
| `methods` | `FnDecl[]` | Implemented methods |

#### `ConstDecl`

| Field | Type | Description |
|-------|------|-------------|
| `kind` | `"ConstDecl"` | |
| `name` | `String` | Constant name |
| `ty` | `Type` | Constant type |
| `value` | `Expr` | Constant value |

#### `VarDecl`

| Field | Type | Description |
|-------|------|-------------|
| `kind` | `"VarDecl"` | |
| `name` | `String` | Variable name |
| `ty` | `Type` | Variable type |
| `value` | `Expr` | Initializer value |

#### `Import`

| Field | Type | Description |
|-------|------|-------------|
| `kind` | `"Import"` | |
| `path` | `String` | Import path |
| `alias` | `String \| null` | Optional alias |

#### `MacroDecl`

| Field | Type | Description |
|-------|------|-------------|
| `kind` | `"MacroDecl"` | |
| `name` | `String` | Macro name |
| `params` | `String[]` | Parameter names |
| `body` | `Block` | Macro body |

### Statements

#### `Block`

| Field | Type | Description |
|-------|------|-------------|
| `kind` | `"Block"` | |
| `stmts` | `Stmt[]` | Ordered statements |

#### `ExprStmt`

| Field | Type | Description |
|-------|------|-------------|
| `kind` | `"ExprStmt"` | |
| `expr` | `Expr` | Expression statement |

#### `AssignStmt`

| Field | Type | Description |
|-------|------|-------------|
| `kind` | `"AssignStmt"` | |
| `target` | `Expr` | Assignment target (usually `Ident`) |
| `value` | `Expr` | Assigned value |

#### `IfStmt`

| Field | Type | Description |
|-------|------|-------------|
| `kind` | `"IfStmt"` | |
| `cond` | `Expr` | Condition expression |
| `then` | `Block` | Then block |
| `else_` | `Block \| null` | Else block (optional) |

#### `WhileStmt`

| Field | Type | Description |
|-------|------|-------------|
| `kind` | `"WhileStmt"` | |
| `cond` | `Expr` | Condition expression |
| `body` | `Block` | Loop body |

#### `MatchStmt`

| Field | Type | Description |
|-------|------|-------------|
| `kind` | `"MatchStmt"` | |
| `cond` | `Expr` | Match subject expression |
| `arms` | `MatchArm[]` | Ordered match arms |

#### `ReturnStmt`

| Field | Type | Description |
|-------|------|-------------|
| `kind` | `"ReturnStmt"` | |
| `expr` | `Expr \| null` | Returned value (`null` for `ret unit`) |

#### `BreakStmt`

| Field | Type | Description |
|-------|------|-------------|
| `kind` | `"BreakStmt"` | |

#### `ContinueStmt`

| Field | Type | Description |
|-------|------|-------------|
| `kind` | `"ContinueStmt"` | |

### Expressions

#### `Ident`

| Field | Type | Description |
|-------|------|-------------|
| `kind` | `"Ident"` | |
| `name` | `String` | Identifier name |

#### `Literal`

| Field | Type | Description |
|-------|------|-------------|
| `kind` | `"Literal"` | |
| `value` | `string \| number \| boolean \| null` | Literal value |

#### `CallExpr`

| Field | Type | Description |
|-------|------|-------------|
| `kind` | `"CallExpr"` | |
| `callee` | `Expr` | Callee expression |
| `args` | `Expr[]` | Argument expressions |

#### `BinaryOp`

| Field | Type | Description |
|-------|------|-------------|
| `kind` | `"BinaryOp"` | |
| `op` | `String` | Operator (`+`, `-`, `*`, `/`, `%`, `==`, `!=`, `<`, `<=`, `>`, `>=`, `and`, `or`, etc.) |
| `left` | `Expr` | Left operand |
| `right` | `Expr` | Right operand |

#### `UnaryOp`

| Field | Type | Description |
|-------|------|-------------|
| `kind` | `"UnaryOp"` | |
| `op` | `String` | Operator (`-`, `!`, `~`, etc.) |
| `operand` | `Expr` | Operand expression |

#### `IndexExpr`

| Field | Type | Description |
|-------|------|-------------|
| `kind` | `"IndexExpr"` | |
| `object` | `Expr` | Indexed object |
| `index` | `Expr` | Index expression |

#### `FieldAccess`

| Field | Type | Description |
|-------|------|-------------|
| `kind` | `"FieldAccess"` | |
| `object` | `Expr` | Object expression |
| `field` | `String` | Field name |

#### `AwaitExpr`

| Field | Type | Description |
|-------|------|-------------|
| `kind` | `"AwaitExpr"` | |
| `operand` | `Expr` | Awaited expression |

#### `SpawnExpr`

| Field | Type | Description |
|-------|------|-------------|
| `kind` | `"SpawnExpr"` | |
| `body` | `Block` | Spawned block |

### Patterns

#### `Pattern::Literal`

| Field | Type | Description |
|-------|------|-------------|
| `kind` | `"Pattern::Literal"` | |
| `value` | `Literal` | Literal value |

#### `Pattern::Ident`

| Field | Type | Description |
|-------|------|-------------|
| `kind` | `"Pattern::Ident"` | |
| `name` | `String` | Binding name |

#### `Pattern::Wildcard`

| Field | Type | Description |
|-------|------|-------------|
| `kind` | `"Pattern::Wildcard"` | |

#### `Pattern::Or`

| Field | Type | Description |
|-------|------|-------------|
| `kind` | `"Pattern::Or"` | |
| `patterns` | `Pattern[]` | Ordered alternatives |

### Match Arms

#### `MatchArm`

| Field | Type | Description |
|-------|------|-------------|
| `kind` | `"MatchArm"` | |
| `pattern` | `Pattern` | Match pattern |
| `guard` | `Expr \| null` | Optional guard condition |
| `body` | `Block` | Arm body |

### Types

#### `Type::Int8` â€¦ `Type::Int128`

| Field | Type | Description |
|-------|------|-------------|
| `kind` | `"Type::Int8"` â€¦ `"Type::Int128"` | |

#### `Type::UInt8` â€¦ `Type::UInt128`

| Field | Type | Description |
|-------|------|-------------|
| `kind` | `"Type::UInt8"` â€¦ `"Type::UInt128"` | |

#### `Type::F32`

| Field | Type | Description |
|-------|------|-------------|
| `kind` | `"Type::F32"` | |

#### `Type::F64`

| Field | Type | Description |
|-------|------|-------------|
| `kind` | `"Type::F64"` | |

#### `Type::Bool`

| Field | Type | Description |
|-------|------|-------------|
| `kind` | `"Type::Bool"` | |

#### `Type::Char`

| Field | Type | Description |
|-------|------|-------------|
| `kind` | `"Type::Char"` | |

#### `Type::Byte`

| Field | Type | Description |
|-------|------|-------------|
| `kind` | `"Type::Byte"` | |

#### `Type::Unit`

| Field | Type | Description |
|-------|------|-------------|
| `kind` | `"Type::Unit"` | |

#### `Type::Str`

| Field | Type | Description |
|-------|------|-------------|
| `kind` | `"Type::Str"` | |

#### `Type::Qubit`

| Field | Type | Description |
|-------|------|-------------|
| `kind` | `"Type::Qubit"` | |

#### `Type::Vec<N>`

| Field | Type | Description |
|-------|------|-------------|
| `kind` | `"Type::Vec<N>"` | `N` is `4`, `8`, etc. |

#### `Type::Array<T, N>`

| Field | Type | Description |
|-------|------|-------------|
| `kind` | `"Type::Array<T, N>"` | `T` is element type, `N` is length |

#### `Type::Map<K, V>`

| Field | Type | Description |
|-------|------|-------------|
| `kind` | `"Type::Map<K, V>"` | `K` is key type, `V` is value type |

#### `Type::Option<T>`

| Field | Type | Description |
|-------|------|-------------|
| `kind` | `"Type::Option<T>"` | `T` is element type |

#### `Type::Result<T, E>`

| Field | Type | Description |
|-------|------|-------------|
| `kind` | `"Type::Result<T, E>"` | `T` is success type, `E` is error type |

#### `Type::Function<T..., R>`

| Field | Type | Description |
|-------|------|-------------|
| `kind` | `"Type::Function<T..., R>"` | `T...` are parameter types, `R` is return type |

### Effects

#### `Effect::IO`

| Field | Type | Description |
|-------|------|-------------|
| `kind` | `"Effect::IO"` | |

#### `Effect::DATABASE`

| Field | Type | Description |
|-------|------|-------------|
| `kind` | `"Effect::DATABASE"` | |

#### `Effect::NETWORK`

| Field | Type | Description |
|-------|------|-------------|
| `kind` | `"Effect::NETWORK"` | |

#### `Effect::FILESYSTEM`

| Field | Type | Description |
|-------|------|-------------|
| `kind` | `"Effect::FILESYSTEM"` | |

#### `Effect::QUANTUM`

| Field | Type | Description |
|-------|------|-------------|
| `kind` | `"Effect::QUANTUM"` | |

## 3. Cross-language invariance

**Claim:** the same program written with English, Romanian, French, Arabic, Chinese, Russian, or Japanese keywords produces the same canonical AST shape and the same LIR structure.

### Example 1: Hello World

**English:**
```lo
#lingua: EN
function main() returns Unit:
    print("Hello, world!")
    return ()
```

**Romanian:**
```lo
#lingua: RO
funcÈ›ie main() returneazÄƒ Unit:
    print("Salut, lume!")
    returneazÄƒ ()
```

**Arabic:**
```lo
#lingua: AR
Ø¯Ø§Ù„Ø© main() ÙŠÙØ±Ø¬Ø¹ ÙˆØ­Ø¯Ø©:
    print("Ù…Ø±Ø­Ø¨Ø§ØŒ Ø§Ù„Ø¹Ø§Ù„Ù…!")
    Ø¥Ø±Ø¬Ø§Ø¹ ()
```

**Chinese:**
```lo
#lingua: ZH
å‡½æ•° main() è¿”å›žç±»åž‹ å•ä½:
    print("ä½ å¥½ï¼Œä¸–ç•Œï¼")
    è¿”å›ž ()
```

**Canonical AST (all four produce identical JSON):**

```json
{
  "kind": "File",
  "items": [
    {
      "kind": "FunctionDecl",
      "name": "main",
      "params": [],
      "ret": { "kind": "Type::Unit" },
      "effects": [],
      "body": {
        "kind": "Block",
        "stmts": [
          {
            "kind": "ExprStmt",
            "expr": {
              "kind": "CallExpr",
              "callee": { "kind": "Ident", "name": "print" },
              "args": [
                { "kind": "Literal", "value": "Hello, world!" }
              ]
            }
          },
          {
            "kind": "ReturnStmt",
            "expr": null
          }
        ]
      }
    }
  ]
}
```

**Key invariant:** the `lingua` field is stripped, `funcÈ›ie` maps to `FunctionDecl`, `returneazÄƒ` maps to `ReturnStmt`, string literals preserve their original content (the string content itself is not normalizedâ€”only structure is).

### Example 2: If/else

**English:**
```lo
#lingua: EN
function abs(x: int32) returns int32:
    if x < 0 then:
        return -x
    else:
        return x
```

**French:**
```lo
#lingua: FR
function abs(x: int32) returns int32:
    if x < 0 then:
        return -x
    else:
        return x
```

**Canonical AST:**
```json
{
  "kind": "File",
  "items": [
    {
      "kind": "FunctionDecl",
      "name": "abs",
      "params": [
        { "kind": "Type::Int32", "name": "x" }
      ],
      "ret": { "kind": "Type::Int32" },
      "effects": [],
      "body": {
        "kind": "Block",
        "stmts": [
          {
            "kind": "IfStmt",
            "cond": {
              "kind": "BinaryOp",
              "op": "<",
              "left": { "kind": "Ident", "name": "x" },
              "right": { "kind": "Literal", "value": 0 }
            },
            "then": {
              "kind": "Block",
              "stmts": [
                {
                  "kind": "ReturnStmt",
                  "expr": {
                    "kind": "UnaryOp",
                    "op": "-",
                    "operand": { "kind": "Ident", "name": "x" }
                  }
                }
              ]
            },
            "else_": {
              "kind": "Block",
              "stmts": [
                {
                  "kind": "ReturnStmt",
                  "expr": { "kind": "Ident", "name": "x" }
                }
              ]
            }
          }
        ]
      }
    }
  ]
}
```

## 3. What is NOT part of the AST

- **Language pack name** â€” stripped (`lingua_meta` removed).
- **Source spans** â€” stripped (`Span` fields removed).
- **Comments** â€” not represented in AST.
- **Whitespace/indentation** â€” not represented (structure is explicit via `Block`).
- **Keyword spelling** â€” `funcÈ›ie`, `function`, `function` all map to `FunctionDecl`.

## 4. Testing

Every rule in this specification carries a stable identifier (AST-001 through AST-014). Conformance tests in `tests/conformance/lex/`, `tests/conformance/gram/`, and `tests/conformance/type/` must verify that:

1. The same program in different languages produces byte-identical canonical AST JSON.
2. Rejected programs produce identical rejection reasons across languages.
3. The JSON serialization rules (sorted keys, compact whitespace, trailing newline) are strictly followed.

A negative test that passes in English must also pass in Romanian, French, Arabic, and Chinese with the same error code.

## 5. What is NOT claimed

1. **Byte-identical machine code** across languages or backends. Only normalized LIR structure and supported-core behavior are verified.
2. **Complete type checking**. The type system in SPEC-03 is partial; some type errors may not be caught.
3. **Full quantum semantics**. Quantum effects are simulated deterministically; shot sampling and noise are not modeled.
4. **Async/await/spawn as real concurrency**. These use synchronous lowering; `spawn` runs immediately and returns a completed handle.

