# RFC-0006: Precise GC Pointer Maps

Status: Draft
Author: Claudiu Groza (Vemeth)
Created: 2026-12-22
Target spec version: spec-0.1
Depends on: SPEC-04 (Memory Model), SPEC-14 (Canonical AST), SPEC-15 (LIR)
Supersedes: none

## 1. Summary

This RFC proposes replacing the conservative word scan of the optional GC
with **precise pointer maps** ("type descriptors") for both heap objects and
root slots, while keeping a conservative fallback for foreign (FFI) data.

It does not change language semantics. It changes how the collector decides
which words are pointers, so that dead objects are no longer retained just
because an integer or a stale stack word happens to look like a heap address.

## 2. Motivation

The current collector (`stdlib/core/gc_kernels.c`, mirrored by
`impl/runtime/src/lib.rs`) is a conservative mark-and-sweep:

- a root slot is scanned as `size` raw bytes, word by word;
- a marked object is scanned the same way;
- a word is treated as a pointer if it falls inside any tracked allocation
  (interior pointers mark their containing object).

Consequences:

1. **Retention of dead objects.** A stale integer, a string byte sequence, or
   an old stack value that equals a heap address keeps an object alive until
   the next collection (and possibly forever).
2. **Unnecessary scanning.** Every word of every live string is scanned.
3. **No way to distinguish data from pointers**, which matters for the LLM
   weights, the corpus, and any binary payload.
4. **Interior-pointer heuristics** are safe but imprecise.

The groundwork is already in place: C, LLVM and x86_64 codegen register roots,
LIR carries types for every register, and generics are monomorphised.

## 3. Scope

In scope:

- descriptor format and encoding;
- allocation and root-registration APIs;
- marking algorithm;
- FFI/foreign-memory fallback;
- migration and testing.

Out of scope:

- moving, compacting, generational or reference-counting collectors;
- finalizers;
- changes to SPEC-04's optional-GC rules (MEM-050…MEM-054);
- thread suspension (already implemented cooperatively).

## 4. Design

### 4.1 Descriptor format

A descriptor describes the layout of a memory region as a sequence of
pointer-sized words:

```
struct LoGcMap {
    uint32_t words;      // number of pointer-sized words covered
    const uint8_t *bits; // bit i set => word i is a pointer
};
```

A bitmask is compact for the common case (few pointers in many words) and
cheap to iterate. Very large arrays can use a repeating descriptor
(`element_map`, `count`) instead of a bitmap.

Descriptors are static data emitted by codegen. An id (`u32`) indexes a
read-only descriptor table shared by the runtime.

### 4.2 Leaf and composite descriptors

- `string`, scalars, `float`, `bool`, `unit`: **leaf** (no pointer words) as
  *objects*. A variable of type `string` is a slot containing one pointer, so
  the *slot* map has one pointer word.
- `[T]`: repeating element map.
- `struct S { a: T1, b: T2 }`: concatenation of field maps, with padding.
- `option<T>` / `result<T, E>`: the boxed representation is
  `{ i32 tag; i32 pad; i64 payload }`. The payload map depends on `T`/`E`; the
  tag itself is not a pointer.
- `&T` / `&mut T`: one pointer word in a slot; the referent is not owned by
  the GC.
- `joinhandle<T>`: one pointer/opaque word.

### 4.3 Allocation API

Keep the existing untyped entry point for foreign/unknown memory:

```
void *lo_alloc(size_t size, size_t align);            // conservative map
void *lo_alloc_typed(size_t size, size_t align, uint32_t map_id);
```

Compiler-generated allocations use `lo_alloc_typed`. The object header in the
GC table stores `map_id` next to `size`/`align`.

### 4.4 Root API

Replace the size-based registration:

```
void lo_gc_root_add(void *slot, size_t size);          // conservative (FFI)
void lo_gc_root_add_typed(void *slot, uint32_t map_id); // precise
```

A root frame stores `(slot, map_id)` pairs. Codegen derives the slot map from
the LIR type of the register: a `string` register is one pointer word, a
`struct` is its field map, an `int32` is a leaf (no pointer words, so it is
not even registered).

### 4.5 Marking

```
worklist = []
for each root (slot, map):
    for each pointer word i in map:
        push(load(slot + i*8))
while worklist not empty:
    address = pop()
    if address is not the base of a tracked object: continue
    if marked: continue
    mark it
    map = descriptor(object.map_id)
    for each pointer word i in map:
        push(load(object + i*8))
```

Only base addresses are followed: no interior-pointer heuristic is needed,
because a precise root always points to the base of an object. Tagged
payloads are described by their static map.

### 4.6 FFI and foreign memory

- Any pointer received from C through `extern function` is foreign unless the
  runtime routed its allocation. Foreign slots use the conservative map.
- The conservative map preserves today's behavior exactly: scan every word
  and mark any address inside a tracked object.
- Optional: `lo_gc_register_foreign(ptr, size, map_id)` for kernel authors
  who want to make a foreign buffer precise.

### 4.7 Where descriptors live

| Backend | Descriptor storage |
|---|---|
| C | `static const uint8_t` bitmaps + a `static const LoGcMap` table in the generated source |
| LLVM | private constant globals and a table global |
| x86_64 | `.rodata` labels and a table in the emitted assembly |
| Rust runtime | `&'static LoGcMap` registry |

## 5. Changes by component

- **`impl/loc/src/backend/c.rs`**: emit descriptors per function/type; call
  `lo_alloc_typed`; register typed roots; keep a conservative map for
  `extern` results.
- **`impl/loc/src/backend/llvm.rs`**: same in IR.
- **`impl/loc/src/backend/x86_64.rs`**: emit the descriptor table in
  `.rodata` and typed root entries per slot (instead of one whole-frame
  conservative region).
