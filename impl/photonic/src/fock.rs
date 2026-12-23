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

}
