# Lingua Omnibus — Status

Single source of truth for what is implemented, what is tested, and what is
**not** claimed. This document is updated with every release. If a claim in
`README.md` is not backed by a row here, treat it as aspirational.

Last validated: **2026-12-18** on Windows 11 with Rust stable, clang/LLVM, and
Python 3.

## Verification commands

Run from the repository root:

```powershell
cargo build --release --manifest-path impl/loc/Cargo.toml
cargo build --release --manifest-path impl/lotest/Cargo.toml
cargo build --release --manifest-path impl/backends/Cargo.toml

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

On Linux/macOS, drop the `.exe` suffix. The C and LLVM checks require `clang`
on `PATH`; the C backend also tries `gcc`, `cc`, and `tcc`. The native x86_64
check requires `clang` as the assembler/linker driver.

## Verification results

| Check | Command | Result (2026-12-18) |
|---|---|---|
| Conformance + negative tests | `lotest` | **163 / 163 pass** (122 conformance + 41 negative) |
| Cross-language LIR parity | `verify-lir-parity.py` | **22 / 22** multi-language groups |
| Cross-language AST/LIR parity | `verify-semantic-parity.py` | **22 / 22** groups |
| C vs LLVM behavior | `verify-backend-equivalence.py` | **115 agree**, 11 skipped |
| C vs native x86_64 behavior | `verify-x86_64.py` | **99 agree**, 27 skipped |
| `loc check` over examples | `loc check` loop | **127 / 127** files |
| UTF-8 validity | `verify-utf8.py` | **782 files valid**, no BOM/mojibake |
| Keyword collisions | `keyword_collision_check.py` | 30 packs, **1 warning** (Spanish `y`) |
| Capability checking (SPEC-11) | `verify-capabilities.py` | sandbox + grants, lopm.toml, CLI, effect↔capability map, E0401 |
| lofmt / lopm / lolsp | `verify-tools.py` | formatting + `--check` + `--ast`; package init/check/publish/install/keygen/verify (Ed25519 signing); LSP diagnostics/completion/hover/definition/formatting/rename; 63 checks |
| Registry publish/install | `verify-registry.py` | `loregistry` HTTP server + `lopm publish`/`install`; Ed25519 signature verified; vendor extraction |
| linguadb | `verify-linguadb.py` + `cargo test` | embedded persistent tables; WHERE; type checks; update/delete; Unicode; restart; ACID tx rollback/commit; concurrency; format; CLI |
| lodoc | `verify-lodoc.py` + `cargo test` | `///` + `/** */`; rendering; `--output`; `--preserve-bidi`; Bidi strip; BOM-free UTF-8; multi-language keyword; no-docs |
| macros | `verify-macros.py` | `macro` + `name!`; expression + block bodies; nested; shadowing; arity; unknown; recursion; C/LLVM/x86_64 |
| PowerPC64 scalar emission | `verify-powerpc.py` + `cargo test` + `backend-powerpc.yml` | `loc build --target powerpc64`; scalar emission; prologue/epilogue; recursion; loops; calls; printf; reject arrays/float; not runnable |
| ARM64 + RISC-V scalar emission | `verify-arm64-riscv.py` + `cargo test` + `backend-arm64.yml` + `backend-riscv.yml` | `loc build --target arm64/riscv64`; scalar emission; prologue/epilogue; recursion; loops; calls; printf; `%ld` + `%s`; back-branches; string constants; reject arrays/floats/quantum; `clang -c` syntax checks where target available; no QEMU/cross-linker; not runnable |
| Target matrix | `verify-targets.py` | `loc targets`; `loc build --target` for x86_64, arm64, riscv64, powerpc64, wasm32, qasm3; research targets rejected |
| Photonic netlist | `cargo test -p photonic` | RFC-0009 milestones 1-2: format, parser, validator, round-trip, dual-rail mapping, unitary verification; no hardware execution |

## Component status