- **`impl/runtime/src/lib.rs`**: descriptor registry, precise mark, mixed
  conservative fallback, and the same API as the C prelude.
- **`stdlib/core/gc_kernels.c`**: reference C implementation.

## 6. Testing

1. **Retention test**: allocate object `A`; store its address as an integer in
   a live slot; drop the real root. A conservative collector keeps `A`; a
   precise one must collect it (`lo_gc_len()` returns 0).
2. **Precision keeps live objects**: pointer chains, cycles, arrays of
   strings, structs with mixed scalar/pointer fields, option/result boxes.
3. **Mixed mode**: a foreign conservative root still keeps its referent.
4. **Cross-backend**: the same program produces the same `lo_gc_len()` after
   collection on C, LLVM and x86_64.
5. **Poison test** (debug): fill new allocations with a pointer-looking
   pattern; assert the collector follows only descriptor-marked words.
6. Existing `verify-gc.py`, `verify-backend-equivalence.py` and
   `verify-x86_64.py` must stay green.

## 7. Security

- **Under-marking** (a real pointer missing from a map) is a use-after-free:
  the highest-risk failure. Mitigations: descriptors generated from the same
  type information as codegen, poison tests, cross-backend tests, and a
  conservative fallback for anything not statically known.
- **Over-marking** (a non-pointer marked) only retains memory; it is safe.
- Descriptor ids crossing the codegen/runtime boundary must be versioned with
  the LIR version.

## 8. Performance

- Leaf objects (strings dominate) are never scanned: O(1) per object.
- Composite maps skip padding and scalar fields.
- Cost: descriptor lookup per marked object and bit iteration per word.
- Expected win on allocation-heavy workloads; measure with the existing
  examples before/after.

## 9. Alternatives

| Alternative | Why not |
|---|---|
| Keep conservative scanning | Safe, but retains dead objects and scans every word. |
| Reference counting | Cycles, per-assignment overhead, still needs a cycle collector. |
| Region-based memory | Different language semantics (SPEC-04). |
| Moving/compacting GC | Needs precise maps anyway, plus pinning for FFI; a later step. |

## 10. Drawbacks

- Larger codegen surface and new ABI (descriptor ids).
- Debugging a wrong descriptor is harder than a conservative scan.
- Every type shape (including generics and FFI) must be covered.
- Two GC implementations (Rust runtime and generated C) must agree on the
  descriptor format.

## 11. Open questions

- **Q1.** Bitmask vs sparse offset list vs repeating element descriptor.
- **Q2.** Tag-dependent payload maps for `option`/`result`: static union map
  or per-box map?
- **Q3.** One descriptor per allocation site or per type shape (sharing)?
- **Q4.** Should the Rust runtime GC and the generated-C GC be unified first?
- **Q5.** How do closures describe captured variables?
- **Q6.** How should interior pointers from FFI be registered?
- **Q7.** Does MEM-054's `gc` declaration need a value for "precise"?

## 12. Milestones

1. Descriptor format + Rust runtime implementation with conservative
   fallback + unit tests.
2. C backend: precise maps for strings, options and structs; typed roots.
3. LLVM backend parity.
4. x86_64 backend parity.
5. Remove conservative scanning for compiler-generated data; keep FFI
   fallback; update SPEC-04 implementation notes.

## 13. Implementation update (2026-12-22)

Milestone 1 is implemented in `impl/runtime/src/lib.rs`:

- `GcMap` (bitmask descriptor) and `register_gc_map` (id registry);
- `lo_gc_root_push_typed(slots, maps, count)` with the conservative
  `lo_gc_root_push` kept for FFI;
- `lo_alloc_typed(size, align, map_id)`;
- precise marking that follows only descriptor-marked words, with the
  conservative fallback for map id 0.

Runtime tests cover: an integer lookalike is retained by a conservative root
but collected under a precise leaf map; pointer fields are traced while data
words are ignored; cycles are collected when unreachable; descriptor lookup
and defaults. Codegen still emits conservative maps; that is milestone 2.

Milestone 2 is implemented for the C backend: string and I/O objects use a
leaf descriptor, root slots carry a one-word pointer descriptor for
string/reference/option/result values, struct locals are walked field by field,
and scalar locals are not registered at all. Arrays and 64-bit opaque values
remain conservative, as does the FFI fallback. The C GC kernel table mirrors
the Rust runtime.

Milestone 3 is implemented for LLVM: each SSA definition is stored in a shadow
slot and registered with its descriptor (one pointer word for pointer-bearing
values, conservative for 64-bit opaque values, nothing for scalars); helper
string allocations are leaf objects.

Milestone 4 is implemented for x86_64: every LIR slot is registered
individually with its descriptor (pointer, conservative for integers/unknown
values, or skipped for scalars), and array regions are registered
conservatively when their element type can hold pointers. The whole-frame
region is gone.

The two GC implementations are now unified (Q4): `impl/runtime` compiles
`stdlib/core/gc_kernels.c` through `build.rs` and exposes it with Rust types,
so the runtime, the tests and every code generator share one collector.

Closure environment payloads are precise: each `alloc.env` site carries a
capture mask, and codegen emits a static descriptor (word 0 is the code
pointer; capture words are marked only when their type can hold a pointer).
The C backend embeds descriptors directly; LLVM emits module-level map
constants; x86_64 emits them in `.rodata`.

Further precision work: the C backend registers array elements individually
and chooses the option/result box descriptor from the payload type (pointer vs
leaf); LLVM registers every alloca element with its descriptor (nested arrays
included), and x86_64 registers array elements individually. Plain `i64` slots
are no longer registered on any backend: LLVM and x86_64 carry a distinct
`Box` classification for boxed values and GC pointers, so plain integers are
leaves. Only the explicit FFI fallback stays conservative.
