# RFC-0005: WASM Playground — Design Document

Status: Draft
Author: Claudiu Groza (Vemeth)
Created: 2026-12-22
Target spec version: spec-0.1
Depends on: SPEC-01 (Lexical), SPEC-02 (Grammar), SPEC-03 (Type system), SPEC-09 (Toolchain), SPEC-14 (Canonical AST), SPEC-15 (LIR)
Supersedes: none

## 1. Summary

This RFC proposes a browser playground for Lingua Omnibus: the compiler
front-end compiled to WebAssembly, running entirely in the page, with the
language packs passed in by the UI. The playground can check a program, show
its canonical AST, and show its LIR — with no installation, no server, and no
network round-trip per keystroke.

The first milestone is **compile-only**: user code is analyzed, never
executed. Running programs in the browser is a separate, later step (§9).

## 2. Motivation

### 2.1 Why

- Trying Lingua Omnibus currently requires Rust, clang/LLVM, and a checkout.
  That is a large barrier for the exact audience the language targets:
  people who program in their own natural language.
- A playground is the most direct way to show the core promise: the same
  program in EN/RO/AR/ZH produces the same canonical AST and the same LIR
  structure.
- The existing Hugging Face Space is a JavaScript mock of the compiler. A
  real WASM build replaces the mock with the actual implementation.

### 2.2 Why not a server

- The project is offline-first and has no telemetry; sending source code to a
  server contradicts that.
