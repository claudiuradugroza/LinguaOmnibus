# Quick Start

This guide builds the reference compiler, runs the test suite, and compiles
programs in several natural languages. It has been verified on Windows 11; the
same commands work on Linux and macOS with the `.exe` suffix removed.

## Prerequisites

| Tool | Needed for | Notes |
|---|---|---|
| Rust 1.75+ | Building the compiler and test runner | `rustup` is the easiest install. |
| clang / LLVM | C and LLVM backends | Must be on `PATH`. The C backend also tries `gcc`, `cc`, and `tcc`. |
| Python 3 | CI verification scripts | Only needed for the parity checks. |

Check your tools:

```powershell
rustc --version
clang --version
python --version
```

## 1. Build

From the repository root:

```powershell
cargo build --release --manifest-path impl/loc/Cargo.toml
cargo build --release --manifest-path impl/lotest/Cargo.toml
```

The binaries are written to the workspace target directory:

```text
impl/target/release/loc.exe
impl/target/release/lotest.exe
```

On Linux/macOS they are `impl/target/release/loc` and
`impl/target/release/lotest`.

## 2. Check and run a program

```powershell
impl/target/release/loc.exe check examples/hello-world/hello-en.lo
# check: OK

impl/target/release/loc.exe run examples/hello-world/hello-en.lo
# Hello, world!
```

`loc run` builds a temporary native binary, runs it, and removes it. It does
not leave an artifact next to your source file.

Recursion and control flow:

```powershell
impl/target/release/loc.exe run examples/fibonacci/fibonacci-en.lo
# 55
```

## 3. Run the same program in other languages

Arabic (right-to-left):

```powershell
impl/target/release/loc.exe run examples/hello-world/hello-ar.lo
# مرحبا، العالم!
```

Chinese:

```powershell
impl/target/release/loc.exe run examples/hello-world/hello-zh.lo
# 你好，世界！
```

Romanian and French:

```powershell
impl/target/release/loc.exe run examples/hello-world/hello-ro.lo
impl/target/release/loc.exe run examples/hello-world/hello-fr.lo
```

Fibonacci in Arabic and Chinese also prints `55`:

```powershell
impl/target/release/loc.exe run examples/fibonacci/fibonacci-ar.lo
impl/target/release/loc.exe run examples/fibonacci/fibonacci-zh.lo
```

## 4. Inspect the AST and LIR

```powershell
impl/target/release/loc.exe emit-lir examples/hello-world/hello-en.lo
impl/target/release/loc.exe dump-ast --canonical examples/hello-world/hello-en.lo
```

Normalized LIR for every `hello-world` language variant:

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

## 5. Build a native binary

`loc build` writes `<source-stem>.bin` **next to the source file**. To avoid
overwriting the tracked example binaries, copy the source to a scratch
directory first:

```powershell
New-Item -ItemType Directory -Force scratch | Out-Null
Copy-Item examples/hello-world/hello-en.lo scratch/
impl/target/release/loc.exe build scratch/hello-en.lo --backend c
# Built: scratch\hello-en.bin

.\scratch\hello-en.bin
# Hello, world!
```

Backends:

```powershell
impl/target/release/loc.exe build scratch/hello-en.lo --backend c
impl/target/release/loc.exe build scratch/hello-en.lo --backend llvm
impl/target/release/loc.exe build scratch/hello-en.lo --backend x86_64
```

The C and LLVM backends are verified for the supported core. The `x86_64`
native backend covers the scalar core: 99 examples agree with the C backend,
including recursion, loops, and option/result with `?`; arrays, aggregates and
quantum are rejected there explicitly.

## 6. Run the test suite and proof checks

```powershell
impl/target/release/lotest.exe

python ci/verify-lir-parity.py
python ci/verify-semantic-parity.py
python ci/verify-backend-equivalence.py
python ci/verify-utf8.py
python ci/keyword_collision_check.py
```

Expected results:

```text
lotest:                        156 passed, 0 failed
LIR parity:                    22 / 22 groups
Semantic parity:               22 / 22 groups
Backend equivalence:           115 examples agree, 12 skipped
UTF-8:                         762 files valid, no BOM/mojibake
Keyword collisions:            30 packs, 1 warning (Spanish "y")
```

The skipped backend examples and the exact scope of every claim are documented
in [`docs/proof.md`](proof.md).

## 7. OpenQASM 3.0 emitter (optional)

The QASM emitter is a separate tool. Build it, emit LIR for the Bell circuit,
and translate that LIR:

```powershell
cargo build --release --manifest-path impl/qasm3/Cargo.toml

impl/target/release/loc.exe emit-lir examples/bell-circuit/bell-en.lo |
    Out-File -Encoding utf8 bell.lir
impl/target/release/qasm3.exe bell.lir
```

Output:

```text
OPENQASM 3.0;
include "stdgates.inc";

qubit[2] q;
bit[2] c;

h q[0];
cx q[0], q[1];
```

## Troubleshooting

| Symptom | Fix |
|---|---|
| `no C compiler found` | Install LLVM/clang and add `C:\Program Files\LLVM\bin` to `PATH`. |
| `no compiler found for LLVM IR` | The LLVM backend needs `clang` on `PATH`. |
| `unexpected character '\u{feff}'` | Save the `.lo` file as UTF-8 **without** a BOM. In VS Code, choose “UTF-8”, not “UTF-8 with BOM”. |
| `loc build` overwrote an example `.bin` | Build from a scratch copy, or use `loc run`. |
| `Unsupported instruction: ... index ...` | Dynamic array indexing is not implemented in the C backend yet. |
| `Unsupported instruction: ... closure ...` | Closures have frontend/LIR support only; backend code generation is not implemented. |
| `Unsupported instruction: effect.enter quantum` | Quantum effects are not implemented in the C/LLVM backends; use the QASM emitter. |

## Next steps

- [`docs/proof.md`](proof.md) — what is verified, and what is not.
- [`IMPLEMENTATION_STATUS.md`](../IMPLEMENTATION_STATUS.md) — component-level status.
- [`README.md`](../README.md) — project overview and feature table.
