# Lingua Omnibus — Implementation Status

Last updated: **2026-12-18**

This document describes what is implemented and tested, not what is specified.
The exact verification commands and scope are in [`docs/proof.md`](docs/proof.md).

## Verification snapshot

| Check | Result (2026-12-18) |
|---|---|
| `lotest` | **163 / 163 pass** (122 conformance + 41 negative) |
| Cross-language LIR parity | **22 / 22** groups |
| Cross-language AST/LIR parity | **22 / 22** groups |
| C vs LLVM backend equivalence | **115 agree**, 11 skipped |
| C vs native x86_64 equivalence | **99 agree**, 27 skipped |
| `loc check` over examples | **127 / 127** files |
| UTF-8 validity | **782 files valid, no BOM/mojibake** |
| Keyword collisions | 30 packs, **1 warning** (Spanish `y`) |

## Core components

| Functionality | Specified | Implemented | Tested |
|---|---|---|---|
| Lexer (30 packs) | Yes | Yes | Yes (en, ro, fr, ar, zh, de, ja, es, ru examples) |
| Parser | Yes | Yes | Yes |
| Type checker | Yes | Partial | Partial |
| Canonical AST (`dump-ast --canonical`) | Yes | Partial | Partial |
| LIR (`emit-lir`) | Yes | Partial | Partial |
| C backend | Yes | Yes | Yes (supported core) |
| LLVM backend | Yes | Partial | Partial (supported core) |
| x86_64 native backend | Yes | Partial | Yes (99-example C equivalence subset; scalars, strings, option/result with `?`, functions ≤4 params, recursion, loops, branches) |
| OpenQASM 3.0 emitter | Yes | Yes | Partial (Bell circuit; `loc build --target qasm3`) |
| WASM backend | Yes | Yes (core) | Yes (direct wasm32 binary; validated + run under WASI; scalars, loops, branches, calls, print; arrays/closures/quantum rejected) |
| ARM64 scalar emission | Partial | Scalar emission only | Yes (instruction patterns; clang `-c` where target available; no QEMU/cross-linker; rejects arrays/floats/quantum; not runnable) |
| RISC-V scalar emission | Partial | Scalar emission only | Yes (instruction patterns; clang `-c` where target available; no QEMU/cross-linker; rejects arrays/floats/quantum; not runnable) |
| PowerPC64 native emission | Partial | Scalar emission only | Yes (verify-powerpc.py; 38 checks; no PowerPC toolchain/QEMU; verified instruction patterns) |
| Package manager (lopm) | Yes | Partial | Yes (local + HTTP registry; reference server in `impl/loregistry`) |
| LSP (lolsp) | Yes | Partial | Yes (end-to-end tested) |
| Runtime (GC, alloc) | Yes | Partial | No |
| Pons framework | Yes (design) | Partial | Partial (modules type-check; request parsing and response serialization tested, plus a runnable single-file server over std.net sockets) |
| Multi-word keywords | Yes | Yes | Yes |
| INDENT/DEDENT tokens | Yes | Yes | Yes |
| `#lingua:` case-insensitive | Yes | Yes | Yes |
| Pattern matching (match) | Yes | Yes | Yes (literal patterns, `_`, bindings, or-patterns, struct patterns, tuple patterns, and enum patterns) |
| Generics (TYPE-018/019) | Partial | Partial | Generic functions with type parameters and bounds; explicit type arguments at call sites (`foo::<T>(args)`); generic inference from arguments; monomorphization in C backend. Explicit type argument substitution in LIR for direct calls; `var x = foo::<T>(args)` without annotation shows unresolved generic in LIR (minor edge case). |
| Closures / lambdas | Yes | Partial | Non-capturing lambdas are first-class function values (TYPE-017); move-capturing closures are heap environments with tagged pointers and can escape (C and x86_64); borrowed-capture closures remain non-escaping with `__closure_N` direct calls |
| Async / await / spawn | Yes | Yes | Yes (real OS threads; spawn creates OS thread via spawn_thread, await/join waits via join_thread; no scheduling; spawn closures are checked for 'static and Send captures, E0301/E0302) |
| `#version` directive | Planned | No | No |

## Language packs

| Status | Packs |
|---|---|
| ✅ Reference (examples + parity + backend equivalence) | **en, ro, de, ja, es, ru** |
| ✅ Example parity / partial end-to-end | fr, ar, zh |
| ⚠️ Translated keywords only, no end-to-end tests | it, nl, pl, pt, ko, hi, tr, sv, da, no, fi, cs, hu, el, he, th, vi, id, uk, bg, hr |

Notes:

- **German (de)**, **Japanese (ja)**, **Spanish (es)**, and **Russian (ru)** are
  Reference languages: 17 example groups each, AST/LIR parity, and inclusion
  in the backend-equivalence set. Spanish note: `y` is the AND keyword, so it
  cannot be used as an identifier.
- **Arabic (ar)** and **Chinese (zh)** have hello-world and fibonacci variants.
  They pass `loc check`, AST/LIR parity, and are in the backend-equivalence set.
- **French (fr)** is exercised by six example groups and passes AST/LIR parity;
  `hello-fr` is in the backend-equivalence set.
- All 30 packs pass the keyword-collision check. The only warning is Spanish
  `y` (`KW_AND`), which also appears in the common-identifier list.

## Conformance tests

| Prefix | Tests | Prefix | Tests |
|---|---:|---|---:|
| `conv` | 37 | `mem` | 8 |
| `gram` | 22 | `lir` | 5 |
| `lex` | 19 | `eff` | 9 |
| `type` | 9 | `tool` | 2 |
| `back` | 1 | `comp` | 1 |
| `gov` | 1 | `ldb` | 2 |
| `sec` | 2 | `std` | 3 |

- **122** conformance tests, all passing (121 in the prefix directories above
  plus `031_reborrow_after_block.lo` at the `conformance/` root).
- **41** negative tests, all correctly rejected:
  `001_type_mismatch`, `002_undefined_var`, `003_missing_colon`,
  `004_bad_indent`, `005_type_mismatch`, `006_borrow_conflict`,
  `007_return_local_ref`, `008_return_mut_local_ref`,
  `009_return_borrowed_var`, `010_await_outside_async`,
  `011_use_after_move`, `012_quantum_without_effect`,
  `013_reborrow_freeze`, `014_reborrow_mut_from_shared`,
  `015_reborrow_shared_from_mut`, `016_double_borrow_x`,
  `017_use_reborrowed`, `018_tuple_pattern`, `019_struct_pattern`,
  `020_reborrow_chain_freeze_source`, `022_use_reborrowed_as_arg`,
  `023_negate_unsigned`, `024_invalid_cast`, `025_misplaced_try`,
  `026_try_without_option`, `027_bound_not_satisfied`,
  `028_cannot_infer_generic`, `029_reborrow_return`,
  `030_reborrow_reassign`, `031_or_pattern_binding`,
  `032_implicit_capture_conflict`, `033_implicit_capture_mut`,
  `034_move_is_global`, `035_two_shared_captures_assign`,
  `036_conservative_mutation_shadow`,
  `038_field_assign_borrowed`, `039_spawn_non_static`, `040_spawn_non_send`,
  `041_escaping_closure_ref`, `042_call_arity`, `043_call_arg_type`.
- **Total: 163 / 163.**

## Toolchain

| Component | Status |
|---|---|
| loc (compiler) | ✅ Functional (check, run, build, emit-lir, dump-ast) |
| lotest (test runner) | ✅ Functional (163 tests) |
| lofmt (formatter) | ⚠️ Safe formatting + `--check` + `--ast` (re-parse verify); leading indentation preserved |
| lodoc (doc generator) | ✅ Implemented (LEX-084 + LEX-085; `///` + `/** */`; fn/struct/enum/interface/impl; Markdown; `--output`; `--preserve-bidi`; BOM-free UTF-8; e2e tested) |
| lopm (package manager) | ⚠️ Implemented subset (init/check/list/version/publish/install/keygen/verify; local packaging + vendor + Ed25519 signing; HTTP registry client; end-to-end tested) |
| loregistry (reference registry) | ✅ Implemented (HTTP `GET`/`PUT /packages/{name}/{version}`, `X-LOPM-Signature`, `/index.json`, `latest`, optional bearer token; unit tests + `lopm publish`→`install` e2e) |
| loc-wasm / playground | ✅ Implemented (front-end in `wasm32-unknown-unknown`; parity-tested against native `loc` on all examples and negative tests; compiled programs run in a Web Worker with a minimal WASI shim) |
| lolsp (language server) | ⚠️ Implemented subset (diagnostics; completion; hover; definition; formatting; rename + prepareRename; end-to-end tested) |
| runtime | ⚠️ Partial (panic handler, one mark-and-sweep GC shared by the Rust runtime and all code generators via `stdlib/core/gc_kernels.c`, with conservative root marking and precise pointer maps per RFC-0006; the C, LLVM and x86_64 backends register typed roots (arrays per element) and leaf string/I/O objects; closure environments use generated payload maps; global DB tables are roots while OS resources stay manually managed; collection is stop-the-world: the C backend parks spawned threads at safepoints with a bounded wait) |
| C backend | ✅ Functional for supported core (x86_64 via clang) |
| LLVM backend | ✅ Functional for supported core (via clang) |
| x86_64 native backend | ✅ Functional for scalar subset (hello, fib, while, functions, variables, closure, borrow); rejects arrays/quantum with explicit error |
| OpenQASM 3.0 emitter | ✅ `loc build --target qasm3` (Bell verified) |
| WASM backend | ✅ Functional for the supported core (`loc build --target wasm32`; WASI-verified) |
| ARM64 + RISC-V | ✅ Scalar emission through `loc build --target arm64/riscv64` (not runnable; no QEMU/cross-linker; verified instruction patterns + clang `-c`; `backend-arm64.yml` + `backend-riscv.yml`) |
| PowerPC64 native emission | ✅ Scalar emission through `loc build --target powerpc64` (not runnable; no PowerPC toolchain; verified instruction patterns; `backend-powerpc.yml` manual) |
| photonic netlist | ✅ Format + parser/validator + dual-rail mapping/unitary check (RFC-0009 milestones 1-2; no hardware execution) |
| FFI (extern function) | ⚠️ Partial (declarations parsed/emitted; linking depends on symbols) |
| linguadb | ⚠️ Implemented subset (embedded persistent tables; WHERE; per-process ACID tx; atomic rename; no client-server / full SQL) |
| stdlib | ⚠️ Partial (core, io, string as compiler builtins, db, quantum, profile, net; string-keyed Map runtime in the C backend) |
| security | ✅ Capability checking + standalone checker (SPEC-11; opt-in `--sandbox`; `lopm.toml` + CLI grants); no OS-level syscall sandbox; package signing is an opt-in lopm extension (Ed25519) |
| LLM engine | ✅ Real trainable decoder-only transformer in `packages/llm` (`transformer.c`: attention, LayerNorm, GELU, backprop, AdamW, sampling, weight save/load, gradient-check self-test); legacy bigram model kept |
| Hybrid quantum runtime | ✅ Functional (deterministic state-vector simulator in C/LLVM backends: alloc_qubit, H, CNOT, measure; measurement = most probable outcome, reproducible) |

## Known issues

1. **C/LLVM backend coverage.** Arrays, closures, quantum effects and the
   supported scalar core are implemented for both backends. Remaining gaps are
   dynamic array indexing, escaping/higher-order closures, and full quantum
   semantics (shot sampling, noise); these are rejected explicitly or skipped
   rather than producing silently wrong output.
2. **x86_64 native backend scope.** Implements scalars, strings, functions (up
   to 4 parameters), recursion, loops and branches. Arrays, aggregates and
   quantum intrinsics are rejected with an explicit error; use `--backend c`
   or `--backend llvm`. Fixed ~2 KiB stack frame.
3. **Temp paths and `-march=native` — resolved.** The C and LLVM backends now use
   `TempDir` (unique temp directory per invocation, `impl/loc/src/backend/temp.rs`)
   and `-march=x86-64 -flto -fomit-frame-pointer` instead of `-march=native` for
   reproducibility. Parallel builds no longer race on temp files. Byte-identical
   LIR still produces byte-identical compiler input, though the final binary may
   differ due to clang version differences.
4. **UTF-8 BOM.** The lexer rejects a leading byte-order mark; `.lo` files must
   be saved as UTF-8 without BOM. `ci/verify-utf8.py` enforces BOM-free UTF-8
   and rejects common mojibake signatures in sources, language packs, and
   public Markdown/HTML documents.
5. **Effects enforced** at type-check time: undeclared effects rejected (E0501), effect mismatch on assignment rejected (E0101). Quantum blocks require [QUANTUM]; `read_file`/`write_file` require [FILESYSTEM] (SPEC-05 EFF-007, SPEC-06 STD-003); `print` requires [IO] but is capability-gated only in `--sandbox` mode (E0401_missing_capability).
6. **Async/await/spawn use real OS threads.** `spawn(closure)` creates an OS thread running the closure concurrently (via `spawn_thread`); `await`/`join()` waits via `join_thread` and returns its result. `async` auto-carries `[IO]`; `await` requires async (E0201). Spawn closures are checked for `'static` captures (E0301_non_static_spawn) and Send captures (E0302_non_send_spawn); there is no scheduler or async I/O suspension.
7. **21 language packs** have translated keywords only. Romanian additionally ships an `errors.json` catalog that localizes compiler diagnostics; packs without one fall back to English messages.
8. **Type checker, canonical AST, and LIR** remain partial.
9. **`lopm test`, lolsp code-action refactors, and a hosted public registry**
   are not implemented. `impl/loregistry` is a reference HTTP registry
   (publish/install end-to-end tested), but it is not deployed publicly.
10. **QASM integration — resolved.** `loc build --target qasm3` emits
    OpenQASM 3.0 text. The `qasm3` tool remains available for LIR input.
11. **No byte-identical machine-code guarantee.** Only normalized LIR structure
    and supported-core behavior are verified. Cross-language claims are
    structural AST/LIR parity, not byte-identical machine code.

## Known limitations — closures

All four over-restrict (valid programs may be rejected) rather than
miscompile; they are **deferred until a concrete use case emerges**, not
scheduled as permanent TODOs. Contract tests lock the current behavior:
`034_move_is_global`, `035_two_shared_captures_assign`,
`036_conservative_mutation_shadow`, `037_post_nll_capture_release`.

1. **Single capture mode per LIR closure instruction.** `closure <mode> (n)`
   carries one mode per instruction; per-variable modes exist only in the type
   checker. Observability only, not correctness.
2. **`move` is global.** `move |...|` forces Move for every captured
   variable. Per-variable modes (explicit `capture(x by ref, y by mut)` and
   derived implicit modes) refine the ownership analysis, but cannot be
   mixed with `move` in one closure; partial move is not supported.
3. **Mutation analysis is conservative under shadowing.** Assigning a
   shadowed inner variable can mark the outer binding as mutably captured,
   over-rejecting an otherwise valid program.
4. **NLL releases one capture per closure.** `borrow_stack` keeps a single
   entry per closure, so after the closure's last use only that capture is
   restored in the environment; other captures stay borrowed until the end of
   the scope. Same safe direction as (3) (over-rejection), different
   mechanism.
