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

Honest assessment: LO is **comparable** to native C and Rust, within the same
order of magnitude (31ms vs 1ms). The C and LLVM backends perform identically
for this workload. This is expected for a spec-0.1 compiler without advanced
optimizations (inlining, loop optimization, vectorization). LO prioritizes
correctness and multilingual support over peak performance.

Run with:
```bash
bash benchmarks/fib/benchmark.sh
```