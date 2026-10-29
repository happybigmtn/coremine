use super::SeedFamily;
use sha2::{Digest, Sha256};

/// SHA256 over length-prefixed domains: version,family,root,role,identity,game,session.
/// Policies receive only their policy stream, never a root or game-engine stream.
#[must_use]
pub fn derive_seed(
    family: SeedFamily,
    root: u64,
    role: &str,
    identity: &str,
    game: &str,
    session: u64,
) -> [u8; 32] {
    let family = match family {
        SeedFamily::Dev => "dev",
        SeedFamily::Holdout => "holdout",
    };
    let mut h = Sha256::new();
    for part in [
        b"edge-agents-v1".as_slice(),
        family.as_bytes(),
        &root.to_be_bytes(),
        role.as_bytes(),
        identity.as_bytes(),
        game.as_bytes(),
        &session.to_be_bytes(),
    ] {
        h.update((part.len() as u64).to_be_bytes());
        h.update(part);
    }
    h.finalize().into()
}
pub(super) fn engine_seed(bytes: [u8; 32]) -> u64 {
    let mut first = [0; 8];
    first.copy_from_slice(&bytes[..8]);
    u64::from_be_bytes(first)
}

/// The game ID plus all embedded law/model bytes (which include authored `MODEL_ID`s).
/// A changed model cannot silently reuse the old engine seed domain.
pub(super) fn game_domain(game: &str) -> String {
    let sources = crate::economy::quote::registry::Sources::EMBEDDED;
    let mut hash = Sha256::new();
    for part in [
        sources.ledger,
        sources.params,
        sources.mega_ball,
        sources.lightning_blackjack,
    ] {
        hash.update((part.len() as u64).to_be_bytes());
        hash.update(part.as_bytes());
    }
    let digest = crate::economy::hash::Digest::of_bytes(&hash.finalize());
    format!("{game}/models/{}", digest.to_hex())
}
