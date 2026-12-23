# RFC-0009: Photonic Target — Linear-Optical Netlist Emission

Status: Draft
Author: Claudiu Groza (Vemeth)
Created: 2026-12-23
Target spec version: spec-0.1
Depends on: SPEC-06 (Quantum), SPEC-07 (Backends), SPEC-15 (LIR), RFC-0005 (WASM playground for the emission pattern)
Supersedes: none

## 1. Summary

This RFC proposes a **photonic emission target** for Lingua Omnibus: a
compiler path that lowers a `quantum { ... }` block to a linear-optical
netlist (modes, phase shifters, beam splitters, squeezers, detectors) instead
of a qubit circuit or machine code.

It is deliberately an **emission + mathematical verification** target. There is
no photonic hardware to run on, and no claim of a runnable photonic binary.
The honest, checkable claim is: for a restricted gate set, the emitted
linear-optical circuit implements the intended qubit unitary on the dual-rail
encoded subspace, and this is verified numerically.

## 2. Motivation

Lingua Omnibus already has a qubit-level quantum model: `quantum { ... }` with
`alloc_qubit`, `H`, `CNOT`, `measure`, a deterministic state-vector simulator,
and an OpenQASM 3.0 emitter. Photonics is one of the main physical platforms
for quantum information, and the project's target matrix lists it as research.
A defined target keeps the language honest: it says what would be emitted,
what can be checked, and what cannot.

Photonic hardware also connects to the chiplet direction: photonic integrated
circuits, co-packaged optics and silicon photonics are the physical substrate.

## 3. Background (what photonic computing actually is)

There are two families, and they are not interchangeable:

### 3.1 Discrete-variable (DV) photonics

Information lives in discrete modes of light (paths, polarisation, time bins).

- **Dual-rail encoding**: one qubit = one photon in exactly one of two modes
  (`|0⟩ = |1,0⟩`, `|1⟩ = |0,1⟩`).
- **Linear optical elements**: phase shifters implement `U(1)` on a mode and
  beam splitters implement `SU(2)` on a pair of modes (a Mach-Zehnder
  interferometer gives arbitrary single-qubit unitaries).
- **Probabilistic non-linearities**: with linear optics alone, two-qubit gates
  are non-deterministic. The KLM protocol uses ancilla photons, beam splitters
  and photon detection; it succeeds with a probability below one and requires
  feed-forward/active switching.
- **Detection**: single-photon detectors (photon presence) or photon-number
  resolving detectors.
- **Dominant noise**: photon loss (typically the limiting factor), detector
  inefficiency, dark counts, indistinguishability errors.

### 3.2 Continuous-variable (CV) photonics

Information lives in the quadratures `x` and `p` of a qumode.

- **Gaussian operations**: squeezing, displacement, beam splitters, phase
  shifts (all are experimentally standard).
- **Non-Gaussian operations** (needed for universality): photon counting,
  cubic phase, GKP state preparation.
- **Encodings**: GKP states encode a qubit in a harmonic oscillator; Clifford
  gates are Gaussian, magic states provide non-Clifford gates. Cat qubits
  encode a qubit in superpositions of coherent states with bias against one
  error type.
- **Detection**: homodyne (measure `x` or `p`), heterodyne.

### 3.3 Why it matters for a compiler

A qubit program must be *re-encoded* for photonics. There is no single
canonical mapping: dual-rail + KLM, GKP + magic states, or measurement-based
cluster states are all valid and have very different resource costs. A
compiler target must pick an encoding and say so.

## 4. Scope

In scope:

- a netlist format for photonic circuits;
- the dual-rail encoding of LO qubits;
- lowering of `H`, `X`, `Z`, phase gates and `measure` to linear optics;
- a mathematical verification that the emitted circuit matches the intended
  unitary on the encoded subspace;
- a documented, probabilistic treatment of `CNOT`.

Out of scope:

- running on photonic hardware or a foundry PDK;
- a full BosonSampling simulator (photon-number state spaces grow factorially);
- GKP state preparation and magic-state distillation;
- feed-forward control timing;
- CV qumodes as a first-class LO type (a separate RFC).

## 5. Design

### 5.1 Encoding

Milestone 1 uses **dual-rail path encoding**:

- LO qubit `i` maps to optical modes `2i` and `2i+1`;
- `|0⟩` = one photon in mode `2i`; `|1⟩` = one photon in mode `2i+1`;
- the compiled circuit is a linear-optical unitary over `2n` modes;
- measurement is photon detection in the two modes of a pair.

This encoding makes single-qubit gates exact and linear-optical. Two-qubit
gates are the hard part (§5.4).

