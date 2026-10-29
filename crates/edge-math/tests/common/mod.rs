//! The committed 60-digit reference vectors (`tools/reference_vectors.py`).

use edge_math::{Atomic, Outcome};

const FIXTURE: &str = include_str!("../fixtures/reference_vectors.txt");

/// The whitespace-separated fields of every fixture line of `kind`, without the kind.
pub fn lines(kind: &str) -> Vec<Vec<&'static str>> {
    FIXTURE
        .lines()
        .filter(|line| !line.starts_with('#'))
        .map(|line| line.split_whitespace().collect::<Vec<_>>())
        .filter(|fields| fields.first() == Some(&kind))
        .map(|fields| fields[1..].to_vec())
        .collect()
}

pub fn int(field: &str) -> i128 {
    field
        .parse()
        .unwrap_or_else(|_| panic!("not an i128: {field}"))
}

pub fn uint(field: &str) -> u128 {
    field
        .parse()
        .unwrap_or_else(|_| panic!("not a u128: {field}"))
}

/// `n g1 w1 … gn wn` starting at `fields[0]`.
pub fn outcomes(fields: &[&str]) -> Vec<Outcome> {
    let count = usize::try_from(uint(fields[0])).unwrap_or(0);
    (0..count)
        .map(|i| Outcome {
            net: Atomic(int(fields[1 + 2 * i])),
            weight: uint(fields[2 + 2 * i]),
        })
        .collect()
}
