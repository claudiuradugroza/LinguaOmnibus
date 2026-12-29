# SPEC-04: Type System & Effects

Version: 0.1 (Draft)
Status: Draft â€” open for RFC review
Dependencies: spec/00-conventions.md (spec-0.1), spec/02-lexical.md (spec-0.1), spec/01-ast.md (spec-0.1)
Applies to: every `.lo` source file, every `loc` type-checker implementation, every `lolsp`/`lofmt`/`lodoc` consumer of the AST, every language pack under `langpacks/`

## 1. Motivation

The type system is where SPEC-01's lexical surface and SPEC-02's grammar acquire meaning. It must be precise enough that any two conforming implementations accept or reject the same programs, and it must support linear types for quantum resources (no-cloning at the type level). Every type rule carries a stable identifier (TYPE-001 through TYPE-030+) and is mapped to at least one conformance test.

This document defines:
- Scalar, composite, and quantum types
- Effect declarations and enforcement (`[IO]`, `[DATABASE]`, `[NETWORK]`, `[FILESYSTEM]`, `[QUANTUM]`)
- Ownership and borrow checking (`Owned`, `Moved`, `MutBorrowed`, `Reborrowed`)
- Type inference rules and effect mismatch rejection

## 2. Normative specification

### 2.1 Primitive types

**TYPE-001.** Primitive integers MUST have exact bit widths: `i8`, `int8`, `i16`, `int16`, `i32`, `int32`, `i64`, `int64`, `i128`, `int128` and `u8`, `uint8`, `u16`, `uint16`, `u32`, `uint32`, `u64`, `uint64`, `u128`, `uint128`. The keyword for each is the pack's `TY_INT` slot qualified by width.

**TYPE-002.** Primitive floating-point types MUST be `f32` and `f64`, IEEE 754 binary32 and binary64 respectively. The keyword for each is the pack's `TY_FLOAT` slot qualified by width.

**TYPE-003.** `KW_BOOL` MUST be a 1-byte type with exactly two values: `true` and `false`.

**TYPE-004.** `KW_CHAR` MUST be a 4-byte UTF-32 code point (one Unicode scalar value).

**TYPE-005.** `KW_BYTE` MUST be a 1-byte unsigned integer (`u8`).

**TYPE-006.** `KW_UNIT` MUST be a zero-sized type with exactly one value: `unit` (also written `()`). It is the default return type (GRAM-037).

**TYPE-007.** `KW_STRING` MUST be a UTF-8 encoded, growable string type. `string` literals are delimited by `"` (LEX-070).

**TYPE-008.** `KW_QUBIT` MUST be a linear type: exactly one owner, no implicit `Copy`, no implicit `Clone`. Copying a qubit MUST be rejected with error `TYPE-010_qubit_not_copy`.

**TYPE-009.** `KW_QREG<N>` MUST be a fixed-size register of `N` qubits, where `N` is a positive integer literal. `QREG` is linear.

**TYPE-010.** `KW_QCIRCUIT` and `KW_QSTATE` MUST be linear types; no implicit duplication.

**TYPE-011.** All primitive types MUST be declared in the active language pack's types mapping `TY_*` slots to natural-language names (CONV-060).

### 2.2 Composite types

**TYPE-012.** Tuple types are written `(T1, T2, ..., Tn)`. A 1-tuple `(T)` is distinct from `T`. A 0-tuple `()` is `KW_UNIT`.

**TYPE-013.** Array types are written `[T; N]` where `N` is a positive integer constant expression. Arrays are homogeneous.

**TYPE-014.** Map types are written `Map<K, V>`. Keys MUST be comparable (`Ord`).

**TYPE-015.** `KW_OPTION<T>` MUST be an enum with two variants: `Some(T)` and `None`. `None` has no payload.

**TYPE-016.** `KW_RESULT<T, E>` MUST be an enum with two variants: `Ok(T)` and `Err(E)`. `null` MUST NOT be a valid `Result` value.

**TYPE-017.** `KW_FUNCTION <(T1, ..., Tn)> (KW_RETURNS U)?` MUST be a function type. Functions are first-class values.

### 2.3 Generics with bounds

