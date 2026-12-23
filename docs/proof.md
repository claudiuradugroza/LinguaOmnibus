# Proof: What Lingua Omnibus Verifies

This document records what is **actually verified** in this repository, how to
reproduce each check, and what is **not** claimed. It is the source of truth for
the verification claims in `README.md`.

Last validated: **2026-12-18** on Windows 11 with Rust stable, clang/LLVM, and
Python 3. CI runs the same checks on `windows-latest`.

## Reproduce everything

Run from the repository root.

```powershell
cargo build --release --manifest-path impl/loc/Cargo.toml
cargo build --release --manifest-path impl/lotest/Cargo.toml

impl/target/release/lotest.exe
python ci/verify-lir-parity.py
python ci/verify-semantic-parity.py
python ci/verify-backend-equivalence.py
python ci/verify-x86_64.py
python ci/verify-utf8.py
python ci/keyword_collision_check.py
python ci/verify-capabilities.py
python ci/verify-tools.py
python ci/verify-linguadb.py
python ci/verify-lodoc.py
python ci/verify-macros.py
python ci/verify-powerpc.py
python ci/verify-arm64-riscv.py
```

On Linux/macOS, drop the `.exe` suffix. The C and LLVM checks require
`clang` on `PATH`; the C backend also tries `gcc`, `cc`, and `tcc`. The native
x86_64 check requires `clang` as the assembler/linker driver.

## Verification results

