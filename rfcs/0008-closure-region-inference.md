# RFC-0008: Region Inference for Closure Environments

Status: Draft
Author: Claudiu Groza (Vemeth)
Created: 2026-12-23
Target spec version: spec-0.1
Depends on: SPEC-04 (Memory Model), SPEC-05 (Effects), SPEC-03 (Type system), RFC-0007 (First-class functions)
Supersedes: none

## 1. Summary

First-class closures now work, but their lifetime story is conservative:
only closures whose captures are owned and `'static` become function values.
This RFC proposes region inference for closure environments so that a closure
that borrows a local can still be passed to a function and called while the
borrow is valid, and is rejected exactly when it would outlive its referent.

Regions are a compile-time, erased concept. No backend changes are required.

## 2. Motivation

The current rule (`Type::Path("closure")` for any borrowing or non-`'static`
closure) is sound but rejects useful code:

```
function with_logger(log: function<(string)> returns unit) returns unit:
    log("hello")
    return ()

function main() returns Unit:
    var prefix = "app"
    with_logger(|message: string| { print(prefix); print(message) })
    return ()
```

The closure borrows `prefix` and is used only inside `with_logger`, yet it is
rejected because the closure is not `'static`.

A region system can prove this program safe: the closure environment lives
for the duration of the call, which is inside the scope of `prefix`.

## 3. Scope

In scope:

- regions for closure environments (captures);
- constraints between regions at creation, call, pass, store and return;
- inference and checking in the type checker;
- error codes and diagnostics.

Out of scope:

- general lifetime polymorphism on all references (`&'a T` syntax);
- returning a closure that borrows a caller-provided value (would require
  lifetime parameters on function types);
- borrow checking of struct fields beyond what exists today;
- runtime changes (regions are erased).

## 4. Current state

- References are `Type::Ref(T)` / `Type::MutRef(T)`; there is no lifetime in
  the type.
- `borrow_stack` tracks active borrows per scope with NLL last-use release.
- `closure_captures` records `(name, mode)`; `closure_vars` records borrowed
  names for the escape check.
- The conservative rule types a closure as `Function` only when every capture
  is `Move` and `'static`; otherwise it is `Path("closure")` (direct calls
  only).

## 5. Design

### 5.1 Regions

A region is a set of program points. At spec-0.1 we use a small lattice:

| Region | Meaning |
|---|---|
| `'static` | outlives the program |
| `'fn(N)` | the body of function N (caller region) |
| `'local(V)` | the lexical scope of variable V |
| `'borrow(B)` | the lifetime of an active borrow B |
| `'env(C)` | the environment of closure C |

Regions are represented as inference variables in a union-find with the
partial order `'local(V) ⊆ 'fn(N) ⊆ 'static`. A region variable may be
constrained to outlive another (`r1 ⊇ r2`).

### 5.2 Capture entries

Every closure has an environment descriptor:

```
EnvDesc {
    captures: Vec<Capture { name, mode, region }>,
    env_region: Region,       // lifetime of the environment itself
}
```

- `Move` capture: the value is owned by the environment. Its region is the
  environment's region (`'env(C)`), and the environment may escape if the
  value is `'static`.
- `Shared` / `Mutable` capture: the environment stores a reference. The
  capture's region is the region of the referent (`'local(V)` or a caller
  region). The environment region must be a subset of it: `'env(C) ⊆ r_ref`.

`EnvDesc` is attached to `Type::Function` (alongside parameters, return and
effects). It is erased in LIR names.

### 5.3 Constraints

At each program point we generate:

| Point | Constraint |
|---|---|
| closure creation, shared/mut capture of V | `'env(C) ⊆ region(V)` |
| closure creation, move capture of V | `'env(C) = 'env(C)`; the value's region is transferred |
| direct call of C | `'env(C) ⊇ 'call_site` |
| passing C as an argument to a parameter of type F | `'env(C) ⊆ 'env(F)` |
| storing C into a struct field | `'env(C) ⊆ 'scope(struct value)` |
| returning C | `'env(C) ⊇ 'fn_return` (i.e. `'static` unless the return type is region-parameterized) |
| borrowing a local V | `region(V) = 'local(V)` |

The escape rule becomes: a closure may escape only if every borrowed capture's
region outlives the destination. For a returned closure that means `'static`
(or a caller region, when function types gain region parameters).