**TYPE-018.** Generic parameters are declared as `<IDENT : Bound?>` where `Bound` is a trait/interface name. Unbounded generics default to the `Sized` bound.

**TYPE-019.** Type inference MUST resolve generic arguments from usage sites. If a generic cannot be inferred, the compiler MUST reject with error `T0201_cannot_infer_generic`.

**TYPE-020.** Generic bounds MUST be satisfied at the call site. An unsatisfied bound MUST be rejected with error `T0202_bound_not_satisfied`.

**TYPE-021.** Monomorphisation MUST be performed at compile time. No runtime type erasure for generics.

### 2.4 Effects

**TYPE-022.** The following effects MUST be declared explicitly on function declarations via the `with [...]` syntax:

| Effect | Capability | Meaning |
|--------|------------|---------|
| `[IO]` | `io` | Print/stdout builtins (`print`) |
| `[DATABASE]` | `database` | `db_create_table`, `db_insert`, `db_select`, `db_update`, `db_delete` |
| `[NETWORK]` | `network` | Network I/O |
| `[FILESYSTEM]` | `filesystem` | File system builtins (`read_file`, `write_file`) and other file operations |
| `[QUANTUM]` | `quantum` | Quantum intrinsics (`alloc_qubit`, `H`, `CNOT`, `measure`) |

**TYPE-023.** Async functions (`async function`) auto-carry `[IO]`. `await` requires an async context â€” rejected with `E0201_await_outside_async`.

**TYPE-024.** `spawn` starts its closure on a new OS thread and returns a `JoinHandle<T>`. The closure must be `'static` and its captures `Send` (SPEC-05 EFF-031/EFF-032, `E0301_non_static_spawn` / `E0302_non_send_spawn`). `spawn` does NOT require `[IO]` unless the closure body performs `[IO]` effects.

**TYPE-025.** Effect checking happens at type-check time. Calling a function with an undeclared effect MUST be rejected with `E0501_undeclared_effect`. Effect mismatch on assignment MUST be rejected with `E0101_effect_mismatch`. Missing capability in sandbox mode MUST be rejected with `E0401_missing_capability`.

### 2.5 Ownership and borrows

**TYPE-026.** Every value has exactly one of the following ownership states:
- `Owned` â€” the variable owns the value and may move it.
- `Moved` â€” the value has been moved out; any use is rejected with `M0101_use_after_move`.
- `Borrowed(N)` â€” `N` shared borrows are active. `N = 0` is equivalent to `Owned`.
- `MutBorrowed` â€” a mutable borrow is active. No other access is permitted.
- `Reborrowed(Box<Ownership>)` â€” the variable has been reborrowed (`&mut r1` where `r1: &mut T` or `& r1` where `r1: &mut T`). The variable is frozen; direct use is rejected with `M0205_reborrow_conflict`. When the reborrow dies, ownership is restored to the previous state.

**TYPE-027.** Moving a non-`Copy` value (`string`, `string`, `string`, `string`) marks the source as `Moved`. Using a moved value is rejected with `M0101_use_after_move`.

**TYPE-028.** Borrowing a `MutBorrowed` variable with `&` is rejected with `M0201_borrow_conflict`. Borrowing a borrowed variable with `&mut` is rejected with `M0201_borrow_conflict`.

**TYPE-029.** Assigning to a borrowed variable is rejected with `M0201_borrow_conflict`.

**TYPE-030.** Returning a reference to a local variable is rejected with `M0204_return_local_ref`.

### 2.6 Type checking rules

**TYPE-031.** Assignment type checking: `var x: T = expr` requires `expr` to have type `T` (or a subtype per Â§2.7). Mismatch is rejected with `T0204_return_type_mismatch`.

**TYPE-032.** Function call argument checking: each argument must match the corresponding parameter type exactly. Mismatch is rejected with `T0204_return_type_mismatch`.

**TYPE-033.** Return type checking: `ret expr` requires `expr` to have the function's return type. Mismatch is rejected with `T0204_return_type_mismatch`.

**TYPE-034.** Binary operation type promotion: `add`, `sub`, `mul`, `div`, `rem` promote to the wider operand type. `bitand`, `bitor`, `bitxor`, `shl`, `shr` require integer operands. `eq`, `ne`, `lt`, `le`, `gt`, `ge` accept any type but string `eq`/`ne` uses content equality.

