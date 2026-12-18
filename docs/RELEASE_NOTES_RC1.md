# Lingua Omnibus v0.1.0-rc1

Release candidate 1 for spec-0.1. This is the first tagged release; the
project targets spec-0.1 ("Draft") and the API may still change.

## What this release is

A multilingual programming language toolchain: source written with the
keywords of any language pack compiles to the same canonical AST and the same
LIR structure, and from there to native code.

## Verified at this tag

| Evidence | Result |
|---|---|
| Conformance + negative tests (`lotest`) | 153 / 153 (116 conformance + 37 negative) |
| Examples passing `loc check` | 127 / 127 |
| Cross-language AST parity (27 programs × 7 languages) | 189 variants, 27/27 groups identical |
| Cross-language AST/LIR parity over examples | 22 / 22 groups (hello-world: 9 languages) |
| Language packs exercised end-to-end | 9 (en, ro, de, ja, es, ru, fr, ar, zh) of 30 |
| Backend equivalence C ↔ LLVM | 115 examples agree, 0 disagreements |
| Backend equivalence C ↔ native x86_64 | 99 examples agree, 0 disagreements |
| WASM backend (validate + WASI run) | 16 / 16 checks |
| UTF-8 validity | 741 files, no BOM/mojibake |

Every number is reproducible with the commands in
[`proof.md`](proof.md). CI results are attached to the tagged commit.

## How to build and test

Prerequisites: Rust 1.75+ and clang/LLVM on `PATH` (see
[`QUICK_START.md`](QUICK_START.md)).

```powershell
cargo build --release --manifest-path impl/loc/Cargo.toml
cargo build --release --manifest-path impl/lotest/Cargo.toml
impl/target/release/loc.exe run examples/hello-world/hello-en.lo
impl/target/release/lotest.exe
```

## What is supported

- **Languages**: 30 packs; 9 exercised end-to-end (en, ro, de, ja, es, ru, fr,
  ar, zh); the other 21 have translated keywords only.
- **Backends**: C (reference), LLVM, native x86_64, WASM (wasm32-wasi),
  OpenQASM 3.0 (separate tool), ARM64/RISC-V/PowerPC scalar assembly emission
  (not runnable).
- **Features**: ownership/borrowing enforced, effects checked, closures,
  async/await/spawn (OS threads), macros, match, option/result with `?`
  propagation, generics with bounds and monomorphisation, std.string/std.db.

## Known limitations

See section "What is not claimed" in [`proof.md`](proof.md) and
[`../IMPLEMENTATION_STATUS.md`](../IMPLEMENTATION_STATUS.md). Highlights:

- Byte-identical *machine code* is not claimed. What is guaranteed is
  byte-identical LIR for the same source (CONV-042) and structurally identical
  AST/LIR across languages after normalizing string data and identifiers.
- ARM64/RISC-V/PowerPC emit assembly only (no cross-linker/QEMU).
- WASM targets wasm32-wasi; closures and quantum are rejected there.
- **Closures**: one capture mode per LIR closure instruction; `move` applies
  to every capture (no partial move); mutation analysis is conservative under
  shadowing; NLL releases only one capture per closure after its last use.
  All of these over-restrict rather than miscompile, and are deferred until a
  concrete use case emerges. Contract tests: `034_move_is_global`,
  `035_two_shared_captures_assign`, `036_conservative_mutation_shadow`,
  `037_post_nll_capture_release`.
- GC is a mark-and-sweep heap in the runtime (`lo_gc_collect`/`lo_gc_mark`
  exported); generated code does not yet emit root marking (GC is optional per
  SPEC-04).
- No hosted package registry; `lopm` has an HTTP registry client and Ed25519
  package signing.
- The `?` operator propagates at runtime on all four backends, but
  `Option`/`Result` have a runtime representation only in the runnable
  backends; structural equality is not implemented.

## Spec status

The normative documents are spec-0.1 drafts; this release is a candidate, not
a 1.0.