### 5.2 Netlist format

A new text format, emitted as `<file>.photonic`:

```
photonic 0.1
modes 4
# one line per component, in optical order
source 0
source 1
phase 0 0.785398
beamsplitter 0 1 0.5
squeeze 2 0.1
detect 0 threshold
homodyne 1 x
```

Rules:

- `modes N` declares the number of optical modes.
- `source M` injects a single photon into mode M.
- `phase M angle` applies `e^{i angle}` to mode M.
- `beamsplitter M1 M2 theta` applies the 2×2 unitary
  `[[cos θ, -sin θ], [sin θ, cos θ]]` to modes `M1`, `M2`.
- `squeeze M r` applies a squeezing operator (CV part, reserved).
- `detect M threshold|number` is a measurement.
- `homodyne M x|p` is a CV measurement.
- Comments start with `#`.
- Component order is significant.

The format is deliberately simple: it can be parsed by a simulator or a
hardware vendor tool, and it can be diffed in CI.

### 5.3 Single-qubit gates

For a dual-rail qubit in modes `(a, b)`, any `U(2)` is a 2-mode linear optical
unitary, implemented by a beam splitter plus phases:

- `H` → 50/50 beam splitter with the appropriate phases;
- `X` → swap of the two modes (beam splitter with `θ = π/2` and phases);
- `Z` → phase `π` on the `|1⟩` mode;
- phase gates → phase on one mode.

These are exact and deterministic.

### 5.4 Two-qubit gates: honest probabilistic CNOT

Linear optics alone cannot implement a deterministic CNOT between dual-rail
qubits. The KLM scheme uses:

- two ancilla photons,
- a network of beam splitters,
- photon detection,
- classical feed-forward on success.

The emitted netlist therefore contains a **probabilistic gadget**:

```
# CNOT(control=0, target=1), KLM-style
gadget cnot 0 1 success 0.25
  source 4
  source 5
  beamsplitter 0 4 0.5
  ...
end
```

A `gadget` block is a structured comment plus components: the compiler
records the success probability and the required feed-forward, while a
consumer may retry on failure. A deterministic CNOT requires measurement-based
cluster states or GKP magic states; those are future encodings.

### 5.5 Measurement

- `threshold` detection: a photon in mode `2i` means `0`, in `2i+1` means `1`;
- the LO `measure` builtin returns the bit;
- mid-circuit measurement with feed-forward is represented by a
  `feedforward` annotation (not executed in milestone 1).

### 5.6 Compiler architecture

- New crate `impl/photonic` (library plus a thin CLI) that consumes LIR
  (quantum ops only) and emits the netlist.
- `loc build --target photonic` writes `<file>.photonic`.
- `loc targets` reports photonic as research until the emitter lands.
- The emitter rejects any non-quantum LIR it cannot map, explicitly.

## 6. Verification (the only claim we make)

For a circuit with `n` qubits and no measurements, the emitted linear-optical
unitary `U_opt` on `2n` modes must satisfy, for every computational basis
state `|b⟩`:

```
U_opt · encode(|b⟩) = encode(U_qubit · |b⟩)
```

where `encode` maps a qubit basis state to the single-photon dual-rail state.
Single-photon subspaces are small (`2^n` states), so this is checkable
numerically for `n ≤ 8`.

The test suite:

- H, X, Z, phase gates: exact unitary equivalence on the encoded subspace;
- CNOT gadget: verifies the post-selected branch (success flag) equals CNOT on
  the ancilla-vacuum subspace, with the documented success probability;
- netlist round-trip (emit → parse → same components);
- unitarity of every emitted linear-optical network;
- rejection of unsupported LIR.

It does **not** claim hardware correctness, loss tolerance, or that the
probabilistic gadget succeeds in practice.

## 7. Security

- No hardware access and no network: emission is a pure file operation.
- Classical simulation of multi-photon circuits is expensive (BosonSampling is
  believed classically hard); verification is limited to small photon numbers.
- A photonic netlist is data, not executable code; no new sandbox question.

## 8. Performance

- Mode count grows as `2n` plus ancillas: a CNOT gadget adds several modes and
  photons per gate.
- Circuit depth and success probability are the real resource metrics; the
  RFC records them per gadget.
- The emitter itself is linear in the number of quantum operations.

## 9. Alternatives