The authoritative verification results table is in
[`docs/STATUS.md`](STATUS.md#verification-results). The table below is
reproduced here for convenience; `docs/STATUS.md` is the source of truth.

| Check | Command | Result (2026-12-18) |
|---|---|---|
| Conformance + negative tests | `lotest` | **161 / 161 pass** (122 conformance + 39 negative) |
| Cross-language LIR parity | `verify-lir-parity.py` | **22 / 22** multi-language groups |
| Cross-language AST/LIR parity | `verify-semantic-parity.py` | **22 / 22** groups |
| C vs LLVM behavior | `verify-backend-equivalence.py` | **115 agree**, 11 skipped |
| C vs native x86_64 behavior | `verify-x86_64.py` | **99 agree**, 27 skipped |
| `loc check` over examples | `loc check` loop | **127 / 127** files |
| UTF-8 validity | `verify-utf8.py` | **779 files valid**, no BOM/mojibake |
| Keyword collisions | `keyword_collision_check.py` | 30 packs, **1 warning** (Spanish `y`) |
| PowerPC64 scalar emission | `verify-powerpc.py` + `cargo test` + `backend-powerpc.yml` | scalar emission; not runnable |
| ARM64 + RISC-V scalar emission | `verify-arm64-riscv.py` + `cargo test` + `backend-arm64.yml` + `backend-riscv.yml` | scalar emission; not runnable |

## Claim 1: Keyword language does not change program structure

**Claim:** the same program written with English, Romanian, French, Arabic,
Chinese, Russian, German, Japanese, or Spanish keywords produces the same
canonical AST shape and the same LIR structure.

**Verification:** `ci/verify-lir-parity.py` and `ci/verify-semantic-parity.py`.

Both scripts group example files by program name, run `loc emit-lir` (and
`loc dump-ast --canonical` for the semantic check), and compare hashes. Before
comparing, they normalize only data that is allowed to differ between
translations:

| Normalized | Why |
|---|---|
| String literal contents (`const.str "..."` → `const.str "<str>"`) | A French or Arabic program may print translated text. |
| `lingua_meta.pack` | The selected language pack is expected to differ. |
| Identifier spelling (AST check only, alpha-renamed `v0`, `v1`, …) | Translations may localize variable and function names. |

Everything else must match exactly: item order, statement order, types,
operators, control flow, calls, and register numbering. Registers are allocated
deterministically as `%r1`, `%r2`, … per function, so LIR is byte-identical
after string normalization.

**Result:** all 22 multi-language example groups pass. This includes:

- `hello-world`: **9 variants** — English, Romanian, French, Arabic, Chinese, Russian, German, Japanese, Spanish.
- `fibonacci`: **8 variants** — English, Romanian, Arabic, Chinese, Russian, German, Japanese, Spanish.
- 19 further groups (arrays, bell, borrow, cli-tool, closure, database, enums,
  functions, http-server, if-else, json-parser, option, quantum, structs,
  variables, visitor, while-loop).

Normalized LIR for every `hello-world` variant:

```text
lir 1.2.0
module main {
  fn main : () -> unit
  entry:
    %r1 = const.str "<str>"
    %r2 = call %print(%r1)
    ret unit
  }
}
```

**Scope:** this is structural parity, not a claim that machine-code bytes are
identical. Native code generation is checked separately, and only for the
supported core (Claim 3).

## Claim 2: Arabic and Chinese work end-to-end

**Claim:** the Arabic (`ar`) and Chinese (`zh`) packs parse, type-check, emit
LIR, and produce correct output through the C and LLVM backends.

Both packs use single-token keywords, which satisfies GRAM-073 for packs with
`multiphrasal_keywords: false`. Duplicate keyword entries were removed, and
`KW_RETURN` / `KW_RETURNS` are distinct in each pack.

**Arabic:**

```lo
#lingua: AR
دالة main() يُرجع وحدة:
    print("مرحبا، العالم!")
    إرجاع ()
```

```text
$ loc check langpacks/ar/tests/hello.lo
check: OK
$ loc run langpacks/ar/tests/hello.lo
مرحبا، العالم!
```

**Chinese:**

```lo
#lingua: ZH
函数 main() 返回类型 单位:
    print("你好，世界！")
    返回 ()
```

```text
$ loc check langpacks/zh/tests/hello.lo
check: OK
$ loc run langpacks/zh/tests/hello.lo
你好，世界！
```

**Recursion and control flow:** `examples/fibonacci/fibonacci-ar.lo` and
`fibonacci-zh.lo` both print `55`, and both agree between the C and LLVM
backends. They are part of the 41-example C/LLVM run and the 35-example
native x86_64 run.

**Files:** `langpacks/ar/tests/hello.lo`, `langpacks/zh/tests/hello.lo`,
`examples/hello-world/hello-ar.lo`, `hello-zh.lo`,
`examples/fibonacci/fibonacci-ar.lo`, `fibonacci-zh.lo`,
`examples/fibonacci/fibonacci-ro.lo`,
`tests/parity/exemplu_raport_ru.lo`,
`examples/raport-exemplu/raport.lo`

## Claim 3: Backend equivalence for the supported core

**Claim:** for the supported core subset, the C and LLVM backends produce the
same stdout and exit code for the same LIR.

**Verification:** `ci/verify-backend-equivalence.py`. It builds each example in
a private temporary directory with both backends, runs both binaries with a
10-second timeout, and compares `(exit code, stdout)`.

**Result:** 45 examples agree; 10 are skipped.

Supported stems:

```text
hello, if-else, while, functions, fibonacci, database,
enums, structs, visitor, option, variables, arrays,
borrow, closure, quantum, bell
```

Skipped examples and the reason:

| Example | Reason |
|---|---|
| `cli-tool` | File I/O and command-line argument handling are outside the non-interactive core check. |
| `http-server` | Long-running network server; not a bounded stdout check. |
| `json-parser` | Module-scope constants are not yet lowered to defined LIR registers; the generated LIR references undeclared registers, so the build fails rather than producing wrong output. |
| `ffi-demo` | Declaration-only demo that requires external symbols to link. |

Feature notes for the supported set:

- **Scalars and strings.** C and LLVM track register/slot types and use
  type-appropriate `printf` formats (`%lld`, `%g`, `%s`, `%c`, `%p`). Booleans
  print as `0`/`1`.
- **Arrays.** The LIR emitter allocates `alloca [elem; len]` and emits one
  indexed `store` per element; `index` yields the element value. Both backends
  implement this representation.
- **Closures.** Non-escaping closures are lowered in LIR to ordinary functions
  named `__closure_N`; captured values become leading `cap0…` arguments and
  calls through the closure variable become direct calls. This is not a
  function-pointer or escaping-closure implementation.
- **Quantum effects.** `effect.enter/exit quantum` are accepted, and
  `alloc_qubit`, `H`, `CNOT`, and measurement are lowered to an embedded
  deterministic state-vector simulator (up to 20 qubits). Measurement returns
  the most probable basis outcome (ties resolve to `0`) and collapses the
  state, so output is reproducible in CI. This is a simulation path, not
  quantum hardware, not a random sampler, and not a claim of quantum speedup.
  The Bell example therefore runs on both backends but prints nothing by
  design.

### x86_64 native backend

The native backend is checked separately by `ci/verify-x86_64.py`, which
compiles each scalar example with both C and x86_64 and compares
`(exit code, stdout)`.

**Result:** 41 examples agree; 14 are skipped (arrays, quantum, bell, plus the
same I/O/FFI examples skipped by the C/LLVM check).

| Program | Expected | x86_64 result |
|---|---|---|
| `hello-world` (EN/RO/FR/AR/ZH) | localized greeting | ✅ correct |
| `fibonacci` (EN/RO/AR/ZH) | `55` | ✅ correct |
| `while-loop` | `55` | ✅ correct |
| `variables` | `42`, `3.14`, `hello`, `1` | ✅ correct |
| `functions` | `8` | ✅ correct |
| `closure` | `15` | ✅ correct |

Scope and limits of the native backend:

- Scalars (`int`, `float`, `bool`, `char`, `byte`), strings, functions with up
  to four parameters, recursion, loops, branches and direct calls are
  implemented.
- Arrays, aggregate allocation/copy, and quantum intrinsics are **rejected
  with an explicit error** instead of generating silently wrong code. Use
  `--backend c` or `--backend llvm` for those features.
- The frame is a fixed 2 KiB (about 240 stack slots). Deep recursion beyond
  that limit is not supported.
- The generated assembly targets the host ABI (Windows x64 or System V) and is
  assembled with `clang`. It is not cross-compiled.

### OpenQASM 3.0

The QASM emitter is a separate tool (`impl/qasm3`), not a `loc build` backend.
For the Bell example it emits valid OpenQASM 3.0:

```text
OPENQASM 3.0;
include "stdgates.inc";

qubit[2] q;
bit[2] c;

h q[0];
cx q[0], q[1];
```

`loc build --backend qasm3` currently selects the C backend; use the `qasm3`
tool on `loc emit-lir` output instead.

## Claim 4: Test suite and negative tests

`lotest` runs every `.lo` file under `tests/conformance/` with `loc check`, then
runs the negative tests and requires them to fail.

```text
Total: 161, Passed: 161, Failed: 0
```

Conformance tests by prefix (115; plus 1 root-level
`031_reborrow_after_block.lo` = 116 total):

| Prefix | Tests | Prefix | Tests |
|---|---:|---|---:|
| `conv` | 37 | `mem` | 7 |
| `gram` | 22 | `lir` | 5 |
| `lex` | 19 | `eff` | 5 |
| `type` | 9 | `tool` | 2 |
| `back` | 1 | `comp` | 1 |
| `gov` | 1 | `ldb` | 2 |
| `sec` | 2 | `std` | 2 |

Negative tests (37 total), all rejected as required:

```text
001_type_mismatch                002_undefined_var
003_missing_colon                004_bad_indent
005_type_mismatch                006_borrow_conflict
007_return_local_ref             008_return_mut_local_ref
009_return_borrowed_var          010_await_outside_async
011_use_after_move               012_quantum_without_effect
013_reborrow_freeze              014_reborrow_mut_from_shared
015_reborrow_shared_from_mut     016_double_borrow_x
017_use_reborrowed               018_tuple_pattern
019_struct_pattern               020_reborrow_chain_freeze_source
022_use_reborrowed_as_arg        023_negate_unsigned
024_invalid_cast                 025_misplaced_try
026_try_without_option           027_bound_not_satisfied
028_cannot_infer_generic         029_reborrow_return
030_reborrow_reassign            031_or_pattern_binding
032_implicit_capture_conflict    033_implicit_capture_mut
034_move_is_global               035_two_shared_captures_assign
036_conservative_mutation_shadow 037_post_nll_capture_release
038_field_assign_borrowed
```

## Claim 5: Encoding and keyword hygiene

- `ci/verify-utf8.py`: **779 files** are valid UTF-8 without a BOM or common
  mojibake signatures (all `.lo` files, `keywords.json` packs, and public
  Markdown/HTML documents).
- `ci/keyword_collision_check.py`: **30 packs** validated. One warning:
  Spanish `y` (`KW_AND`) also appears in the common-identifier list. This is a
  warning, not an error, and is documented rather than hidden.
- The Arabic and Chinese packs were rewritten to remove duplicate entries and
  to keep all keywords single-token. Russian (`ru`), German (`de`) and
  Japanese (`ja`) were added as fully translated packs; German, Japanese,
  Spanish (`es`) and Russian are exercised end-to-end by examples and parity
  checks.

**Known encoding limitation:** the lexer rejects a leading byte-order mark in
`.lo` files. The UTF-8 check now rejects BOMs in every checked file, so this
cannot regress silently.

## Claim 6: What is not claimed

The following are explicitly **not** guaranteed today:

1. **Byte-identical machine code** across languages or backends. Only
   normalized LIR structure and supported-core behavior are verified.
2. **Reproducible builds across machines.** Native backends now use
   `-march=x86-64` (explicit target) instead of `-march=native` (host-tuned),
   and each compilation gets a unique temporary directory instead of shared
   fixed paths (`%TEMP%/loc-gen.c`, etc.). Parallel builds no longer race on
   temp files. Byte-identical LIR still produces byte-identical compiler input,
   though the final binary may still differ due to clang version differences.
3. **All 30 language packs are production-tested.** Five packs (en, ro, fr,
   ar, zh) are exercised by examples; the other 25 have translated keywords
   only.
4. **Async/await/spawn use real OS threads.** `spawn(closure)` creates an OS
   thread running the closure concurrently (via `spawn_thread` from
   `thread_kernels.c`) and returns a `JoinHandle<T>`; `await` / `join()`
   waits for the thread via `join_thread` and yields its result. `async
   function`, `await`, `spawn`, `JoinHandle.join()` parse, type-check
   (async functions auto-carry `[IO]`; `await` requires async context, E0201)
   and lower to LIR with `spawn_thread` / `join_thread` calls. Spawn
   closures are checked for `'static` captures (E0301_non_static_spawn) and
   Send captures (E0302_non_send_spawn); no scheduling or async I/O
   suspension exists.
5. **File I/O effect is `[FILESYSTEM]`, not `[IO]`.** `read_file` and
   `write_file` require the `[FILESYSTEM]` effect (SPEC-05 EFF-007, SPEC-06
   STD-003) and the `filesystem` capability in sandbox mode. `print` requires
   `[IO]` but is capability-gated only when `--sandbox` is enabled
   (E0401_missing_capability).
5. **Complete type checking, canonical AST, or LIR.** These remain partial; see
   `IMPLEMENTATION_STATUS.md`. In particular, module-scope constants in the
   JSON parser example are not yet lowered to defined LIR registers.
6. **Escaping or higher-order closures.** Closures are lowered to direct calls
   with captured values as arguments. Storing a closure in a data structure,
   returning it, or calling it through a function pointer is not supported.
7. **Full quantum semantics.** The C/LLVM path is a deterministic state-vector
   simulator with most-probable measurement; it does not model shot sampling,
   noise, or hardware execution. The x86_64 backend rejects quantum intrinsics.
8. **Native x86_64 coverage beyond the scalar subset.** Arrays, aggregates and
   quantum are rejected there by design; the 35-example check covers scalars,
   strings, functions, recursion, loops and branches.
9. **Benchmark superiority.** The benchmarks are indicative, not a rigorous
   comparison; current output is slower than hand-written C/Rust.
10. **QASM integration into `loc build`.** The emitter is a separate tool.
11. **WASM, ARM64, RISC-V, PowerPC production readiness.** WASM
    + **ARM64 / RISC-V scalar emission** + PowerPC64 scalar
    emission verified in-repo. **WASM** builds valid wasm32-wasi modules directly
    (validated with `WebAssembly.validate`, run under WASI for the supported
    core; targets wasm32-wasi, not wasm32-unknown-unknown); **ARM64** checks
    AArch64 instruction patterns; **RISC-V** checks RV64 instruction patterns;
    PowerPC64 checks emitted instruction patterns; honest rejection. Where
    clang has `aarch64` / `riscv64` targets, `clang -c` syntax checks run;
    PowerPC checks emission only. **No QEMU, no cross-linker, no runnable
    binary, no machine-output checks.** No ARM64/RISC-V/PowerPC claim of
    runnable binary; only scalar-core *assembly emission*.
12. **Full SPEC-03 type system.** Generic parameters with bounds
    (`<T: Bound>`) are parsed, inferred from argument types at call sites,
    and checked against `impl` declarations (T0202); uninferable parameters
    are rejected (T0201). Monomorphisation (TYPE-021) is performed by the LIR emitter: every
    instantiation of a generic function is emitted as its own specialized
    function (`combine$string`, `combine$i32`) with the type parameters
    substituted, so type-directed operations (string concatenation vs integer
    addition) are chosen per instantiation. The `?` operator has TYPE-035 typing,
    GRAM-024 statement-tail checking, and runnable propagation on all four
    backends (boxed Option/Result; early return on None/Err, verified by
    `ci/verify-option-try.py`, backend equivalence, the WASM checks and the
    x86_64 equivalence run).
    Error codes for ownership, lifetime and effect errors use the M/E prefixes
    of SPEC-04/05 (e.g. M0101_use_after_move); SPEC-03 was aligned to the same
    codes on 2026-12-18.

If a claim in the README is not backed by a row in this document, treat it as
aspirational rather than verified.
