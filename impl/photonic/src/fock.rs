//! Small truncated Fock-space simulator for linear optics (RFC-0009
//! milestone 3 support).
//!
//! With indistinguishable photons the amplitude from an input occupation
//! state to an output state is `perm(U[T, S]) / sqrt(prod T! prod S!)`.

use std::collections::HashMap;

use crate::dual_rail::Complex;

type Matrix = Vec<Vec<Complex>>;

/// Permanent of a square complex matrix (Ryser's formula).
pub fn permanent(matrix: &[Vec<Complex>]) -> Complex {
    let n = matrix.len();
    if n == 0 {
        return Complex::ONE;
    }
    let mut total = Complex::ZERO;
    for mask in 1..(1usize << n) {
        let mut product = Complex::ONE;
        for row in matrix.iter().take(n) {
            let mut row_sum = Complex::ZERO;
            for (col, value) in row.iter().enumerate() {
                if mask & (1 << col) != 0 {
                    row_sum = row_sum.add(*value);
                }
            }
            product = product.mul(row_sum);
        }
        let bits = mask.count_ones() as i32;
        let sign = if (n as i32 - bits) % 2 == 0 { 1.0 } else { -1.0 };
        total = total.add(product.scale(sign));
    }
    total
}

fn factorial(n: u8) -> f64 {
    (1..=n as u64).map(|value| value as f64).product::<f64>().max(1.0)
}

fn occupation_factor(state: &[u8]) -> f64 {
    state.iter().map(|&count| factorial(count)).product()
}

/// All occupation vectors with `photons` photons over `modes` modes.
pub fn basis(modes: usize, photons: usize) -> Vec<Vec<u8>> {
    fn walk(modes: usize, remaining: usize, current: &mut Vec<u8>, out: &mut Vec<Vec<u8>>) {
        if modes == 0 {
            if remaining == 0 {
                out.push(current.clone());
            }
            return;
        }
        for count in 0..=remaining {
            current.push(count as u8);
            walk(modes - 1, remaining - count, current, out);
            current.pop();
        }
    }
    let mut out = Vec::new();
    walk(modes, photons, &mut Vec::new(), &mut out);
    out
}

/// Output amplitudes `<T|U|S>` for one input Fock state.
pub fn propagate(unitary: &[Vec<Complex>], input: &[u8]) -> Vec<(Vec<u8>, Complex)> {
    let modes = unitary.len();
    let photons: usize = input.iter().map(|&count| count as usize).sum();
    let inputs: Vec<usize> = input
        .iter()
        .enumerate()
        .flat_map(|(mode, &count)| std::iter::repeat(mode).take(count as usize))
        .collect();
    let input_factor = occupation_factor(input);
    let mut out = Vec::new();
    for output in basis(modes, photons) {
        let outputs: Vec<usize> = output
            .iter()
            .enumerate()
            .flat_map(|(mode, &count)| std::iter::repeat(mode).take(count as usize))
            .collect();
        let mut sub = vec![vec![Complex::ZERO; photons]; photons];
        for (row, &out_mode) in outputs.iter().enumerate() {
            for (col, &in_mode) in inputs.iter().enumerate() {
                sub[row][col] = unitary[out_mode][in_mode];
            }
        }
        let amplitude = permanent(&sub).scale(1.0 / (occupation_factor(&output) * input_factor).sqrt());
        if amplitude.abs() > 1e-12 {
            out.push((output, amplitude));
        }
    }
    out
}

/// Post-selected operator on the signal modes.
///
/// `ancilla_pattern` gives the required occupation of the ancilla modes
/// (indexed from `ancilla_start`). Returns a map input state -> output
/// amplitudes (signal part only) and the total success probability for the
/// supplied inputs.
pub fn postselect(
    unitary: &[Vec<Complex>],
    inputs: &[Vec<u8>],
    ancilla_start: usize,
    ancilla_pattern: &[u8],
) -> HashMap<Vec<u8>, Vec<(Vec<u8>, Complex)>> {
    let mut operator = HashMap::new();
    for input in inputs {
        let mut outputs = Vec::new();
        for (output, amplitude) in propagate(unitary, input) {
            if output[ancilla_start..] == *ancilla_pattern {
                outputs.push((output[..ancilla_start].to_vec(), amplitude));
            }
        }
        operator.insert(input.clone(), outputs);
    }
    operator
}

/// Fidelity between a target operator and a post-selected operator, both
/// square matrices on the same basis: `|<T, O>|^2 / (||T||^2 ||O||^2)`.
/// This is in `[0, 1]` by Cauchy-Schwarz (clamped for floating-point error).
pub fn operator_fidelity(target: &[Vec<Complex>], operator: &[Vec<Complex>]) -> f64 {
    if target.len() != operator.len() {
        return 0.0;
    }
    let mut inner = Complex::ZERO;
    let mut norm_target = 0.0_f64;
    let mut norm_operator = 0.0_f64;
    for (target_row, operator_row) in target.iter().zip(operator.iter()) {
        for (t, o) in target_row.iter().zip(operator_row.iter()) {
            inner = inner.add(t.conj().mul(*o));
            norm_target += t.abs().powi(2);
            norm_operator += o.abs().powi(2);
        }
    }
    if norm_target == 0.0 || norm_operator == 0.0 {
        return 0.0;
    }
    let fidelity = inner.abs().powi(2) / (norm_target * norm_operator);
    fidelity.clamp(0.0, 1.0)
}

