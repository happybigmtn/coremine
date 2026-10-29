//! Seed derivation and the bounded-draw sampler of EDGE-1 (ONCHAIN §3.2 Seed; D51).
//!
//! Once σ(r*) is known, an obligation's outcomes come from fixed-width seeds:
//!
//! ```text
//! seed_d  = SHA-256("EDGE/v1/seed" ‖ program_id ‖ u16_be(game) ‖ player ‖ u64_be(seq)
//!                   ‖ u32_be(d) ‖ σ(r*))
//! block_j = SHA-256(seed_d ‖ u32_be(j)),  j = 0, 1, …
//! ```
//!
//! A draw over `n` outcomes reads the big-endian `u64` words of block 0, then block 1, …,
//! accepts the first word `w < ⌊2⁶⁴/n⌋·n` and outputs `w mod n`, so no outcome is favoured.
//!
//! The crate is `no_std` with no dependencies and takes SHA-256 as a function, so
//! `edge-core` hashes with the runtime's syscall and the local reference and indexers with
//! any library, over the same bytes. `tests/fixtures/entropy_vectors.txt` holds the shared
//! vectors, generated independently by `tools/entropy_vectors.py`.
#![no_std]

use core::{fmt, num::NonZeroU64};

/// The ASCII domain tag that opens every seed preimage.
pub const SEED_DOMAIN: [u8; 12] = *b"EDGE/v1/seed";
/// Bytes of a seed preimage: tag, program id, game, player, sequence, draw index and σ.
pub const SEED_PREIMAGE_LEN: usize = 12 + 32 + 2 + 32 + 8 + 4 + 48;

/// SHA-256 of a byte string, supplied by the caller (a syscall onchain, a library off it).
pub type Sha256 = fn(&[u8]) -> [u8; 32];

/// A game's id in the genesis game set.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GameId(pub u16);

/// The player's persistent obligation sequence number, assigned by the program.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Sequence(pub u64);

/// Which draw of an obligation, fixed by the game rule.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DrawIndex(pub u32);

/// The seed of one draw.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Seed(pub [u8; 32]);

/// Why a seed or a draw could not be produced.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum EntropyError {
    /// A draw over zero outcomes was requested.
    EmptyRange,
    /// Every word of all 2³² blocks was rejected (probability below 2^(−2³⁴)).
    StreamExhausted,
}

impl fmt::Display for EntropyError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let message = match self {
            Self::EmptyRange => "a draw needs at least one outcome",
            Self::StreamExhausted => "every word of the draw's block stream was rejected",
        };
        f.write_str(message)
    }
}

/// The number of outcomes `n ≥ 1` of one draw.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct DrawRange(NonZeroU64);

impl DrawRange {
    /// # Errors
    ///
    /// [`EntropyError::EmptyRange`] when `outcomes` is zero.
    pub fn new(outcomes: u64) -> Result<Self, EntropyError> {
        NonZeroU64::new(outcomes)
            .map(Self)
            .ok_or(EntropyError::EmptyRange)
    }

    /// The number of outcomes.
    #[must_use]
    pub fn get(self) -> u64 {
        self.0.get()
    }

    /// `⌊2⁶⁴/n⌋·n`: words below it are accepted.
    fn acceptance_limit(self) -> u128 {
        let n = u128::from(self.get());
        (1u128 << 64) / n * n
    }
}

/// Everything a seed commits to. Every field has a fixed width, so no two inputs share a
/// preimage.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct SeedInput<'a> {
    pub program_id: &'a [u8; 32],
    pub game: GameId,
    pub player: &'a [u8; 32],
    pub sequence: Sequence,
    pub draw_index: DrawIndex,
    /// σ(r*) in the program's canonical compressed G1 encoding.
    pub signature: &'a [u8; 48],
}

impl SeedInput<'_> {
    /// The preimage bytes, in the order ONCHAIN §3.2 lists them.
    #[must_use]
    pub fn preimage(&self) -> [u8; SEED_PREIMAGE_LEN] {
        let parts: [&[u8]; 7] = [
            &SEED_DOMAIN,
            self.program_id,
            &self.game.0.to_be_bytes(),
            self.player,
            &self.sequence.0.to_be_bytes(),
            &self.draw_index.0.to_be_bytes(),
            self.signature,
        ];
        let mut out = [0u8; SEED_PREIMAGE_LEN];
        let mut offset = 0;
        for part in parts {
            out[offset..offset + part.len()].copy_from_slice(part);
            offset += part.len();
        }
        out
    }

    /// The seed of this draw.
    #[must_use]
    pub fn seed(&self, sha256: Sha256) -> Seed {
        Seed(sha256(&self.preimage()))
    }
}

/// Draws a uniform value in `0..range` from `seed` by rejection sampling over the seed's
/// block stream.
///
/// # Errors
///
/// [`EntropyError::StreamExhausted`] if all 2³² blocks are rejected, which cannot happen in
/// practice: each word is rejected with probability below ½.
pub fn sample(seed: &Seed, range: DrawRange, sha256: Sha256) -> Result<u64, EntropyError> {
    let limit = range.acceptance_limit();
    let mut input = [0u8; 36];
    input[..32].copy_from_slice(&seed.0);
    for block_index in 0..=u32::MAX {
        input[32..].copy_from_slice(&block_index.to_be_bytes());
        let block = sha256(&input);
        for word in block.chunks_exact(8) {
            let mut bytes = [0u8; 8];
            bytes.copy_from_slice(word);
            let value = u64::from_be_bytes(bytes);
            if u128::from(value) < limit {
                return Ok(value % range.get());
            }
        }
    }
    Err(EntropyError::StreamExhausted)
}
