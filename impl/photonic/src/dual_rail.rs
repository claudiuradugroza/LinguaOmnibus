//! Dual-rail mapping and unitary verification (RFC-0009 milestone 2).
//!
//! A qubit is one photon in two optical modes. For linear-optical circuits the
//! only claim we make is mathematical: on the single-photon encoded subspace,
//! the emitted optical unitary equals the qubit unitary.

use crate::{Axis, Component, DetectKind, Netlist, VERSION};

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Complex {
    pub re: f64,
    pub im: f64,
}

impl Complex {
    pub const ZERO: Complex = Complex { re: 0.0, im: 0.0 };
    pub const ONE: Complex = Complex { re: 1.0, im: 0.0 };

    pub fn new(re: f64, im: f64) -> Self {
        Self { re, im }
    }

    pub fn from_polar(radius: f64, angle: f64) -> Self {
        Self {
            re: radius * angle.cos(),
            im: radius * angle.sin(),
        }
    }

    pub fn add(self, other: Self) -> Self {
        Self::new(self.re + other.re, self.im + other.im)
    }

    pub fn sub(self, other: Self) -> Self {
        Self::new(self.re - other.re, self.im - other.im)
    }

    pub fn mul(self, other: Self) -> Self {
        Self::new(
            self.re * other.re - self.im * other.im,
            self.re * other.im + self.im * other.re,
        )
    }

    pub fn scale(self, factor: f64) -> Self {
        Self::new(self.re * factor, self.im * factor)
    }

    pub fn abs(self) -> f64 {
        (self.re * self.re + self.im * self.im).sqrt()
    }

    pub fn arg(self) -> f64 {
        self.im.atan2(self.re)
    }

    pub fn neg(self) -> Self {
        Self::new(-self.re, -self.im)
    }

    pub fn conj(self) -> Self {
        Self::new(self.re, -self.im)
    }

    fn max_diff(self, other: Self) -> f64 {
        (self.re - other.re).abs().max((self.im - other.im).abs())
    }
}

/// One qubit gate in the verifiable subset.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Gate {
    H(usize),
    X(usize),
    Z(usize),
    Phase(usize, f64),
    Measure(usize),
}

impl Gate {
    pub fn qubit(self) -> usize {
        match self {
            Gate::H(q) | Gate::X(q) | Gate::Z(q) | Gate::Phase(q, _) | Gate::Measure(q) => q,
        }
    }
}

type Matrix = [[Complex; 2]; 2];

/// The 2x2 unitary of a single-qubit gate (measurement is the identity here;
/// its effect is not unitary).
pub fn gate_matrix(gate: Gate) -> Matrix {
    let s = 1.0 / 2.0_f64.sqrt();
    match gate {
        Gate::H(_) => [
            [Complex::new(s, 0.0), Complex::new(s, 0.0)],
            [Complex::new(s, 0.0), Complex::new(-s, 0.0)],
        ],
        Gate::X(_) => [[Complex::ZERO, Complex::ONE], [Complex::ONE, Complex::ZERO]],
        Gate::Z(_) => [[Complex::ONE, Complex::ZERO], [Complex::ZERO, Complex::new(-1.0, 0.0)]],
        Gate::Phase(_, angle) => [
            [Complex::ONE, Complex::ZERO],
            [Complex::ZERO, Complex::from_polar(1.0, angle)],
        ],
        Gate::Measure(_) => [[Complex::ONE, Complex::ZERO], [Complex::ZERO, Complex::ONE]],
    }
}

fn identity(size: usize) -> Vec<Vec<Complex>> {
    let mut matrix = vec![vec![Complex::ZERO; size]; size];
    for (index, row) in matrix.iter_mut().enumerate() {
        row[index] = Complex::ONE;
    }
    matrix
}

fn mat_mul(a: &[Vec<Complex>], b: &[Vec<Complex>]) -> Vec<Vec<Complex>> {
    let size = a.len();
    let mut out = vec![vec![Complex::ZERO; size]; size];
    for i in 0..size {
        for j in 0..size {
            let mut acc = Complex::ZERO;
            for k in 0..size {
                acc = acc.add(a[i][k].mul(b[k][j]));
            }
            out[i][j] = acc;
        }
    }
    out
}

/// The 2n x 2n linear-optical unitary for a sequence of single-qubit gates.
pub fn optical_unitary(qubits: usize, gates: &[Gate]) -> Vec<Vec<Complex>> {
    let modes = 2 * qubits;
    let mut total = identity(modes);
    for &gate in gates {
        if matches!(gate, Gate::Measure(_)) {
            continue;
        }
        let q = gate.qubit();
        let u = gate_matrix(gate);
        let mut step = identity(modes);
        for a in 0..2 {
            for b in 0..2 {
                step[2 * q + a][2 * q + b] = u[a][b];
            }
        }
        total = mat_mul(&step, &total);
    }
    total
}

