//! The seed and the sampler reproduce the independent `hashlib` vectors byte for byte
//! (ONCHAIN §3.2 Seed; D51).
#![expect(clippy::expect_used, reason = "a failing test panics with its context")]

use std::{fs, path::Path};

use edge_entropy::{
    sample, DrawIndex, DrawRange, EntropyError, GameId, Seed, SeedInput, Sequence,
    SEED_PREIMAGE_LEN,
};
use sha2::{Digest, Sha256};

fn sha256(bytes: &[u8]) -> [u8; 32] {
    Sha256::digest(bytes).into()
}

fn lines(kind: &str) -> Vec<Vec<String>> {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/entropy_vectors.txt");
    fs::read_to_string(path)
        .expect("read entropy vectors")
        .lines()
        .filter(|line| !line.starts_with('#'))
        .map(|line| {
            line.split_whitespace()
                .map(str::to_owned)
                .collect::<Vec<_>>()
        })
        .filter(|fields| fields[0] == kind)
        .map(|fields| fields[1..].to_vec())
        .collect()
}

fn bytes<const N: usize>(hex: &str) -> [u8; N] {
    assert_eq!(hex.len(), 2 * N, "{hex}");
    let mut out = [0u8; N];
    for (i, byte) in out.iter_mut().enumerate() {
        *byte = u8::from_str_radix(&hex[2 * i..2 * i + 2], 16).expect("hex digit");
    }
    out
}

#[test]
fn every_seed_vector_matches() {
    let vectors = lines("seed");
    assert!(vectors.len() >= 30, "only {} seed vectors", vectors.len());
    for v in vectors {
        let program = bytes::<32>(&v[0]);
        let player = bytes::<32>(&v[2]);
        let signature = bytes::<48>(&v[5]);
        let input = SeedInput {
            program_id: &program,
            game: GameId(v[1].parse().expect("game")),
            player: &player,
            sequence: Sequence(v[3].parse().expect("seq")),
            draw_index: DrawIndex(v[4].parse().expect("draw index")),
            signature: &signature,
        };
        assert_eq!(input.preimage().len(), SEED_PREIMAGE_LEN);
        assert_eq!(input.seed(sha256), Seed(bytes::<32>(&v[6])), "{v:?}");
    }
}

#[test]
fn every_sampler_vector_matches_including_rejections_across_blocks() {
    let vectors = lines("sample");
    let crossing_blocks = vectors
        .iter()
        .filter(|v| v[3] != "1" && v[3] != "2")
        .count();
    assert!(crossing_blocks >= 4, "too few multi-word vectors");
    assert!(vectors
        .iter()
        .any(|v| v[3].parse::<u32>().expect("words") > 8));
    for v in &vectors {
        let range = DrawRange::new(v[1].parse().expect("n")).expect("non-empty range");
        let value = sample(&Seed(bytes::<32>(&v[0])), range, sha256);
        assert_eq!(value, Ok(v[2].parse().expect("value")), "{v:?}");
    }
}

#[test]
fn the_preimage_is_the_fixed_width_concatenation() {
    let program = [1u8; 32];
    let player = [2u8; 32];
    let signature = [3u8; 48];
    let input = SeedInput {
        program_id: &program,
        game: GameId(0x0405),
        player: &player,
        sequence: Sequence(0x0607_0809_0a0b_0c0d),
        draw_index: DrawIndex(0x0e0f_1011),
        signature: &signature,
    };
    let mut expected = b"EDGE/v1/seed".to_vec();
    expected.extend_from_slice(&program);
    expected.extend_from_slice(&[0x04, 0x05]);
    expected.extend_from_slice(&player);
    expected.extend_from_slice(&[0x06, 0x07, 0x08, 0x09, 0x0a, 0x0b, 0x0c, 0x0d]);
    expected.extend_from_slice(&[0x0e, 0x0f, 0x10, 0x11]);
    expected.extend_from_slice(&signature);
    assert_eq!(input.preimage().to_vec(), expected);
}

#[test]
fn an_empty_range_is_refused() {
    assert_eq!(DrawRange::new(0), Err(EntropyError::EmptyRange));
    assert_eq!(DrawRange::new(38).map(DrawRange::get), Ok(38));
}

#[test]
fn a_one_outcome_range_always_draws_zero() {
    let range = DrawRange::new(1).expect("non-empty range");
    for byte in 0..=255u8 {
        assert_eq!(sample(&Seed([byte; 32]), range, sha256), Ok(0));
    }
}
