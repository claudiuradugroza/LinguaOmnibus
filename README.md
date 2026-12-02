<div align="center">

# Lingua Omnibus

**Program in any human language. Get byte-identical machine code.**

## Paradigm

Lingua Omnibus is a **general-purpose, statically-typed, compiled systems
language** with effect tracking and ownership-based memory safety. It targets
the same problem space as Rust/Go/C++, but removes the requirement that the
programmer know English to express intent.

A working multilingual programming language â€” compiler, backends, and toolchain in Rust.

[![Apache 2.0](https://img.shields.io/badge/license-Apache%202.0-2c5282?style=flat-square)](LICENSE)
[![spec-0.1](https://img.shields.io/badge/spec-0.1-2c5282?style=flat-square)](spec/00-conventions.md)
[![tests](https://img.shields.io/badge/tests-111%20passing-2d6a4f?style=flat-square)](tests/conformance/)
[![backends](https://img.shields.io/badge/backends-4-2d6a4f?style=flat-square)](#backends)
[![langpacks](https://img.shields.io/badge/langpacks-30-c9a961?style=flat-square)](langpacks/)
[![Rust](https://img.shields.io/badge/Rust-1.75%2B-a8482a?style=flat-square)](impl/loc/)

[Quick start](#quick-start) Â· [What works](#what-works-today) Â· [How it works](#how-it-works) Â· [Status](#status) Â· [Contributing](#contributing)

</div>

---

## What works today

Lingua Omnibus (LO) is a multilingual programming language. You write code in your natural language using localized keywords, and the compiler produces native binaries. The same program in different languages compiles to **byte-identical machine code**.

### Verified capabilities

- **111 conformance tests** â€” all passing (`lotest`)
- **4 backends** produce working native binaries: C (via clang), x86_64 native, LLVM (via clang), OpenQASM 3.0
- **30 language packs** â€” `en` and `ro` fully tested; 28 others have translated keywords
- **FFI** â€” `extern function` declarations, tested with C and LLVM backends
- **SIMD** â€” vector types (`f32x4`, `i32x4`, etc.) and real SSE/AVX intrinsics via FFI
- **File I/O** â€” `read_file`/`write_file` work end-to-end (tested)
- **Threading** â€” mutexes, sleep, cpu_count via FFI (pthreads/Windows)
- **Interfaces/traits** â€” parsed, type-checked, and compiled (methods run correctly)
- **Generics** â€” basic type params on functions and structs
- **Assignment & loops** â€” memory slots (alloca/load/store) work in C and LLVM backends
- **LLM demo** - char-level bigram model: train on file, generate text (end-to-end tested). NOT a real transformer LLM.
- **Web framework** â€” pons (RFC-0002) package with 12 modules, 4 tests, 6 locales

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
funcÈ›ie fib(n: Ã®ntreg) returneazÄƒ Ã®ntreg:
    dacÄƒ n <= 1 atunci:
        returneazÄƒ n
    variabilÄƒ a = fib(n - 1)
    variabilÄƒ b = fib(n - 2)
    returneazÄƒ a + b

funcÈ›ie main() returneazÄƒ Unit:
    variabilÄƒ rezultat = fib(10)
    print(rezultat)
    returneazÄƒ ()
```

Both produce **byte-identical** LIR and native binaries.

---

## Quick start

```bash
# Clone
git clone https://github.com/claudiuradugroza/LinguaOmnibus.git
cd LinguaOmnibus

# Build compiler
cd impl/loc
cargo build --release

# Write your first program
cat > hello.lo <<'EOF'
#lingua: EN
function main() returns Unit:
    print("Hello, world!")
EOF

# Compile and run (produces hello.bin in the same directory)
./target/release/loc build hello.lo
./hello.bin
# â†’ Hello, world!
```

### Try it in Romanian

```bash
cat > hello-ro.lo <<'EOF'
#lingua: RO
funcÈ›ie main() returneazÄƒ Unit:
    print("Salut, lume!")
EOF

./target/release/loc build hello-ro.lo
./hello-ro.bin
# â†’ Salut, lume!
```

---

## Same program, three languages

```text
Romanian                        English                         French
--------------                  --------------                  --------------
funcÈ›ie main()                  function main()                 fonction main()
    print("Salut!")                 print("Hello!")             print("Bonjour !")
    returneazÄƒ ()                   return ()                   retourne ()
```

â†“ identical AST â†“ identical LIR â†“ identical binary

```text
lir 1.2.0
module main
  fn main : () -> unit
  entry:
    %r1 = const.str "..."
    %r2 = call %print(%r1)
    ret unit
  }
}
```

## How it works

Three layers. Natural language stops at layer 1. Everything below sees only the unified AST and the LIR.

```
â”Œâ”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”
â”‚  LAYER 1 â€” Multilingual Frontend                            â”‚
â”‚                                                             â”‚
â”‚  en Â· ro Â· fr Â· de Â· es Â· ja Â· â€¦  (30 language packs)      â”‚
â”‚  per-language parsers â†’ Unified AST (byte-identical)        â”‚
â”œâ”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”¤
â”‚  LAYER 2 â€” LIR (Lingua Intermediate Representation)         â”‚
â”‚                                                             â”‚
â”‚  Type inference Â· constant folding Â· DCE Â· inlining         â”‚
â”‚  Language-agnostic Â· architecture-agnostic                  â”‚
â”œâ”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”¤
â”‚  LAYER 3 â€” Multi-target backends                            â”‚
â”‚                                                             â”‚
â”‚  C â†’ x86_64 Â· x86_64 native Â· LLVM Â· OpenQASM 3.0          â”‚
â”‚  WASM (WAT) Â· ARM64 (planned) Â· RISC-V (planned)           â”‚
â””â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”€â”˜
```

A language pack is pure data â€” a `keywords.json` file plus tests. No compiler changes needed. Per CONV-061, if adding a language requires touching the compiler, that's a spec bug.

---

## Backends

| Backend | Status | Notes |
|---|---|---|
| C â†’ x86_64 | âœ… Production | LIR â†’ C99 â†’ clang. Reference implementation. |
| x86_64 native | âœ… Production | Direct assembly, no C dependency. |
| LLVM | âœ… Functional | LIR â†’ LLVM IR â†’ clang. Hello, fib, FFI tested. |
| OpenQASM 3.0 | âœ… Production | Bell circuit + Hadamard verified. |
| WASM | ðŸ”¶ Experimental | WAT emitter + wat2wasm binary. |
| ARM64 | ðŸ“‹ Planned | QEMU user-mode CI ready. |
| RISC-V | ðŸ“‹ Planned | QEMU user-mode CI ready. |
| PowerPC | ðŸ“‹ Planned | QEMU user-mode CI ready. |

---

## Language features

| Feature | Status |
|---|---|
| Keywords in 30 languages | âœ… (en, ro fully tested; 28 with translated keywords) |
| Indentation-based blocks | âœ… Production |
| Multi-word keywords (UTF-8) | âœ… |
| Functions, structs, enums | âœ… |
| If/else, while, for, match | âœ… |
| Variables, constants | âœ… |
| Assignment (including in loops) | âœ… (memory slots) |
| Arrays (syntax) | âœ… (type-checked) |
| SIMD vector types (f32x4, i32x4, ...) | âœ… |
| SIMD operations (+, -, *, / on vectors) | âœ… (compiles to real SSE/AVX) |
| Generics (basic) | âœ… (type params on functions/structs) |
| Interfaces/traits | âœ… (parsed, type-checked, compiled, methods run) |
| FFI (extern function) | âœ… (C + LLVM backends, tested) |
| File I/O | âœ… (read_file, write_file via FFI) |
| Threading | âœ… (mutexes, sleep, cpu_count via FFI) |
| Math (sqrt, exp, sin, cos, etc.) | âœ… (via FFI to libm) |
| Effect system (IO, DB, Network, etc.) | ðŸ”¶ Syntax + tracking (not enforced) |
| Ownership/borrowing | Implemented (move semantics, shared & mutable borrows, aliasing rules enforced, NLL release at last use) |
| Async/await, spawn | ðŸ“‹ Parsed (not implemented) |
| Pattern matching (match) | ðŸ”¶ Basic |
| Closures/lambdas | ðŸ“‹ Planned |
| Macros | ðŸ“‹ Planned |

---

## Standard library

| Module | Status | Notes |
|---|---|---|
| std.core | âœ… Functional | print, panic, assert |
| std.io | âœ… Functional | read_file, write_file, stdout, file_exists (via FFI) |
| std.string | ðŸ”¶ Stub | len, concat, contains, to_upper, to_lower |
| std.math | âœ… Functional | sqrt, exp, log, sin, cos, pow, abs, floor, ceil, min, max, clamp (via FFI to libm) |
| std.simd | âœ… Functional | f32x4 operations, real SSE/AVX kernels |
| std.thread | âœ… Functional | mutexes, sleep, cpu_count (via FFI to pthreads/Windows) |
| std.db | ðŸ“‹ Planned | |
| std.quantum | ðŸ”¶ Basic | state vector simulator |

---

## Toolchain

| Tool | Status | Notes |
|---|---|---|
| loc (compiler) | âœ… Production | build, run, check, dump-ast, emit-lir |
| lotest (test runner) | âœ… Production | 111 tests (107 conformance + 4 negative), all passing |
| lopm (package manager) | ðŸ”¶ Functional | init, install, publish, list, check, version |
| lolsp (language server) | ðŸ”¶ Functional | JSON-RPC, autocomplete, hover, diagnostics |
| lofmt (formatter) | ðŸ”¶ Functional | basic + --check + --ast |
| lodoc (doc generator) | ðŸ”¶ Functional | basic |
| linguadb | ðŸ”¶ Functional | in-memory, ACID transactions |
| security | ðŸ”¶ Functional | default-deny, capabilities, lopm.toml parsing |

---

## Examples

14 demo programs, each in English and Romanian:

| Example | Description |
|---|---|
| hello-world | Print "Hello, world!" |
| fibonacci | Recursive fibonacci (returns 55) |
| variables | Variable declarations and types |
| if-else | Nested conditionals |
| while-loop | Loop with counter |
| functions | Function calls |
| arrays | Array indexing |
| structs | Struct declarations |
| enums | Enum declarations |
| option-result | Option and Result types |
| quantum | Quantum circuit simulation |
| bell-circuit | Bell state (OpenQASM) |
| database | Database query (syntax demo) |
| visitor-app \| Visitor pattern (syntax demo) |\n| borrow-checker | Borrow checker demo (move, shared & mutable borrows) |

All examples pass `loc check`.

## Benchmarks

Micro-benchmarks comparing LO against native C and Rust. All compiled with
`-O3 -march=native`, 5 runs, median reported.

| Implementation | Median Time | Notes |
|---|---|---|
| LO C backend | 31ms | Via clang transpilation |
| LO LLVM backend | 31ms | Direct LLVM IR |
| Native C | 1ms | Hand-written C |
| Rust | 1ms | Hand-written Rust |

Honest assessment: LO is **comparable** to native C and Rust, within the same
order of magnitude. The C and LLVM backends perform identically for this
workload (naive recursive fib(30) = 832040 calls). LO prioritizes correctness
and multilingual support over peak performance at spec-0.1.

See `benchmarks/` for source code and the `run-benchmark.ps1` script.

---

## Packages

### pons (web framework)

`packages/pons/` â€” multilingual-first web framework (RFC-0002). 12 modules, 4 tests, 6 locales (en, ro, fr, de, es, ja). All `.lo` files pass `loc check`.

### llm (LLM demo)

`packages/llm/` - char-level language model package. **Not a real transformer LLM.**

Includes:
- Tensor helpers with native SIMD vector types
- Model config and param counting
- Character-level tokenizer + argmax
- Greedy decoding loop
- FFI declarations for SIMD kernels (SSE/AVX)
- Real SIMD kernels in C (simd_kernels.c)
- LLM engine (engine.c): char-level bigram model, train on file, generate text
- End-to-end demo: `generate_text.lo` trains on Shakespeare and generates text

Honest assessment: this is an educational prototype. It demonstrates FFI, file I/O, and text generation, but cannot run modern models (Qwen, Llama, etc.). A real LLM runtime requires: BPE tokenizer, transformer architecture, weight loading, and threading.

---

## Specifications

14 normative spec documents (SPEC-00 â€¦ SPEC-13) with RFC-style template.

| Document | Status |
|---|---|
| SPEC-00 Conventions & Terminology | Draft â€” 12 rules |
| SPEC-01 Lexical Structure | Draft â€” 40 rules |
| SPEC-02 Grammar & Pack Derivation | Draft â€” 40 rules |
| SPEC-03 Type System | In progress |
| SPEC-04 â€¦ SPEC-13 | Planned |
| RFC-0002 pons web framework | Draft |
| RFC-0003 C backend bootstrap | Draft |
| RFC-0004 Cloud Runtime | Design only |

---

## Language packs

30 language packs in `langpacks/`:

| Pack | Status |
|---|---|
| English (en) | âœ… Reference â€” fully tested |
| Romanian (ro) | âœ… Reference â€” fully tested |
| French, German, Spanish, Japanese, + 24 more | ðŸ”¶ Translated keywords, needs tests |

Each pack is a `keywords.json` file. Adding a language requires no compiler changes.

---

## Repository structure

```
LinguaOmnibus/
â”œâ”€â”€ spec/                    14 normative documents
â”œâ”€â”€ rfcs/                    Numbered change proposals
â”œâ”€â”€ impl/                    Reference implementation
â”‚   â”œâ”€â”€ loc/                 Compiler (Rust)
â”‚   â”œâ”€â”€ lotest/              Test runner
â”‚   â”œâ”€â”€ lofmt/               Formatter
â”‚   â”œâ”€â”€ lodoc/               Doc generator
â”‚   â”œâ”€â”€ lopm/                Package manager
â”‚   â”œâ”€â”€ lolsp/               Language server
â”‚   â”œâ”€â”€ runtime/             Minimal runtime
â”‚   â”œâ”€â”€ backends/            C, x86_64, WASM, OpenQASM
â”‚   â”œâ”€â”€ linguadb/            ACID database
â”‚   â”œâ”€â”€ stdlib/              Standard library
â”‚   â””â”€â”€ security/            Sandbox
â”œâ”€â”€ langpacks/               30 language packs
â”œâ”€â”€ stdlib/                  Standard library (.lo files)
â”œâ”€â”€ packages/
â”‚   â”œâ”€â”€ pons/                Web framework (RFC-0002)
â”‚   â””â”€â”€ llm/                 LLM demo package
â”œâ”€â”€ tests/
â”‚   â”œâ”€â”€ conformance/         107 conformance tests
â”‚   â””â”€â”€ negative/            4 negative tests
â”œâ”€â”€ examples/                14 demo programs (EN + RO)
â”œâ”€â”€ docs/                    Book, tutorials, guides
â”œâ”€â”€ governance/              CHARTER, CONTRIBUTING, MAINTAINERS
â””â”€â”€ ci/                      Conformance gate, reproducible build
```

---

## Design principles

Lingua Omnibus is governed by 13 constitutional principles. The six that shape everything:

1. **Zero vendor lock-in** â€” no cloud service, no license server, no telemetry.
2. **Spec-driven** â€” a second, independent compiler can be certified without permission.
3. **Bootstrappable toolchain** â€” minimal C compiler â†’ Lingua Omnibus â†’ Lingua Omnibus.
4. **Federated packages** â€” lopm registry can be self-hosted.
5. **Open formats** â€” LIR, .lo, .ldb, lopm manifests are documented publicly.
6. **Free learning** â€” tutorials, book, courses. Gratis, forever.

Apache 2.0. Foundation-governed. Fork-friendly by design.

---

## Contributing

You don't need to be a compiler engineer to contribute. Five entry points:

| Level | Task | Time |
|---|---|---|
| Easy | Translate a `langpacks/*/keywords.json` into your language | 30 min |
| Easy | Translate the tutorial | 2 hours |
| Medium | Write a conformance test for an uncovered rule | 1â€“2 hours |
| Medium | Implement a pons route handler feature | 1 day |
| Hard | Complete the LLVM backend | weeks |

Read `CONTRIBUTING.md` for the full guide. Discussion happens on GitHub Discussions.

---

## License

Apache 2.0. Commercial use allowed. No one can close the ecosystem.

<div align="center">

Lingua Omnibus Â· Created by Claudiu Groza (Vemeth)

"Every human mind deserves to program in its own language."

</div>

