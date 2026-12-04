# Proof: What Lingua Omnibus Verifies

This document records what is **actually verified** in this repository, how to
reproduce each check, and what is **not** claimed. It is the source of truth for
the verification claims in `README.md`.

Last validated: **2026-12-04** on Windows 11 with Rust stable, clang/LLVM, and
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
python ci/verify-utf8.py
python ci/keyword_collision_check.py
```

On Linux/macOS, drop the `.exe` suffix. The C and LLVM checks require
`clang` on `PATH`; the C backend also tries `gcc`, `cc`, and `tcc`.

## Verified today

| Check | Command | Result (2026-12-04) |
|---|---|---|
| Conformance + negative tests | `lotest` | **115 / 115 pass** (106 conformance, 9 negative) |
| Cross-language LIR parity | `verify-lir-parity.py` | **19 / 19** multi-language groups |
| Cross-language AST/LIR parity | `verify-semantic-parity.py` | **19 / 19** groups |
| C vs LLVM behavior | `verify-backend-equivalence.py` | **25 examples agree**, 24 skipped |
| `loc check` over examples | `loc check` loop | **49 / 49** files |
| UTF-8 validity | `verify-utf8.py` | **302 files valid, no BOM/mojibake** |
| Keyword collisions | `keyword_collision_check.py` | 30 packs, **1 warning** |
| Arabic / Chinese end-to-end | `loc check` + `loc run` | **both pass** |

## Claim 1: Keyword language does not change program structure

**Claim:** the same program written with English, Romanian, French, Arabic, or
Chinese keywords produces the same canonical AST shape and the same LIR
structure.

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

**Result:** all 19 multi-language example groups pass. This includes:

- `hello-world`: **5 variants** — English, Romanian, French, Arabic, Chinese.
- `fibonacci`: **4 variants** — English, Romanian, Arabic, Chinese.
- 17 further groups (arrays, bell, borrow, cli-tool, closure, database, enums,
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
backends. They are part of the 25-example backend-equivalence run.

**Files:** `langpacks/ar/tests/hello.lo`, `langpacks/zh/tests/hello.lo`,
`examples/hello-world/hello-ar.lo`, `hello-zh.lo`,
`examples/fibonacci/fibonacci-ar.lo`, `fibonacci-zh.lo`.

## Claim 3: Backend equivalence for the supported core

**Claim:** for the supported core subset, the C and LLVM backends produce the
same stdout and exit code for the same LIR.

**Verification:** `ci/verify-backend-equivalence.py`. It builds each example in
a private temporary directory with both backends, runs both binaries with a
10-second timeout, and compares `(exit code, stdout)`.

**Result:** 25 examples agree; 24 are skipped.

Supported stems:

```text
hello, if-else, while, functions, fibonacci, database,
enums, structs, visitor, option
```

Skipped examples and the reason:

| Example | Reason |
|---|---|
| `variables` | C prints a float as integer bits; LLVM lacks float/string type tracking. |
| `arrays` | C has no `index` instruction; LLVM compiles it but returns the wrong element (`0` instead of `1`). |
| `borrow-checker` | C backend cannot type string loads/stores; compilation fails. |
| `closure` | No closure code generation in either backend. |
| `quantum`, `bell-circuit` | No quantum-effect code generation in either backend. |
| `cli-tool`, `http-server` | File/network I/O and long-running behavior are outside the non-interactive core check. |
| `json-parser` | Outside the supported core; not yet verified. |
| `ffi-demo` | Requires external symbols to link; it is a declaration demo, not a self-contained program. |

### x86_64 native backend

The x86_64 backend is **not** in the equivalence set. Current observed behavior:

| Program | Expected | x86_64 result |
|---|---|---|
| `hello-world` | `Hello, world!` | ✅ correct |
| `fibonacci` | `55` | ❌ prints `7` |
| `while-loop` | `55` | ❌ prints `0` |

It is therefore reported as experimental, not production-ready.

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
Total: 115, Passed: 115, Failed: 0
```

Conformance tests by prefix (106 total):

| Prefix | Tests | Prefix | Tests |
|---|---:|---|---:|
| `conv` | 37 | `mem` | 7 |
| `gram` | 19 | `lir` | 5 |
| `lex` | 19 | `eff` | 3 |
| `type` | 8 | `tool` | 2 |
| `back` | 1 | `comp` | 1 |
| `gov` | 1 | `ldb` | 1 |
| `sec` | 1 | `std` | 1 |

Negative tests (9 total), all rejected as required:

```text
001_type_mismatch        005_type_mismatch        008_return_mut_local_ref
002_undefined_var        006_borrow_conflict      009_return_borrowed_var
003_missing_colon        007_return_local_ref
004_bad_indent
```

## Claim 5: Encoding and keyword hygiene

- `ci/verify-utf8.py`: **302 files** are valid UTF-8 without a BOM or common
  mojibake signatures (all `.lo` files, `keywords.json` packs, and public
  Markdown/HTML documents).
- `ci/keyword_collision_check.py`: **30 packs** validated. One warning:
  Spanish `y` (`KW_AND`) also appears in the common-identifier list. This is a
  warning, not an error, and is documented rather than hidden.
- The Arabic and Chinese packs were rewritten to remove duplicate entries and
  to keep all keywords single-token.

**Known encoding limitation:** the lexer rejects a leading byte-order mark in
`.lo` files. The UTF-8 check now rejects BOMs in every checked file, so this
cannot regress silently.

## Claim 6: What is not claimed

The following are explicitly **not** guaranteed today:

1. **Byte-identical machine code** across languages or backends. Only
   normalized LIR structure and supported-core behavior are verified.
2. **Reproducible builds across machines.** The C and LLVM backends invoke
   `clang -O3 -march=native` and use fixed temporary paths (`loc-gen.c`,
   `loc-out.ll`), so binaries are host-tuned and parallel builds can race.
3. **All 30 language packs are production-tested.** Five packs (en, ro, fr,
   ar, zh) are exercised by examples; the other 25 have translated keywords
   only.
4. **Effect enforcement.** Effects are parsed and tracked, but not enforced.
5. **Async/await/spawn.** Parsed, not implemented.
6. **Complete type checking, canonical AST, or LIR.** These remain partial; see
   `IMPLEMENTATION_STATUS.md`.
7. **Backend coverage for closures, quantum effects, dynamic array indexing,
   and all string/float operations.** See the skipped table above.
8. **x86_64 native correctness** beyond simple hello-world programs.
9. **Benchmark superiority.** The benchmarks are indicative, not a rigorous
   comparison; current output is slower than hand-written C/Rust.
10. **QASM integration into `loc build`.** The emitter is a separate tool.
11. **WASM, ARM64, RISC-V, PowerPC production readiness.** WASM is
    experimental; the other targets are stubs. Their GitHub workflows are
    manual-only status notices, not tests: ARM64/RISC-V/PowerPC report that
    code generation is absent, and WASM only checks that the WAT emitter
    produces output. None of them claim a runnable binary.

If a claim in the README is not backed by a row in this document, treat it as
aspirational rather than verified.
