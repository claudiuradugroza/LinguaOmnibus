$LOC = "C:\Users\Admin\Desktop\Lingua-Omnibus\impl\target\release\loc.exe"
$CLANG = "C:\Program Files\LLVM\bin\clang.exe"
$BASE = "C:\Users\Admin\Desktop\Lingua-Omnibus\benchmarks\fib"

Write-Host "=== Lingua Omnibus fib(30) Benchmark ==="
Write-Host "Fibonacci(30) = 832040"
Write-Host ""

function Run-Times($label, $buildCmd, $runCmd) {
    Write-Host ("--- " + $label + " ---")
    $times = @()
    for ($i = 1; $i -le 5; $i++) {
        & $buildCmd >$null 2>&1
        $t1 = Get-Date
        & $runCmd >$null 2>&1
        $t2 = Get-Date
        $ms = [int]($t2 - $t1).TotalMilliseconds
        $times += $ms
        Write-Host ("Run " + $i + ": " + $ms + "ms")
    }
    $sorted = $times | Sort-Object
    $median = $sorted[2]
    Write-Host ("Median: " + $median + "ms")
    Write-Host ""
    return $median
}

# --- LO C backend ---
$cMedian = Run-Times "LO C backend (-O3 -march=native)" `
    { & $LOC build "$BASE\fib-en.lo" --backend c } `
    { & "$BASE\fib-en.bin" }

# --- LO LLVM backend ---
$llvmMedian = Run-Times "LO LLVM backend (-O3 -march=native)" `
    { & $LOC build "$BASE\fib-en.lo" --backend llvm } `
    { & "$BASE\fib-en.bin" }

# --- Native C ---
$cNativeMedian = Run-Times "Native C (-O3 -march=native)" `
    { & $CLANG -O3 -march=native -o "$BASE\fib-native" "$BASE\fib-native.c" } `
    { & "$BASE\fib-native.exe" }

# --- Rust ---
if (Get-Command rustc -ErrorAction SilentlyContinue) {
    $rustMedian = Run-Times "Rust (rustc -O3)" `
        { rustc -O3 -o "$BASE\fib-rust" "$BASE\fib-rust.rs" } `
        { & "$BASE\fib-rust.exe" }
} else {
    Write-Host "rustc not found, skipping Rust benchmark"
    Write-Host ""
    $rustMedian = -1
}

Write-Host "=== Summary (median ms) ==="
Write-Host ("LO C backend:     " + $cMedian + "ms")
Write-Host ("LO LLVM backend:  " + $llvmMedian + "ms")
Write-Host ("Native C:         " + $cNativeMedian + "ms")
if ($rustMedian -ge 0) { Write-Host ("Rust:             " + $rustMedian + "ms") }
Write-Host "=== Benchmark complete ==="