- A static page with a WASM module can be hosted anywhere (GitHub Pages,
  Hugging Face Spaces, a file://-like preview) with zero backend cost.

### 2.3 Why not now (in RC1/RC2)

The compiler still has partial type checking, canonical AST and LIR, and the
native backends shell out to clang. The playground deliberately exposes only
the front-end, so it does not depend on the native backend state.

## 3. Architecture

```
┌──────────────────────────────────────────────────────────┐
│ Browser page (static HTML/JS)                             │
│  ┌────────────────┐   ┌───────────────────────────────┐  │
│  │ Editor + pack  │──▶│ loc-wasm (Rust → wasm32)       │  │
│  │ selector       │   │  lexer → parser → typechecker │  │
│  │                │◀──│  canonical AST / LIR          │  │
│  └────────────────┘   └───────────────────────────────┘  │
│         │                                                 │
│         └── language pack JSON (from langpacks/)           │
└──────────────────────────────────────────────────────────┘
```

### 3.1 Build target

- Target: `wasm32-unknown-unknown` (no WASI).
- No `wasm-bindgen`, no `wasm-pack`: the module exports a small, documented C
  ABI and the page instantiates it with `WebAssembly.instantiateStreaming`.
  This keeps the build to a plain `cargo build --target wasm32-unknown-unknown`
  and avoids a second toolchain.
- New crate: `impl/loc-wasm` (crate-type `cdylib`), depending on the `loc`
  library.

### 3.2 Memory ABI

The module exports:

| Export | Signature | Purpose |
|---|---|---|
| `lo_alloc` | `(len: usize) -> *mut u8` | allocate an input buffer |
| `lo_free` | `(ptr: *mut u8, len: usize)` | free an input buffer |
| `lo_analyze` | `(mode, src_ptr, src_len, pack_ptr, pack_len, grammar_ptr, grammar_len, messages_ptr, messages_len) -> *mut u8` | run the front-end |

`lo_analyze` writes a result encoded as `[u32 little-endian length][UTF-8 JSON]`
and returns its pointer; the caller reads the length, decodes the JSON, and
calls `lo_free`. `mode` is one of `check`, `ast`, `lir`. Errors are returned as
JSON (`{"ok":false,"error":{"code":"...","message":"..."}}`), never as a trap.

### 3.3 Language pack loading

`LanguagePack::load(iso, root)` currently reads `langpacks/{iso}/keywords.json`
and `grammar.json` from disk. It is refactored into:

- `LanguagePack::from_json(iso, keywords_json, grammar_json)` — pure;
- `LanguagePack::load(...)` — reads the files and calls `from_json`.

The playground embeds the 30 packs as JSON at build time and passes the
selected pair into WASM. No filesystem is needed. An optional `errors.json`
catalog is passed alongside so compiler diagnostics are localized in the page
too.

### 3.4 Front-end entry points

The `loc` library exposes the modules already declared in `lib.rs`. The
canonical AST dumper currently lives in `main.rs`; it moves to
`impl/loc/src/canonical.rs` so both the CLI and the WASM crate can call it.

The WASM entry point performs the same sequence as the CLI:

1. `Lexer::new(source, Some(pack))`
2. `Parser::new(lexer).parse()`
3. `macros::expand_macros(...)`
4. mode-dependent:
   - `check`: `TypeChecker::new().check(&ast)`
   - `ast`: `canonical::dump_ast_canonical(&ast)`
   - `lir`: `LirEmitter::new().emit(&ast)`

No backend, no subprocess, no filesystem, no clock.

## 4. Frontend

- Static page: editor, language-pack selector, mode switch (check / AST / LIR),
  output pane, and a status line.
- The packs are generated from `langpacks/*/keywords.json` + `grammar.json`
  into a single JSON asset at build time (a small Node or Rust script).
- First home: `playground/` in the repository; deployable to the existing
  Hugging Face Space (replacing the mock).
- Optional later: embed the same module in Studio as a "Web" mode.

## 5. Testing

- **Parity with native `loc`**: for every `.lo` file in `examples/`, run both
  `loc` (native CLI) and the WASM module in Node, and compare:
  - `check`: exit status (ok / first error code);
  - `ast`: canonical JSON (modulo `lingua_meta.pack`, as the parity scripts do);
  - `lir`: LIR text (modulo string literal contents).
- **ABI tests**: allocation round-trip, invalid mode, malformed pack JSON,
  oversized input.
- The parity harness runs in CI (`ci/verify-wasm-playground.py` or a Node
  script).

## 6. Security

- The MVP does not execute user code, so there is no sandbox question.
- The module has no WASI imports: no filesystem, no network, no clock.
- Phase 2 (execution) must run generated code in a separate Web Worker with a
  WASI shim and no host capabilities, and must never run it in the page's own
  origin.

## 7. Alternatives considered

| Alternative | Why rejected |
|---|---|
| Full `loc` + WASI with a virtual FS | Pulls in the native backends and `std::process`; much larger surface for a first milestone. |
| Server-side compiler API | Violates offline-first/privacy and adds hosting. |
| JS reimplementation of the lexer/parser | A second implementation that can drift from the reference; no parity guarantee. |

## 8. Drawbacks

- The playground does not run programs in phase 1; it demonstrates the
  compiler front-end, not execution.
- `wasm32-unknown-unknown` has no threads; the type checker is single-threaded,
  so this is fine.
- Language packs must be regenerated when they change; the build script keeps
  that explicit.

## 9. Future work (phase 2)

- Compile the program to the existing WASM backend and execute it under a WASI
  shim in a Worker, with stdout captured.
- Share the module with Studio.
- Support `#lingua:` detection in the playground (currently the pack selector
  is explicit).

### Implementation update (2026-12-22)

The phase-2 MVP is implemented: the playground's `Run` mode compiles the
program with the WASM backend and executes it in a Web Worker
(`playground/worker.js`) through a minimal WASI shim
(`playground/wasi-shim.js`, `fd_write`/`proc_exit`). `playground/test-execution.mjs`
runs 15 example programs - including six language variants of fibonacci - and
compares their output with the reference results from `ci/verify-wasm.py`.
The page is deployed at <https://huggingface.co/spaces/vemeth/lingua-omnibus-playground>.

## 10. Milestones

1. `LanguagePack::from_json` + `canonical` moved into the library.
2. `impl/loc-wasm` crate with the ABI and a Node loader test.
3. `playground/` static page and pack asset generation.
4. Parity harness for all examples, wired into CI.
5. Deploy to the Hugging Face Space.
