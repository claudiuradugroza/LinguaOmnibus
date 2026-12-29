SPEC-15: Standard Library

Version: 1.0-RC1
Status: Final â€” RC1 (frozen for release candidate 1)
Dependencies: spec/00-conventions.md (spec-0.1), spec/02-lexical.md (spec-0.1), spec/04-type-system.md (spec-0.1), spec/09-effects.md (spec-0.1), spec/14-toolchain.md (spec-0.1), spec/20-lir.md (spec-0.1)
Applies to: every standard library implementation, every .lo source file importing std modules

1. Motivation

The standard library provides core, io, string, db, quantum, math, simd, thread, and security modules. API stability follows SemVer for the language version. This document defines:

    the standard library modules and their APIs,

    the stability guarantee,

    the module system (compilation units per SPEC-09),

    which functions are LO source vs. compiler builtins (honest about the RC1 implementation split).

2. Normative specification

STD-001. The standard library API surface (module names, function names, signatures) is stable under SemVer for the language version: MAJOR bumps break API, MINOR adds features, PATCH fixes bugs.

STD-002. The core module MUST provide: print, panic, assert, type introspection functions.

STD-003. The io module MUST provide: file read/write (requires KW_FILESYSTEM effect; see SPEC-05 EFF-007 and SPEC-11 filesystem capability).

STD-004. The string module MUST provide: len, concat, contains, to_upper, to_lower (no effect required).

STD-005. The db module MUST provide: database client operations (requires KW_DATABASE effect, SPEC-08).

STD-006. The quantum module MUST provide: alloc_qubit, measure, quantum gates (requires KW_QUANTUM effect).

STD-007. The math module MUST provide: math functions (sqrt, exp, log, sin, cos, pow, abs, floor, ceil, min, max, clamp).

STD-008. The simd module MUST provide: vector operations (f32x4, i32x4, etc.).

STD-009. The thread module MUST provide: threading primitives (cpu_count, sleep_ms, mutexes).

STD-010. Option<T> and Result<T, E> MUST be in the core module with standard combinators (map, and_then, unwrap, etc.).

