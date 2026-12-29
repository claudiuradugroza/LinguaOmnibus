SPEC-20: Intermediate Representation (LIR)

Version: 1.0-RC1
Status: Final â€” RC1 (frozen for release candidate 1)
Dependencies: spec/00-conventions.md (spec-0.1), spec/02-lexical.md (spec-0.1), spec/03-grammar.md (spec-0.1), spec/06-types.md (spec-0.1), spec/07-memory.md (spec-0.1), spec/09-effects.md (spec-0.1)
Applies to: every loc implementation, every backend implementation, every LIR consumer

1. Motivation

LIR (Lingua Intermediate Representation) is the universal semantic form produced by every language pack's compiler front end and consumed by every back end. LIR has its own version, independent of the language version (CONV-031). Two conforming implementations compiling the same program MUST produce byte-identical LIR (CONV-042). This document defines:

    the LIR text format and binary format,

    the LIR instruction set,

    LIR versioning (independent SemVer),

    LIR identity requirements (CONV-042).

2. Normative specification

2.1 LIR versions

LIR-001. The LIR format MUST have its own SemVer version, independent of the language version (CONV-031).

LIR-002. The LIR file header MUST declare the LIR version: lir {MAJOR}.{MINOR}.{PATCH}.

LIR-003. The current LIR version is 1.2.0.

2.2 LIR text format

LIR-010. LIR text files MUST be UTF-8 encoded without BOM (CONV-070).

LIR-011. A LIR module is declared as: module <name> { ... }.

LIR-012. Functions are declared as: fn <name> : (<params>) -> <ret> { ... }.

LIR-013. Instructions are in three-address code (SSA-like): %result = <op> %arg1, %arg2.

LIR-014. Basic blocks are labeled: entry:, block1:, etc.

LIR-015. Control flow: br (unconditional branch), br.cond (conditional branch), ret (return).

LIR-016. All values are SSA (single static assignment): a virtual register (%name) is assigned exactly once.

2.3 LIR instruction set

LIR-020. Arithmetic: add, sub, mul, div, rem for int and float types; neg for unary negation.

LIR-021. Comparison: eq, ne, lt, le, gt, ge for int and float types.

LIR-022. Logic: and, or, xor, not, shl, shr.

LIR-023. Constants: const.int, const.float, const.bool, const.str, const.char, const.byte, const.unit, const.null.

LIR-024. Memory: alloc (scalar and array [elem; len]), load, store (scalar and array [obj, idx, val]), index, copy, move, drop.

LIR-025. Control: call, ret, br, br.cond, switch.

LIR-026. Concurrency: spawn_thread (func, arg) â†’ thread handle; join_thread (handle) â†’ result.

LIR-027. Quantum: qubit.alloc, qubit.measure, qubit.gate.

LIR-028. Effects: effect.enter, effect.exit (annotate effect scope).

LIR-029. Type conversion: cast <expr> as <type>.

LIR-030. Closures: closure <capture_mode> (<param_count>) { ... } with capture arguments.

> **Note (per-variable capture modes).** `closure <capture_mode>` carries a
> single mode per instruction. Per-variable capture modes (e.g. one capture
> shared, another mutable) exist only in the type checker's ownership
> analysis; an implementation MUST NOT assume the LIR instruction can express
> them. A `move` closure captures every captured variable by move.

2.4 LIR identity (CONV-042)

