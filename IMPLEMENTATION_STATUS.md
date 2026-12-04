# Lingua Omnibus — Implementation Status

Last updated: **2026-12-04**

This document describes what is implemented and tested, not what is specified.
The exact verification commands and scope are in [`docs/proof.md`](docs/proof.md).

## Verification snapshot

| Check | Result (2026-12-04) |
|---|---|
| `lotest` | **115 / 115 pass** (106 conformance, 9 negative) |
| Cross-language LIR parity | **19 / 19** groups |
| Cross-language AST/LIR parity | **19 / 19** groups |
| C vs LLVM backend equivalence | **25 examples agree**, 24 skipped |
| `loc check` over examples | **49 / 49** files |
| UTF-8 validity | **232 files valid** |
| Keyword collisions | 30 packs, **1 warning** (Spanish `y`) |

## Core components

| Functionality | Specified | Implemented | Tested |
|---|---|---|---|
| Lexer (30 packs) | Yes | Yes | Yes (en, ro, fr, ar, zh examples) |
| Parser | Yes | Yes | Yes |
| Type checker | Yes | Partial | Partial |
| Canonical AST (`dump-ast --canonical`) | Yes | Partial | Partial |
| LIR (`emit-lir`) | Yes | Partial | Partial |
| C backend | Yes | Yes | Yes (supported core) |
| LLVM backend | Yes | Partial | Partial (supported core) |
| x86_64 native backend | Yes | Partial | No (hello only; fib/while incorrect) |
| OpenQASM 3.0 emitter | Yes | Yes | Partial (Bell circuit) |
| WASM backend | Yes | Partial | No |
| ARM64 / RISC-V / PowerPC | Yes | Stub | No |
| Package manager (lopm) | Yes | Partial | No |
| LSP (lolsp) | Yes | Partial | No |
| Runtime (GC, alloc) | Yes | Partial | No |
| Pons framework | Yes (design) | Partial | No |
| Multi-word keywords | Yes | Yes | Yes |
| INDENT/DEDENT tokens | Yes | Yes | Yes |
| `#lingua:` case-insensitive | Yes | Yes | Yes |
| `#version` directive | Planned | No | No |

## Language packs

| Status | Packs |
|---|---|
| ✅ End-to-end (examples, parity, backend equivalence) | **en, ro, fr, ar, zh** |
| ⚠️ Translated keywords only, no end-to-end tests | de, es, ja, pt, it, nl, pl, ru, ko, hi, tr, sv, da, no, fi, cs, hu, el, he, th, vi, id, uk, bg, hr |

Notes:

- **Arabic (ar)** and **Chinese (zh)** have hello-world and fibonacci variants.
  Both pass `loc check`, `loc run`, AST/LIR parity, and C/LLVM equivalence.
- **French (fr)** is exercised by six example groups and passes AST/LIR parity;
  `hello-fr` is in the backend-equivalence set.
- All 30 packs pass the keyword-collision check. The only warning is Spanish
  `y` (`KW_AND`), which also appears in the common-identifier list.

## Conformance tests

| Prefix | Tests | Prefix | Tests |
|---|---:|---|---:|
| `conv` | 37 | `mem` | 7 |
| `gram` | 19 | `lir` | 5 |
| `lex` | 19 | `eff` | 3 |
| `type` | 8 | `tool` | 2 |
| `back` | 1 | `comp` | 1 |
| `gov` | 1 | `ldb` | 1 |
| `sec` | 1 | `std` | 1 |

- **106** conformance tests, all passing.
- **9** negative tests, all correctly rejected:
  `001_type_mismatch`, `002_undefined_var`, `003_missing_colon`,
  `004_bad_indent`, `005_type_mismatch`, `006_borrow_conflict`,
  `007_return_local_ref`, `008_return_mut_local_ref`,
  `009_return_borrowed_var`.
- **Total: 115 / 115.**

## Toolchain

| Component | Status |
|---|---|
| loc (compiler) | ✅ Functional (check, run, build, emit-lir, dump-ast) |
| lotest (test runner) | ✅ Functional (115 tests) |
| lofmt (formatter) | ⚠️ Basic (basic + `--check` + `--ast`) |
| lodoc (doc generator) | ⚠️ Basic |
| lopm (package manager) | ⚠️ Partial (init, install, publish, list, check, version; not end-to-end tested) |
| lolsp (language server) | ⚠️ Partial (JSON-RPC, autocomplete, hover, diagnostics; not end-to-end tested) |
| runtime | ⚠️ Partial (panic handler, GC, alloc tracker, threading via FFI) |
| C backend | ✅ Functional for supported core (x86_64 via clang) |
| LLVM backend | ✅ Functional for supported core (via clang) |
| x86_64 native backend | ⚠️ Experimental (hello works; recursion/loops wrong) |
| OpenQASM 3.0 emitter | ✅ Separate `qasm3` tool (Bell verified) |
| WASM backend | ⚠️ Experimental (WAT + wat2wasm) |
| ARM64 / RISC-V / PowerPC | 🔜 Stub |
| FFI (extern function) | ⚠️ Partial (declarations parsed/emitted; linking depends on symbols) |
| linguadb | ⚠️ Partial (in-memory, ACID transactions) |
| stdlib | ⚠️ Partial (core, io, string, math, simd, thread) |
| security | ⚠️ Partial (default-deny, capabilities, lopm.toml parsing) |
| LLM engine | Prototype (char-level bigram, file I/O, generation) — **not** a real transformer LLM |
| Hybrid quantum runtime | ✅ Functional (state vector simulator, H/X/Y/Z/CNOT, measurement) |

## Known issues

1. **C backend numeric/string typing.** `variables-en` prints `3.14` as
   `4614253070214989087` (integer bits); `load` assumes `int64_t`; string
   loads/stores fail to compile in `borrow-checker`.
2. **LLVM backend lacks float/string type tracking.** `variables-en` fails with
   `%r6 defined with type 'ptr' but expected 'i32'`.
3. **Arrays.** The C backend has no `index` instruction; the LLVM backend
   compiles `arrays-en` but prints `0` instead of `1`.
4. **Closures.** Frontend and LIR only; the C/LLVM backends reject the
   `closure` instruction.
5. **Quantum effects.** The C/LLVM backends reject `effect.enter quantum`;
   the OpenQASM 3.0 emitter is a separate tool.
6. **x86_64 native backend.** Hello works, but `fibonacci` prints `7` instead
   of `55`, and `while-loop` prints `0` instead of `55`.
7. **Fixed temp paths and `-march=native`.** The C and LLVM backends use
   `%TEMP%/loc-gen.c` and `%TEMP%/loc-out.ll`; parallel builds can race, and
   binaries are host-tuned. Reproducible builds across machines are not claimed.
8. **UTF-8 BOM.** The lexer rejects a leading byte-order mark; `.lo` files must
   be saved as UTF-8 without BOM.
9. **Effects are tracked, not enforced.**
10. **Async/await/spawn** are parsed but not implemented.
11. **25 language packs** have translated keywords only.
12. **Type checker, canonical AST, and LIR** remain partial.
13. **lopm and lolsp** are not end-to-end tested.
14. **QASM is not integrated into `loc build`.** `--backend qasm3` currently
    selects the C backend; use the `qasm3` tool on `emit-lir` output.
15. **No byte-identical machine-code guarantee.** Only normalized LIR structure
    and supported-core behavior are verified.
16. **Legacy encoding in some docs.** `Prezentare.md`, `Tutorial.html`, and a
    few specification files still contain mojibake from earlier encodings; the
    README, proof, and quick start are clean UTF-8.