STD-011. Every public function MUST have a doc-comment (/// per LEX-084) consumable by lodoc.

STD-012. Functions that require an effect (KW_FILESYSTEM, KW_DATABASE, KW_QUANTUM, KW_NETWORK) MUST fail type-checking with E0501_undeclared_effect when called from a function that does not declare that effect. `print` (std.core) requires no declared effect; in sandbox mode it is gated by the `io` capability (E0401_missing_capability).

STD-013. std.string functions are compiler builtins in RC1 (mapped to embedded C/LLVM string kernels); they are NOT LO source. The import std.string declaration is accepted as a namespace marker. A future version may reimplement std.string in LO (dogfooding).

3. Formal grammar or tables

Table â€” standard library modules:

| Module | Purpose | Effects required | Implementation (RC1) |
|--------|---------|------------------|----------------------|
| std.core | Primitive operations, Option, Result, print, panic, assert | none | Rust (impl/stdlib/src/lib.rs) + LO builtins |
| std.io | Input/output, file system | KW_FILESYSTEM | Rust + LO builtins |
| std.string | String operations: len, concat, contains, to_upper, to_lower | none | Compiler builtins â†’ embedded C/LLVM kernels |
| std.db | LinguaDB client | KW_DATABASE | Rust stub + LO builtins |
| std.quantum | Qubit allocation, measurement, gates | KW_QUANTUM | Rust stub + LO builtins |
| std.math | Mathematical functions | none | Rust + LO builtins + C libm |
| std.simd | Vector operations: f32x4, i32x4, etc. | none | Rust + LO builtins + embedded C/LLVM kernels |
| std.thread | Threading primitives: cpu_count, sleep_ms, mutexes | none | Rust + LO builtins + C kernels |
| std.profile | Timing: monotonic clock, elapsed, report | none (report: KW_IO) | LO + embedded C/LLVM kernels |
| std.net | TCP sockets: listen, accept, recv, send, close | none | LO + native socket kernels (Winsock/BSD) |

Table â€” std.core API:

| Function | Signature | Notes |
|----------|-----------|-------|
| print | (msg: string) -> Unit | |
| panic | (msg: string) -> Never | aborts |
| assert | (cond: bool, msg: string) -> Unit | |

Table â€” std.io API:

| Function | Signature | Effects |
|----------|-----------|---------|
| read_file | (path: string) -> string | KW_FILESYSTEM |
| write_file | (path: string, content: string) -> Unit | KW_FILESYSTEM |

Table â€” std.string API:

| Function | Signature | Notes |
|----------|-----------|-------|
| len | (s: string) -> int32 | Unicode scalar count |
| concat | (a: string, b: string) -> string | freshly allocated a+b |
| contains | (s: string, sub: string) -> bool | substring |
| to_upper | (s: string) -> string | ASCII letters upcased, UTF-8 preserved |
| to_lower | (s: string) -> string | ASCII letters lowered, UTF-8 preserved |
| trim | (s: string) -> string | strip leading/trailing ASCII whitespace (extension) |
| index_of | (s: string, sub: string) -> int32 | code-point index of first occurrence, -1 if absent (extension) |
| substring | (s: string, start: int32, len: int32) -> string | len code points from start (extension) |
| repeat | (s: string, n: int32) -> string | s repeated n times (extension) |
| char_at | (s: string, i: int32) -> char | i-th Unicode code point (extension) |
| to_string | (n: int32) -> string | decimal representation (extension) |
| parse_int | (s: string) -> int32 | parse decimal, 0 when no digits (extension) |

Table â€” std.db API:

| Function | Signature | Effects |
|----------|-----------|---------|
| db_create_table | (name: string) -> bool | KW_DATABASE |
| db_insert | (table: string, key: string, value: string) -> bool | KW_DATABASE |
| db_select | (table: string, key: string) -> string | KW_DATABASE |
| db_update | (table: string, key: string, value: string) -> bool | KW_DATABASE |
| db_delete | (table: string, key: string) -> bool | KW_DATABASE |

Table â€” std.quantum API:

| Function | Signature | Effects |
|----------|-----------|---------|
| alloc_qubit | () -> int32 | KW_QUANTUM |
| measure | (qubit: int32) -> int32 | KW_QUANTUM |
| h_gate | (qubit: int32) -> Unit | KW_QUANTUM |
| cnot_gate | (q1: int32, q2: int32) -> Unit | KW_QUANTUM |

Table â€” std.math API:

| Function | Signature | Notes |
|----------|-----------|-------|
| sqrt | (x: f64) -> f64 | |
| exp | (x: f64) -> f64 | |
| log | (x: f64) -> f64 | |
| sin | (x: f64) -> f64 | |
| cos | (x: f64) -> f64 | |
| pow | (x: f64, y: f64) -> f64 | |
| abs | (x: f64) -> f64 | |
| floor | (x: f64) -> f64 | |
| ceil | (x: f64) -> f64 | |
| min | (a: int32, b: int32) -> int32 | |
| max | (a: int32, b: int32) -> int32 | |
| clamp | (x: int32, lo: int32, hi: int32) -> int32 | |

Table â€” std.simd API:

| Function | Signature | Notes |
|----------|-----------|-------|
| f32x4_add | (a: f32x4, b: f32x4) -> f32x4 | element-wise add |
| f32x4_sub | (a: f32x4, b: f32x4) -> f32x4 | element-wise sub |
| f32x4_mul | (a: f32x4, b: f32x4) -> f32x4 | element-wise mul |
| f32x4_div | (a: f32x4, b: f32x4) -> f32x4 | element-wise div |
| i32x4_add | (a: i32x4, b: i32x4) -> i32x4 | element-wise add |
| i32x4_sub | (a: i32x4, b: i32x4) -> i32x4 | element-wise sub |
| i32x4_mul | (a: i32x4, b: i32x4) -> i32x4 | element-wise mul |

Table â€” std.thread API:

| Function | Signature | Notes |
|----------|-----------|-------|
| cpu_count | () -> int32 | number of CPU cores |
| sleep_ms | (ms: int32) -> Unit | sleep milliseconds |
| new_mutex | () -> int32 | create mutex handle |
| mutex_lock | (m: int32) -> Unit | lock mutex |
| mutex_unlock | (m: int32) -> Unit | unlock mutex |
| mutex_destroy | (m: int32) -> Unit | destroy mutex |

Table — std.profile API:

| Function | Signature | Notes |
|----------|-----------|-------|
| now_ms | () -> int64 | monotonic clock in milliseconds |
| start | () -> int64 | alias of now_ms |
| elapsed | (start: int64) -> int64 | milliseconds since start |
| report | (label: string, start: int64) -> int64 | prints "label: N ms" (requires KW_IO) |

The native clock is `now_ms` from `stdlib/profile/profile_kernels.c`
(`GetTickCount64` on Windows, `CLOCK_MONOTONIC` elsewhere). The C, LLVM and
x86_64 backends support it; the WASM backend rejects it explicitly.

Table — std.net API:

| Function | Signature | Notes |
|----------|-----------|-------|
| listen | (port: int32) -> int64 | bind 127.0.0.1 and listen; -1 on error |
| accept | (fd: int64) -> int64 | client socket; -1 on error |
| recv | (fd: int64) -> string | one read (up to 8 KiB), GC-managed |
| send | (fd: int64, data: string) -> int32 | bytes written |
| close | (fd: int64) -> Unit | close a socket |

The socket kernels live in `stdlib/net/net_kernels.c` (Winsock on Windows,
BSD sockets elsewhere) and are linked by the C backend; Windows needs
`ws2_32`.

4. Examples

4.1 Using std.io â€” EN and RO

#lingua: EN
import std.io
function main() returns Unit with [FILESYSTEM]:
    std.io.read_file("input.txt")
    return Unit

#lingua: RO
import std.io
funcÈ›ie main() returneazÄƒ Unit cu [FILESYSTEM]:
    std.io.read_file("input.txt")
    return Unit

4.2 Using std.string â€” EN

#lingua: EN
import std.string
function main() returns Unit:
    print(len("hello"))        # 5
    print(concat("a", "b"))    # ab
    print(contains("abc", "b"))# 1 (true)
    print(to_upper("abc"))     # ABC
    print(to_lower("ABC"))     # abc
    return Unit

5. Conformance tests

Minimum required at spec-0.1 / RC1. Every file carries a # covers: STD-NNN header per CONV-013.

| Rule | Test path |
|------|-----------|
| STD-001 â€¦ STD-008 | conformance/std/001/stdlib.lo |
| STD-004 (std.string) | conformance/std/002/string.lo |

6. Interactions with other sections

SPEC-00: STD rules reify the STD prefix (CONV-020).

SPEC-03: Standard library types are SPEC-03 types.

SPEC-05: std.io requires KW_FILESYSTEM, std.db requires KW_DATABASE, std.quantum requires KW_QUANTUM. std.string requires no effect.

SPEC-08: std.db is the client for LinguaDB.

SPEC-09: Modules are compilation units; lopm distributes std packages.

SPEC-15: LIR type annotations MUST match SPEC-03 types exactly.

7. Open questions (RC1 status)

Q1. Is std part of the compiler or a separate package? â€” RESOLVED for RC1: std is shipped with the compiler (impl/stdlib/) but versioned independently per SemVer.

Q2. Should std be usable without the standard library (no_std)? â€” DEFERRED to spec-1.0 for embedded targets.

Q3. Module path resolution. How does import resolve std.io â†’ std/io.lo? â€” RESOLVED for RC1: lopm-managed module search path; std modules are compiler builtins in RC1, the import is a namespace marker.

8. Change log

| Version | Date | Summary |
|---------|------|---------|
| 0.1 | 2026-11-20 | Initial draft. Defines std modules, stability guarantee, doc-comment requirement. |
| 1.0-RC1 | 2026-12-11 | Finalized for RC1. Added std.string, std.math, std.simd, std.thread modules, effect requirements (STD-009), builtin-vs-LO-source honesty (STD-010), resolved Q1/Q3, deferred Q2. |
| 0.1 | 2026-12-22 | Added std.profile (now_ms, start, elapsed, report) with the native monotonic-clock kernels. |

End of SPEC-10 (spec-0.1 / RC1).

