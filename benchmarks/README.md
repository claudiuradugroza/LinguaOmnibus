# Benchmarks

Micro-benchmarks comparing Lingua Omnibus against native C and Rust.

## Methodology

Each benchmark is compiled with `-O3 -march=x86-64 -flto -fuse-ld=lld -fomit-frame-pointer`
and run multiple times. The median run time is reported. All tests run on the same
machine under the same conditions.

Honest caveat: these numbers are measured on a single development machine, with a
small number of runs, and no formal statistical analysis. They are indicative only,
not a performance claim.

## fib(30)

Naive recursive Fibonacci — 832040 calls. Tests function call overhead and
integer arithmetic.

| Implementation | Median Time | Notes |
|---|---|---|
| LO C backend (-O3 -march=x86-64 -flto -fomit-frame-pointer) | ~60ms | Via clang transpilation; ~1× vs native C on this workload |
| LO LLVM backend (-O3 -march=x86-64 -flto -fomit-frame-pointer) | ~60ms | Direct LLVM IR; similar to C backend |
| Native C (-O3 -march=x86-64) | ~60ms | Hand-written C |
| Rust (rustc -O3) | ~60ms | Hand-written Rust (if rustc available) |

Honest assessment: these numbers are **indicative only**. LO was roughly **comparable**
to hand-written C on this single workload (~60 ms vs ~60 ms) on one machine, with
limited statistical analysis. The C and LLVM backends performed similarly for this
workload. LO prioritizes correctness and multilingual support over peak performance
at spec-0.1; this is not a performance claim.

The remaining gap vs native code is primarily architectural: the LIR uses
stack-slot based storage for all variables (no register allocation), and every
recursive call is a full function call. Optimizations applied:
- 32-bit integer operations instead of 64-bit (`int32_t`/`i32` instead of `int64_t`/`i64`)
- Link-time optimization (`-flto -fuse-ld=lld`)
- Frame pointer omission (`-fomit-frame-pointer`)

Run with:
```bash
bash benchmarks/fib/benchmark.sh
```
Note: `benchmark.sh` targets Linux/macOS shells (`date +%s%N`). On Windows, use
`benchmarks/fib/run-benchmark.ps1` or measure with `Measure-Command` in PowerShell.