LIR-031. Two conforming implementations compiling the same .lo program (same #lingua: semantics, same pack version, same spec_compatibility, same lir_version) MUST produce byte-identical LIR after optimization passes documented as optional in this spec.

LIR-032. Optional optimization passes: dead code elimination, constant folding, inlining. These MUST NOT change observable semantics.

LIR-033. The LIR version in the header MUST match the lir_version declared in CONV-034.

2.5 LIR binary format

LIR-040. The binary format is a straightforward encoding of the text format: magic number "LOIR", version, then a sequence of records (function, instruction, block).

LIR-041. The binary format MUST be losslessly convertible to/from the text format (round-trip guaranteed).

LIR-042. Binary LIR MUST NOT embed absolute addresses or implementation-specific data.

3. Formal grammar or tables

module     = "lir" version "module" ident "{" function* "}" ;
version    = DIGIT "." DIGIT "." DIGIT ;
function   = "fn" ident ":" "(" param* ")" "->" type "{" block* "}" ;
block      = ident ":" instruction* terminator ;
instruction  = "%" ident "=" opcode operand* ;
terminator   = "ret" operand | "br" label | "br.cond" operand label label | "switch" operand label+ ;

Table â€” LIR opcodes:

| Opcode | Operands | Semantics |
|--------|----------|-----------|
| add | %a, %b | integer/float addition |
| sub | %a, %b | subtraction |
| mul | %a, %b | multiplication |
| div | %a, %b | division |
| rem | %a, %b | remainder |
| neg | %a | unary negation |
| eq | %a, %b | equality |
| ne | %a, %b | inequality |
| lt | %a, %b | less than |
| le | %a, %b | less than or equal |
| gt | %a, %b | greater than |
| ge | %a, %b | greater than or equal |
| and | %a, %b | bitwise/logical and |
| or | %a, %b | bitwise/logical or |
| xor | %a, %b | bitwise xor |
| not | %a | bitwise/not |
| shl | %a, %b | shift left |
| shr | %a, %b | shift right |
| cast | %a as <type> | type conversion |
| const.int | %n | integer constant |
| const.float | %n | floating-point constant |
| const.bool | %b | boolean constant |
| const.str | %s | string constant |
| const.char | %c | character constant |
| const.byte | %b | byte constant |
| const.unit | | unit value |
| const.null | | null pointer |
| alloca | [%elem; len] or <type> | allocate stack slot (scalar or array) |
| load | %ptr | load from pointer |
| store | %ptr, %val | store scalar to pointer |
| store | %obj, %idx, %val | store array element |
| index | %arr, %idx | load array element |
| copy | %src | copy (Copy types) |
| move | %src | move (linear types) |
| drop | %val | drop value |
| call | %fn, %arg+ | function call |
| ret | %val | return value |
| br | %label | unconditional branch |
| br.cond | %cond, %label_true, %label_false | conditional branch |
| switch | %operand, %label+ | jump table |
| spawn_thread | %func, %arg | spawn OS thread â†’ thread handle |
| join_thread | %handle | join thread â†’ result |
| qubit.alloc | | allocate qubit |
| qubit.measure | %qubit | measure qubit â†’ bool |
| qubit.gate | %qubit, %gate | apply quantum gate |
| effect.enter | %effect | enter effect scope |
| effect.exit | %effect | exit effect scope |
| closure | <mode> (<n>) { ... } | closure with captures |

4. Examples

4.1 Hello world LIR (byte-identical for EN and RO)

lir 1.2.0
module hello {
  fn main : () -> unit {
  entry:
    %msg = const.str "Hello, world!"
    call @std.io.print(%msg)
    ret unit
  }
}

4.2 Add function LIR

lir 1.2.0
module math {
  fn add : (i32, i32) -> i32 {
  entry:
    %result = add %a, %b
    ret %result
  }
}

4.3 Concurrent LIR (spawn/join)

lir 1.2.0
module concurrent {
  fn worker : (i32) -> i32 {
  entry:
    %doubled = mul %n, const.int 2
    ret %doubled
  }
  fn main : () -> unit {
  entry:
    %arg = const.int 21
    %h = spawn_thread %worker, %arg
    %result = join_thread %h
    call @std.io.print(%result)
    ret unit
  }
}

## 4.4 Text processing in Romanian (RO)

#lingua: RO
funcÈ›ie main() returneazÄƒ int32 cu [FILESYSTEM]:
    variabilÄƒ conÈ›inut: string = read_file("input.txt")
    variabilÄƒ caractere: int32 = len(conÈ›inut)
    variabilÄƒ linii: int32 = numÄƒrÄƒ_linii(conÈ›inut)
    variabilÄƒ cuvinte: int32 = numÄƒrÄƒ_cuvinte(conÈ›inut)
    variabilÄƒ propoziÈ›ii: int32 = numÄƒrÄƒ_propoziÈ›ii(conÈ›inut)
    variabilÄƒ lung: string = cel_mai_lung_cuvÃ¢nt(conÈ›inut)

    variabilÄƒ hist: [int32] = [0, 0, 0, 0, 0, 0, 0, 0, 0, 0]
    variabilÄƒ total_caractere_cuvinte: int32 = statistici_lungime(conÈ›inut, hist)

    variabilÄƒ medie: int32 = 0
    dacÄƒ cuvinte > 0 atunci:
        medie = total_caractere_cuvinte / cuvinte

    print("=== Raport detaliat ===")
    print("Caractere:")
    print(caractere)
    print("Linii:")
    print(linii)
    print("Cuvinte:")
    print(cuvinte)
    print("PropoziÈ›ii:")
    print(propoziÈ›ii)
    print("Cel mai lung cuvÃ¢nt:")
    print(lung)
    print("Media lungimii cuvintelor:")
    print(medie)
    print("Histograma lungimii cuvintelor (1-10):")
    variabilÄƒ i: int32 = 1
    cÃ¢t timp i <= 10:
        print("Lungime ")
        print(i)
        print(": ")
        print(hist[i])
        i = i + 1

    returneazÄƒ 0
}

