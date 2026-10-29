//! Immutable pre-adoption v1 sampler boundary. Unrelated application bytes are excluded.
use super::{DrawError, ALGORITHM};
use crate::economy::quote::types::GameId;
use sha2::{Digest, Sha256};

#[path = "identity/manifest.rs"]
mod manifest;

const DIRECT: &str = include_str!("v1-direct-dependencies.txt");
const LOCK: &str = include_str!("v1-lock.txt");

fn same_record(expected: &str, actual: &str) -> bool {
    normalized(expected).eq(normalized(actual))
}

fn normalized(text: &str) -> impl Iterator<Item = &str> {
    text.lines().map(str::trim).filter(|line| !line.is_empty())
}

fn dependencies(manifest: &str, lock: &str) -> Result<(), DrawError> {
    manifest::validate(manifest)?;
    for expected in LOCK.split("[[package]]").skip(1) {
        if !lock
            .split("[[package]]")
            .skip(1)
            .any(|actual| same_record(expected, actual))
        {
            return Err(DrawError::Dependencies);
        }
    }
    Ok(())
}

pub(super) fn fingerprint(game: GameId) -> Result<[u8; 32], DrawError> {
    if !cfg!(all(
        target_arch = "x86_64",
        target_pointer_width = "64",
        target_endian = "little"
    )) {
        return Err(DrawError::UnsupportedPlatform);
    }
    dependencies(
        include_str!("../../../Cargo.toml"),
        include_str!("../../../Cargo.lock"),
    )?;
    let (rules, adapter) = native_sources(game)?;
    let sources: [&[u8]; 8] = [
        ALGORITHM.as_bytes(),
        super::validate::model(game)?.as_bytes(),
        include_bytes!("v1-protocol.txt"),
        DIRECT.as_bytes(),
        LOCK.as_bytes(),
        include_bytes!("native.rs"),
        rules,
        adapter,
    ];
    let mut hash = Sha256::new();
    for bytes in sources {
        let length = u64::try_from(bytes.len()).map_err(|_| DrawError::Overflow)?;
        hash.update(length.to_le_bytes());
        hash.update(bytes);
    }
    Ok(hash.finalize().into())
}

fn native_sources(game: GameId) -> Result<(&'static [u8], &'static [u8]), DrawError> {
    match game {
        GameId::AmericanRoulette => Ok((
            include_bytes!("../../american_roulette/rules.rs"),
            include_bytes!("../../american_roulette/economy.rs"),
        )),
        GameId::XxxtremeLightningRoulette => Ok((
            include_bytes!("../../xxxtreme_lightning_roulette/rules.rs"),
            include_bytes!("../../xxxtreme_lightning_roulette/economy.rs"),
        )),
        GameId::DreamCatcher => Ok((
            include_bytes!("../../dream_catcher/rules.rs"),
            include_bytes!("../../dream_catcher/economy.rs"),
        )),
        GameId::MegaBall => Ok((
            include_bytes!("../../mega_ball/rules.rs"),
            include_bytes!("../../mega_ball/economy.rs"),
        )),
        GameId::Craps
        | GameId::Baccarat
        | GameId::Blackjack
        | GameId::LightningBaccarat
        | GameId::GoldenWealthBaccarat
        | GameId::LightningBlackjack
        | GameId::DragonTiger => Err(DrawError::Unsupported(game)),
    }
}

#[cfg(test)]
mod tests {
    use super::{dependencies, DrawError};

    const MANIFEST: &str = include_str!("../../../Cargo.toml");
    const LOCK: &str = include_str!("../../../Cargo.lock");

    #[test]
    fn unrelated_manifest_comments_and_lock_package_rows_remain_valid() {
        let manifest = format!("{MANIFEST}\n# unrelated manifest comment\n");
        let lock = format!("{LOCK}\n[[package]]\nname = \"unrelated\"\nversion = \"99.0.0\"\n");
        dependencies(&manifest, &lock).expect("unrelated bytes are outside native identity");
    }

    #[test]
    fn obsolete_declaration_in_dev_dependencies_cannot_bind_runtime_selection() {
        for required in super::DIRECT.lines() {
            let name = required
                .split_once('=')
                .expect("fixed declaration")
                .0
                .trim();
            let changed = MANIFEST.replace(required, &format!("{name} = \"=99.0.0\""));
            let shadowed = changed.replace(
                "[dev-dependencies]",
                &format!("[dev-dependencies]\n{required}"),
            );
            assert!(
                matches!(dependencies(&shadowed, LOCK), Err(DrawError::Dependencies)),
                "unused dev declaration must not bind runtime {name}"
            );
        }
    }

    #[test]
    fn alternate_relevant_dependency_forms_refuse_instead_of_using_unused_records() {
        for declaration in [
            "[target.'cfg(unix)'.dependencies]\nrand = \"=0.10.3\"",
            "[dev-dependencies.other_rng]\npackage = 'rand'\nversion = \"=0.10.3\"",
            "[dev-dependencies.other_rng]\n\"package\" = \"rand\"\nversion = \"=0.10.3\"",
            "[patch.crates-io]\nrand = { path = \"elsewhere\" }",
        ] {
            let changed = format!("{MANIFEST}\n{declaration}\n");
            assert!(matches!(
                dependencies(&changed, LOCK),
                Err(DrawError::Dependencies)
            ));
        }
        let alias = MANIFEST.replace(
            "rand = \"=0.9.2\"",
            "rand = { package = \"rand\", version = \"=0.9.2\" }",
        );
        assert!(matches!(
            dependencies(&alias, LOCK),
            Err(DrawError::Dependencies)
        ));
        let extra_alias = MANIFEST.replace(
            "[dependencies]",
            "[dependencies]\nother_rng = { package = \"rand\", version = \"=0.10.3\" }",
        );
        assert!(matches!(
            dependencies(&extra_alias, LOCK),
            Err(DrawError::Dependencies)
        ));
        let no_scalar = MANIFEST.replace("rand = \"=0.9.2\"", "");
        let subtable = format!("{no_scalar}\n[dependencies.rand]\nversion = \"=0.10.3\"\n");
        assert!(matches!(
            dependencies(&subtable, LOCK),
            Err(DrawError::Dependencies)
        ));
    }

    #[test]
    fn unrelated_sections_and_dependencies_do_not_change_selected_identity() {
        let changed = format!(
            "{MANIFEST}\n[package.metadata.native_notes]\nrand = \"unused\"\n\
             [target.'cfg(unix)'.dev-dependencies]\nunrelated = \"1\"\n"
        );
        dependencies(&changed, LOCK).expect("nonselection metadata and unrelated dependency");
    }

    #[test]
    fn selected_rng_checksum_and_direct_alias_cannot_silently_drift() {
        let changed = LOCK.replace(
            "6db2770f06117d490610c7488547d543617b21bfa07796d7a12f6f1bd53850d1",
            "0000000000000000000000000000000000000000000000000000000000000000",
        );
        assert!(matches!(
            dependencies(MANIFEST, &changed),
            Err(DrawError::Dependencies)
        ));
        let changed = MANIFEST.replace("rand = \"=0.9.2\"", "rand = \"=0.10.3\"");
        assert!(matches!(
            dependencies(&changed, LOCK),
            Err(DrawError::Dependencies)
        ));
    }
}