/// Post-selected operator on a chosen signal basis.
///
/// Rows are outputs, columns are inputs. Only branches with `ancilla_total`
/// photons in the ancilla modes are kept.
pub fn postselected_matrix(
    unitary: &[Vec<Complex>],
    inputs: &[Vec<u8>],
    outputs: &[Vec<u8>],
    ancilla_start: usize,
    ancilla_total: u8,
) -> Vec<Vec<Complex>> {
    let mut matrix = vec![vec![Complex::ZERO; inputs.len()]; outputs.len()];
    for (column, input) in inputs.iter().enumerate() {
        for (output, amplitude) in propagate(unitary, input) {
            if output[ancilla_start..].iter().map(|&n| n as u32).sum::<u32>()
                != ancilla_total as u32
            {
                continue;
            }
            let signal = &output[..ancilla_start];
            if let Some(row) = outputs.iter().position(|candidate| candidate == signal) {
                matrix[row][column] = matrix[row][column].add(amplitude);
            }
        }
    }
    matrix
}

#[cfg(test)]
mod tests {
    use super::*;

    fn bs(theta: f64) -> Vec<Vec<Complex>> {
        let (cos, sin) = (theta.cos(), theta.sin());
        vec![
            vec![Complex::new(cos, 0.0), Complex::new(-sin, 0.0)],
            vec![Complex::new(sin, 0.0), Complex::new(cos, 0.0)],
        ]
    }

    #[test]
    fn hong_ou_mandel_dip() {
        // Two indistinguishable photons on a 50/50 beam splitter never leave
        // in coincidence.
        let unitary = bs(std::f64::consts::FRAC_PI_4);
        let outputs = propagate(&unitary, &[1, 1]);
        let coincidence = outputs
            .iter()
            .find(|(state, _)| state == &vec![1, 1])
            .map(|(_, amplitude)| amplitude.abs())
            .unwrap_or(0.0);
        assert!(coincidence < 1e-12, "coincidence amplitude {coincidence}");
        let bunching: f64 = outputs
            .iter()
            .filter(|(state, _)| state == &vec![2, 0] || state == &vec![0, 2])
            .map(|(_, amplitude)| amplitude.abs().powi(2))
            .sum();
        assert!((bunching - 1.0).abs() < 1e-12, "bunching probability {bunching}");
    }

    #[test]
    fn single_photon_follows_the_unitary() {
        let unitary = bs(0.3);
        let outputs = propagate(&unitary, &[1, 0]);
        let mut total = 0.0_f64;
        for (state, amplitude) in &outputs {
            total += amplitude.abs().powi(2);
            let expected = unitary[state.iter().position(|&c| c == 1).unwrap()][0];
            assert!((amplitude.sub(expected)).abs() < 1e-12);
        }
        assert!((total - 1.0).abs() < 1e-12);
    }

    fn eye(size: usize) -> Matrix {
        let mut matrix = vec![vec![Complex::ZERO; size]; size];
        for (index, row) in matrix.iter_mut().enumerate() {
            row[index] = Complex::ONE;
        }
        matrix
    }

    fn diagonal(values: &[f64]) -> Vec<Vec<Complex>> {
        let mut matrix = eye(values.len());
        for (index, value) in values.iter().enumerate() {
            matrix[index][index] = Complex::new(*value, 0.0);
        }
        matrix
    }

    const NS_TARGET: [f64; 5] = [1.0, 1.0, -1.0, 1.0, 1.0];

    #[test]
    fn fidelity_is_exact_and_bounded() {
        let target = diagonal(&NS_TARGET);
        // O = k T for a complex scalar k.
        let k = Complex::new(0.3, -2.0);
        let operator: Vec<Vec<Complex>> = target
            .iter()
            .map(|row| row.iter().map(|value| value.mul(k)).collect())
            .collect();
        assert!((operator_fidelity(&target, &operator) - 1.0).abs() < 1e-12);
        // O with no diagonal entries is orthogonal to the diagonal target.
        let mut orthogonal = vec![vec![Complex::ZERO; 5]; 5];
        for index in 0..5 {
            orthogonal[index][(index + 1) % 5] = Complex::ONE;
        }
        assert!(operator_fidelity(&target, &orthogonal) < 1e-12);
    }

    #[test]
    fn identity_circuit_postselects_identity() {
        let inputs = vec![
            vec![1, 0, 1, 0],
            vec![0, 1, 1, 0],
            vec![1, 1, 1, 0],
            vec![2, 0, 1, 0],
            vec![0, 2, 1, 0],
        ];
        let outputs = vec![
            vec![1, 0],
            vec![0, 1],
            vec![1, 1],
            vec![2, 0],
            vec![0, 2],
        ];
        let operator = postselected_matrix(&eye(4), &inputs, &outputs, 2, 1);
        assert_eq!(operator, eye(5), "identity optics must give the identity");
        // <NS, I> = 3, ||NS||^2 = 5, ||I||^2 = 5.
        let fidelity = operator_fidelity(&diagonal(&NS_TARGET), &operator);
        assert!((fidelity - 9.0 / 25.0).abs() < 1e-12, "fidelity {fidelity}");
    }

}