## 5. Conformance tests

Minimum required at spec-0.1. Every file carries a # covers: LIR-NNN header per CONV-013.

| Rule | Test path |
|------|-----------|
| LIR-001 â€¦ LIR-003 | conformance/lir/001/version.lo |
| LIR-010 â€¦ LIR-016 | conformance/lir/010/text_format.lo |
| LIR-020 â€¦ LIR-030 | conformance/lir/020/instruction_set.lo |
| LIR-031 â€¦ LIR-033 | conformance/lir/030/identity.lo |
| LIR-040 â€¦ LIR-042 | conformance/lir/040/binary_format.lo |

6. Interactions with other sections

SPEC-00: LIR rules reify the LIR prefix (CONV-020); CONV-031 (independent version), CONV-034 (declared LIR version), CONV-042 (byte-identical LIR).

SPEC-01: LEX-078/079 (U+2028/U+2029, bidi escapes in LIR strings) are LIR requirements.

SPEC-02: GRAM-051 (lingua_meta stripped before LIR generation) is an LIR requirement.

SPEC-03: LIR type annotations MUST match SPEC-03 types exactly.

SPEC-04: LIR must encode move, borrow, drop instructions for ownership semantics.

SPEC-05: LIR must encode effect annotations on function declarations.

SPEC-07 (BACKENDS): Backends consume LIR and produce target-specific output.

SPEC-09 (TOOL): loc emits LIR; loc --version --json declares lir_version (CONV-034).

7. Open questions

Q1. SSA vs register-based. LIR-016 mandates SSA. Should LIR use register-based (virtual registers can be reassigned) for simpler codegen? Proposal: keep SSA; it simplifies optimizations and identity proofs.

Q2. LIR binary encoding. LIR-040 defines a simple record format. Should we use a more compact encoding (LEB128, etc.)? Proposal: keep simple text-compatible binary for spec-0.1; optimize later.

Q3. Debug info in LIR. Should LIR carry source locations? Proposal: debug info in a separate section, not in the core LIR format.

Q4. LIR version bump policy. When does LIR version increment independently of language version? Proposal: whenever the instruction set or binary format changes.

8. Change log

| Version | Date | Summary |
|---------|------|---------|
| 0.1 | 2026-11-20 | Initial draft. Defines LIR versions, text format, instruction set, identity rules (CONV-042), binary format. |
| 1.0-RC1 | 2026-12-11 | Finalized for RC1. Added const.* opcodes, alloca arrays, spawn_thread/join_thread concurrency, cast, closure opcodes. Updated opcode table and examples. |

End of SPEC-15 (spec-0.1 / RC1).

