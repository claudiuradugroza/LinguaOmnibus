# Benchmarks

Micro-benchmarks comparing Lingua Omnibus against native C and Rust.

## Methodology

Each benchmark is compiled with `-O3 -march=native` and run 5 times. The median
run time is reported. All tests run on the same machine under the same
conditions.

## fib(30)

Naive recursive Fibonacci — 832040 calls. Tests function call overhead and
integer arithmetic.

| Implementation | Median Time | Notes |
|---|---|---|
| LO C backend (-O3 -march=native) | 31ms | Via clang transpilation |
| LO LLVM backend (-O3 -march=native) | 31ms | Direct LLVM IR |
| Native C (-O3 -march=native) | 1ms | Hand-written C |
| Rust (rustc -O3) | 1ms | Hand-written Rust |

Honest assessment: these numbers are **indicative only**. LO was roughly 30×
slower than hand-written C and Rust on this single workload (31 ms vs 1 ms) on
one machine, with no statistical analysis. The C and LLVM backends performed
similarly for this workload. LO prioritizes correctness and multilingual
support over peak performance at spec-0.1; this is not a performance claim.

Run with:
```bash
bash benchmarks/fib/benchmark.sh
```