<div align="center">

# Lingua Omnibus

**Program in any human language. Compile to the same program.**

**161/161 tests · 189 AST-parity variants in 7 languages · 9 packs end-to-end · 115 C↔LLVM equivalent examples**

## Paradigm

Lingua Omnibus is a **general-purpose, statically-typed, compiled systems language** with effect tracking and ownership-based memory safety. It targets the same problem space as Rust/Go/C++, but removes the requirement that the programmer know English to express intent.

A working multilingual programming language — compiler, backends, and toolchain in Rust.

[![Apache 2.0](https://img.shields.io/badge/license-Apache%202.0-2c5282?style=flat-square)](LICENSE)
[![spec-0.1](https://img.shields.io/badge/spec-0.1-2c5282?style=flat-square)](spec/00-conventions.md)
[![tests](https://img.shields.io/badge/tests-161%20passing-2d6a4f?style=flat-square)](tests/)
[![backends](https://img.shields.io/badge/backends-7-2d6a4f?style=flat-square)](#backends)
[![langpacks](https://img.shields.io/badge/langpacks-30-c9a961?style=flat-square)](langpacks/)
[![Rust](https://img.shields.io/badge/Rust-1.75%2B-a8482a?style=flat-square)](impl/loc/)

[Quick start](#quick-start) · [What works](#what-works-today) · [How it works](#how-it-works) · [Proof](docs/proof.md) · [Status](IMPLEMENTATION_STATUS.md) · [Contributing](#contributing)

</div>

---

## Status at a glance (2026-12-18)

| Evidence | Result |
|---|---|
| Conformance + negative tests (`lotest`) | **161 / 161** (122 conformance + 39 negative) |
| Examples passing `loc check` | **127 / 127** |
| Cross-language AST parity (27 programs × 7 languages) | **189 variants, 27/27 groups identical** |
| Cross-language AST/LIR parity over examples | **22 / 22 groups** (hello-world: 9 languages) |
| Language packs exercised end-to-end | **9** (en, ro, de, ja, es, ru, fr, ar, zh) of 30 |
| Backend equivalence C ↔ LLVM | **115 examples agree**, 11 outside the subset, 0 disagreements |
| Backend equivalence C ↔ native x86_64 | **99 examples agree**, 27 outside the subset, 0 disagreements |
| WASM backend (`WebAssembly.validate` + WASI run) | **16 / 16 checks** |
| UTF-8 validity | **780 files**, no BOM/mojibake |

Every number is reproducible from the commands in [docs/proof.md](docs/proof.md); limitations are listed there and in [IMPLEMENTATION_STATUS.md](IMPLEMENTATION_STATUS.md). Release notes: [docs/RELEASE_NOTES_RC2.md](docs/RELEASE_NOTES_RC2.md) (v0.1.0-rc2); RC1 archived in [docs/RELEASE_NOTES_RC1.md](docs/RELEASE_NOTES_RC1.md).

---

## Quick start

Prerequisites: Rust 1.75+ and clang/LLVM on `PATH`.

```powershell
cargo build --release --manifest-path impl/loc/Cargo.toml

impl/target/release/loc.exe check examples/hello-world/hello-en.lo
impl/target/release/loc.exe run examples/hello-world/hello-en.lo
# Hello, world!

impl/target/release/loc.exe run examples/fibonacci/fibonacci-en.lo
# 55
```

On Linux/macOS, use `impl/target/release/loc` (no `.exe`).

The same commands work in Arabic and Chinese:

```powershell
impl/target/release/loc.exe run examples/hello-world/hello-ar.lo   # مرحبا، العالم!
impl/target/release/loc.exe run examples/hello-world/hello-zh.lo   # 你好，世界！
```

Full build, test, and troubleshooting instructions: [`docs/QUICK_START.md`](docs/QUICK_START.md).

---

## What works today

Lingua Omnibus (LO) is a multilingual programming language. You write code in your natural language using localized keywords, and the compiler produces native binaries. The same program in different languages produces the same canonical AST (after normalizing string data and identifier spelling) and the same LIR structure (after normalizing string data).

### Verified capabilities

- **161 tests** — 122 conformance + 39 negative, all passing (`lotest`)
- **Cross-language parity** — 22 multi-language example groups produce identical ASTs (string data and identifier spelling normalized) and identical LIR (string data normalized)
- **Backend equivalence** — C and LLVM agree on stdout and exit code for 115 supported-core examples; C and native x86_64 agree on 99 scalar-core examples
- **30 language packs** — English, Romanian, French, Arabic, Chinese, Russian, German, Japanese, and Spanish are exercised by examples; 21 packs have translated keywords only
- **Arabic and Chinese** — parse, type-check, run, and print correct output; both are in the backend-equivalence set
- **FFI** — `extern function` declarations are parsed and emitted; linking depends on the external symbols
- **SIMD** — vector types (`f32x4`, `i32x4`, etc.) and SSE/AVX kernels via FFI
- **File I/O** — `read_file`/`write_file` via FFI (covered by conformance tests; backend coverage is partial)
- **Threading** — mutexes, sleep, cpu_count via FFI (pthreads/Windows)
- **Interfaces/traits** — basic parse/type-check/codegen support
- **Generics** — basic type params on functions and structs
- **Assignment & loops** — memory slots (`alloca`/`load`/`store`) work in the C and LLVM backends for the supported core
- **LLM engine** - a real, trainable decoder-only transformer (multi-head attention, LayerNorm, GELU, AdamW): trains on a text file and generates text (`packages/llm`)
- **Web framework** — pons (RFC-0002) package with 12 modules, 4 tests, 6 locales

The exact scope, commands, and known gaps are in [`docs/proof.md`](docs/proof.md).

### Quick demo

```lo
#lingua: EN
function fib(n: int32) returns int32:
    if n <= 1 then:
        return n
    var a = fib(n - 1)
    var b = fib(n - 2)
    return a + b

function main() returns Unit:
    var result = fib(10)
    print(result)
    return ()
```

Output: `55`

The same program in Romanian:

```lo
#lingua: RO
funcție fib(n: int32) returnează int32:
    dacă n <= 1 atunci:
        returnează n
    altfel:
        returnează fib(n - 1) + fib(n - 2)

funcție main() returnează Unit:
    variabilă rez = fib(10)
    print(rez)
    returnează ()
```

Both produce the same AST (string data and identifier spelling normalized) and the same LIR (string data normalized), and print `55`.

---

## Same program, three languages

```text
Romanian                        English                         French
----------------                --------------                  --------------
funcție main()                  function main()                 fonction main()
    print("Salut!")                 print("Hello!")             print("Bonjour !")
    returnează ()                   return ()                   retourne ()
```

— same AST shape — same LIR structure (string data aside) — equivalent behavior

### Russian, Japanese, and Chinese

```lo
#lingua: RU
функция main() возвращает Unit:
    print("Привет, мир!")
    вернуть ()

#lingua: JA
関数 main() returns Unit:
    print("こんにちは、世界！")
    返す ()

#lingua: ZH
函数 main() 返回类型 单位:
    print("你好，世界！")
    返回 ()
```

All three print their respective greetings and produce identical AST/LIR structure.

#### Russian Fibonacci

```lo
#lingua: RU
функция fib(n: int32) возвращает int32:
    если n <= 1 тогда:
        вернуть n
    вернуть fib(n - 1) + fib(n - 2)

функция main() возвращает Unit:
    переменная res = fib(10)
    print(res)
    вернуть ()
```

Output: `55`

---

```text
lir 1.2.0
module main {
  fn main : () -> unit
  entry:
    %r1 = const.str "..."
    %r2 = call %print(%r1)
    ret unit
  }
}
```

The LIR shown is normalized: the string literal is the only difference between
the three variants. Machine-code bytes are not claimed to be identical; C and
LLVM behavior is compared in the backend-equivalence check.

## How it works

Three layers. Natural language stops at layer 1. Everything below sees only the unified AST and the LIR.

```
┌─────────────────────────────────────────────────────────────────┐
│  LAYER 1 — Multilingual Frontend                                │
│                                                                 │
│  en · ro · fr · ar · zh · …  (30 language packs)                │
│  shared lexer/parser + per-language keywords → unified AST      │
├─────────────────────────────────────────────────────────────────┤
│  LAYER 2 — LIR (Lingua Intermediate Representation)             │
│                                                                 │
│  LIR emission · deterministic registers · type annotations      │
│  Language-agnostic · architecture-agnostic                      │
├─────────────────────────────────────────────────────────────────┤
│  LAYER 3 — Multi-target backends                                │
│                                                                 │
│  C → x86_64 · LLVM (verified core) · x86_64 (verified scalar core)      │
│  OpenQASM 3.0 · WASM · ARM64/RISC-V/PowerPC scalar emission      │
└─────────────────────────────────────────────────────────────────┘
```

A language pack is pure data — a `keywords.json` file plus tests. No compiler changes needed. Per CONV-061, if adding a language requires touching the compiler, that's a spec bug. Packs may also ship `errors.json` to localize compiler diagnostics (Romanian does); missing catalogs fall back to English.

---

## Backends

Backend status, verification scripts, and honest scope notes are maintained
in [`docs/STATUS.md`](docs/STATUS.md#component-status). The table below
summarizes; `docs/STATUS.md` is the source of truth.

| Backend | Status | Notes |
|---|---|---|
| C → x86_64 | ✅ Functional | Reference backend; 115-example C/LLVM equivalence subset |
| LLVM | ✅ Functional (core) | Same 115-example C/LLVM equivalence subset as C |
| x86_64 native | ✅ Functional (scalar core) | 99-example equivalence; scalars, strings, option/result with `?`, functions (≤4 params), recursion, loops, branches |
| OpenQASM 3.0 | ✅ Emitter (`loc build --target qasm3`) | Bell circuit emits `h` + `cx` |
| WASM | ✅ Functional (core, wasm32-wasi) | `loc build --target wasm32`: direct wasm32 binary encoding (no external assembler); validated with `WebAssembly.validate` and run under WASI for scalars, arrays, `len`, loops, branches, calls, print, option/result with `?`; closures/quantum rejected explicitly |
| ARM64 | ✅ Scalar emission (not runnable) | `loc build --target arm64`: AArch64 AAPCS64; `clang -c` where target available; no QEMU/cross-linker |
| RISC-V | ✅ Scalar emission (not runnable) | `loc build --target riscv64`: RV64 LP64; `clang -c` where target available; no QEMU/cross-linker |
| PowerPC | ✅ Scalar emission (not runnable) | `loc build --target powerpc64`: PowerPC64 ELFv2; instruction patterns verified; no toolchain/QEMU |

`loc targets` prints this matrix, including research targets (photonic, neuromorphic, chiplet) that have no backend.

---

## Language features

| Feature | Status |
|---|---|
| Keywords in 30 languages | ✅ (en, ro, fr, ar, zh, ru, ja exercised by examples; 23 translated only) |
| Indentation-based blocks | ✅ Production |
| Multi-word keywords (UTF-8) | ✅ |
| Functions, structs, enums | ✅ |
| If/else, while, for, match | ✅ |
| Variables, constants | ✅ |
| Assignment (including in loops) | ✅ (memory slots) |
| Arrays (syntax) | ✅ syntax/type-check; C and LLVM lower `alloca [elem; len]` plus per-element `store`, typed `index` |
| SIMD vector types (f32x4, i32x4, ...) | ✅ Parsed and type-checked; C backend emits SSE/AVX intrinsics (`_mm_set_ps`, `_mm_add_ps`, etc.); LLVM backend emits `<4 x float>` vector IR with `fadd`/`fsub`/`fmul`/`fdiv`; x86_64 native backend rejects explicitly. |
| SIMD operations (+, -, *, / on vectors) | ✅ C backend: SSE/AVX intrinsics per element type; LLVM backend: `<N x ty>` vector arithmetic; x86_64 native backend: rejected explicitly. |
| Generics (basic) | ✅ (type params on functions/structs) |
| Interfaces/traits | ✅ basic (parse, type-check, codegen) |
| FFI (extern function) | ✅ declarations; linking depends on external symbols |
| File I/O | ✅ (read_file, write_file via FFI; backend coverage partial) |
| Threading | ✅ (mutexes, sleep, cpu_count via FFI) |
| Math (sqrt, exp, sin, cos, etc.) | ✅ (via FFI to libm) |
| Effect system (IO, DB, Network, Quantum) | ✅ Enforced | Effects declared on functions; caller must declare callee's effects (E0501_undeclared_effect). Effect mismatch on assignment rejected (E0101_effect_mismatch). Quantum blocks require [QUANTUM]. `read_file`/`write_file` require [FILESYSTEM] per SPEC-05/SPEC-06; `print` is gated by the `io` capability only in sandbox mode (E0401_missing_capability). |
| Ownership/borrowing | Implemented (move semantics, shared & mutable borrows, aliasing rules enforced, NLL release at last use) |
| Async/await, spawn | ✅ Implemented (real OS threads) | `async function`, `await`, `spawn(closure)`, `JoinHandle.join()`. Async functions auto-carry `[IO]`; `await` only inside async (E0201); effects checked. `spawn` creates an OS thread running the closure concurrently (via `spawn_thread`); `await`/`join()` waits for the thread via `join_thread` and returns its result. No scheduling, `'static`/Send bounds, or async I/O suspension are checked in spec-0.1. |
| Pattern matching (match) | ✅ Implemented | Literal patterns (int, float, string, bool, char, null), `_` wildcard, identifier binding, or-patterns `a \| b`. First matching arm runs; arms checked in order. Tuple/struct/enum patterns are not implemented. |
| Closures/lambdas | ✅ Frontend + LIR + backend codegen; non-escaping closures lowered to direct calls of `__closure_N` with captures as leading arguments |
| Macros | ✅ Spec-0.1 subset | `macro name(params): block`, invoke `name!(args)`. Expression + statement-block bodies; nested macros; param shadowing; arity; unknown-macro; recursion guard (32). **Not hygienic**; args re-evaluated per `param` occurrence; injected names can capture; no compile-time eval, no pattern matching, no proc macros. |

---

## Standard library

| Module | Status | Notes |
|---|---|---|
| std.core | ✅ Functional | print, panic, assert |
| std.io | ✅ Functional | read_file, write_file, stdout, file_exists (via FFI) |
| std.string | ✅ Implemented | `len`, `concat`, `contains`, `to_upper`, `to_lower`. `len` counts Unicode scalar values; `concat` returns a freshly allocated string; `contains` checks substring. `to_upper`/`to_lower` convert ASCII letters only, leaving other UTF-8 (Arabic, Chinese, accented) bytes intact. |
| std.math | ✅ Functional | sqrt, exp, log, sin, cos, pow, abs, floor, ceil, min, max, clamp (via FFI to libm) |
| std.simd | ✅ Functional | f32x4 operations, real SSE/AVX kernels |
| std.thread | ✅ Functional | mutexes, sleep, cpu_count (via FFI to pthreads/Windows) |
| std.profile | ✅ Functional | monotonic clock (`now_ms`), `start`/`elapsed`/`report` (C, LLVM, x86_64; rejected on WASM) |
| std.net | ✅ Functional (C backend) | TCP sockets: `listen`, `accept`, `recv`, `send`, `close` (Winsock/BSD kernels) |
| std.db | ✅ Implemented (in-memory subset) | `db_create_table`, `db_insert`, `db_select`, `db_update`, `db_delete`. In-memory keyed-table; string values; `[DATABASE]`. No schema, `WHERE`, transactions (ACID), persistence, or concurrent access; separate `linguadb` embedded DB is implemented but `std.db` LO builtins are not wired to it. |
| std.quantum | ✅ Deterministic state-vector simulator in C/LLVM backends (alloc_qubit, H, CNOT, measure; reproducible most-probable measurement) |

---

## Toolchain

| Tool | Status | Notes |
|---|---|---|
| loc (compiler) | ✅ Functional | build, run, check, dump-ast, emit-lir |
| lotest (test runner) | ✅ Functional | 161 tests (122 conformance + 39 negative), all passing |
| lopm (package manager) | ✅ Implemented subset | `init`, `check`, `list`, `version`, `publish`, `install`, `keygen`, `verify`. `check`: loc.toml `[package]`, name, semver, BOM-free UTF-8, `.lo` `#lingua`. `publish`: verified local package staging `.lopm-packages/name-version/` with `CHECKSUMS.sha256` + Ed25519 signature; HTTP registry upload (tar.gz + `X-LOPM-Signature`). `install`: local directory → `vendor/`, verifying checksums and signatures (fail closed), `--vendor`/`--offline`, `--pubkey`, `list`. `lopm test` not implemented. End-to-end tested. |
| loregistry (reference registry) | ✅ Implemented | HTTP registry for lopm: `GET`/`PUT /packages/{name}/{version}`, `X-LOPM-Signature` propagation, `/index.json`, `latest` resolution, optional bearer token for publishes. End-to-end tested with `lopm publish` → `lopm install` (signature verified). |
| lolsp (language server) | ✅ Implemented subset | JSON-RPC (Content-Length); diagnostics; completion (keywords + builtins + std.string/std.db + async/match/spawn); hover (builtins + local fn/var + keyword); definition (fn/var/struct/enum); full-document formatting; rename + prepareRename (whole-document, word-boundary, Unicode-aware); shutdown. Real-time incremental sync is full-document sync; no code-action refactors; end-to-end tested. |
| lofmt (formatter) | ✅ Safe formatting + `--check` + `--ast` | Trailing whitespace, leading/trailing blank lines, final newline, CRLF→LF. Leading indentation untouched. `--ast` verifies source + output re-parse. |
| lodoc (doc generator) | ✅ Implemented | `///` + `/** */` doc-comments (LEX-084) attached to fn/struct/enum/interface/impl/const/var (multi-language keywords best-effort); Markdown rendering; `--output`; `--preserve-bidi` (LEX-085 Bidi strip by default); BOM-free UTF-8; `pub`, `async`, `extern`. Required public `///` per STD-008 can now be rendered. |
| linguadb | ✅ Implemented subset | Embedded persistent relational tables; `create_table`, `insert`, `select`, `update`, `delete`. `WHERE` (`=`,`!=`,`<`,`<=`,`>`,`>=`,`AND`,`OR`, parens); declared columns + type checks (Integer/Float/Boolean/String); per-process ACID `transaction` (atomicity/consistency/isolation/durability); atomic file replacement; process mutex. Simple documented `LINGUADB-TABLE v1` percent-escaped TSV. No client-server, cross-process locking, full SQL/JOIN/ORDER BY/GROUP BY, indexes, recovery journal, distributed. `std.db` LO builtins are separate in-memory. |
| security | ✅ Capability checking + standalone checker | SPEC-11 default-deny sandbox for `loc check/build/run --sandbox`, grants `io,database,network,filesystem,quantum`, `lopm.toml [capabilities]`, CLI `--capabilities`, effect↔capability mapping; `CapabilityChecker` in impl/security. No OS-level syscall sandbox; package signing is an opt-in lopm extension (Ed25519). |
| studio (desktop UI) | ✅ Core implemented | Tauri 2 + React + Zustand + Zod. Playground (check, run, AST, LIR, deterministic explanation) and Verify (LIR + semantic parity, test suite, backend equivalence, packs, keyword collisions). Typed Rust commands invoke `loc`, `lotest`, and the `ci/` scripts; browser preview runs without the shell. SQLite persistence (preferences, cached results, history) and en/ro UI strings included. |
| playground (WASM) | ✅ Implemented | `loc` lexer/parser/type checker/LIR/wasm backend compiled to `wasm32-unknown-unknown` (no WASI, no wasm-bindgen), with the 30 language packs passed from the page. Parity-tested against native `loc` on all examples and negative tests; compiled programs run in a Web Worker with a minimal WASI shim (15 execution cases, including 6 language variants). |

---

## Examples

127 `.lo` files across 24 example programs, in English, Romanian, French, Arabic, Chinese, German, Japanese, Spanish, and Russian. All 127 pass `loc check`.

| Example | Languages | Description |
|---|---|---|
| hello-world | EN, RO, FR, AR, ZH, RU, JA, DE, ES | Print a greeting; all 9 variants pass AST/LIR parity |
| fibonacci | EN, RO, AR, ZH, RU, JA, DE, ES | Recursive Fibonacci; prints 55 |
| variables | EN, RO, DE, JA, ES, RU | Variable declarations and typed printing (int, float, string, bool) |
| if-else | EN, RO, DE, JA, ES, RU | Nested conditionals |
| match | EN, RO, DE, JA, ES, RU | Pattern matching (literal, `_`, or-pattern; C/LLVM/x86_64 agree) |
| while-loop | EN, RO, DE, JA, ES, RU | Loop with counter |
| functions | EN, RO, DE, JA, ES, RU | Function calls |
| arrays | EN, RO, DE, JA, ES, RU | `alloca [elem; len]`, per-element `store`, typed `index`; C/LLVM/x86_64 agree |
| structs | EN, RO, DE, JA, ES, RU | Struct declarations |
| enums | EN, RO, DE, JA, ES, RU | Enum declarations |
| option-result | EN, RO, DE, JA, ES, RU | Option and Result types; `option-try-en`/`result-try-en` prove `?` early-return on C and LLVM |
| quantum | EN, RO, DE, JA, ES, RU | Deterministic state-vector simulator; effect.enter/exit quantum, alloc_qubit, H, CNOT, measure |
| bell-circuit | EN, RO, DE, JA, ES, RU | Bell state; verified with the QASM emitter |
| database | EN, RO, DE, JA, ES, RU | Database query syntax |
| visitor-app | EN, RO, DE, JA, ES, RU | Visitor pattern |
| borrow-checker | EN, RO, FR, DE, JA, ES, RU | Move and borrow demo; C/LLVM/x86_64 agree |
| cli-tool | EN, RO, FR | File I/O and loops; not in the non-interactive backend check |
| http-server | EN, RO, FR | HTTP server demo; long-running, not in the backend check |
| json-parser | EN, RO, FR | Parser demo; outside the supported core |
| closure | EN, RO, FR, DE, JA, ES, RU | Non-escaping closures lowered to `__closure_N` direct calls; C/LLVM/x86_64 agree |
| strings | EN, RO | std.string kernels: trim, index_of, substring, repeat, char_at, to_string, parse_int; C/LLVM agree |
| generics | EN, RO | Monomorphisation: one generic `combine<T>(a + b)` specializes to `combine$string` (concat) and `combine$i32` (add); C/LLVM agree |
| ffi-demo | EN | FFI declaration demo; requires external symbols to link |
| raport-exemplu | RO | Aplicație de analiză text în limba română: citește `input.txt`, numără linii/cuvinte/propoziții, cel mai lung cuvânt, histogramă lungimi; efect `[FILESYSTEM]`; rulează end-to-end pe backend-ul C |

The supported-core subset used by the backend-equivalence check is listed in
[`docs/proof.md`](docs/proof.md).

## Benchmarks

`benchmarks/fib/` contains an indicative naive `fib(30)` micro-benchmark. On the
development machine used for the last run, the LO C and LLVM backends were
roughly 30× slower than hand-written C and Rust (about 31 ms vs 1 ms).

This is **not** a rigorous benchmark: it is a single workload on one machine,
compiled with `-march=x86-64 -flto -fomit-frame-pointer` (not `-march=native`),
with no statistical analysis. It reflects a spec-0.1 compiler without advanced
optimization, not a performance claim. See `benchmarks/README.md` for the source
and script.

---

## Packages

### pons (web framework)

`packages/pons/` — multilingual-first web framework (RFC-0002). 12 modules, 4 tests, 6 locales (en, ro, fr, de, es, ja). All `.lo` files pass `loc check`.

### llm (language model package)

`packages/llm/` - a small, real transformer language model package.

Includes:
- **Trainable decoder-only transformer** (`transformer.c`): byte-level
  tokenizer, token + positional embeddings, causal multi-head attention,
  LayerNorm, GELU FFN, cross-entropy loss, manual backpropagation, AdamW
  with warmup + cosine decay, temperature/top-k sampling, binary weight
  save/load, gradient-check self-test
- Tensor helpers with native SIMD vector types
- Model config and param counting
- Character-level tokenizer + argmax, greedy decoding loop
- FFI declarations for SIMD kernels (SSE/AVX) and real SIMD kernels in C
- BPE tokenizer prototype (`tokenizer.c`)
- Legacy char-level bigram engine (`engine.c`), kept for the original
  end-to-end FFI example
- End-to-end example: `generate_text.lo` trains on *Alice in Wonderland*
  (`data/corpus.txt`) and generates text

Model card, configuration, C source and trained weights are published at
[vemeth/LinguaOmnibus](https://huggingface.co/vemeth/LinguaOmnibus) on Hugging Face.

Honest assessment: this is an educational transformer, not a production LLM
runtime. It trains from scratch on small text files; it cannot load modern
pretrained models (Qwen, Llama, etc.) - that needs GGUF/safetensors weight
loading, a production BPE tokenizer, and larger-scale compute.

---

## Specifications

15 normative spec documents (SPEC-00 … SPEC-15) with RFC-style template.

| Document | Status |
|---|---|
| SPEC-00 Conventions & Terminology | Draft — 12 rules |
| SPEC-01 Lexical Structure | Draft — 40 rules |
| SPEC-02 Grammar & Pack Derivation | Draft — 40 rules |
| SPEC-03 Type System | In progress |
| SPEC-04 Memory Model | Draft |
| SPEC-05 Effects & Concurrency | Draft |
| SPEC-06 Standard Library | Final — RC1 (STD-001…010) |
| SPEC-07 Backends | Draft |
| SPEC-08 LinguaDB | Draft |
| SPEC-09 Toolchain | Draft |
| SPEC-11 Security | Draft |
| SPEC-12 Compatibility & Versioning | Draft |
| SPEC-13 Governance | Draft |
| SPEC-14 Canonical AST | Draft |
| SPEC-15 Intermediate Representation (LIR) | Draft — LIR-001…042 (42 rules) |
| RFC-0002 pons web framework | Draft |
| RFC-0003 C backend bootstrap | Draft |
| RFC-0004 Cloud Runtime | Design only |

---

## Language packs

30 language packs in `langpacks/`:

| Pack | Status |
|---|---|
| English (en) | ✅ Reference — examples + parity + backend equivalence |
| Romanian (ro) | ✅ Reference — examples + parity + backend equivalence |
| German (de) | ✅ Reference — examples + parity + backend equivalence |
| Japanese (ja) | ✅ Reference — examples + parity + backend equivalence |
| Spanish (es) | ✅ Reference — examples + parity + backend equivalence |
| Russian (ru) | ✅ Reference — examples + parity + backend equivalence |
| French (fr) | ✅ Example parity; hello-fr in backend equivalence |
| Arabic (ar) | ✅ hello + fibonacci run; parity + backend equivalence |
| Chinese (zh) | ✅ hello + fibonacci run; parity + backend equivalence |
| Italian, Polish, + 19 more | ⚠️ Translated keywords only; no end-to-end tests yet |

Each pack is a `keywords.json` file. Adding a language requires no compiler changes.

---

## Repository structure

```
LinguaOmnibus/
├── spec/                    15 normative documents (SPEC-00…15)
├── rfcs/                    Numbered change proposals
├── impl/                    Reference implementation
│   ├── loc/                 Compiler (Rust)
│   ├── lotest/              Test runner
│   ├── lofmt/               Formatter
│   ├── lodoc/               Doc generator
│   ├── lopm/                Package manager
│   ├── loregistry/          Reference package registry
│   ├── lolsp/               Language server
│   ├── runtime/             Minimal runtime
│   ├── backends/            C, x86_64, WASM, OpenQASM
│   ├── linguadb/            ACID database
│   ├── stdlib/              Standard library
│   └── security/            Sandbox
├── studio/                  Desktop UI (Tauri 2 + React)
├── playground/              WASM playground (loc front-end in the browser)
├── langpacks/               30 language packs
├── stdlib/                  Standard library (.lo files)
├── packages/
│   ├── pons/                Web framework (RFC-0002)
│   └── llm/                 Language model package
├── tests/
│   ├── conformance/         122 conformance tests
│   └── negative/            39 negative tests
├── examples/                24 programs, 127 .lo files (EN/RO/FR/AR/ZH/DE/JA/ES/RU)
├── docs/                    Quick start, proof, book, tutorials
├── governance/              CHARTER, CONTRIBUTING, MAINTAINERS
└── ci/                      Parity, backend, UTF-8, and keyword checks
```

---

## Design principles

Lingua Omnibus is governed by 13 constitutional principles. The six that shape everything:

1. **Zero vendor lock-in** — no cloud service, no license server, no telemetry.
2. **Spec-driven** — a second, independent compiler can be certified without permission.
3. **Bootstrappable toolchain** — minimal C compiler → Lingua Omnibus → Lingua Omnibus.
4. **Federated packages** — lopm registry can be self-hosted.
5. **Open formats** — LIR, .lo, .ldb, lopm manifests are documented publicly.
6. **Free learning** — tutorials, book, courses. Gratis, forever.

Apache 2.0. Foundation-governed. Fork-friendly by design.

---

## Contributing

You don't need to be a compiler engineer to contribute. Five entry points:

| Level | Task | Time |
|---|---|---|
| Easy | Translate a `langpacks/*/keywords.json` into your language | 30 min |
| Easy | Translate the tutorial | 2 hours |
| Medium | Write a conformance test for an uncovered rule | 1–2 hours |
| Medium | Implement a pons route handler feature | 1 day |
| Hard | Extend backend coverage (closures, quantum, arrays) | weeks |

Read `CONTRIBUTING.md` for the full guide. Discussion happens on GitHub Discussions.

---

## License

Apache 2.0. Commercial use allowed. No one can close the ecosystem.

<div align="center">

Lingua Omnibus · Created by Claudiu Groza (Vemeth)

"Every human mind deserves to program in its own language."

</div>