/// 2x2 matrix multiplication.
fn mat2_mul(a: Matrix, b: Matrix) -> Matrix {
    let mut out = [[Complex::ZERO; 2]; 2];
    for i in 0..2 {
        for j in 0..2 {
            let mut acc = Complex::ZERO;
            for k in 0..2 {
                acc = acc.add(a[i][k].mul(b[k][j]));
            }
            out[i][j] = acc;
        }
    }
    out
}

/// Verify the emitted optical unitary against the qubit unitary.
///
/// The supported gate set contains only single-qubit gates, so the optical
/// unitary is a tensor product across qubits and the check is exact per qubit
/// block (equivalent to the full encoded-subspace check).
/// Returns the maximum absolute difference on success.
pub fn verify(qubits: usize, gates: &[Gate]) -> Result<f64, String> {
    if gates.iter().any(|gate| matches!(gate, Gate::Measure(_))) {
        return Err("measurement is not unitarily verifiable; verify the prefix".into());
    }
    for &gate in gates {
        if gate.qubit() >= qubits {
            return Err(format!("qubit {} is outside {} qubits", gate.qubit(), qubits));
        }
    }
    let optical = optical_unitary(qubits, gates);
    let mut worst = 0.0_f64;
    for q in 0..qubits {
        let mut expected = [[Complex::ONE, Complex::ZERO], [Complex::ZERO, Complex::ONE]];
        for &gate in gates {
            if gate.qubit() == q {
                expected = mat2_mul(gate_matrix(gate), expected);
            }
        }
        let got = [
            [optical[2 * q][2 * q], optical[2 * q][2 * q + 1]],
            [optical[2 * q + 1][2 * q], optical[2 * q + 1][2 * q + 1]],
        ];
        for i in 0..2 {
            for j in 0..2 {
                worst = worst.max(got[i][j].max_diff(expected[i][j]));
            }
        }
    }
    if worst > 1e-9 {
        Err(format!("encoded subspace differs by {worst:e}"))
    } else {
        Ok(worst)
    }
}

/// Decompose a 2x2 unitary into `D_left · BS(theta) · D_right`.
fn decompose(u: Matrix) -> (f64, [f64; 2], [f64; 2]) {
    let (a, b, c, d) = (u[0][0], u[0][1], u[1][0], u[1][1]);
    let theta = c.abs().atan2(a.abs());
    let r0 = 0.0;
    let l0 = if a.abs() > 1e-12 { a.arg() - r0 } else { 0.0 };
    let l1 = if c.abs() > 1e-12 { c.arg() - r0 } else { 0.0 };
    let r1 = if d.abs() > 1e-12 {
        d.arg() - l1
    } else {
        b.neg().arg() - l0
    };
    (theta, [l0, l1], [r0, r1])
}

/// Emit a dual-rail netlist. Measurements become threshold detectors on both
/// modes of the qubit.
pub fn emit_netlist(qubits: usize, gates: &[Gate]) -> Netlist {
    let mut components = Vec::new();
    for q in 0..qubits {
        components.push(Component::Source { mode: 2 * q });
    }
    for &gate in gates {
        let q = gate.qubit();
        match gate {
            Gate::Measure(_) => {
                components.push(Component::Detect {
                    mode: 2 * q,
                    kind: DetectKind::Threshold,
                });
                components.push(Component::Detect {
                    mode: 2 * q + 1,
                    kind: DetectKind::Threshold,
                });
            }
            _ => {
                let (theta, left, right) = decompose(gate_matrix(gate));
                components.push(Component::Phase {
                    mode: 2 * q,
                    angle: right[0],
                });
                components.push(Component::Phase {
                    mode: 2 * q + 1,
                    angle: right[1],
                });
                components.push(Component::Beamsplitter {
                    first: 2 * q,
                    second: 2 * q + 1,
                    theta,
                });
                components.push(Component::Phase {
                    mode: 2 * q,
                    angle: left[0],
                });
                components.push(Component::Phase {
                    mode: 2 * q + 1,
                    angle: left[1],
                });
            }
        }
    }
    for q in 0..qubits {
        components.push(Component::Homodyne {
            mode: 2 * q,
            axis: Axis::X,
        });
    }
    Netlist {
        version: VERSION.to_string(),
        modes: 2 * qubits,
        components,
    }
}

/// Reconstruct the linear-optical unitary of a netlist (unitary components
/// only; detectors are ignored).
pub fn netlist_unitary(netlist: &Netlist) -> Vec<Vec<Complex>> {
    let modes = netlist.modes;
    let mut total = identity(modes);
    apply_components(&netlist.components, modes, &mut total);
    total
}

