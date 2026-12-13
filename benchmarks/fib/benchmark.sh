#!/usr/bin/env bash
# Fibonacci benchmark: LO (C backend) vs LO (LLVM) vs native C vs Rust
set -euo pipefail

REPO_ROOT="$(cd "$(dirname "$0")/.." && pwd)"
LOC="$REPO_ROOT/impl/target/release/loc.exe"
CLANG="C:\Program Files\LLVM\bin\clang.exe"

RUNS=5

echo "=== Lingua Omnibus fib(30) Benchmark ==="
echo "Fibonacci(30) = 832040"
echo ""

# --- LO C backend ---
echo "--- LO C backend (-O3 -march=native) ---"
for i in $(seq 1 $RUNS); do
    "$LOC" build benchmarks/fib/fib-en.lo --backend c >/dev/null 2>&1
    start=$(date +%s%N)
    benchmarks/fib/fib-en.bin >/dev/null 2>&1
    end=$(date +%s%N)
    echo "  Run $i: $(( (end - start) / 1000000 )) ms"
done

# --- LO LLVM backend ---
echo "--- LO LLVM backend (-O3 -march=native) ---"
for i in $(seq 1 $RUNS); do
    "$LOC" build benchmarks/fib/fib-en.lo --backend llvm >/dev/null 2>&1
    start=$(date +%s%N)
    benchmarks/fib/fib-en.bin >/dev/null 2>&1
    end=$(date +%s%N)
    echo "  Run $i: $(( (end - start) / 1000000 )) ms"
done

# --- Native C ---
echo "--- Native C (-O3 -march=native) ---"
for i in $(seq 1 $RUNS); do
    "$CLANG" -O3 -march=x86-64 -flto -fuse-ld=lld -fomit-frame-pointer -o benchmarks/fib/fib-native benchmarks/fib/fib-native.c >/dev/null 2>&1
    start=$(date +%s%N)
    benchmarks/fib/fib-native.exe >/dev/null 2>&1
    end=$(date +%s%N)
    echo "  Run $i: $(( (end - start) / 1000000 )) ms"
done

# --- Rust ---
echo "--- Rust (rustc -O3) ---"
if command -v rustc >/dev/null 2>&1; then
    for i in $(seq 1 $RUNS); do
        rustc -O3 -o benchmarks/fib/fib-rust benchmarks/fib/fib-rust.rs >/dev/null 2>&1
        start=$(date +%s%N)
        benchmarks/fib/fib-rust.exe >/dev/null 2>&1
        end=$(date +%s%N)
        echo "  Run $i: $(( (end - start) / 1000000 )) ms"
    done
else
    echo "  rustc not found, skipping"
fi

echo ""
echo "=== Benchmark complete ==="