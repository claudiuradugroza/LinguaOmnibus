# RFC-0007: First-Class Functions and Escaping Closures

Status: Draft
Author: Claudiu Groza (Vemeth)
Created: 2026-12-22
Target spec version: spec-0.1
Depends on: SPEC-03 (Type system, TYPE-017), SPEC-04 (Memory), SPEC-05 (Effects), SPEC-06 (Stdlib), SPEC-15 (LIR), RFC-0006 (Precise GC pointer maps)
Supersedes: none

## 1. Summary

TYPE-017 already specifies that functions are first-class values, but `loc`
lowers every closure to a direct call to a generated `__closure_N` function and
rejects the ones that escape. This RFC defines the runtime representation and
typing rules that make functions and closures first-class: function types,
function values, heap-allocated closure environments, and indirect calls.

## 2. Motivation

Today:

- `var f = |x: int32| x + 1` works only because the call `f(5)` is rewritten to
  a direct call;
- a closure cannot be passed to a function, stored in a struct, returned, or
  selected at runtime;
- returning a closure that captures a local is rejected (correctly, since the
  environment is the caller's stack), even when the captures are moved;
- the type checker types every closure as `Path("closure")`, so there is no
  signature to check at a call site.

This is the largest remaining expressiveness gap in the language, and it is
already promised by the specification.

## 3. Scope

In scope:

- function types and function values;
- closure environments and indirect calls;
- capture semantics and escaping rules;
- GC interaction with closure environments;
- codegen in the runnable backends.

Out of scope:

- trait objects / dynamic dispatch over interfaces;
- async closures;
- exception or effect-polymorphic function types (effects keep the existing
  subtyping rules, SPEC-05 EFF-010/EFF-011).

## 4. Design

### 4.1 Function types

Use the TYPE-017 syntax:

```
function<(int32, int32)> returns int32
function<(string)> returns unit
```

A function type carries parameter types, a return type, and (internally) the
effects already allowed by the existing effect rules.

### 4.2 Runtime representation

A function value is one machine word: a pointer to a GC-managed closure
object:

```
closure object:
  word 0: code pointer (function to call)
  word 1: environment pointer (0 for a named function)
  word 2..: captured values (layout described by a GC map, RFC-0006)
```

Named functions (`var f = add`) get a constant closure object with
`env = 0`. A lambda allocates a closure object and fills the environment.

Calling convention for a closure body:

```
__closure_N(env: ptr, arg1, arg2, ...) -> ret
```

The body loads captures from `env` at fixed offsets. Named functions keep
their normal signature; the caller passes the extra `env` argument only for
closures.

### 4.3 LIR

Three instructions are added:

```
%r = const.fn add            # address of a named function, typed as a closure
%r = make.closure __c1, 3     # allocate a closure object: code, env size/words
%r = call.indirect %f, %a1, %a2
```

`make.closure` is followed by the existing `capture` pseudo-instructions that
fill the environment. The direct `call f(...)` form stays as the fast path when
the callee is statically known.

### 4.4 Capture semantics

The existing capture modes keep their meaning:

- `move`: the captured value is moved into the environment (the closure owns it);
- `shared` / `mut`: the environment stores a reference; the closure's lifetime
  is bounded by the borrow.

An escaping closure (returned, stored in an aggregate, passed to a thread)
requires every capture to be `move`, or `'static` references. This generalizes
the current `EscapingClosure` check instead of rejecting all escaping closures.

The environment is GC-managed, so a moved capture lives as long as the closure is
reachable (root registration covers the closure pointer; the environment map
marks captured pointers).

### 4.5 Type checking

- `Expr::Closure` infers `Type::Function(params, ret)` from its parameter and
  body types (the return type is the body's last expression).
- `Expr::Ident` of a named function yields its `Type::Function`.
- `Expr::Call` with a callee of function type checks arity and argument types,
  and yields the return type.
- Assignment and parameter passing require function-type compatibility:
  identical parameters/return, with effect subsumption.
- A closure with a non-`move` capture that escapes the captured variable's
  scope is rejected (`E0301_non_static_spawn` for spawn; a new
  `M0207_escaping_closure` for returns/aggregates).

### 4.6 Codegen

| Backend | Representation | Indirect call |
|---|---|---|
| C | `int64_t` closure pointer; environment as a struct | `((ret (*)(void*, ...))code)(env, args)` |
| LLVM | `i8*` closure pointer | `call ret (void*, ...) %code(...)` |
| x86_64 | slot holding the pointer | `call rax` after loading arguments |
| WASM backend | rejected explicitly until supported | - |

The direct-call fast path is kept, so existing programs produce the same LIR and
the same output.

### 4.7 GC maps for environments

A closure environment is an object with a descriptor (RFC-0006): word 0 is the
code pointer (not a GC pointer), word 1 is the environment pointer (or the
environment is inline), and captured words are pointers or scalars according to
their types. This is exactly the descriptor mechanism already implemented.

## 5. Testing

- `apply(f: function<(int32)> returns int32, x: int32) -> int32` with a named
  function and with a lambda.
- Return a `move` closure from a function and call it after the parent returns.
- Store a closure in a struct field and call it.
- Two closures with different capture modes; shared capture rejected after the
  owner's scope ends.
- A closure captured by a spawned thread (Send/'static rules).
- Multilingual parity: the same higher-order program in EN/RO/JA/AR.
- GC: environment survives collection while the closure is live; collected when
  unreachable.

## 6. Security

- The environment descriptor must be correct (under-marking is a use-after-free).
- Indirect calls must not bypass effect or capability checks: the function type
  carries the effects, and a closure's declared effects are checked when it is
  created.
- No executable memory is allocated; only code pointers to compiler-generated
  functions are stored.

## 7. Performance

- Named function values are a constant pointer; calls are one indirect branch.
- Lambda environments allocate one box per closure creation. Escape analysis
  (future) can stack-allocate non-escaping ones, preserving today's zero-cost
  lowering for the direct-call case.

## 8. Alternatives

| Alternative | Why not |
|---|---|
| Fat pointer `(code, env)` by value | Two words per value complicates every register/ABI; a box is one word. |
| Defunctionalization (one enum per program) | Whole-program and does not fit separate compilation or FFI. |
| Monomorphize higher-order functions | Code bloat and does not help storage in data structures. |
| Keep rejecting escaping closures | Contradicts TYPE-017 and blocks real programs. |

## 9. Drawbacks

- One allocation per lambda creation (until escape analysis).
- Indirect calls are harder for the optimizer.
- The environment descriptor adds another place where layout and GC must agree.
- Ownership of captures becomes visible in the type system.

## 10. Open questions

- **Q1.** Inline environment (`{code, cap0, cap1…}`) vs separate environment object?
- **Q2.** Does the closure object own its environment, or are they one object?
- **Q3.** How are `Send`/`Sync` defined for closure values (their captures)?
- **Q4.** Should the effect set be part of the function type, and how is
  subtyping checked at an indirect call?
- **Q5.** Can a `mut` capture escape behind a `move` closure? (No, unless the
  closure is consumed.)
- **Q6.** Do we need function-type variance (contravariant parameters)?
  Proposal: invariant at spec-0.1.

## 11. Milestones

1. **Function types + named function values + indirect calls** (no
   environment): parser support for `function<...> returns ...`, `const.fn`,
   `call.indirect` in C/LLVM/x86_64, conformance test.
2. **Closure environments**: `make.closure`, capture filling, calling a lambda
   through a variable, GC descriptors.
3. **Escaping**: returning `move` closures, storing them in structs/arrays,
   new error for non-`move` escapes.
4. **Threads + parity**: Send/'static for closure environments, WASM decision.

Milestone 1 is the smallest useful slice: it enables `map`/`filter` with named
functions and lays the LIR/ABI groundwork for the rest.

## 12. Implementation update (2026-12-22)

Milestone 1 is implemented:

- function types parse as `function<(T1, T2)> returns U`;
- named functions are values (`const.fn`);
- calls through a function-typed variable or parameter lower to
  `call.indirect`;
- the C, LLVM and x86_64 backends emit both direct and indirect calls
  (`tests/conformance/eff/033/higher_order.lo` passes on all three).

Capturing closures with environments are still lowered to direct calls
(milestone 2). As a first slice of it, non-capturing lambdas are now
first-class too: they lower to a function pointer and can be stored, passed and
called indirectly (`tests/conformance/eff/034/first_class_lambda.lo`).

The spawn path now uses a real environment record: captures are packed into one
heap record and the thread receives a single environment pointer, so spawn
closures with several captures work (previously they emitted an invalid
multi-argument `spawn_thread`). `ci/verify-spawn.py` covers it on C and x86_64.

Move-capturing closures are now real environments too: the value is a tagged
heap pointer (`env | 1`) whose word 0 is the code pointer and whose following
words are the captures; `call.indirect` dispatches on the tag. A closure that
owns all its captures can be returned and stored
(`tests/conformance/eff/035/escaping_closure.lo`, C and x86_64). Borrowing
closures keep the non-escaping direct-call path. LLVM does not yet lower the
environment instructions.

Escaping captures are checked: a returned closure must not borrow a local, and
every moved capture must be `'static`
(`tests/negative/041_escaping_closure_ref.lo`).