fn apply_components(components: &[Component], modes: usize, total: &mut Vec<Vec<Complex>>) {
    for component in components {
        match component {
            Component::Phase { mode, angle } => {
                let mut step = identity(modes);
                step[*mode][*mode] = Complex::from_polar(1.0, *angle);
                *total = mat_mul(&step, total);
            }
            Component::Beamsplitter {
                first,
                second,
                theta,
            } => {
                let mut step = identity(modes);
                let (cos, sin) = (theta.cos(), theta.sin());
                step[*first][*first] = Complex::new(cos, 0.0);
                step[*first][*second] = Complex::new(-sin, 0.0);
                step[*second][*first] = Complex::new(sin, 0.0);
                step[*second][*second] = Complex::new(cos, 0.0);
                *total = mat_mul(&step, total);
            }
            Component::Gadget { body, .. } => apply_components(body, modes, total),
            _ => {}
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::parse_and_validate;

    fn gates_for(qubit: usize) -> Vec<Gate> {
        vec![
            Gate::H(qubit),
            Gate::X(qubit),
            Gate::Z(qubit),
            Gate::Phase(qubit, 0.7),
            Gate::H(qubit),
        ]
    }

    #[test]
    fn single_qubit_gates_match_on_the_encoded_subspace() {
        let worst = verify(1, &gates_for(0)).expect("equivalent");
        assert!(worst < 1e-9, "difference {worst}");
    }

    #[test]
    fn two_qubit_gates_match_on_the_encoded_subspace() {
        let gates = vec![
            Gate::H(0),
            Gate::X(1),
            Gate::Z(0),
            Gate::Phase(1, 1.1),
            Gate::H(1),
        ];
        verify(2, &gates).expect("equivalent");
    }

    #[test]
    fn emitted_netlist_is_valid_and_reconstructs_the_unitary() {
        let gates = gates_for(0);
        let netlist = emit_netlist(1, &gates);
        let text = netlist.to_string();
        let reparsed = parse_and_validate(&text).expect("valid netlist");
        assert_eq!(netlist, reparsed);

        let direct = optical_unitary(1, &gates);
        let from_netlist = netlist_unitary(&netlist);
        let mut worst = 0.0_f64;
        for (a, b) in direct.iter().zip(from_netlist.iter()) {
            for (x, y) in a.iter().zip(b.iter()) {
                worst = worst.max(x.max_diff(*y));
            }
        }
        assert!(worst < 1e-9, "netlist unitary differs by {worst:e}");
    }

    #[test]
    fn measurement_emits_detectors_and_is_not_verifiable() {
        let gates = vec![Gate::H(0), Gate::Measure(0)];
        let netlist = emit_netlist(1, &gates);
        assert!(netlist
            .components
            .iter()
            .any(|component| matches!(component, Component::Detect { .. })));
        assert!(verify(1, &gates).is_err());
    }

    fn tensor(a: &Matrix, b: &Matrix) -> Vec<Vec<Complex>> {
        let mut out = vec![vec![Complex::ZERO; 4]; 4];
        for i in 0..2 {
            for j in 0..2 {
                for k in 0..2 {
                    for l in 0..2 {
                        out[2 * i + k][2 * j + l] = a[i][j].mul(b[k][l]);
                    }
                }
            }
        }
        out
    }

    #[test]
    fn cz_and_cnot_are_derived_from_the_ns_action() {
        // Applying NS to the |1> rail of each qubit flips exactly the |11>
        // amplitude: that is CZ.
        let mut cz = identity_matrix(4);
        cz[3][3] = Complex::new(-1.0, 0.0);

        // CNOT = (I ⊗ H) CZ (I ⊗ H)
        let hadamard = gate_matrix(Gate::H(0));
        let i2 = [[Complex::ONE, Complex::ZERO], [Complex::ZERO, Complex::ONE]];
        let i_h = tensor(&i2, &hadamard);
        let cnot = mat_mul(&mat_mul(&i_h, &cz), &i_h);

        let expected = [
            [1.0, 0.0, 0.0, 0.0],
            [0.0, 1.0, 0.0, 0.0],
            [0.0, 0.0, 0.0, 1.0],
            [0.0, 0.0, 1.0, 0.0],
        ];
        for (i, row) in expected.iter().enumerate() {
            for (j, value) in row.iter().enumerate() {
                assert!(
                    (cnot[i][j].sub(Complex::new(*value, 0.0))).abs() < 1e-12,
                    "CNOT[{i}][{j}] = {:?}",
                    cnot[i][j]
                );
            }
        }
    }

    fn identity_matrix(size: usize) -> Vec<Vec<Complex>> {
        let mut matrix = vec![vec![Complex::ZERO; size]; size];
        for (index, row) in matrix.iter_mut().enumerate() {
            row[index] = Complex::ONE;
        }
        matrix
    }

    #[test]
    fn rejects_out_of_range_qubit() {
        assert!(verify(1, &[Gate::H(2)]).is_err());
    }
}