| Alternative | Why not |
|---|---|
| CV/GKP first | More realistic for fault tolerance, but requires squeezing, homodyne, GKP state preparation and magic-state distillation; far larger than a netlist emitter. |
| Measurement-based cluster states | Needs cluster-state generation and adaptive measurement; a different whole-program model. |
| Target a vendor SDK (Perceval, Strawberry Fields) via FFI | Large external dependency and a moving target; the netlist can be converted later. |
| Extend OpenQASM with photonic extensions | Not standardised and not ceiling-free; a separate format is easier to validate. |
| Pretend to run on hardware | Dishonest. |

## 10. Drawbacks

- No runnable photonic binary, no hardware claim.
- Dual-rail CNOT is probabilistic and resource-heavy.
- The netlist does not model loss, which dominates real photonic machines.
- The verification is mathematical, not physical.

## 11. Open questions

- **Q1.** Dual-rail first, or jump to GKP?
- **Q2.** Should the netlist be text or JSON (machine-readable)?
- **Q3.** Do we need a truncated Fock-space simulator, or integrate an existing
  SDK for verification?
- **Q4.** How is feed-forward represented and scheduled?
- **Q5.** Are photonic components part of `std.quantum` or a separate
  `std.photonics` module?
- **Q6.** Should the CNOT gadget be a fixed library circuit or synthesised
  per-fidelity target?

## 12. Milestones

1. Netlist format, parser and validator (`photonic 0.1`).
2. Dual-rail mapping for H/X/Z/phase and measurement; unitary verification.
3. KLN/KLM CNOT gadget with success metadata and post-selection check.
4. A small truncated Fock-state simulator (or an SDK bridge) for end-to-end
   verification of 1–2 qubit circuits.
5. GKP encoding and Clifford-only Gaussian path.
6. `loc build --target photonic` integration and a CI target check.

Milestone 2 is the first honest claim: a photonic netlist whose linear-optical
unitary provably matches the qubit circuit on the encoded subspace.

## 13. Implementation update (2026-12-23)

Milestone 1 is implemented in `impl/photonic`: the `photonic 0.1` netlist
format, a parser with line-numbered errors, a validator, a stable Display for
round-trip, and a CLI (`photonic <file> [--normalize]`), with unit tests.

Milestone 2 is implemented in `impl/photonic/src/dual_rail.rs`: dual-rail
mapping for H/X/Z/phase/measure, a 2x2 unitary decomposition into phase
shifters and a beam splitter, and verification of the optical unitary against
the qubit unitary per qubit block (the gate set does not entangle qubits).
Measurement emits threshold detectors and is excluded from unitary
verification. Unit tests cover equivalence, netlist reconstruction,
measurement and out-of-range qubits.

This is still a mathematical claim about linear optics, not a hardware claim.

Milestone 3 is not yet achieved. The Fock-space simulator
(`impl/photonic/src/fock.rs`, permanent-based, with Hong-Ou-Mandel and
single-photon tests) and the post-selection API are implemented, but the first
nonlinear-sign candidate (two 50/50 beam splitters between the signal and
ancilla modes, one ancilla photon, post-selecting one photon in each ancilla)
does not implement the NS gate: its post-selected operator is not the required
diagonal sign flip. A verified CNOT gadget therefore remains open; the
simulator is the foundation for deriving and checking one.

Numerical search (2026-12-23): a 4-mode circuit with two beam splitters, four
phases and one ancilla photon was searched over 300 random restarts with
coordinate ascent against the 5-state target `diag(1, 1, -1, 1, 1)` on
`{|1,0>, |0,1>, |1,1>, |2,0>, |0,2>}`, post-selecting on exactly one ancilla
photon. The best fidelity was **0.586**, so this topology is not sufficient.
When the one-photon sector was left out of the target, the search found the
trivial linear phase solution (fidelity ~1), which is not a nonlinear sign gate
- a useful warning about under-constrained targets. A verified NS/CNOT gadget
needs a larger interferometer (more beam splitters and ancillas) and remains
open.

A wider search (4 beam splitters, 8 phases, 2 ancilla photons, seeded with a
KLM-inspired 50/50 topology) was then run with a corrected objective: the
fidelity is the full-matrix inner product
`|<T, O>|^2 / (||T||^2 ||O||^2)`, validated on constructed operators (exact
match = 1, orthogonal = 0, identity optics = 9/25). The best fidelity for this
interferometer was **0.591**, so it is still not an NS gate. No CNOT gadget is
claimed.

The CZ/CNOT derivation is verified at the qubit level: applying the NS sign
flip to the `|1>` rail of each qubit is exactly CZ, and
`CNOT = (I ⊗ H) CZ (I ⊗ H)` reproduces the CNOT matrix
(`dual_rail::tests::cz_and_cnot_are_derived_from_the_ns_action`). This is
conditional on a working NS; it does not provide the optical NS itself.