| Component | Status | Details |
|---|---|---|
| Lexer (30 packs) | ✅ Implemented | en, ro, fr, ar, zh, de, ja, es, ru exercised by examples; 21 translated only |
| Parser | ✅ Implemented | |
| Type checker | ⚠️ Partial | Ownership, borrow checking, effects enforced at type-check time |
| Canonical AST (`dump-ast --canonical`) | ⚠️ Partial | |
| LIR (`emit-lir`) | ⚠️ Partial | Deterministic registers, type annotations |
| C backend | ✅ Functional | Supported core: scalars, strings, functions, recursion, loops, branches, arrays, closures, quantum; typed `printf` |
| LLVM backend | ✅ Functional (core) | Same supported core as C |
| x86_64 native backend | ✅ Functional (scalar core) | 99-example equivalence; scalars, strings, option/result with `?`, functions (≤4 params), recursion, loops, branches; rejects arrays/aggregates/quantum explicitly |
| OpenQASM 3.0 emitter | ✅ Functional (`loc build --target qasm3`) | Bell circuit emits `h` + `cx` |
| WASM | ✅ Functional (core, wasm32-wasi) | `loc build --target wasm32`: direct wasm32 binary encoding (no external assembler); `WebAssembly.validate` + WASI run verified by `verify-wasm.py`; scalars, arrays, `len`, option/result with `?`; closures/quantum rejected explicitly |
| ARM64 scalar emission | ✅ Implemented (not runnable) | `loc build --target arm64`: AArch64 AAPCS64; `clang -c` syntax checks where target available; no QEMU/cross-linker |
| RISC-V scalar emission | ✅ Implemented (not runnable) | `loc build --target riscv64`: RV64 LP64; `clang -c` syntax checks where target available; no QEMU/cross-linker |
| PowerPC64 scalar emission | ✅ Implemented (not runnable) | `loc build --target powerpc64`: ELFv2; instruction patterns verified; no PowerPC toolchain/QEMU |
| Package manager (lopm) | ⚠️ Partial | Local packaging + vendor + Ed25519 signing (keygen/verify); HTTP registry client; reference registry server in `impl/loregistry` (no public deployment); `publish` stages locally by default |
| Registry (loregistry) | ✅ Implemented | `GET`/`PUT /packages/{name}/{version}`, `X-LOPM-Signature`, `/index.json`, `latest`, optional bearer token; unit tests + end-to-end publish/install |
| WASM playground (loc-wasm) | ✅ Implemented | `wasm32-unknown-unknown`, no WASI imports; check/AST/LIR parity with native `loc` on all examples and negative tests; compiled programs execute in a Web Worker with a minimal WASI shim |
| LSP (lolsp) | ⚠️ Partial | Diagnostics, completion, hover, definition, formatting, rename (+prepareRename); no code-action refactors |
| Runtime (GC, alloc) | ⚠️ Partial | One mark-and-sweep GC shared by the Rust runtime and all code generators (`stdlib/core/gc_kernels.c`), with conservative root marking and precise pointer maps (RFC-0006); the C, LLVM and x86_64 backends register typed roots (arrays per element) and leaf string/I/O objects; closure environments use generated payload maps; global DB tables are roots; OS resources stay manual; collection is stop-the-world, with spawned threads parked at safepoints (bounded wait) |
| Pons framework | ⚠️ Partial | Modules type-check; request parsing and response serialization tested, plus a runnable single-file server over std.net sockets |
| SIMD (f32x4, i32x4, ...) | ⚠️ Partial | C backend: SSE/AVX intrinsics; LLVM backend: vector IR; x86_64 native: rejected explicitly |
| FFI (extern function) | ⚠️ Partial | Declarations parsed/emitted; linking depends on symbols |
| linguadb | ⚠️ Partial | Embedded persistent tables; WHERE; per-process ACID tx; no client-server |
| stdlib | ⚠️ Partial | core, io, string (builtins incl. trim/index_of/substring/repeat/char_at/to_string/parse_int), db, quantum, profile, net; string-keyed Map runtime in the C backend |
| security | ✅ Capability checking | SPEC-11; opt-in `--sandbox`; `lopm.toml` + CLI grants; no OS-level syscall sandbox |
| LLM engine | ✅ Trainable transformer | Real decoder-only transformer in `packages/llm` (`transformer.c`): attention, LayerNorm, GELU, backprop, AdamW, sampling, weight save/load; legacy bigram model kept |
| Hybrid quantum runtime | ✅ Functional | Deterministic state-vector simulator; measurement = most probable outcome |

## Language packs

| Status | Packs |
|---|---|
| ✅ Reference (examples + parity + backend equivalence) | en, ro, de, ja, es, ru |
| ✅ Example parity / partial end-to-end | fr, ar, zh |
| ⚠️ Translated keywords only, no end-to-end tests | it, nl, pl, pt, ko, hi, tr, sv, da, no, fi, cs, hu, el, he, th, vi, id, uk, bg, hr |

## What is NOT claimed

The following are explicitly **not** guaranteed:

1. **Byte-identical machine code** across languages or backends. Only
   normalized LIR structure and supported-core behavior are verified.
2. **Reproducible builds across machines.** Native backends use
   `-march=x86-64` (explicit target) instead of `-march=native` (host-tuned),
   and each compilation gets a unique temporary directory. Parallel builds no
   longer race on temp files. Byte-identical LIR still produces byte-identical
   compiler input, though the final binary may still differ due to clang
   version differences.
3. **All 30 language packs are production-tested.** Nine packs (en, ro, fr,
   ar, zh, ru, de, ja, es) are exercised by examples; the other 21 have
   translated keywords only.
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
5. **Complete type checking, canonical AST, or LIR.** These remain partial;
   see component table above. Module-scope constants in the JSON parser
   example are not yet lowered to defined LIR registers.
6. **Escaping or higher-order closures.** Closures are lowered to direct calls
   with captured values as arguments. Storing a closure in a data structure,
   returning it, or calling it through a function pointer is not supported.
7. **Full quantum semantics.** The C/LLVM path is a deterministic state-vector
   simulator with most-probable measurement; it does not model shot sampling,
   noise, or hardware execution.
8. **Native x86_64 coverage beyond the scalar subset.** Arrays, aggregates and
   quantum are rejected there by design; the 35-example check covers scalars,
   strings, functions, recursion, loops and branches.
9. **Benchmark superiority.** The benchmarks are indicative, not a rigorous
   comparison; current output is slower than hand-written C/Rust.
10. **QASM integration into `loc build`.** Resolved: `loc build --target qasm3`.
11. **WASM, ARM64, RISC-V, PowerPC production readiness.** Scalar-core
    assembly emission only; no QEMU, no cross-linker, no runnable binary, no
    machine-output checks.

## Reproducibility notes

- Temp files: each `loc run`/`loc build` invocation uses a unique temporary
  directory (`TempDir::new("loc-...")`), avoiding races on shared
  `%TEMP%/loc-gen.c` / `loc-out.ll` / `loc-gen.s` paths.
- Target CPU: `-march=x86-64` is used instead of `-march=native` for
  reproducibility across machines. Binaries may still differ due to clang
  version differences.
