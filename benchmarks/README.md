# Benchmarks

Micro-benchmarks comparing Lingua Omnibus against native C and Rust.

## Methodology

Each benchmark is compiled with `-O3 -march=x86-64 -flto -fuse-ld=lld -fomit-frame-pointer`
and run 10 times. The median run time is reported. All tests run on the same
machine under the same conditions.

## fib(30)

Naive recursive Fibonacci — 832040 calls. Tests function call overhead and
integer arithmetic.

| Implementation | Median Time | Notes |
|---|---|---|
| LO C backend (-O3 -march=x86-64 -flto -fomit-frame-pointer) | ~32ms | Via clang transpilation |
| LO LLVM backend (-O3 -march=x86-64 -flto -fomit-frame-pointer) | ~33ms | Direct LLVM IR |
| Native C (-O3 -march=x86-64) | 1ms | Hand-written C |
| Rust (rustc -O3) | 1ms | Hand-written Rust |

Honest assessment: these numbers are **indicative only**. LO was roughly 32×
slower than hand-written C and Rust on this single workload (~32 ms vs 1 ms) on
one machine, with limited statistical analysis. The C and LLVM backends performed
similarly for this workload. LO prioritizes correctness and multilingual
support over peak performance at spec-0.1; this is not a performance claim.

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

Run with:
```bash
bash benchmarks/fib/benchmark.sh
```