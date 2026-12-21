# Lingua Omnibus v0.1.0-rc2

Release candidate 2 for spec-0.1. Supersedes `v0.1.0-rc1`; the project
targets spec-0.1 ("Draft") and the API may still change.

RC1 remains an immutable snapshot at commit `52678be`. This document describes
what is new in RC2; it does not rewrite RC1's notes.

## What changed since RC1

- **Studio desktop UI** (`studio/`): Tauri 2 shell with typed Rust commands
  over `loc`, `lotest`, and the `ci/` verification scripts; React + Zustand +
  Zod frontend; SQLite persistence (preferences, cached results, session
  history); English/Romanian UI strings; bundled `.lo` fixtures; AST/LIR
  views; parity group selection; structured command errors.
- **LLM package**: `packages/llm/src/transformer.c` is now a real, trainable
  decoder-only transformer (causal multi-head attention, LayerNorm, GELU FFN,
  cross-entropy loss, manual backpropagation, AdamW with warmup + cosine decay,
  top-k sampling, weight save/load), with a gradient-check/overfit self-test
  and a bundled public-domain training corpus.
- **loc**: restored `dump-ast --canonical` after a regression, so the canonical
  AST is available again to the parity scripts and to Studio.
- **Docs**: aligned the verification numbers across `README.md`,
  `IMPLEMENTATION_STATUS.md`, `docs/STATUS.md`, `docs/proof.md` and
  `docs/QUICK_START.md`.
- **Test accounting**: RC1 recorded 153 tests as 116 conformance + 37 negative.
  After the closure fixes, `037_post_nll_capture_release` passes and was
  reclassified as `tests/conformance/mem/070/post_nll_capture_release.lo`, so
  RC2 reports 117 conformance + 36 negative (the same 153 total).
- **Version**: all toolchain, package, and Studio manifests are at
  `0.1.0-rc2`.

## Verified at this tag

| Evidence | Result |
|---|---|
| Conformance + negative tests (`lotest`) | 153 / 153 (117 conformance + 36 negative) |
| Examples passing `loc check` | 127 / 127 |
| Cross-language AST parity (27 programs × 7 languages) | 189 variants, 27/27 groups identical |
| Cross-language AST/LIR parity over examples | 22 / 22 groups (hello-world: 9 languages) |
| Language packs exercised end-to-end | 9 (en, ro, de, ja, es, ru, fr, ar, zh) of 30 |
| Backend equivalence C ↔ LLVM | 115 examples agree, 0 disagreements |
| Backend equivalence C ↔ native x86_64 | 99 examples agree, 0 disagreements |
| WASM backend (validate + WASI run) | 16 / 16 checks |
| UTF-8 validity | 759 files, no BOM/mojibake |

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

Studio (Tauri 2 + React):

```powershell
cd studio
npm install
npm run dev        # browser preview
npm run tauri dev  # desktop shell
npm run test:rust  # Rust command tests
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
- **Tooling**: `loc`, `lotest`, `lofmt`, `lodoc`, `lopm`, `lolsp`, `Studio`.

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
  All of these over-restrict rather than miscompile.
- GC is a mark-and-sweep heap in the runtime; generated code does not yet emit
  root marking (GC is optional per SPEC-04).
- No hosted package registry; `lopm` has an HTTP registry client and Ed25519
  package signing.
- **Studio** needs built `loc`/`lotest` binaries for real data; outside the
  Tauri shell it runs with deterministic preview data.
- **LLM package**: an educational transformer, not a production LLM runtime;
  it trains from scratch and cannot load Qwen/Llama weights.

## Spec status

The normative documents are spec-0.1 drafts; this release is a candidate, not
a 1.0.