### 5.5 Solving

1. Collect constraints while type checking (same pass that builds the borrow
   stack).
2. Close the graph (transitivity).
3. Assign each variable the least upper bound of its constraints.
4. Any cycle involving a local scope and `'static` is an error
   (`M0207_region_outlives`).

Solving happens at the end of the function, after NLL last-use information is
known.

### 5.6 Function types

`Type::Function(params, ret, effects)` gains an environment region:
`Function(params, ret, effects, env_region)`. Equality for assignment becomes
subtyping on the environment region:

- a closure with a shorter environment is usable where a longer one is
  expected (the callee will not use it longer than promised) — contravariant on
  the environment;
- parameters and return stay invariant at spec-0.1.

### 5.7 Interaction with the borrow checker

`borrow_stack` entries gain a region. A borrow is released at NLL last use or
when its region ends. The existing over-restrictions (one capture mode per LIR
closure, global `move`, conservative mutation) remain; this RFC does not change
them.

## 6. Errors

| Code | Meaning |
|---|---|
| `M0206_escaping_closure` | existing: closure escapes with a borrowed capture |
| `M0207_region_outlives` | a region constraint requires a local to outlive its scope |
| `M0208_missing_region_param` | a closure borrows a caller value but the return type has no region parameter |

## 7. Testing

- Borrowing closure called directly in scope: accepted.
- Borrowing closure passed to a function that calls it within the call:
  accepted.
- Borrowing closure returned: rejected (`M0206`/`M0207`).
- Borrowing closure stored in a struct that is returned: rejected.
- Move closure capturing a `'static` value: accepted and escaping.
- Move closure capturing a reference to a local: rejected.
- Two closures sharing a mut capture: borrow rules still apply.
- Caller-region parameter (future): returning a closure that borrows a param.

All examples must keep passing `loc check`; the 115/99 backend equivalence
suites must stay green (regions are erased).

## 8. Security

Region inference is the proof that a borrowed environment cannot outlive its
referent. An unsound inference is a use-after-free; the conservative current
rule is the fallback when inference fails. When in doubt, the checker must
reject, never accept.

## 9. Performance

Compile-time only: a union-find over region variables and a graph closure per
function. Runtime is unchanged (regions erased).

## 10. Alternatives

| Alternative | Why not |
|---|---|
| Keep the conservative `'static` rule | Sound but rejects common higher-order code. |
| Explicit Rust-style lifetimes in the source | More expressive, but a large syntax and inference surface; the language promises natural-language simplicity. |
| GC everything, no lifetime tracking | Unsound for borrowed captures (the referent is on the stack and can die). |
| Reference counting for environments | Does not solve stack borrows; adds runtime cost. |
| Arena regions per function | Coarse; rejects returning closures that own data. |

## 11. Open questions

- **Q1.** Do we add region parameters to function types (caller-region closures)?
- **Q2.** Is `'env(C) ⊆ region(V)` enough for shared captures, or do we need
  read/write distinctions?
- **Q3.** How do regions interact with `spawn` (a thread has its own region)?
- **Q4.** Should region inference cover all references, or only closure
  environments first?
- **Q5.** How are regions displayed in diagnostics without leaking type theory?
- **Q6.** Can the solver reuse the NLL last-use data, or does it need its own
  liveness pass?

## 12. Milestones

1. Region variables and constraints for closure captures only; solve at the
   end of the function; keep the conservative fallback on failure.
2. Allow borrowing closures to be passed to functions (constraint on call
   arguments).
3. Reject escapes through aggregates and returns with `M0207`.
4. Region parameters on function types (caller-region closures).
5. Extend to all references (a separate RFC).

Milestone 1 is a pure type-checker change: it can only turn some rejects into
accepts, never accepts into rejects, and it leaves codegen untouched.

## 13. Implementation update (2026-12-23)

Milestone 1 is partially implemented:

- every capturing closure now uses a heap environment (not only `move` ones);
- an interprocedural call-only analysis allows passing a borrowed closure when
  the callee only calls the parameter and never stores or returns it;
- storing or returning it is rejected (`M0206`), and struct literal fields are
  type-checked so a closure cannot hide in an aggregate;
- `ci/verify-closures.py` covers both directions on C, LLVM and x86_64.

The full region solver (region variables, subtyping, caller-region parameters,
`M0207`) is still to be built.