**TYPE-035.** `const.int` is always `i64`. `const.float` is always `f64`. `const.bool` is `bool`. `const.char` is `char`. `const.byte` is `u8`. `const.unit` is `unit`. `const.null` is `option<T>` where `T` is inferred from context.

**TYPE-036.** `print` accepts any type and prints with typed format (`%d`, `%lld`, `%g`, `%s`, `%c`, `%p`). `print` returns `i32`.

**TYPE-037.** Quantum intrinsics require `[QUANTUM]`:
- `alloc_qubit() -> i32`
- `measure(qubit: i32) -> i32` (or `KW_MEASURE`)
- `H(qubit: i32)`
- `CNOT(control: i32, target: i32)`

## 3. Cross-language type invariance

**Claim:** the same program written with English, Romanian, French, Arabic, Chinese, Russian, or Japanese keywords produces the same canonical AST structure and the same LIR structure, including identical type annotations and effect annotations.

### Example

**English:**
```lo
function add(a: i32, b: i32) returns i32:
    return a + b
```

**Romanian:**
```lo
funcÈ›ie aduna(a: i32, b: i32) returneazÄƒ int32:
    returneazÄƒ a + b
```

**Canonical AST (identical for both):**
```json
{
  "kind": "FunctionDecl",
  "name": "add",
  "params": [
    { "kind": "Type::Int32", "name": "a" },
    { "kind": "Type::Int32", "name": "b" }
  ],
  "ret": { "kind": "Type::Int32" },
  "effects": [],
  "body": {
    "kind": "Block",
    "stmts": [
      {
        "kind": "ReturnStmt",
        "expr": {
          "kind": "BinaryOp",
          "op": "+",
          "left": { "kind": "Ident", "name": "a" },
          "right": { "kind": "Ident", "name": "b" }
        }
      }
    ]
  }
}
```

## 4. What is NOT claimed

1. **Byte-identical machine code** across languages or backends. Only normalized LIR structure and supported-core behavior are verified.
2. **Complete type checking**. Some type errors may not be caught at spec-0.1; the type checker is partial.
3. **Full quantum semantics**. Quantum is a deterministic state-vector simulator; shot sampling, noise, and hardware execution are not modeled.
4. **Async/await/spawn scheduling**. `spawn` runs on a real OS thread, but there is no lightweight-thread scheduler or async I/O suspension; the `'static`/`Send` bounds are checked for spawn closures (EFF-031/EFF-032).
5. **Escaping or higher-order closures**. Closures are lowered to direct calls with captured values as arguments. Storing a closure in a data structure, returning it, or calling it through a function pointer is not supported.

## 5. Testing

Every rule in this specification carries a stable identifier (TYPE-001 through TYPE-030+). Conformance tests in `tests/conformance/type/` must verify that:

1. Type mismatches are rejected with the correct error code.
2. Effect mismatches are rejected with `E0101_effect_mismatch`.
3. Undeclared effects are rejected with `E0501_undeclared_effect`.
4. Missing capabilities in sandbox mode are rejected with `E0401_missing_capability`.
5. A type error in English produces the same error code in Romanian, French, Arabic, Chinese, Russian, and Japanese.

A negative test that passes in English must also pass in all other supported languages with the same error code.

## 6. What is NOT claimed

1. **Byte-identical machine code** across languages or backends. Only normalized LIR structure and supported-core behavior are verified.
2. **Complete type checking**. Some type errors may not be caught at spec-0.1; the type checker is partial.
3. **Full quantum semantics**. Quantum is a deterministic state-vector simulator; shot sampling, noise, and hardware execution are not modeled.
4. **Async/await/spawn scheduling**. `spawn` runs on a real OS thread, but there is no lightweight-thread scheduler or async I/O suspension. The `'static`/`Send` bounds (EFF-031/EFF-032) are checked for spawn closures.
5. **Escaping or higher-order closures**. Closures are lowered to direct calls with captured values as arguments. Storing a closure in a data structure, returning it, or calling it through a function pointer is not supported.

