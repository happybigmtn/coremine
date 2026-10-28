// Native currency instructions execute real SPL Token CPIs in pinned SVM.
mod common;
use common::*;

// Legacy v1 artifacts from commit ba87dc0, produced by
// solana/scripts/build-legacy-ba87.sh into the untracked target/legacy-ba87/.
// build.rs sets cfg(legacy_ba87) only when all three files exist. These are the
// unchanged historical artifacts: the ELFs declare ba87's program IDs
// (BA87_IDS), not the current ones, and run only at those IDs.
#[cfg(legacy_ba87)]
mod legacy_ba87 {
    pub fn gate_so() -> &'static [u8] {
        include_bytes!("../../../target/legacy-ba87/coremine_token_gate.so")
    }
    pub fn solana_so() -> &'static [u8] {
        include_bytes!("../../../target/legacy-ba87/solana.so")
    }
    pub fn idl() -> &'static str {
        include_str!("../../../target/legacy-ba87/coremine.json")
    }
}
#[cfg(not(legacy_ba87))]
mod legacy_ba87 {
    fn missing() -> ! {
        panic!(
            "legacy-ba87 fixtures missing: solana/target/legacy-ba87/{{solana.so,\
             coremine_token_gate.so,coremine.json}}. Run solana/scripts/build-legacy-ba87.sh \
             (see its header), then re-run cargo test."
        )
    }
    pub fn gate_so() -> &'static [u8] {
        missing()
    }
    pub fn solana_so() -> &'static [u8] {
        missing()
    }
    pub fn idl() -> &'static str {
        missing()
    }
}

// The Mine and Gate program IDs a set of ELFs is installed at. Anchor refuses
// to run a program at an ID other than the one it declares.
#[derive(Clone, Copy)]
struct ProgramIds {
    mining: Address,
    gate: Address,
}
// ba87dc0's IDs: both declare_id!s and the Gate's MINING_PROGRAM_ID.
const BA87_IDS: ProgramIds = ProgramIds {
    mining: anchor_lang::address!("FrYq6RzQi1LmwNbM8HNUR7Hk8qPrDU1Napvexj6nSmES"),
    gate: anchor_lang::address!("3ZvESShPULHcJSWHaMPv4GKzH2zebR6AEWKwDShmPfFs"),
};
const LEGACY_BA87_COMMIT: &str = "ba87dc0a7a941d4aad0fe440489c2e64e4a8af38";
fn current_ids() -> ProgramIds {
    ProgramIds {
        mining: solana::id(),
        gate: coremine_token_gate::ID,
    }
}

// The identity-normalized ba87 fixture, built by the same script into the
// untracked target/legacy-ba87-current-id/: ba87dc0's source with only the
// program-ID literals in solana/fixtures/legacy-ba87-current-id.substitutions
// replaced by the current IDs, so ba87's code runs at the current addresses.
// It is not the historical ELFs; see solana/fixtures/legacy-ba87-current-id.md.
// It is read at run time, so without it only the legacy tests fail.
mod legacy_ba87_current_id {
    use super::{current_ids, sha256_hex, BA87_IDS, LEGACY_BA87_COMMIT};
    use std::path::PathBuf;

    pub const SUBSTITUTIONS: &str =
        include_str!("../../../fixtures/legacy-ba87-current-id.substitutions");
    const MINING_SHA256: &str = "1fd6d45c4c6de7d925a701787bdf314307836e0b2e39ce5b19838f52838419e2";
    const GATE_SHA256: &str = "d6834b71d3a6b92039a6c09371641d5e93158c9ba376fdf1a921a5b6d4febad8";

    fn read(name: &str) -> Vec<u8> {
        let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
            .join("../../target/legacy-ba87-current-id")
            .join(name);
        std::fs::read(&path).unwrap_or_else(|error| {
            panic!(
                "legacy-ba87-current-id fixture {}: {error}. Run \
                 solana/scripts/build-legacy-ba87.sh (see its header), then re-run cargo test.",
                path.display()
            )
        })
    }

    /// The (Gate, Mine) ELFs, once the fixture is shown to come from ba87dc0
    /// with exactly the committed substitutions, each mapping a ba87 ID to the
    /// current one.
    pub fn load() -> (Vec<u8>, Vec<u8>) {
        assert_eq!(
            String::from_utf8(read("substitutions")).unwrap(),
            SUBSTITUTIONS,
            "target/legacy-ba87-current-id was built from other substitutions; rebuild it"
        );
        assert!(String::from_utf8(read("PROVENANCE"))
            .unwrap()
            .lines()
            .any(|line| line == format!("source_commit: {LEGACY_BA87_COMMIT}")));
        let mut roles = Vec::new();
        for row in SUBSTITUTIONS
            .lines()
            .filter(|line| !line.trim().is_empty() && !line.starts_with('#'))
        {
            let [_path, role, from, to, _lines]: [&str; 5] = row
                .split_whitespace()
                .collect::<Vec<_>>()
                .try_into()
                .unwrap_or_else(|_| panic!("substitution row {row:?}"));
            let (historical, current) = match role {
                "mining" => (BA87_IDS.mining, current_ids().mining),
                "gate" => (BA87_IDS.gate, current_ids().gate),
                _ => panic!("substitution role {role:?}"),
            };
            assert_eq!(from, historical.to_string(), "{row}");
            assert_eq!(to, current.to_string(), "{row}");
            roles.push(role);
        }
        assert!(roles.contains(&"mining") && roles.contains(&"gate"));
        let gate = read("coremine_token_gate.so");
        let mining = read("solana.so");
        let fixture_hashes = [sha256_hex(&mining), sha256_hex(&gate)];
        assert_eq!(
            fixture_hashes,
            [MINING_SHA256, GATE_SHA256],
            "normalized fixture ELF differs from its committed pin"
        );
        let current_hashes = [
            sha256_hex(include_bytes!("../../../target/deploy/solana.so")),
            sha256_hex(include_bytes!(
                "../../../target/deploy/coremine_token_gate.so"
            )),
        ];
        println!(
            "{}",
            serde_json::json!({"native_artifact_sha256":{
                "normalized_legacy_solana.so":fixture_hashes[0],
                "normalized_legacy_coremine_token_gate.so":fixture_hashes[1],
                "current_solana.so":current_hashes[0],
                "current_coremine_token_gate.so":current_hashes[1]
            }})
        );
        (gate, mining)
    }
}

#[test]
fn native_currency_creates_real_spl_mint_with_independent_u64_supply_units() {
    for token_program in [
        anchor_spl::token::Token::id(),
        anchor_spl::token_2022::Token2022::id(),
    ] {
        let mut svm = LiteSVM::new();
        let payer = Keypair::new();
        svm.airdrop(&payer.pubkey(), 2_000_000_000).unwrap();
        svm.add_program(
            coremine_token_gate::ID,
            include_bytes!("../../../target/deploy/coremine_token_gate.so"),
        )
        .unwrap();
        svm.add_program(
            solana::id(),
            include_bytes!("../../../target/deploy/solana.so"),
        )
        .unwrap();
        let parameters = parameters([1; 32]);
        let currency = currency_address(&payer, &parameters);
        let mint = mint_address(currency, &parameters.genesis);
        let mut other_genesis = parameters.genesis;
        other_genesis[31] ^= 1;
        let wrong_mint = mint_address(currency, &other_genesis);
        let wrong_creation =
            create_for_token(&payer, &wrong_mint, parameters.clone(), token_program);
        let wrong_transaction = transaction(&svm, &payer, None, wrong_creation);
        let failure = svm.send_transaction(wrong_transaction).unwrap_err();
        assert!(
            format!("{:?}", failure.err).contains("InvalidSeeds"),
            "{failure:?}"
        );
        for address in [currency, supply_address(currency), wrong_mint, mint] {
            assert!(svm.get_account(&address).is_none());
        }
        println!(
            "{}",
            json!({"v2_wrong_genesis_mint_refused":{
            "token_program":token_program.to_string(), "error":format!("{:?}",failure.err),
            "compute_units":failure.meta.compute_units_consumed, "no_partial_state":true}})
        );
        let instruction = create_for_token(&payer, &mint, parameters, token_program);
        let mint_meta = instruction
            .accounts
            .iter()
            .find(|meta| meta.pubkey == mint)
            .unwrap();
        assert!(
            !mint_meta.is_signer,
            "Gate must derive/sign the mint initialization"
        );
        let message = Message::new_with_blockhash(
            &[instruction],
            Some(&payer.pubkey()),
            &svm.latest_blockhash(),
        );
        let transaction =
            VersionedTransaction::try_new(VersionedMessage::Legacy(message), &[&payer]).unwrap();
        let packet = wincode::serialize(&transaction).unwrap().len();
        assert!(packet <= 1232);
        let measured = svm.send_transaction(transaction).unwrap();
        let account = svm.get_account(&currency).unwrap();
        let state: &solana::NativeCurrency = bytemuck::from_bytes(&account.data[8..]);
        assert_eq!(state.mint, mint);
        assert_eq!(state.supply, supply_address(currency));
        let gate_state: coremine_token_gate::NativeSupply = self::state(&svm, state.supply);
        assert_eq!(gate_state.currency, currency);
        assert_eq!(gate_state.mint, mint);
        assert_eq!(gate_state.mined_lifetime, state.mined_lifetime);
        assert_eq!(gate_state.mined_total, 0);
        assert_eq!(state.founder, payer.pubkey());
        assert_eq!(state.mined_lifetime, 291_666_666_602_500);
        assert_eq!(state.mined_total, 0);
        assert_eq!(state.decimals, 6);
        assert_eq!(state.airdrop_ceiling, 15_350_877_192_982);
        let mint_state = svm.get_account(&mint).unwrap();
        assert_eq!(mint_state.owner, token_program);
        assert_eq!(&mint_state.data[4..36], supply_address(currency).as_ref());
        assert_eq!(
            u64::from_le_bytes(mint_state.data[36..44].try_into().unwrap()),
            0
        );
        assert_eq!(mint_state.data[44], 6);
        assert_eq!(mint_state.data[45], 1);
        assert_eq!(&mint_state.data[46..50], &[0u8; 4]);
        println!(
            "{}",
            json!({"native_currency_initialized":{"currency":currency.to_string(),"mint":mint.to_string(),
        "decimals":6,"independent_supply":true,"mined_lifetime_minor":state.mined_lifetime,
        "airdrop_reserved_minor":state.airdrop_ceiling,"packet_bytes":packet,"compute_units":measured.compute_units_consumed,
        "currency_rent_lamports":account.lamports,"mint_rent_lamports":mint_state.lamports,
        "supply_gate":state.supply.to_string(),"gate_bytes":svm.get_account(&state.supply).unwrap().data.len(),"gate_rent_lamports":svm.get_account(&state.supply).unwrap().lamports}})
        );
    }
}

#[test]
fn unsafe_combined_native_supply_rolls_back_currency_and_mint_creation() {
    let mut svm = LiteSVM::new();
    let payer = Keypair::new();
    svm.airdrop(&payer.pubkey(), 2_000_000_000).unwrap();
    svm.add_program(
        coremine_token_gate::ID,
        include_bytes!("../../../target/deploy/coremine_token_gate.so"),
    )
    .unwrap();
    svm.add_program(
        solana::id(),
        include_bytes!("../../../target/deploy/solana.so"),
    )
    .unwrap();
    let mut parameters = parameters([2; 32]);
    parameters.airdrop_ceiling = u64::MAX;
    let currency = currency_address(&payer, &parameters);
    let mint = mint_address(currency, &parameters.genesis);
    let before = svm.get_account(&payer.pubkey()).unwrap().lamports;
    let instruction = create(&payer, &mint, parameters);
    let message = Message::new_with_blockhash(
        &[instruction],
        Some(&payer.pubkey()),
        &svm.latest_blockhash(),
    );
    let transaction =
        VersionedTransaction::try_new(VersionedMessage::Legacy(message), &[&payer]).unwrap();
    let error = svm.send_transaction(transaction).unwrap_err();
    assert!(
        format!("{:?}", error.err).contains("Custom(6013)"),
        "{error:?}"
    );
    assert!(svm.get_account(&currency).is_none());
    assert!(svm.get_account(&mint).is_none());
    assert_eq!(
        before - svm.get_account(&payer.pubkey()).unwrap().lamports,
        error.meta.fee
    );
}
#[test]
fn native_commit_prove_admit_collect_two_claims_recovers_rent_without_reopening_claims() {
    native_token_lifecycle(anchor_spl::token::Token::id());
}
#[test]
fn native_token_extensions_collects_real_rewards_and_recovers_rent() {
    native_token_lifecycle(anchor_spl::token_2022::Token2022::id());
}
fn native_token_lifecycle(token_program: Address) {
    native_token_lifecycle_with_legacy_creation(token_program, false);
}
#[test]
fn legacy_gate_stored_mint_continues_full_lifecycle_after_v2_program_load() {
    for token_program in [
        anchor_spl::token::Token::id(),
        anchor_spl::token_2022::Token2022::id(),
    ] {
        native_token_lifecycle_with_legacy_creation(token_program, true);
    }
}
fn native_token_lifecycle_with_legacy_creation(token_program: Address, legacy: bool) {
    native_token_lifecycle_with_airdrop(token_program, legacy, false);
}
/// ba87's v1 `create_currency`, addressed to the Mine and Gate at `ids` with
/// the currency and supply PDAs derived under those IDs. The v1 wire is the v2
/// creation's parameters and account order, with the discriminator from the
/// retained generated ba87 IDL and an externally signed mint.
fn legacy_creation(
    ids: ProgramIds,
    founder: &Keypair,
    mint: Address,
    params: solana::CurrencyParameters,
    token_program: Address,
) -> (Instruction, Address, Address) {
    let currency = Address::find_program_address(
        &[
            b"native-currency",
            founder.pubkey().as_ref(),
            &params.identity,
        ],
        &ids.mining,
    )
    .0;
    let supply = Address::find_program_address(&[b"native-supply", currency.as_ref()], &ids.gate).0;
    let current_currency = currency_address(founder, &params);
    let current_supply = supply_address(current_currency);
    let mut creation = create_for_token(founder, &mint, params, token_program);
    // Use the retained actual generated v1 ABI, not a fabricated state image.
    let old_idl: Value = serde_json::from_str(legacy_ba87::idl()).unwrap();
    let entry = old_idl["instructions"]
        .as_array()
        .unwrap()
        .iter()
        .find(|entry| entry["name"] == "create_currency")
        .unwrap();
    let discriminator: Vec<u8> = entry["discriminator"]
        .as_array()
        .unwrap()
        .iter()
        .map(|byte| u8::try_from(byte.as_u64().unwrap()).unwrap())
        .collect();
    creation.data[..discriminator.len()].copy_from_slice(&discriminator);
    creation.program_id = ids.mining;
    for meta in &mut creation.accounts {
        if meta.pubkey == current_currency {
            meta.pubkey = currency;
        } else if meta.pubkey == current_supply {
            meta.pubkey = supply;
        } else if meta.pubkey == coremine_token_gate::ID {
            meta.pubkey = ids.gate;
        } else if meta.pubkey == mint {
            meta.is_signer = true;
        }
    }
    assert!(creation
        .accounts
        .iter()
        .any(|meta| meta.pubkey == mint && meta.is_signer));
    (creation, currency, supply)
}
/// The legacy lifecycle's creation parameters, for creation-only checks.
fn legacy_parameters(identity: [u8; 32]) -> solana::CurrencyParameters {
    let mut params = parameters(identity);
    params.epoch_budget = 5;
    params.era_length = 2;
    params.airdrop_ceiling = 0;
    params.earliest_start = 100;
    params
}
/// A fresh bank with the Gate and Mine ELFs installed at `ids`, at the legacy
/// lifecycle's creation time.
fn legacy_bank(ids: ProgramIds, gate_elf: &[u8], mine_elf: &[u8], founder: &Keypair) -> LiteSVM {
    let mut svm = LiteSVM::new();
    svm.airdrop(&founder.pubkey(), 5_000_000_000).unwrap();
    svm.add_program(ids.gate, gate_elf).unwrap();
    svm.add_program(ids.mining, mine_elf).unwrap();
    time(&mut svm, 100, 10);
    svm
}
fn canonical_bump(seeds: &[&[u8]], program: &Address) -> u8 {
    Address::find_program_address(seeds, program).1
}
#[test]
fn legacy_ba87_elfs_execute_only_at_the_program_ids_they_declare() {
    // The retained generated v1 ABI also carries the historical Mine ID.
    let old_idl: Value = serde_json::from_str(legacy_ba87::idl()).unwrap();
    assert_eq!(old_idl["address"], BA87_IDS.mining.to_string());
    let (gate_elf, mine_elf) = legacy_ba87_current_id::load();
    // Compiled from ba87's source, the normalized ELFs are neither the
    // historical bytes nor the current programs.
    for (normalized, historical, current) in [
        (
            gate_elf.as_slice(),
            legacy_ba87::gate_so(),
            include_bytes!("../../../target/deploy/coremine_token_gate.so").as_slice(),
        ),
        (
            mine_elf.as_slice(),
            legacy_ba87::solana_so(),
            include_bytes!("../../../target/deploy/solana.so").as_slice(),
        ),
    ] {
        assert!(normalized != historical && normalized != current);
    }
    let historical = (
        "historical",
        legacy_ba87::gate_so(),
        legacy_ba87::solana_so(),
    );
    let normalized = (
        "identity_normalized",
        gate_elf.as_slice(),
        mine_elf.as_slice(),
    );
    let current = current_ids();
    // (installed at, Gate ELF, Mine ELF, the program refusing to run if any)
    for (ids, gate, mine, refused_by) in [
        // The diagnosed configuration: the historical ELFs at the current IDs.
        (current, historical, historical, Some(current.mining)),
        (current, historical, normalized, Some(current.gate)),
        (current, normalized, normalized, None),
        (BA87_IDS, normalized, normalized, Some(BA87_IDS.mining)),
        (BA87_IDS, normalized, historical, Some(BA87_IDS.gate)),
        (BA87_IDS, historical, historical, None),
    ] {
        let founder = Keypair::new();
        let legacy_mint = Keypair::new();
        let mut svm = legacy_bank(ids, gate.1, mine.2, &founder);
        let (creation, currency, supply) = legacy_creation(
            ids,
            &founder,
            legacy_mint.pubkey(),
            legacy_parameters([5; 32]),
            anchor_spl::token::Token::id(),
        );
        let before = svm.get_account(&founder.pubkey()).unwrap().lamports;
        let tx = transaction(&svm, &founder, Some(&legacy_mint), creation);
        let result = svm.send_transaction(tx);
        let outcome = if let Some(program) = refused_by {
            let failure = result.unwrap_err();
            assert_eq!(
                format!("{:?}", failure.err),
                "InstructionError(1, IncorrectProgramId)",
                "{failure:?}"
            );
            let refusal = format!("Program {program} failed: incorrect program id for instruction");
            assert!(failure.meta.logs.contains(&refusal), "{failure:?}");
            for address in [currency, supply, legacy_mint.pubkey()] {
                assert!(svm.get_account(&address).is_none());
            }
            assert_eq!(
                before - svm.get_account(&founder.pubkey()).unwrap().lamports,
                failure.meta.fee
            );
            format!("{:?}", failure.err)
        } else {
            result.unwrap();
            assert_eq!(svm.get_account(&currency).unwrap().owner, ids.mining);
            assert_eq!(svm.get_account(&supply).unwrap().owner, ids.gate);
            let stored: solana::NativeCurrency = state(&svm, currency);
            assert_eq!(stored.mint, legacy_mint.pubkey());
            assert_eq!(stored.supply, supply);
            "created".to_string()
        };
        println!(
            "{}",
            json!({"legacy_ba87_program_identity":{
            "mining_id":ids.mining.to_string(),"gate_id":ids.gate.to_string(),
            "gate_elf":gate.0,"mine_elf":mine.0,
            "refused_by":refused_by.map(|program| program.to_string()),"outcome":outcome}})
        );
    }
}
#[test]
fn legacy_ba87_historical_creation_matches_identity_normalized_creation() {
    let (gate_elf, mine_elf) = legacy_ba87_current_id::load();
    let current = current_ids();
    for token_program in [
        anchor_spl::token::Token::id(),
        anchor_spl::token_2022::Token2022::id(),
    ] {
        let founder = Keypair::new();
        let legacy_mint = Keypair::new();
        let mint = legacy_mint.pubkey();
        let params = legacy_parameters([6; 32]);
        let create = |ids: ProgramIds, gate: &[u8], mine: &[u8]| {
            let mut svm = legacy_bank(ids, gate, mine, &founder);
            let (creation, currency, supply) =
                legacy_creation(ids, &founder, mint, params.clone(), token_program);
            let tx = transaction(&svm, &founder, Some(&legacy_mint), creation);
            svm.send_transaction(tx).unwrap();
            (svm, currency, supply)
        };
        // The unchanged historical ELFs at their own IDs, and ba87's source
        // at the current IDs, each create the same legacy currency.
        let (mut historical, historical_currency, historical_supply) =
            create(BA87_IDS, legacy_ba87::gate_so(), legacy_ba87::solana_so());
        let (normalized, currency, supply) =
            create(current, gate_elf.as_slice(), mine_elf.as_slice());
        for (label, historical_address, address, historical_owner, owner) in [
            (
                "currency",
                historical_currency,
                currency,
                BA87_IDS.mining,
                current.mining,
            ),
            (
                "supply",
                historical_supply,
                supply,
                BA87_IDS.gate,
                current.gate,
            ),
            ("mint", mint, mint, token_program, token_program),
        ] {
            let historical_account = historical.get_account(&historical_address).unwrap();
            let account = normalized.get_account(&address).unwrap();
            assert_eq!(historical_account.owner, historical_owner, "{label}");
            assert_eq!(account.owner, owner, "{label}");
            assert_eq!(historical_account.lamports, account.lamports, "{label}");
            assert_eq!(historical_account.data.len(), account.data.len(), "{label}");
        }
        // Apart from the identity-derived supply address and canonical bump,
        // every stored currency byte, discriminator included, is the same.
        let founder_address = founder.pubkey();
        let currency_seeds: [&[u8]; 3] = [
            b"native-currency",
            founder_address.as_ref(),
            &params.identity,
        ];
        let mut historical_state: solana::NativeCurrency = state(&historical, historical_currency);
        let mut normalized_state: solana::NativeCurrency = state(&normalized, currency);
        assert_eq!(historical_state.supply, historical_supply);
        assert_eq!(normalized_state.supply, supply);
        assert_eq!(
            historical_state.bump,
            canonical_bump(&currency_seeds, &BA87_IDS.mining)
        );
        assert_eq!(
            normalized_state.bump,
            canonical_bump(&currency_seeds, &current.mining)
        );
        assert_eq!(historical_state.mint, mint);
        assert_eq!(normalized_state.mint, mint);
        for record in [&mut historical_state, &mut normalized_state] {
            record.supply = Address::new_from_array([0; 32]);
            record.bump = 0;
        }
        assert_eq!(
            bytemuck::bytes_of(&historical_state),
            bytemuck::bytes_of(&normalized_state)
        );
        assert_eq!(
            &historical.get_account(&historical_currency).unwrap().data[..8],
            &normalized.get_account(&currency).unwrap().data[..8]
        );
        // Likewise for the Gate's supply record, apart from its currency and bump.
        let mut historical_gate: coremine_token_gate::NativeSupply =
            state(&historical, historical_supply);
        let mut normalized_gate: coremine_token_gate::NativeSupply = state(&normalized, supply);
        assert_eq!(historical_gate.currency, historical_currency);
        assert_eq!(normalized_gate.currency, currency);
        assert_eq!(
            historical_gate.bump,
            canonical_bump(
                &[b"native-supply", historical_currency.as_ref()],
                &BA87_IDS.gate
            )
        );
        assert_eq!(
            normalized_gate.bump,
            canonical_bump(&[b"native-supply", currency.as_ref()], &current.gate)
        );
        assert_eq!(historical_gate.mint, mint);
        assert_eq!(normalized_gate.mint, mint);
        for record in [&mut historical_gate, &mut normalized_gate] {
            record.currency = Address::new_from_array([0; 32]);
            record.bump = 0;
        }
        assert_eq!(
            bytemuck::bytes_of(&historical_gate),
            bytemuck::bytes_of(&normalized_gate)
        );
        assert_eq!(
            &historical.get_account(&historical_supply).unwrap().data[..8],
            &normalized.get_account(&supply).unwrap().data[..8]
        );
        // Each mint's authority is its own bank's supply PDA; the remaining
        // mint bytes (supply, decimals, initialization, freeze authority) match.
        let historical_mint = historical.get_account(&mint).unwrap().data;
        let normalized_mint = normalized.get_account(&mint).unwrap().data;
        assert_eq!(&historical_mint[4..36], historical_supply.as_ref());
        assert_eq!(&normalized_mint[4..36], supply.as_ref());
        assert_eq!(&historical_mint[..4], &normalized_mint[..4]);
        assert_eq!(&historical_mint[36..], &normalized_mint[36..]);
        // ba87's state belongs to the programs at ba87's IDs. The current
        // programs, installed alongside at the current IDs, refuse it where
        // they accept the same instruction for their own currency: nothing
        // migrates between program addresses.
        historical
            .add_program(
                current.gate,
                include_bytes!("../../../target/deploy/coremine_token_gate.so"),
            )
            .unwrap();
        historical
            .add_program(
                current.mining,
                include_bytes!("../../../target/deploy/solana.so"),
            )
            .unwrap();
        let untouched = historical.get_account(&historical_currency).unwrap();
        let foreign_epoch = epoch_address(historical_currency, 1);
        let foreign_start = ix(
            solana::instruction::StartEpoch { number: 1 },
            solana::accounts::StartEpochAccountConstraints {
                payer: founder.pubkey(),
                currency: historical_currency,
                epoch: foreign_epoch,
                previous_epoch: None,
                last_seeded_epoch: None,
                slot_hashes: solana_sdk_ids::sysvar::slot_hashes::id(),
                system_program: System::id(),
            },
        );
        historical.expire_blockhash();
        let tx = transaction(&historical, &founder, None, foreign_start);
        let failure = historical.send_transaction(tx).unwrap_err();
        assert!(
            format!("{:?}", failure.err).starts_with("InstructionError(1, "),
            "{failure:?}"
        );
        let refusal = format!("Program {} failed: ", current.mining);
        assert!(
            failure
                .meta
                .logs
                .iter()
                .any(|line| line.starts_with(&refusal)),
            "{failure:?}"
        );
        let after = historical.get_account(&historical_currency).unwrap();
        assert_eq!(after.owner, untouched.owner);
        assert_eq!(after.lamports, untouched.lamports);
        assert_eq!(after.data, untouched.data);
        assert!(historical.get_account(&foreign_epoch).is_none());
        println!(
            "{}",
            json!({"legacy_ba87_normalized_creation_matches_historical":{
            "token_program":token_program.to_string(),
            "historical_ids":[BA87_IDS.mining.to_string(),BA87_IDS.gate.to_string()],
            "normalized_ids":[current.mining.to_string(),current.gate.to_string()],
            "identity_derived_differences":["currency.supply","currency.bump","supply.currency","supply.bump","mint.authority"],
            "historical_state_refused_by_current_programs":format!("{:?}",failure.err)}})
        );
    }
}
#[test]
fn native_airdrop_and_genuine_mining_preserve_separate_combined_counters() {
    for token_program in [
        anchor_spl::token::Token::id(),
        anchor_spl::token_2022::Token2022::id(),
    ] {
        native_token_lifecycle_with_airdrop(token_program, false, true);
    }
}
fn native_token_lifecycle_with_airdrop(
    token_program: Address,
    legacy: bool,
    airdrop_enabled: bool,
) {
    let mut svm = LiteSVM::new();
    let founder = Keypair::new();
    let second = Keypair::new();
    for payer in [&founder, &second] {
        svm.airdrop(&payer.pubkey(), 5_000_000_000).unwrap();
    }
    // The legacy case starts from ba87's code at the current program IDs (the
    // identity-normalized fixture); the historical ELFs declare other IDs and
    // run only there. Loading the v2 ELFs below replaces the programs at the
    // same IDs.
    let legacy_elfs = legacy.then(legacy_ba87_current_id::load);
    svm.add_program(
        coremine_token_gate::ID,
        match &legacy_elfs {
            Some((gate, _)) => gate.as_slice(),
            None => include_bytes!("../../../target/deploy/coremine_token_gate.so").as_slice(),
        },
    )
    .unwrap();
    svm.add_program(
        solana::id(),
        match &legacy_elfs {
            Some((_, mine)) => mine.as_slice(),
            None => include_bytes!("../../../target/deploy/solana.so").as_slice(),
        },
    )
    .unwrap();
    time(&mut svm, 100, 10);
    let mut params = parameters([3; 32]);
    params.epoch_budget = 5;
    params.era_length = 2;
    params.airdrop_ceiling = if airdrop_enabled { 3 } else { 0 };
    params.earliest_start = 100;
    let currency = currency_address(&founder, &params);
    let legacy_mint = legacy.then(Keypair::new);
    let mint = legacy_mint
        .as_ref()
        .map(Signer::pubkey)
        .unwrap_or_else(|| mint_address(currency, &params.genesis));
    let genesis = params.genesis;
    if let Some(legacy_mint) = legacy_mint.as_ref() {
        let (creation, legacy_currency, legacy_supply) =
            legacy_creation(current_ids(), &founder, mint, params, token_program);
        assert_eq!(legacy_currency, currency);
        assert_eq!(legacy_supply, supply_address(currency));
        let old_creation = transaction(&svm, &founder, Some(legacy_mint), creation);
        let packet_bytes = wincode::serialize(&old_creation).unwrap().len();
        let measured = svm.send_transaction(old_creation).unwrap();
        assert_ne!(mint, mint_address(currency, &genesis));
        let snapshots: Vec<_> = [currency, supply_address(currency), mint]
            .into_iter()
            .map(|address| (address, svm.get_account(&address).unwrap()))
            .collect();
        // Same program IDs as the legacy creation: a local program-cache
        // replacement, not a move between program addresses.
        svm.add_program(
            coremine_token_gate::ID,
            include_bytes!("../../../target/deploy/coremine_token_gate.so"),
        )
        .unwrap();
        svm.add_program(
            solana::id(),
            include_bytes!("../../../target/deploy/solana.so"),
        )
        .unwrap();
        for (address, before) in snapshots {
            let after = svm.get_account(&address).unwrap();
            assert_eq!(after.data, before.data);
            assert_eq!(after.owner, before.owner);
            assert_eq!(after.lamports, before.lamports);
        }
        println!(
            "{}",
            json!({"legacy_v1_created_then_v2_loaded":{
            "token_program":token_program.to_string(), "currency":currency.to_string(),
            "stored_mint":mint.to_string(), "state_bytes_unchanged":true,
            "legacy_fixture":"legacy-ba87-current-id", "legacy_source_commit":LEGACY_BA87_COMMIT,
            "mining_id":solana::id().to_string(), "gate_id":coremine_token_gate::ID.to_string(),
            "same_program_ids_before_and_after_load":true,
            "initialization_compute_units":measured.compute_units_consumed,
            "initialization_fee_lamports":measured.fee, "packet_bytes":packet_bytes}})
        );
    } else if airdrop_enabled {
        let parameters = parameters([3; 32]);
        let parameters = solana::CurrencyParameters {
            epoch_budget: 5,
            era_length: 2,
            airdrop_ceiling: 3,
            earliest_start: 100,
            ..parameters
        };
        let root = coremine_token_gate::leaf_v3(
            &parameters.genesis,
            &currency,
            &mint,
            &founder.pubkey(),
            3,
            parameters.decimals,
        );
        let create = ix(
            solana::instruction::CreateCurrencyV3 {
                parameters,
                airdrop_root: root,
            },
            solana::accounts::CreateCurrencyV3AccountConstraints {
                payer: founder.pubkey(),
                currency,
                mint,
                supply: supply_address(currency),
                airdrop: solana::instructions::airdrop::airdrop_address(&currency),
                token_gate_program: coremine_token_gate::ID,
                token_program,
                system_program: System::id(),
                mining_program: solana::id(),
            },
        );
        // New v3 creation is not mining progression and needs no epoch prefix.
        let tx = transaction(&svm, &founder, None, create);
        svm.send_transaction(tx).unwrap();
    } else {
        send(
            &mut svm,
            &founder,
            None,
            create_for_token(&founder, &mint, params, token_program),
        );
    }
    let epoch = start(&mut svm, &founder, currency, 1, None, None);
    seed(&mut svm, &founder, currency, epoch);
    let a = proof(&svm, &founder, currency, epoch, founder.pubkey());
    let b = proof(&svm, &second, currency, epoch, second.pubkey());
    let ca = commitment(&mut svm, &founder, currency, epoch, &a);
    let cb = commitment(&mut svm, &second, currency, epoch, &b);
    refuses(
        &mut svm,
        &founder,
        begin(&founder, currency, epoch, &a),
        6008,
    );
    let e: solana::NativeEpoch = state(&svm, epoch);
    time(&mut svm, e.commit_deadline as i64, 12);
    upload(&mut svm, &founder, currency, epoch, &a);
    upload(&mut svm, &second, currency, epoch, &b);
    // Independent progress accounts and distinct fee payers interleave. Each
    // arithmetic transaction reads the epoch; admission alone changes count.
    let mut sequence = 0;
    loop {
        let sa: solana::NativeVerification = state(&svm, a.address);
        if sa.core.verified == 1 {
            break;
        }
        send(
            &mut svm,
            &founder,
            None,
            advance(currency, epoch, &a, sequence),
        );
        send(
            &mut svm,
            &second,
            None,
            advance(currency, epoch, &b, sequence),
        );
        sequence += 1;
        assert_eq!(state::<solana::NativeEpoch>(&svm, epoch).count, 0);
    }
    assert_eq!(sequence, 56);
    assert_eq!(
        state::<solana::NativeVerification>(&svm, b.address)
            .core
            .verified,
        1
    );
    refuses(
        &mut svm,
        &founder,
        advance(currency, epoch, &a, sequence - 1),
        6007,
    );
    send(
        &mut svm,
        &founder,
        None,
        admit(&founder, currency, epoch, &a, ca),
    );
    send(
        &mut svm,
        &second,
        None,
        admit(&second, currency, epoch, &b, cb),
    );
    refuses(
        &mut svm,
        &founder,
        admit(&founder, currency, epoch, &a, ca),
        6011,
    );
    assert_eq!(state::<solana::NativeEpoch>(&svm, epoch).count, 2);
    refuses(
        &mut svm,
        &founder,
        ix(
            solana::instruction::CloseNativeClaim {},
            solana::accounts::CloseNativeClaimAccountConstraints {
                instructions: solana_sdk_ids::sysvar::instructions::id(),
                currency,
                claim: claim_address(epoch, a.recipient),
                refund: founder.pubkey(),
            },
        ),
        6012,
    );
    // The same valid proof can be completed by another fee payer, but the
    // currency claim registry remains keyed only by epoch and recipient.
    let replay = rebound(
        &a,
        &second,
        currency,
        epoch,
        a.recipient,
        a.hint,
        a.data.clone(),
    );
    upload(&mut svm, &second, currency, epoch, &replay);
    for sequence in 0..56 {
        send(
            &mut svm,
            &second,
            None,
            advance(currency, epoch, &replay, sequence),
        );
    }
    refuses(
        &mut svm,
        &second,
        admit(&second, currency, epoch, &replay, ca),
        6011,
    );
    assert_eq!(state::<solana::NativeEpoch>(&svm, epoch).count, 2);
    send(
        &mut svm,
        &second,
        None,
        ix(
            solana::instruction::CloseNativeProof {},
            solana::accounts::CloseNativeProofAccountConstraints {
                instructions: solana_sdk_ids::sysvar::instructions::id(),
                currency,
                verification: replay.address,
                refund: second.pubkey(),
            },
        ),
    );
    assert!(svm.get_account(&replay.address).is_none());
    refuses(
        &mut svm,
        &founder,
        collect_for_token(
            &founder,
            currency,
            epoch,
            mint,
            founder.pubkey(),
            token_program,
        ),
        6012,
    );
    assert!(svm
        .get_account(&destination_for_token(
            mint,
            founder.pubkey(),
            token_program
        ))
        .is_none());
    time(&mut svm, e.proof_deadline as i64, 13);
    let wrong_program = if token_program == anchor_spl::token::Token::id() {
        anchor_spl::token_2022::Token2022::id()
    } else {
        anchor_spl::token::Token::id()
    };
    let wrong_collection = collect_for_token(
        &founder,
        currency,
        epoch,
        mint,
        founder.pubkey(),
        wrong_program,
    );
    svm.expire_blockhash();
    let wrong_transaction = transaction(&svm, &founder, None, wrong_collection);
    let failure = svm.send_transaction(wrong_transaction).unwrap_err();
    // The mint's `mint::token_program` constraint refuses the other program
    // before any associated-token creation is attempted.
    assert!(
        format!("{:?}", failure.err).contains("IllegalOwner"),
        "{failure:?}"
    );
    println!(
        "{}",
        json!({"wrong_token_program_refused":{"mint_program":token_program.to_string(),"supplied_program":wrong_program.to_string(),"error":format!("{:?}",failure.err),"compute_units":failure.meta.compute_units_consumed}})
    );
    assert_eq!(
        state::<solana::NativeClaim>(&svm, claim_address(epoch, a.recipient)).collected,
        0
    );
    assert_eq!(
        state::<solana::NativeCurrency>(&svm, currency).mined_total,
        0
    );
    assert!(svm
        .get_account(&destination_for_token(
            mint,
            founder.pubkey(),
            wrong_program
        ))
        .is_none());
    // Start the next epoch, then make its retained hash unreadable. Valid older
    // collections must continue while that latest epoch's seed cannot be fixed.
    let config: solana::NativeCurrency = state(&svm, currency);
    let latest = epoch_address(currency, config.latest_epoch);
    let last = epoch_address(currency, config.last_seeded_epoch);
    send(
        &mut svm,
        &founder,
        None,
        advance_epoch_instruction(
            &founder,
            currency,
            Some(latest),
            config.latest_epoch + 1,
            Some(last),
        ),
    );
    let config: solana::NativeCurrency = state(&svm, currency);
    let current: solana::NativeEpoch = state(&svm, epoch_address(currency, config.latest_epoch));
    time(&mut svm, e.proof_deadline as i64, current.start_slot + 1);
    let hashes_id = solana_sdk_ids::sysvar::slot_hashes::id();
    let mut malformed = svm.get_account(&hashes_id).unwrap();
    // The pinned SVM refuses byte-invalid sysvars before program execution.
    // A decoded oversized foreign history instead exercises the mining parser's
    // real malformed-history branch (its retained-history limit is 512).
    malformed.data = wincode::serialize(&SlotHashes::new(
        &(0..513)
            .map(|slot| (slot, [19u8; 32].into()))
            .collect::<Vec<_>>(),
    ))
    .unwrap();
    svm.set_account(hashes_id, malformed).unwrap();
    // The token-account rent payer and transaction fee sponsor may differ.
    send(
        &mut svm,
        &second,
        Some(&founder),
        collect_for_token(
            &founder,
            currency,
            epoch,
            mint,
            founder.pubkey(),
            token_program,
        ),
    );
    svm.set_sysvar(&SlotHashes::new(&[(current.start_slot, [0u8; 32].into())]));
    send(
        &mut svm,
        &second,
        None,
        collect_for_token(
            &second,
            currency,
            epoch,
            mint,
            second.pubkey(),
            token_program,
        ),
    );
    let mint_account = svm.get_account(&mint).unwrap();
    assert_eq!(mint_account.owner, token_program);
    let mint_data = mint_account.data;
    let supply = u64::from_le_bytes(mint_data[36..44].try_into().unwrap());
    assert_eq!(supply, 4);
    assert_eq!(
        state::<coremine_token_gate::NativeSupply>(&svm, supply_address(currency)).mined_total,
        4
    );
    assert_eq!(
        state::<solana::NativeCurrency>(&svm, currency).mined_total,
        4
    );
    for recipient in [founder.pubkey(), second.pubkey()] {
        let destination_account = svm
            .get_account(&destination_for_token(mint, recipient, token_program))
            .unwrap();
        assert_eq!(destination_account.owner, token_program);
        let data = destination_account.data;
        assert_eq!(&data[..32], mint.as_ref());
        assert_eq!(&data[32..64], recipient.as_ref());
        assert_eq!(u64::from_le_bytes(data[64..72].try_into().unwrap()), 2);
    }
    refuses(
        &mut svm,
        &founder,
        collect_for_token(
            &founder,
            currency,
            epoch,
            mint,
            founder.pubkey(),
            token_program,
        ),
        6011,
    );
    for (payer, p, commit) in [(&founder, &a, ca), (&second, &b, cb)] {
        let claim = claim_address(epoch, p.recipient);
        for (kind, address) in [
            ("progress", p.address),
            ("claim", claim),
            ("commitment", commit),
        ] {
            let account = svm.get_account(&address).unwrap();
            println!(
                "{}",
                json!({"native_closed_account":{"kind":kind,"address":address.to_string(),"bytes":account.data.len(),"refunded_lamports":account.lamports}})
            );
        }
        let rent = svm.get_account(&p.address).unwrap().lamports
            + svm.get_account(&claim).unwrap().lamports
            + svm.get_account(&commit).unwrap().lamports;
        let before = svm.get_account(&payer.pubkey()).unwrap().lamports;
        send(
            &mut svm,
            payer,
            None,
            ix(
                solana::instruction::CloseNativeClaim {},
                solana::accounts::CloseNativeClaimAccountConstraints {
                    instructions: solana_sdk_ids::sysvar::instructions::id(),
                    currency,
                    claim,
                    refund: payer.pubkey(),
                },
            ),
        );
        // Even with a genuine completed progress account still present, the
        // closed registry cannot be recreated after its proof window expired.
        refuses(
            &mut svm,
            payer,
            admit(payer, currency, epoch, p, commit),
            6008,
        );
        assert!(svm.get_account(&claim).is_none());
        assert_eq!(
            state::<solana::NativeVerification>(&svm, p.address)
                .core
                .verified,
            1
        );
        assert_eq!(
            state::<solana::NativeCurrency>(&svm, currency).mined_total,
            4
        );
        send(
            &mut svm,
            payer,
            None,
            ix(
                solana::instruction::CloseNativeProof {},
                solana::accounts::CloseNativeProofAccountConstraints {
                    instructions: solana_sdk_ids::sysvar::instructions::id(),
                    currency,
                    verification: p.address,
                    refund: payer.pubkey(),
                },
            ),
        );
        send(
            &mut svm,
            payer,
            None,
            ix(
                solana::instruction::CloseNativeCommitment {},
                solana::accounts::CloseNativeCommitmentAccountConstraints {
                    instructions: solana_sdk_ids::sysvar::instructions::id(),
                    currency,
                    commitment: commit,
                    refund: payer.pubkey(),
                },
            ),
        );
        assert!(svm.get_account(&p.address).is_none());
        assert!(svm.get_account(&claim).is_none());
        assert!(svm.get_account(&commit).is_none());
        assert_eq!(
            svm.get_account(&payer.pubkey()).unwrap().lamports,
            before + rent - 20_000
        );
        refuses(&mut svm, payer, begin(payer, currency, epoch, p), 6008);
        assert!(svm.get_account(&p.address).is_none());
        assert!(svm.get_account(&claim).is_none());
    }
    assert_eq!(
        state::<solana::NativeCurrency>(&svm, currency).mined_total,
        4
    );
    // Admission/collection now already carry advancement. Preserve the original
    // snapshot/rent assertions against the actual latest epoch they created.
    let config: solana::NativeCurrency = state(&svm, currency);
    let next = epoch_address(currency, config.latest_epoch);
    assert!(config.latest_epoch >= 2);
    seed(&mut svm, &founder, currency, next);
    let rent = svm.get_account(&epoch).unwrap().lamports;
    let before = svm.get_account(&founder.pubkey()).unwrap().lamports;
    send(
        &mut svm,
        &founder,
        None,
        ix(
            solana::instruction::CloseNativeEpoch {},
            solana::accounts::CloseNativeEpochAccountConstraints {
                instructions: solana_sdk_ids::sysvar::instructions::id(),
                currency,
                epoch,
                refund: founder.pubkey(),
            },
        ),
    );
    assert!(svm.get_account(&epoch).is_none());
    assert_eq!(
        svm.get_account(&founder.pubkey()).unwrap().lamports,
        before + rent - 5000
    );
    assert_eq!(
        state::<coremine_token_gate::NativeSupply>(&svm, supply_address(currency)).mined_total,
        4
    );
    println!(
        "{}",
        json!({"native_lifecycle":{"token_program":token_program.to_string(),"claims":2,"minted_minor":4,"epoch_budget_minor":5,"unminted_dust_minor":1,"verification_transactions_each":sequence,"independent_progress_interleaving":true,"network_throughput_measured":false,"epoch_rent_recovered":rent}})
    );
    if airdrop_enabled {
        let airdrop = solana::instructions::airdrop::airdrop_address(&currency);
        let recipient_address = founder.pubkey();
        let receipt = Address::find_program_address(
            &[
                coremine_token_gate::AIRDROP_CLAIM_SEED_V3,
                airdrop.as_ref(),
                recipient_address.as_ref(),
            ],
            &coremine_token_gate::ID,
        )
        .0;
        let claim = ix(
            solana::instruction::ClaimNativeAirdrop {
                recipient_address,
                amount: 3,
                position: 0,
                path: vec![],
            },
            solana::accounts::ClaimNativeAirdropAccountConstraints {
                payer: second.pubkey(),
                currency,
                supply: supply_address(currency),
                airdrop,
                claim: receipt,
                mint,
                destination: destination_for_token(mint, recipient_address, token_program),
                token_gate_program: coremine_token_gate::ID,
                token_program,
                system_program: System::id(),
            },
        );
        let tx = transaction(&svm, &second, None, claim);
        svm.send_transaction(tx).unwrap();
        assert_eq!(
            state::<solana::NativeCurrency>(&svm, currency).mined_total,
            4
        );
        assert_eq!(
            state::<coremine_token_gate::NativeSupply>(&svm, supply_address(currency)).mined_total,
            4
        );
        assert_eq!(
            state::<coremine_token_gate::NativeAirdropV3>(&svm, airdrop).airdropped_total,
            3
        );
        assert_eq!(
            u64::from_le_bytes(
                svm.get_account(&mint).unwrap().data[36..44]
                    .try_into()
                    .unwrap()
            ),
            7
        );
        let tokens = svm
            .get_account(&destination_for_token(
                mint,
                recipient_address,
                token_program,
            ))
            .unwrap();
        assert_eq!(
            u64::from_le_bytes(tokens.data[64..72].try_into().unwrap()),
            5
        );
    }
}

fn rebound(
    original: &Proof,
    payer: &Keypair,
    currency: Address,
    epoch: Address,
    recipient: Address,
    hint: u16,
    data: Vec<u8>,
) -> Proof {
    let transcript =
        solana::instructions::native::native_transcript(&currency, &epoch, &recipient, hint, &data);
    let address = Address::find_program_address(
        &[
            b"native-proof",
            currency.as_ref(),
            epoch.as_ref(),
            payer.pubkey().as_ref(),
            &transcript,
        ],
        &solana::id(),
    )
    .0;
    Proof {
        data,
        hint,
        commitment: original.commitment,
        transcript,
        address,
        recipient,
    }
}

#[test]
fn native_configured_domain_and_equation_mutations_cannot_register_claims() {
    let mut svm = LiteSVM::new();
    let payer = Keypair::new();
    svm.airdrop(&payer.pubkey(), 5_000_000_000).unwrap();
    svm.add_program(
        coremine_token_gate::ID,
        include_bytes!("../../../target/deploy/coremine_token_gate.so"),
    )
    .unwrap();
    svm.add_program(
        solana::id(),
        include_bytes!("../../../target/deploy/solana.so"),
    )
    .unwrap();
    time(&mut svm, 200, 20);
    let mut params = parameters([4; 32]);
    params.earliest_start = 200;
    let currency = currency_address(&payer, &params);
    let mint = mint_address(currency, &params.genesis);
    send(&mut svm, &payer, None, create(&payer, &mint, params));
    let epoch = start(&mut svm, &payer, currency, 1, None, None);
    seed(&mut svm, &payer, currency, epoch);
    let good = proof(&svm, &payer, currency, epoch, payer.pubkey());
    let commit = commitment(&mut svm, &payer, currency, epoch, &good);
    let e: solana::NativeEpoch = state(&svm, epoch);
    time(&mut svm, e.commit_deadline as i64, 22);
    // Mutations remain structurally valid and hash-bound, so the configured
    // domain checks, rather than the upload hash alone, must reject them.
    for (offset, code) in [
        (0, 6007),
        (256, 6007),
        (1056, 6007),
        (1072, 6007),
        (1104, 6007),
        (1136, 6007),
    ] {
        let mut data = good.data.clone();
        data[offset] ^= 2;
        let bad = rebound(
            &good,
            &payer,
            currency,
            epoch,
            good.recipient,
            good.hint,
            data,
        );
        upload(&mut svm, &payer, currency, epoch, &bad);
        refuses(&mut svm, &payer, advance(currency, epoch, &bad, 0), code);
        assert_eq!(
            state::<solana::NativeVerification>(&svm, bad.address).sequence,
            0
        );
        send(
            &mut svm,
            &payer,
            None,
            ix(
                solana::instruction::CloseNativeProof {},
                solana::accounts::CloseNativeProofAccountConstraints {
                    instructions: solana_sdk_ids::sysvar::instructions::id(),
                    currency,
                    verification: bad.address,
                    refund: payer.pubkey(),
                },
            ),
        );
    }
    let bad = rebound(
        &good,
        &payer,
        currency,
        epoch,
        good.recipient,
        good.hint.wrapping_add(1),
        good.data.clone(),
    );
    upload(&mut svm, &payer, currency, epoch, &bad);
    refuses(&mut svm, &payer, advance(currency, epoch, &bad, 0), 6003);
    // A quotient-equation mutation preserves the genuine passing prime and
    // all64 witness checks, but fails the final RSA equation in the SBF program.
    let mut data = good.data.clone();
    data[768] ^= 2;
    let bad = rebound(
        &good,
        &payer,
        currency,
        epoch,
        good.recipient,
        good.hint,
        data,
    );
    upload(&mut svm, &payer, currency, epoch, &bad);
    for sequence in 0..55 {
        send(
            &mut svm,
            &payer,
            None,
            advance(currency, epoch, &bad, sequence),
        );
    }
    assert_eq!(
        state::<solana::NativeVerification>(&svm, bad.address)
            .core
            .next_round,
        64
    );
    refuses(&mut svm, &payer, advance(currency, epoch, &bad, 55), 6004);
    refuses(
        &mut svm,
        &payer,
        admit(&payer, currency, epoch, &bad, commit),
        6004,
    );
    assert_eq!(state::<solana::NativeEpoch>(&svm, epoch).count, 0);
    assert!(svm
        .get_account(&claim_address(epoch, good.recipient))
        .is_none());
    assert_eq!(
        state::<solana::NativeCurrency>(&svm, currency).mined_total,
        0
    );
}

#[test]
fn native_configuration_refuses_invalid_time_work_decimal_and_integer_domains_atomically() {
    let mut svm = LiteSVM::new();
    let payer = Keypair::new();
    svm.airdrop(&payer.pubkey(), 5_000_000_000).unwrap();
    svm.add_program(
        coremine_token_gate::ID,
        include_bytes!("../../../target/deploy/coremine_token_gate.so"),
    )
    .unwrap();
    svm.add_program(
        solana::id(),
        include_bytes!("../../../target/deploy/solana.so"),
    )
    .unwrap();
    time(&mut svm, 300, 30);
    for case in 0..8 {
        let mut p = parameters([10 + case; 32]);
        let code = match case {
            0 => {
                p.epoch_budget = 0;
                6006
            }
            1 => {
                p.era_length = 0;
                6006
            }
            2 => {
                p.squarings = 0;
                6006
            }
            3 => {
                p.work_window = 0;
                6006
            }
            4 => {
                p.decimals = 20;
                6006
            }
            5 => {
                p.modulus[255] &= 254;
                6006
            }
            6 => {
                p.earliest_start = i64::MAX as u64;
                6015
            }
            _ => {
                p.epoch_budget = u64::MAX;
                6013
            }
        };
        let currency = currency_address(&payer, &p);
        let mint = mint_address(currency, &p.genesis);
        svm.expire_blockhash();
        let tx = transaction(&svm, &payer, None, create(&payer, &mint, p));
        let failure = svm.send_transaction(tx).unwrap_err();
        println!(
            "{}",
            json!({"native_refusal":{"expected_custom_code":code,"error":format!("{:?}",failure.err),"compute_units":failure.meta.compute_units_consumed,"fee_lamports":failure.meta.fee}})
        );
        assert!(
            format!("{:?}", failure.err).contains(&format!("Custom({code})")),
            "case {case}: {failure:?}"
        );
        assert!(svm.get_account(&currency).is_none());
        assert!(svm.get_account(&mint).is_none());
    }
}
#[test]
fn native_proof_upload_retried_chunk_cannot_append_twice() {
    // A chunk whose reply was lost is sent again in a new transaction. The
    // retry must not append the same bytes a second time.
    let (mut svm, payer, currency) = epoch_fixture([57; 32]);
    let epoch = start(&mut svm, &payer, currency, 1, None, None);
    seed(&mut svm, &payer, currency, epoch);
    let p = proof(&svm, &payer, currency, epoch, payer.pubkey());
    commitment(&mut svm, &payer, currency, epoch, &p);
    let e: solana::NativeEpoch = state(&svm, epoch);
    time(&mut svm, e.commit_deadline as i64, 12);
    send(&mut svm, &payer, None, begin(&payer, currency, epoch, &p));
    send(
        &mut svm,
        &payer,
        None,
        write_chunk(&payer, currency, &p, 0, &p.data[..256]),
    );
    refuses(
        &mut svm,
        &payer,
        write_chunk(&payer, currency, &p, 0, &p.data[..256]),
        6000,
    );
    let stored: solana::NativeVerification = state(&svm, p.address);
    assert_eq!(
        stored.core.length, 256,
        "a retried chunk is not appended twice"
    );
    assert_eq!(&stored.core.data[..256], &p.data[..256]);
    // A chunk for a later offset than the bytes written so far is refused too.
    refuses(
        &mut svm,
        &payer,
        write_chunk(&payer, currency, &p, 512, &p.data[512..768]),
        6000,
    );
    // The upload continues at the stored offset and completes exactly once.
    for offset in (256..p.data.len()).step_by(256) {
        let end = (offset + 256).min(p.data.len());
        send(
            &mut svm,
            &payer,
            None,
            write_chunk(&payer, currency, &p, offset as u64, &p.data[offset..end]),
        );
    }
    let stored: solana::NativeVerification = state(&svm, p.address);
    assert_eq!(stored.core.length as usize, p.data.len());
    assert_eq!(&stored.core.data[..], &p.data[..]);
}
#[test]
fn native_epoch_repeated_seed_is_idempotent_even_after_a_later_epoch_starts() {
    let (mut svm, payer, currency) = epoch_fixture([51; 32]);
    let first = start(&mut svm, &payer, currency, 1, None, None);
    seed(&mut svm, &payer, currency, first);
    let original: solana::NativeEpoch = state(&svm, first);
    send(
        &mut svm,
        &payer,
        None,
        fix_seed_instruction(currency, first),
    );
    assert_eq!(
        state::<solana::NativeCurrency>(&svm, currency).seeded_count,
        1
    );
    assert_eq!(
        state::<solana::NativeEpoch>(&svm, first).seed,
        original.seed
    );
    time(&mut svm, original.commit_deadline as i64, 20);
    let second = start(&mut svm, &payer, currency, 2, Some(first), Some(first));
    send(
        &mut svm,
        &payer,
        None,
        fix_seed_instruction(currency, first),
    );
    let current: solana::NativeCurrency = state(&svm, currency);
    assert_eq!(current.latest_epoch, 2);
    assert_eq!(current.seeded_count, 1);
    assert_eq!(current.last_seeded_epoch, 1);
    assert_eq!(
        state::<solana::NativeEpoch>(&svm, first).seed,
        original.seed
    );
    assert_eq!(state::<solana::NativeEpoch>(&svm, second).seed, [0; 32]);
}
#[test]
fn native_epoch_early_void_uses_actual_retained_history_and_preserves_emission_place() {
    let (mut svm, payer, currency) = epoch_fixture([52; 32]);
    let first = start(&mut svm, &payer, currency, 1, None, None);
    let original: solana::NativeEpoch = state(&svm, first);
    time(&mut svm, 101, 600);
    let history = (11..=522)
        .map(|slot| (slot, [19u8; 32].into()))
        .collect::<Vec<_>>();
    svm.set_sysvar(&SlotHashes::new(&history));
    let second = start(&mut svm, &payer, currency, 2, Some(first), None);
    let current: solana::NativeCurrency = state(&svm, currency);
    let next: solana::NativeEpoch = state(&svm, second);
    assert!(next.start_time < original.commit_deadline);
    assert_eq!(current.seeded_count, 0);
    assert_eq!(current.last_seeded_epoch, 0);
    assert_eq!(next.budget, original.budget);
    assert_eq!(next.previous_seed, [0; 32]);
    seed(&mut svm, &payer, currency, second);
    assert_eq!(
        state::<solana::NativeCurrency>(&svm, currency).seeded_count,
        1
    );
    assert_eq!(
        state::<solana::NativeCurrency>(&svm, currency).last_seeded_epoch,
        2
    );
}
#[test]
fn native_epoch_large_slot_gap_without_retention_expiry_cannot_void_early() {
    let (mut svm, payer, currency) = epoch_fixture([53; 32]);
    let first = start(&mut svm, &payer, currency, 1, None, None);
    time(&mut svm, 101, 600);
    for history in [
        vec![(9, [19u8; 32].into())],
        vec![(10, [0u8; 32].into())],
        vec![(10, [19u8; 32].into())],
    ] {
        svm.set_sysvar(&SlotHashes::new(&history));
        refuses(
            &mut svm,
            &payer,
            ix(
                solana::instruction::StartEpoch { number: 2 },
                solana::accounts::StartEpochAccountConstraints {
                    payer: payer.pubkey(),
                    currency,
                    epoch: epoch_address(currency, 2),
                    previous_epoch: Some(first),
                    last_seeded_epoch: None,
                    slot_hashes: solana_sdk_ids::sysvar::slot_hashes::id(),
                    system_program: System::id(),
                },
            ),
            6008,
        );
        assert!(svm.get_account(&epoch_address(currency, 2)).is_none());
        assert_eq!(
            state::<solana::NativeCurrency>(&svm, currency).latest_epoch,
            1
        );
        assert_eq!(
            state::<solana::NativeCurrency>(&svm, currency).seeded_count,
            0
        );
    }
    let original: solana::NativeEpoch = state(&svm, first);
    time(&mut svm, original.commit_deadline as i64, 700);
    let second = start(&mut svm, &payer, currency, 2, Some(first), None);
    assert_eq!(
        state::<solana::NativeEpoch>(&svm, second).start_time,
        original.commit_deadline
    );
    assert_eq!(
        state::<solana::NativeCurrency>(&svm, currency).seeded_count,
        0
    );
}
#[test]
fn native_advance_performs_one_step_and_reuses_seeded_epoch_snapshot() {
    let (mut svm, payer, currency) = epoch_fixture([61; 32]);
    let first = epoch_address(currency, 1);
    let second = epoch_address(currency, 2);
    send(
        &mut svm,
        &payer,
        None,
        advance_epoch_instruction(&payer, currency, None, 1, None),
    );
    assert_eq!(
        state::<solana::NativeCurrency>(&svm, currency).latest_epoch,
        1
    );
    assert_eq!(
        state::<solana::NativeCurrency>(&svm, currency).seeded_count,
        0
    );
    assert_eq!(state::<solana::NativeEpoch>(&svm, first).seed, [0; 32]);
    let currency_before = svm.get_account(&currency).unwrap().data;
    let first_before = svm.get_account(&first).unwrap().data;
    send(
        &mut svm,
        &payer,
        None,
        advance_epoch_instruction(&payer, currency, Some(first), 2, None),
    );
    assert_eq!(svm.get_account(&currency).unwrap().data, currency_before);
    assert_eq!(svm.get_account(&first).unwrap().data, first_before);
    assert!(svm.get_account(&second).is_none());
    time(&mut svm, 101, 11);
    svm.set_sysvar(&SlotHashes::new(&[(10, [19u8; 32].into())]));
    send(
        &mut svm,
        &payer,
        None,
        advance_epoch_instruction(&payer, currency, Some(first), 2, None),
    );
    let fixed: solana::NativeEpoch = state(&svm, first);
    assert_ne!(fixed.seed, [0; 32]);
    assert_eq!(
        state::<solana::NativeCurrency>(&svm, currency).seeded_count,
        1
    );
    assert_eq!(
        state::<solana::NativeCurrency>(&svm, currency).latest_epoch,
        1
    );
    assert!(svm.get_account(&second).is_none());
    send(
        &mut svm,
        &payer,
        None,
        advance_epoch_instruction(&payer, currency, Some(first), 2, Some(first)),
    );
    assert_eq!(
        state::<solana::NativeCurrency>(&svm, currency).seeded_count,
        1
    );
    assert!(svm.get_account(&second).is_none());
    time(&mut svm, fixed.commit_deadline as i64, 12);
    send(
        &mut svm,
        &payer,
        None,
        advance_epoch_instruction(&payer, currency, Some(first), 2, Some(first)),
    );
    let next: solana::NativeEpoch = state(&svm, second);
    assert_eq!(next.seed, [0; 32]);
    assert_eq!(next.previous_seed, fixed.seed);
    assert_eq!(next.previous_digest, fixed.digest);
    assert_eq!(
        state::<solana::NativeCurrency>(&svm, currency).latest_epoch,
        2
    );
    assert_eq!(
        state::<solana::NativeCurrency>(&svm, currency).seeded_count,
        1
    );
}
#[test]
fn native_advance_skips_unusable_hash_and_replaces_only_genuinely_void_epoch() {
    let (mut svm, payer, currency) = epoch_fixture([62; 32]);
    send(
        &mut svm,
        &payer,
        None,
        advance_epoch_instruction(&payer, currency, None, 1, None),
    );
    let first = epoch_address(currency, 1);
    time(&mut svm, 101, 11);
    svm.set_sysvar(&SlotHashes::new(&[(10, [0u8; 32].into())]));
    let before = svm.get_account(&currency).unwrap().data;
    send(
        &mut svm,
        &payer,
        None,
        advance_epoch_instruction(&payer, currency, Some(first), 2, None),
    );
    assert_eq!(svm.get_account(&currency).unwrap().data, before);
    assert!(svm.get_account(&epoch_address(currency, 2)).is_none());
    time(&mut svm, 102, 600);
    let history = (11..=522)
        .map(|slot| (slot, [19u8; 32].into()))
        .collect::<Vec<_>>();
    svm.set_sysvar(&SlotHashes::new(&history));
    send(
        &mut svm,
        &payer,
        None,
        advance_epoch_instruction(&payer, currency, Some(first), 2, None),
    );
    assert_eq!(
        state::<solana::NativeCurrency>(&svm, currency).latest_epoch,
        2
    );
    assert_eq!(
        state::<solana::NativeCurrency>(&svm, currency).seeded_count,
        0
    );
}
#[test]
fn native_automatic_advance_requires_adjacent_exact_currency_prefix_and_keeps_noop_readonly() {
    let (mut svm, payer, currency) = epoch_fixture([65; 32]);
    let epoch = start(&mut svm, &payer, currency, 1, None, None);
    seed(&mut svm, &payer, currency, epoch);
    let record = record_value(&payer, currency, epoch, [81; 32]);
    raw_refuses(&mut svm, &payer, vec![record.clone()], 6017);
    let parameters = parameters([66; 32]);
    let other = currency_address(&payer, &parameters);
    let mint = mint_address(other, &parameters.genesis);
    send(&mut svm, &payer, None, create(&payer, &mint, parameters));
    raw_refuses(
        &mut svm,
        &payer,
        vec![
            advance_epoch_instruction(&payer, other, None, 1, None),
            record.clone(),
        ],
        6007,
    );
    assert_eq!(state::<solana::NativeCurrency>(&svm, other).latest_epoch, 0);
    assert!(svm.get_account(&epoch_address(other, 1)).is_none());
    raw_refuses(
        &mut svm,
        &payer,
        vec![
            check_instruction(currency, Some(epoch)),
            solana_compute_budget_interface::ComputeBudgetInstruction::set_compute_unit_price(1),
            record.clone(),
        ],
        6017,
    );
    let transaction = raw_native_transaction(
        &mut svm,
        &payer,
        vec![check_instruction(currency, Some(epoch)), record],
    );
    if let VersionedMessage::Legacy(message) = &transaction.message {
        let position = message
            .account_keys
            .iter()
            .position(|key| *key == currency)
            .unwrap();
        assert!(
            !message.is_maybe_writable(position, None),
            "no-op prefix must not introduce global currency write lock"
        );
    }
    let packet = wincode::serialize(&transaction).unwrap().len();
    let measured = svm.send_transaction(transaction).unwrap();
    assert_eq!(
        state::<solana::NativeCurrency>(&svm, currency).seeded_count,
        1
    );
    println!(
        "{}",
        json!({"native_readonly_advance":{"currency_write_locked":false,"packet_bytes":packet,"units":measured.compute_units_consumed}})
    );
}
#[test]
fn native_automatic_start_and_seed_rollback_with_refused_single_action() {
    let (mut svm, payer, currency) = epoch_fixture([67; 32]);
    let first = epoch_address(currency, 1);
    let before = svm.get_account(&currency).unwrap().data;
    raw_refuses(
        &mut svm,
        &payer,
        vec![check_instruction(currency, None)],
        6017,
    );
    raw_refuses(
        &mut svm,
        &payer,
        vec![
            advance_epoch_instruction(&payer, currency, None, 1, None),
            record_value(&payer, currency, first, [82; 32]),
        ],
        6008,
    );
    assert_eq!(svm.get_account(&currency).unwrap().data, before);
    assert!(svm.get_account(&first).is_none());
    start(&mut svm, &payer, currency, 1, None, None);
    seed(&mut svm, &payer, currency, first);
    let fixed: solana::NativeEpoch = state(&svm, first);
    time(&mut svm, fixed.commit_deadline as i64, 12);
    let second = start(&mut svm, &payer, currency, 2, Some(first), Some(first));
    time(&mut svm, fixed.commit_deadline as i64 + 1, 13);
    svm.set_sysvar(&SlotHashes::new(&[(12, [19u8; 32].into())]));
    let before = svm.get_account(&currency).unwrap().data;
    let pending = svm.get_account(&second).unwrap().data;
    raw_refuses(
        &mut svm,
        &payer,
        vec![check_instruction(currency, Some(second))],
        6017,
    );
    raw_refuses(
        &mut svm,
        &payer,
        vec![
            advance_epoch_instruction(&payer, currency, Some(second), 3, Some(first)),
            record_value(&payer, currency, first, [83; 32]),
        ],
        6008,
    );
    assert_eq!(svm.get_account(&currency).unwrap().data, before);
    assert_eq!(svm.get_account(&second).unwrap().data, pending);
    let transaction = raw_native_transaction(
        &mut svm,
        &payer,
        vec![
            advance_epoch_instruction(&payer, currency, Some(second), 3, Some(first)),
            record_value(&payer, currency, second, [84; 32]),
        ],
    );
    svm.send_transaction(transaction).unwrap();
    assert_eq!(
        state::<solana::NativeCurrency>(&svm, currency).seeded_count,
        2
    );
    assert_ne!(state::<solana::NativeEpoch>(&svm, second).seed, [0; 32]);
    assert!(svm.get_account(&epoch_address(currency, 3)).is_none());
}

#[test]
fn native_automatic_advance_refuses_cpi_and_forged_instructions_sysvar() {
    use anchor_lang::solana_program::instruction::AccountMeta;
    let (mut svm, payer, currency) = epoch_fixture([69; 32]);
    let epoch = start(&mut svm, &payer, currency, 1, None, None);
    seed(&mut svm, &payer, currency, epoch);
    let record = record_value(&payer, currency, epoch, [85; 32]);
    let mut forged = record.clone();
    forged.accounts.last_mut().unwrap().pubkey = System::id();
    raw_refuses(
        &mut svm,
        &payer,
        vec![check_instruction(currency, Some(epoch)), forged],
        2012, /* pinned Anchor v2 ErrorCode -> ProgramError mapping */
    );
    let proxy = ADVANCE_PROXY;
    svm.add_program(
        proxy,
        include_bytes!("../../../target/deploy/coremine_advance_proxy.so"),
    )
    .unwrap();
    // The fixture uses the same generated handler name/argument wire as RecordCommitment.
    let mut forwarded = record.clone();
    forwarded.program_id = proxy;
    forwarded
        .accounts
        .push(AccountMeta::new_readonly(solana::id(), false));
    raw_refuses(&mut svm, &payer, vec![forwarded.clone()], 6017);
    raw_refuses(
        &mut svm,
        &payer,
        vec![check_instruction(currency, Some(epoch)), forwarded],
        6017,
    );
    assert!(svm.get_account(&record.accounts[3].pubkey).is_none());
    assert_eq!(
        state::<solana::NativeCurrency>(&svm, currency).seeded_count,
        1
    );
}

#[test]
fn native_advance_fixes_latest_seed_when_previous_seeded_epoch_is_distinct() {
    let (mut svm, payer, currency) = epoch_fixture([68; 32]);
    let first = start(&mut svm, &payer, currency, 1, None, None);
    seed(&mut svm, &payer, currency, first);
    let fixed: solana::NativeEpoch = state(&svm, first);
    time(&mut svm, fixed.commit_deadline as i64, 12);
    let second = start(&mut svm, &payer, currency, 2, Some(first), Some(first));
    time(&mut svm, fixed.commit_deadline as i64 + 1, 13);
    svm.set_sysvar(&SlotHashes::new(&[(12, [19u8; 32].into())]));
    send(
        &mut svm,
        &payer,
        None,
        advance_epoch_instruction(&payer, currency, Some(second), 3, Some(first)),
    );
    assert_ne!(state::<solana::NativeEpoch>(&svm, second).seed, [0; 32]);
    assert_eq!(
        state::<solana::NativeCurrency>(&svm, currency).seeded_count,
        2
    );
    assert_eq!(
        state::<solana::NativeCurrency>(&svm, currency).latest_epoch,
        2
    );
    assert!(svm.get_account(&epoch_address(currency, 3)).is_none());
}
#[test]
fn native_recipient_authorized_tip_and_route() {
    for token in [
        anchor_spl::token::Token::id(),
        anchor_spl::token_2022::Token2022::id(),
    ] {
        for mode in 0..7 {
            let mut svm = LiteSVM::new();
            let recipient = Keypair::new();
            let relayer = Keypair::new();
            let payee = Keypair::new();
            for payer in [&recipient, &relayer, &payee] {
                svm.airdrop(&payer.pubkey(), 5_000_000_000).unwrap();
            }
            svm.add_program(
                coremine_token_gate::ID,
                include_bytes!("../../../target/deploy/coremine_token_gate.so"),
            )
            .unwrap();
            svm.add_program(
                solana::id(),
                include_bytes!("../../../target/deploy/solana.so"),
            )
            .unwrap();
            time(&mut svm, 100, 10);
            let mut params = parameters([22; 32]);
            params.epoch_budget = if mode == 6 { 1 } else { 5 };
            params.era_length = 2;
            params.airdrop_ceiling = 0;
            params.earliest_start = 100;
            let currency = currency_address(&recipient, &params);
            let mint = mint_address(currency, &params.genesis);
            send(
                &mut svm,
                &recipient,
                None,
                create_for_token(&recipient, &mint, params, token),
            );
            let epoch = start(&mut svm, &recipient, currency, 1, None, None);
            seed(&mut svm, &recipient, currency, epoch);
            let budget = if mode == 6 { 1 } else { 5 };
            let offered = if mode == 1 {
                5
            } else if mode == 6 {
                1
            } else {
                2
            };
            let route = match mode {
                2 => None,
                3 => Some(recipient.pubkey()),
                4 => Some(System::id()),
                _ => Some(payee.pubkey()),
            };
            let admission_payer = if mode == 0 { &recipient } else { &relayer };
            let authority = (mode != 0 && mode != 5).then_some(recipient.pubkey());
            let paid_to = route.unwrap_or(admission_payer.pubkey());
            let mut p = proof(&svm, &recipient, currency, epoch, recipient.pubkey());
            p.commitment = tip_commitment_for_test(&svm, currency, epoch, &p, offered, route);
            let c = commitment(&mut svm, &recipient, currency, epoch, &p);
            // One extra genuinely verified zero-tip gift makes reward2 < offered5.
            let other = if mode == 1 || mode == 6 {
                let q = proof(&svm, &relayer, currency, epoch, relayer.pubkey());
                let qc = commitment(&mut svm, &relayer, currency, epoch, &q);
                Some((q, qc))
            } else {
                None
            };
            let e: solana::NativeEpoch = state(&svm, epoch);
            time(&mut svm, e.commit_deadline as i64, 12);
            upload(&mut svm, &recipient, currency, epoch, &p);
            let mut sequence = 0;
            while state::<solana::NativeVerification>(&svm, p.address)
                .core
                .verified
                == 0
            {
                send(
                    &mut svm,
                    &recipient,
                    None,
                    advance(currency, epoch, &p, sequence),
                );
                sequence += 1;
            }
            let claim = claim_address(epoch, p.recipient);
            let terms = tip_terms_address(claim);
            refuses(
                &mut svm,
                &recipient,
                admit(&recipient, currency, epoch, &p, c),
                6010,
            );
            for tip in [0, budget + 1, u64::MAX] {
                refuses(
                    &mut svm,
                    &recipient,
                    admit_tip(&recipient, None, currency, epoch, &p, c, tip, route),
                    6018,
                );
            }
            refuses(
                &mut svm,
                &relayer,
                admit_tip(&relayer, None, currency, epoch, &p, c, offered, route),
                6019,
            );
            if budget > 1 {
                refuses(
                    &mut svm,
                    &recipient,
                    admit_tip(&recipient, None, currency, epoch, &p, c, 1, route),
                    6010,
                );
            }
            refuses(
                &mut svm,
                &recipient,
                admit_tip(
                    &recipient,
                    None,
                    currency,
                    epoch,
                    &p,
                    c,
                    offered,
                    Some(mint),
                ),
                6010,
            );
            assert!(svm.get_account(&claim).is_none());
            assert!(svm.get_account(&terms).is_none());
            assert_eq!(state::<solana::NativeEpoch>(&svm, epoch).count, 0);
            if mode == 5 {
                let config: solana::NativeCurrency = state(&svm, currency);
                let digest = solana::tip_authorization_hash(
                    &config,
                    &currency,
                    &epoch,
                    e.number,
                    &p.recipient,
                    offered,
                    route,
                );
                for change in 0..7 {
                    let mut wrong = config;
                    if change == 0 {
                        wrong.genesis[0] ^= 1;
                    }
                    let changed = solana::tip_authorization_hash(
                        &wrong,
                        &if change == 1 { mint } else { currency },
                        &if change == 2 { mint } else { epoch },
                        if change == 3 { e.number + 1 } else { e.number },
                        &if change == 4 {
                            payee.pubkey()
                        } else {
                            p.recipient
                        },
                        if change == 5 { offered + 1 } else { offered },
                        if change == 6 { None } else { route },
                    );
                    let consent = consent_instruction(&recipient, &changed);
                    let tx = detached_tip_transaction(
                        &svm,
                        &relayer,
                        vec![consent],
                        admit_tip(&relayer, None, currency, epoch, &p, c, offered, route),
                    );
                    let failure = svm.send_transaction(tx).unwrap_err();
                    assert!(format!("{:?}", failure.err).contains("Custom(6019)"));
                    assert!(svm.get_account(&claim).is_none());
                    assert!(svm.get_account(&terms).is_none());
                }
                let canonical = consent_instruction(&recipient, &digest);
                for mutation in 0..5 {
                    let mut altered = canonical.clone();
                    let mut consents = vec![];
                    match mutation {
                        0 => {
                            altered.data[48] ^= 1;
                        } // genuine native signature refusal
                        1 => {
                            altered.data[112] ^= 1;
                        } // signature no longer authenticates its message
                        2 => {
                            let signature = altered.data[48..112].to_vec();
                            altered.data[2..4].copy_from_slice(&144u16.to_le_bytes());
                            altered.data.extend(signature);
                        }
                        3 => {
                            for offset in [4, 8, 14] {
                                altered.data[offset..offset + 2]
                                    .copy_from_slice(&1u16.to_le_bytes());
                            }
                            consents.push(canonical.clone());
                        }
                        _ => {
                            altered.data = vec![0, 0];
                        } // native no-op is not verified consent
                    }
                    consents.push(altered);
                    let tx = detached_tip_transaction(
                        &svm,
                        &relayer,
                        consents,
                        admit_tip(&relayer, None, currency, epoch, &p, c, offered, route),
                    );
                    let failure = svm.send_transaction(tx).unwrap_err();
                    if mutation >= 2 {
                        assert!(
                            format!("{:?}", failure.err).contains("Custom(6019)"),
                            "{failure:?}"
                        );
                    }
                    assert!(svm.get_account(&claim).is_none());
                    assert!(svm.get_account(&terms).is_none());
                }
                // A valid signature by another account is not recipient consent.
                let wrong_signer = consent_instruction(&payee, &digest);
                let tx = detached_tip_transaction(
                    &svm,
                    &relayer,
                    vec![wrong_signer],
                    admit_tip(&relayer, None, currency, epoch, &p, c, offered, route),
                );
                assert!(format!("{:?}", svm.send_transaction(tx).unwrap_err().err)
                    .contains("Custom(6019)"));
                // Verification following admission cannot authorize an earlier write.
                let mut following=vec![solana_compute_budget_interface::ComputeBudgetInstruction::set_compute_unit_limit(1_400_000)];
                let action = admit_tip(&relayer, None, currency, epoch, &p, c, offered, route);
                following.push(automatic_prefix(&svm, &relayer, &action).unwrap());
                following.push(action);
                following.push(canonical.clone());
                let tx = VersionedTransaction::try_new(
                    VersionedMessage::Legacy(Message::new_with_blockhash(
                        &following,
                        Some(&relayer.pubkey()),
                        &svm.latest_blockhash(),
                    )),
                    &[&relayer],
                )
                .unwrap();
                assert!(format!("{:?}", svm.send_transaction(tx).unwrap_err().err)
                    .contains("Custom(6019)"));
                let tx = detached_tip_transaction(
                    &svm,
                    &relayer,
                    vec![canonical],
                    admit_tip(&relayer, None, currency, epoch, &p, c, offered, route),
                );
                let packet = wincode::serialize(&tx).unwrap().len();
                assert!(packet <= 1232);
                let measured = svm.send_transaction(tx).unwrap();
                println!(
                    "{}",
                    json!({"native_detached_tip":{"packet_bytes":packet,"compute_units":measured.compute_units_consumed,"fee_lamports":measured.fee}})
                );
            } else {
                send(
                    &mut svm,
                    admission_payer,
                    (mode != 0).then_some(&recipient),
                    admit_tip(
                        admission_payer,
                        authority,
                        currency,
                        epoch,
                        &p,
                        c,
                        offered,
                        route,
                    ),
                );
            }
            let record: solana::NativeTip = state(&svm, terms);
            assert_eq!(record.tip, offered);
            assert_eq!(record.paid_to, paid_to);
            assert_eq!(record.recipient, recipient.pubkey());
            assert_eq!(record.claim, claim);
            assert_eq!(record.currency, currency);
            assert_eq!(record.epoch, epoch);
            assert_eq!(
                state::<solana::NativeClaim>(&svm, claim).admitted,
                solana::TIPPED_CLAIM
            );
            if let Some((q, qc)) = &other {
                upload(&mut svm, &relayer, currency, epoch, q);
                let mut step = 0;
                while state::<solana::NativeVerification>(&svm, q.address)
                    .core
                    .verified
                    == 0
                {
                    send(&mut svm, &relayer, None, advance(currency, epoch, q, step));
                    step += 1;
                }
                send(
                    &mut svm,
                    &relayer,
                    None,
                    admit(&relayer, currency, epoch, q, *qc),
                );
            }
            for owner in [recipient.pubkey(), paid_to, payee.pubkey()] {
                send(
                    &mut svm,
                    &relayer,
                    None,
                    tip_ata(&relayer, owner, mint, token),
                );
            }
            let close = || {
                ix(
                    solana::instruction::CloseNativeTip {},
                    solana::accounts::CloseNativeTipAccountConstraints {
                        tip_terms: terms,
                        refund: admission_payer.pubkey(),
                        currency,
                        instructions: solana_sdk_ids::sysvar::instructions::id(),
                    },
                )
            };
            refuses(&mut svm, &relayer, close(), 6012);
            refuses(
                &mut svm,
                &relayer,
                collect_tip(
                    &relayer,
                    currency,
                    epoch,
                    mint,
                    recipient.pubkey(),
                    paid_to,
                    token,
                ),
                6012,
            );
            let count = state::<solana::NativeEpoch>(&svm, epoch).count;
            let reward = budget / count;
            let paid = offered.min(reward);
            time(&mut svm, e.proof_deadline as i64, 30);
            refuses(
                &mut svm,
                &relayer,
                collect_for_token(&relayer, currency, epoch, mint, recipient.pubkey(), token),
                6007,
            );
            if paid_to != recipient.pubkey() {
                let mut wrong = collect_tip(
                    &relayer,
                    currency,
                    epoch,
                    mint,
                    recipient.pubkey(),
                    paid_to,
                    token,
                );
                let wrong_owner = if paid_to == payee.pubkey() {
                    recipient.pubkey()
                } else {
                    payee.pubkey()
                };
                wrong
                    .accounts
                    .iter_mut()
                    .find(|meta| meta.pubkey == destination_for_token(mint, paid_to, token))
                    .unwrap()
                    .pubkey = destination_for_token(mint, wrong_owner, token);
                // Typed duplicate protection can reject a same-token-account alias
                // before the explicit route guard; either refusal must be atomic.
                let tx = transaction(&svm, &relayer, None, wrong);
                assert!(svm.send_transaction(tx).is_err());
                assert_eq!(state::<solana::NativeClaim>(&svm, claim).collected, 0);
                assert_eq!(
                    state::<solana::NativeCurrency>(&svm, currency).mined_total,
                    0
                );
                assert_eq!(
                    token_amount(&svm, destination_for_token(mint, recipient.pubkey(), token)),
                    0
                );
            }
            if mode == 0 {
                // Finite compute limits deliberately fail the second real mint
                // after the first returned success. A refused transaction must
                // restore both payments and every collection/counter write.
                let mut witnessed = false;
                // Retain the original finite CU trials and extend the bracket
                // after a real Token2022 capture missed its second CPI. Actual
                // first-success/second-invocation witnesses remain mandatory.
                for limit in [
                    32000, 36000, 40000, 44000, 48000, 52000, 56000, 60000, 64000, 68000,
                ] {
                    let mut attempt = svm.clone();
                    attempt.expire_blockhash();
                    let action = collect_tip(
                        &relayer,
                        currency,
                        epoch,
                        mint,
                        recipient.pubkey(),
                        paid_to,
                        token,
                    );
                    let list=[solana_compute_budget_interface::ComputeBudgetInstruction::set_compute_unit_limit(limit),
                        automatic_prefix(&attempt,&relayer,&action).unwrap(),action];
                    let tx = VersionedTransaction::try_new(
                        VersionedMessage::Legacy(Message::new_with_blockhash(
                            &list,
                            Some(&relayer.pubkey()),
                            &attempt.latest_blockhash(),
                        )),
                        &[&relayer],
                    )
                    .unwrap();
                    if let Err(failure) = attempt.send_transaction(tx) {
                        let gate_success = format!("Program {} success", coremine_token_gate::ID);
                        let minted_once =
                            failure.meta.logs.iter().any(|line| line == &gate_success);
                        let invoked_twice = failure
                            .meta
                            .logs
                            .iter()
                            .filter(|line| {
                                line.starts_with(&format!(
                                    "Program {} invoke",
                                    coremine_token_gate::ID
                                ))
                            })
                            .count()
                            >= 2;
                        if minted_once && invoked_twice {
                            assert_eq!(state::<solana::NativeClaim>(&attempt, claim).collected, 0);
                            assert_eq!(state::<solana::NativeTip>(&attempt, terms).settled, 0);
                            assert_eq!(
                                state::<solana::NativeCurrency>(&attempt, currency).mined_total,
                                0
                            );
                            assert_eq!(
                                state::<coremine_token_gate::NativeSupply>(
                                    &attempt,
                                    supply_address(currency)
                                )
                                .mined_total,
                                0
                            );
                            assert_eq!(
                                token_amount(
                                    &attempt,
                                    destination_for_token(mint, recipient.pubkey(), token)
                                ),
                                0
                            );
                            assert_eq!(
                                token_amount(&attempt, destination_for_token(mint, paid_to, token)),
                                0
                            );
                            println!(
                                "{}",
                                json!({"second_tip_mint_rollback":{"limit":limit,"error":format!("{:?}",failure.err),"first_gate_returned_success":true,"second_gate_invoked":true,"logs":failure.meta.logs}})
                            );
                            witnessed = true;
                            break;
                        }
                    }
                }
                assert!(
                    witnessed,
                    "must exercise actual second-payment failure for {token}"
                );
            }
            let collector = if mode == 2 { &payee } else { &relayer };
            send(
                &mut svm,
                collector,
                None,
                collect_tip(
                    collector,
                    currency,
                    epoch,
                    mint,
                    recipient.pubkey(),
                    paid_to,
                    token,
                ),
            );
            if mode == 2 {
                assert_eq!(
                    token_amount(&svm, destination_for_token(mint, payee.pubkey(), token)),
                    0
                );
            }
            assert_eq!(
                token_amount(&svm, destination_for_token(mint, recipient.pubkey(), token)),
                if paid_to == recipient.pubkey() {
                    reward
                } else {
                    reward - paid
                }
            );
            if paid_to != recipient.pubkey() {
                assert_eq!(
                    token_amount(&svm, destination_for_token(mint, paid_to, token)),
                    paid
                );
            }
            assert_eq!(
                state::<coremine_token_gate::NativeSupply>(&svm, supply_address(currency))
                    .mined_total,
                reward
            );
            assert_eq!(
                state::<solana::NativeCurrency>(&svm, currency).mined_total,
                reward
            );
            assert_eq!(state::<solana::NativeEpoch>(&svm, epoch).collected_count, 1);
            assert_eq!(state::<solana::NativeTip>(&svm, terms).settled, 1);
            refuses(
                &mut svm,
                &relayer,
                collect_tip(
                    &relayer,
                    currency,
                    epoch,
                    mint,
                    recipient.pubkey(),
                    paid_to,
                    token,
                ),
                6011,
            );
            let tx = transaction(
                &svm,
                admission_payer,
                (mode != 0 && mode != 5).then_some(&recipient),
                admit_tip(
                    admission_payer,
                    authority,
                    currency,
                    epoch,
                    &p,
                    c,
                    offered,
                    route,
                ),
            );
            assert!(svm.send_transaction(tx).is_err());
            assert_eq!(state::<solana::NativeEpoch>(&svm, epoch).count, count);
            let rent = svm.get_account(&terms).unwrap().lamports;
            let before = svm.get_account(&admission_payer.pubkey()).unwrap().lamports;
            send(&mut svm, &relayer, None, close());
            assert!(svm.get_account(&terms).is_none());
            assert_eq!(
                svm.get_account(&admission_payer.pubkey()).unwrap().lamports,
                before + rent - if mode == 0 { 0 } else { 5000 }
            );
            let close_claim = ix(
                solana::instruction::CloseNativeClaim {},
                solana::accounts::CloseNativeClaimAccountConstraints {
                    claim,
                    refund: admission_payer.pubkey(),
                    currency,
                    instructions: solana_sdk_ids::sysvar::instructions::id(),
                },
            );
            send(&mut svm, &relayer, None, close_claim);
            let tx = transaction(
                &svm,
                admission_payer,
                (mode != 0 && mode != 5).then_some(&recipient),
                admit_tip(
                    admission_payer,
                    authority,
                    currency,
                    epoch,
                    &p,
                    c,
                    offered,
                    route,
                ),
            );
            assert!(svm.send_transaction(tx).is_err());
            assert!(svm.get_account(&terms).is_none());
            assert!(svm.get_account(&claim).is_none());
            assert_eq!(
                state::<solana::NativeCurrency>(&svm, currency).mined_total,
                reward
            );
            println!(
                "{}",
                json!({"tip_route_case":{"mode":mode,"token_program":token.to_string(),"count":count,"reward":reward,"tip":offered,"paid":paid,"recipient":recipient.pubkey().to_string(),"paid_to":paid_to.to_string(),"rent_recovered":rent}})
            );
        }
    }
}

#[test]
fn native_pda_legacy_economic_cpi_remains_refused() {
    for token in [
        anchor_spl::token::Token::id(),
        anchor_spl::token_2022::Token2022::id(),
    ] {
        let mut svm = LiteSVM::new();
        let sponsor = Keypair::new();
        svm.airdrop(&sponsor.pubkey(), 5_000_000_000).unwrap();
        let controller = Address::from_str_const("3VzwJ9ENt2zPAMFn944zmPZE2snSvMQLg6fHA4fAeKwA");
        let recipient = Address::find_program_address(&[b"tip-recipient"], &controller).0;
        svm.airdrop(&recipient, 5_000_000).unwrap();
        svm.add_program(
            controller,
            include_bytes!("../../../target/deploy/coremine_advance_proxy.so"),
        )
        .unwrap();
        svm.add_program(
            coremine_token_gate::ID,
            include_bytes!("../../../target/deploy/coremine_token_gate.so"),
        )
        .unwrap();
        svm.add_program(
            solana::id(),
            include_bytes!("../../../target/deploy/solana.so"),
        )
        .unwrap();
        time(&mut svm, 100, 10);
        let mut params = parameters([55; 32]);
        params.epoch_budget = 5;
        params.era_length = 2;
        params.airdrop_ceiling = 0;
        params.earliest_start = 100;
        let currency = currency_address(&sponsor, &params);
        let mint = mint_address(currency, &params.genesis);
        send(
            &mut svm,
            &sponsor,
            None,
            create_for_token(&sponsor, &mint, params, token),
        );
        let epoch = start(&mut svm, &sponsor, currency, 1, None, None);
        seed(&mut svm, &sponsor, currency, epoch);
        let mut p = proof(&svm, &sponsor, currency, epoch, recipient);
        p.commitment = tip_commitment_for_test(&svm, currency, epoch, &p, 2, None);
        let commitment = commitment(&mut svm, &sponsor, currency, epoch, &p);
        let e: solana::NativeEpoch = state(&svm, epoch);
        time(&mut svm, e.commit_deadline as i64, 12);
        upload(&mut svm, &sponsor, currency, epoch, &p);
        let mut step = 0;
        while state::<solana::NativeVerification>(&svm, p.address)
            .core
            .verified
            == 0
        {
            send(&mut svm, &sponsor, None, advance(currency, epoch, &p, step));
            step += 1;
        }
        let legacy = admit_tip(
            &sponsor,
            Some(recipient),
            currency,
            epoch,
            &p,
            commitment,
            2,
            None,
        );
        let mut forwarded = legacy.clone();
        forwarded.program_id = controller;
        for account in &mut forwarded.accounts {
            if account.pubkey == recipient {
                account.is_signer = false;
            }
        }
        forwarded.accounts.push(
            anchor_lang::solana_program::instruction::AccountMeta::new_readonly(
                solana::id(),
                false,
            ),
        );
        let instructions = vec![
            solana_compute_budget_interface::ComputeBudgetInstruction::set_compute_unit_limit(
                1_400_000,
            ),
            automatic_prefix(&svm, &sponsor, &legacy).unwrap(),
            forwarded,
        ];
        let transaction = VersionedTransaction::try_new(
            VersionedMessage::Legacy(Message::new_with_blockhash(
                &instructions,
                Some(&sponsor.pubkey()),
                &svm.latest_blockhash(),
            )),
            &[&sponsor],
        )
        .unwrap();
        let result = svm.send_transaction(transaction);
        println!(
            "{}",
            json!({"pda_tip_baseline":{"token_program":token.to_string(),"error":result.as_ref().err().map(|e|format!("{:?}",e.err)),
            "logs":result.as_ref().err().map(|e|e.meta.logs.clone()),"full_verifier_steps":step}})
        );
        // Genuine authority does not bypass the preserved economic CPI guard.
        let failure = result.unwrap_err();
        assert!(format!("{:?}", failure.err).contains("Custom(6017)"));
        assert_eq!(state::<solana::NativeEpoch>(&svm, epoch).count, 0);
        assert!(svm.get_account(&claim_address(epoch, recipient)).is_none());
        assert!(svm
            .get_account(&tip_terms_address(claim_address(epoch, recipient)))
            .is_none());
    }
}

#[test]
fn native_pda_tip_handoff_authorizes_exact_recipient_and_preserves_atomic_routes() {
    for token in [
        anchor_spl::token::Token::id(),
        anchor_spl::token_2022::Token2022::id(),
    ] {
        let mut base = LiteSVM::new();
        let sponsor = Keypair::new();
        base.airdrop(&sponsor.pubkey(), 5_000_000_000).unwrap();
        let controller = ADVANCE_PROXY;
        let recipient = Address::find_program_address(&[b"tip-recipient"], &controller).0;
        base.airdrop(&recipient, 5_000_000).unwrap();
        base.add_program(
            controller,
            include_bytes!("../../../target/deploy/coremine_advance_proxy.so"),
        )
        .unwrap();
        base.add_program(
            coremine_token_gate::ID,
            include_bytes!("../../../target/deploy/coremine_token_gate.so"),
        )
        .unwrap();
        base.add_program(
            solana::id(),
            include_bytes!("../../../target/deploy/solana.so"),
        )
        .unwrap();
        time(&mut base, 100, 10);
        let mut params = parameters([56; 32]);
        params.epoch_budget = 5;
        params.era_length = 2;
        params.airdrop_ceiling = 0;
        params.earliest_start = 100;
        let currency = currency_address(&sponsor, &params);
        let mint = mint_address(currency, &params.genesis);
        send(
            &mut base,
            &sponsor,
            None,
            create_for_token(&sponsor, &mint, params, token),
        );
        let epoch = start(&mut base, &sponsor, currency, 1, None, None);
        seed(&mut base, &sponsor, currency, epoch);
        let mut p = proof(&base, &sponsor, currency, epoch, recipient);
        let mut commitments = Vec::new();
        for route in [
            None,
            Some(sponsor.pubkey()),
            Some(System::id()),
            Some(recipient),
        ] {
            p.commitment = tip_commitment_for_test(&base, currency, epoch, &p, 2, route);
            commitments.push((route, commitment(&mut base, &sponsor, currency, epoch, &p)));
        }
        let e: solana::NativeEpoch = state(&base, epoch);
        time(&mut base, e.commit_deadline as i64, 12);
        upload(&mut base, &sponsor, currency, epoch, &p);
        let mut steps = 0;
        while state::<solana::NativeVerification>(&base, p.address)
            .core
            .verified
            == 0
        {
            send(
                &mut base,
                &sponsor,
                None,
                advance(currency, epoch, &p, steps),
            );
            steps += 1;
        }
        let claim = claim_address(epoch, recipient);
        let consent = pda_tip_consent_address(claim);
        let terms = tip_terms_address(claim);
        // The seed mutation is also transactional: a refused authorization
        // rolls it back, while an explicitly separate standalone step commits.
        {
            let mut seeded = base.clone();
            time(&mut seeded, 111, 13);
            seeded.set_sysvar(&SlotHashes::new(&[(12, [29u8; 32].into())]));
            let before_currency = seeded.get_account(&currency).unwrap();
            let latest = epoch_address(currency, 2);
            let before_latest = seeded.get_account(&latest).unwrap();
            let mut instructions = pda_tip_bundle(
                &seeded,
                &sponsor,
                currency,
                epoch,
                &p,
                commitments[0].1,
                2,
                None,
                true,
                true,
            );
            instructions[3].data = solana::instruction::AdmitNativePdaTip {
                tip: 1,
                payee: None,
            }
            .data();
            let failure = seeded
                .send_transaction(pda_tip_transaction(&seeded, &sponsor, instructions))
                .unwrap_err();
            assert!(format!("{:?}", failure.err).contains("Custom(6021)"));
            assert_eq!(
                seeded.get_account(&currency).unwrap().data,
                before_currency.data
            );
            assert_eq!(
                seeded.get_account(&latest).unwrap().data,
                before_latest.data
            );
            assert!(seeded.get_account(&consent).is_none());
            seeded.expire_blockhash();
            let prefix = pda_tip_bundle(
                &seeded,
                &sponsor,
                currency,
                epoch,
                &p,
                commitments[0].1,
                2,
                None,
                true,
                false,
            )[0]
            .clone();
            let metadata = seeded
                .send_transaction(pda_tip_transaction(&seeded, &sponsor, vec![prefix]))
                .unwrap();
            assert_ne!(state::<solana::NativeEpoch>(&seeded, latest).seed, [0; 32]);
            assert_eq!(
                state::<solana::NativeCurrency>(&seeded, currency).seeded_count,
                2
            );
            println!(
                "{}",
                json!({"pda_seed_atomicity":{"token_program":token.to_string(),
                "refused_compute_units":failure.meta.compute_units_consumed,"standalone_compute_units":metadata.compute_units_consumed,
                "refused_seed_rolled_back":true,"standalone_seed_committed":true}})
            );
        }
        // Move only the owned test Clock: the next standalone step genuinely
        // creates epoch3, still within epoch1's original proof deadline124.
        time(&mut base, 120, 22);
        // Standalone Advance is independently valid and commits when alone.
        {
            let mut svm = base.clone();
            let instructions = pda_tip_bundle(
                &svm,
                &sponsor,
                currency,
                epoch,
                &p,
                commitments[0].1,
                2,
                None,
                true,
                false,
            );
            let before = svm.get_account(&sponsor.pubkey()).unwrap().lamports;
            let metadata = svm
                .send_transaction(pda_tip_transaction(
                    &svm,
                    &sponsor,
                    vec![instructions[0].clone()],
                ))
                .unwrap();
            let rent = svm
                .get_account(&epoch_address(currency, 3))
                .unwrap()
                .lamports;
            assert_eq!(
                state::<solana::NativeCurrency>(&svm, currency).latest_epoch,
                3
            );
            assert_eq!(
                before - svm.get_account(&sponsor.pubkey()).unwrap().lamports,
                metadata.fee + rent
            );
            assert!(svm.get_account(&consent).is_none());
            println!(
                "{}",
                json!({"pda_standalone_advance":{"token_program":token.to_string(),
                "compute_units":metadata.compute_units_consumed,"fee_lamports":metadata.fee,"epoch_rent":rent}})
            );
        }
        for case in [
            "omitted-admission-caught",
            "different-terms-caught",
            "different-payer",
            "different-claim",
            "different-proof",
            "different-recipient",
            "missing-signature",
            "reordered-prefix",
            "missing-prefix",
            "above-cap",
        ] {
            let mut svm = base.clone();
            let before_currency = svm.get_account(&currency).unwrap();
            let before_epoch = svm.get_account(&epoch).unwrap();
            let before_payer = svm.get_account(&sponsor.pubkey()).unwrap().lamports;
            let mut instructions = pda_tip_bundle(
                &svm,
                &sponsor,
                currency,
                epoch,
                &p,
                commitments[0].1,
                2,
                None,
                true,
                case.ends_with("caught"),
            );
            match case {
                "omitted-admission-caught" => instructions.truncate(2),
                "different-terms-caught" => {
                    instructions[3].data = solana::instruction::AdmitNativePdaTip {
                        tip: 1,
                        payee: None,
                    }
                    .data()
                }
                "different-payer" => instructions[3].accounts[0].pubkey = recipient,
                "different-claim" => instructions[3].accounts[5].pubkey = terms,
                "different-proof" => instructions[3].accounts[3].pubkey = commitments[0].1,
                "different-recipient" => instructions[1].accounts[8].pubkey = System::id(),
                "missing-signature" => {
                    let i = instructions[1].data.len() - 2;
                    instructions[1].data[i] = 0;
                }
                "reordered-prefix" => instructions.swap(1, 2),
                "missing-prefix" => {
                    instructions.remove(0);
                }
                "above-cap" => {
                    instructions = pda_tip_bundle(
                        &svm,
                        &sponsor,
                        currency,
                        epoch,
                        &p,
                        commitments[0].1,
                        6,
                        None,
                        true,
                        false,
                    );
                }
                _ => unreachable!(),
            }
            // A wrong payer cannot be an outer signer without its private key.
            // Keep it readonly here so the exact following-admission binding,
            // rather than message signature validation, rejects the attempt.
            if case == "different-payer" {
                instructions[3].accounts[0].is_signer = false;
            }
            let tx = pda_tip_transaction(&svm, &sponsor, instructions);
            let packet = wincode::serialize(&tx).unwrap().len();
            let failure = svm.send_transaction(tx).unwrap_err();
            if case.ends_with("caught") {
                assert!(format!("{:?}", failure.err).contains("Custom(6021)"));
                assert!(failure
                    .meta
                    .logs
                    .iter()
                    .any(|l| l.contains("pda-controller-before-consent catch=true")));
                assert!(
                    !failure
                        .meta
                        .logs
                        .iter()
                        .any(|l| l.contains("pda-controller-after-consent")),
                    "pinned SVM aborts the CPI syscall before guest can catch its error"
                );
            }
            assert_eq!(
                svm.get_account(&currency).unwrap().data,
                before_currency.data
            );
            assert_eq!(svm.get_account(&epoch).unwrap().data, before_epoch.data);
            assert!(svm.get_account(&epoch_address(currency, 3)).is_none());
            for account in [consent, claim, terms] {
                assert!(svm.get_account(&account).is_none());
            }
            assert_eq!(
                before_payer - svm.get_account(&sponsor.pubkey()).unwrap().lamports,
                failure.meta.fee
            );
            println!(
                "{}",
                json!({"pda_tip_refused":{"case":case,"token_program":token.to_string(),
                "error":format!("{:?}",failure.err),"packet_bytes":packet,"compute_units":failure.meta.compute_units_consumed,
                "fee_lamports":failure.meta.fee,"new_consent_rent":0,"economic_state_unchanged":true,
                "caught_success":false}})
            );
        }
        for (route, commitment) in commitments {
            let mut svm = base.clone();
            let instructions = pda_tip_bundle(
                &svm, &sponsor, currency, epoch, &p, commitment, 2, route, true, false,
            );
            let tx = pda_tip_transaction(&svm, &sponsor, instructions);
            let packet = wincode::serialize(&tx).unwrap().len();
            assert!(packet <= 1232);
            let metadata = svm.send_transaction(tx).unwrap();
            let stored: solana::NativeTip = state(&svm, terms);
            assert_eq!(stored.paid_to, route.unwrap_or(recipient));
            assert_eq!(stored.recipient, recipient);
            assert_eq!(stored.rent_recipient, sponsor.pubkey());
            assert_eq!(state::<solana::NativeEpoch>(&svm, epoch).count, 1);
            assert_eq!(
                state::<solana::NativeClaim>(&svm, claim).admitted,
                solana::TIPPED_CLAIM
            );
            assert!(
                svm.get_account(&consent).is_none(),
                "transaction-local authorization rent is recovered"
            );
            println!(
                "{}",
                json!({"pda_tip_admission":{"token_program":token.to_string(),"open_route":route.is_none(),
                "packet_bytes":packet,"compute_units":metadata.compute_units_consumed,"fee_lamports":metadata.fee,
                "consent_bytes":std::mem::size_of::<solana::NativePdaTipConsent>()+8,"full_verifier_steps":steps}})
            );
            // A new transaction cannot recreate consumed consent for a second
            // admission: the original claim/terms identity and count persist.
            let before_count = state::<solana::NativeEpoch>(&svm, epoch).count;
            svm.expire_blockhash();
            let replay = pda_tip_bundle(
                &svm, &sponsor, currency, epoch, &p, commitment, 2, route, true, false,
            );
            let rejected = svm
                .send_transaction(pda_tip_transaction(&svm, &sponsor, replay))
                .unwrap_err();
            assert_eq!(
                state::<solana::NativeEpoch>(&svm, epoch).count,
                before_count
            );
            assert!(svm.get_account(&consent).is_none());
            println!(
                "{}",
                json!({"pda_tip_replay_refused":{"token_program":token.to_string(),
                "error":format!("{:?}",rejected.err),"count":before_count,"compute_units":rejected.meta.compute_units_consumed}})
            );
            let paid_to = route.unwrap_or(recipient);
            for owner in [recipient, paid_to] {
                send(
                    &mut svm,
                    &sponsor,
                    None,
                    tip_ata(&sponsor, owner, mint, token),
                );
            }
            time(&mut svm, e.proof_deadline as i64, 20);
            let recipient_before =
                token_amount(&svm, destination_for_token(mint, recipient, token));
            let logs = send_logs(
                &mut svm,
                &sponsor,
                collect_tip(&sponsor, currency, epoch, mint, recipient, paid_to, token),
            );
            // NativeTipCollected accounting (296bf542): `recipient_paid` is the
            // principal (reward - tip). On a self-tip (paid_to == recipient) the
            // recipient's account is credited recipient_paid + tip_paid = the whole
            // reward; otherwise exactly recipient_paid.
            let credited = token_amount(&svm, destination_for_token(mint, recipient, token))
                - recipient_before;
            let events = tip_collected_events(&logs);
            assert_eq!(events.len(), 1, "{logs:?}");
            let (event_recipient, recipient_paid, tip_paid, event_paid_to) = events[0];
            assert_eq!((event_recipient, event_paid_to), (recipient, paid_to));
            assert_eq!((recipient_paid, tip_paid), (3, 2));
            let self_tip = if event_paid_to == event_recipient {
                tip_paid
            } else {
                0
            };
            assert_eq!(
                recipient_paid + self_tip,
                credited,
                "recipient_paid + self-tip == credited"
            );
            println!(
                "{}",
                json!({"tip_event_accounting":{"self_tip":paid_to == recipient,"recipient_paid":recipient_paid,"tip_paid":tip_paid,"credited":credited}})
            );
            let principal = if paid_to == recipient { 5 } else { 3 };
            assert_eq!(
                token_amount(&svm, destination_for_token(mint, recipient, token)),
                principal
            );
            if paid_to != recipient {
                assert_eq!(
                    token_amount(&svm, destination_for_token(mint, paid_to, token)),
                    2
                );
            }
            assert_eq!(
                state::<coremine_token_gate::NativeSupply>(&svm, supply_address(currency))
                    .mined_total,
                5
            );
            assert_eq!(
                state::<solana::NativeCurrency>(&svm, currency).mined_total,
                5
            );
        }
    }
}

#[test]
fn native_pda_prework_old_hook_cannot_authorize_without_verified_work() {
    let mut svm = LiteSVM::new();
    let sponsor = Keypair::new();
    svm.airdrop(&sponsor.pubkey(), 5_000_000_000).unwrap();
    let controller = ADVANCE_PROXY;
    let recipient = Address::find_program_address(&[b"tip-recipient"], &controller).0;
    svm.airdrop(&recipient, 5_000_000).unwrap();
    svm.add_program(
        controller,
        include_bytes!("../../../target/deploy/coremine_advance_proxy.so"),
    )
    .unwrap();
    svm.add_program(
        coremine_token_gate::ID,
        include_bytes!("../../../target/deploy/coremine_token_gate.so"),
    )
    .unwrap();
    svm.add_program(
        solana::id(),
        include_bytes!("../../../target/deploy/solana.so"),
    )
    .unwrap();
    time(&mut svm, 100, 10);
    let mut params = parameters([96; 32]);
    params.epoch_budget = 5;
    params.earliest_start = 100;
    let currency = currency_address(&sponsor, &params);
    let mint = mint_address(currency, &params.genesis);
    send(&mut svm, &sponsor, None, create(&sponsor, &mint, params));
    let epoch = start(&mut svm, &sponsor, currency, 1, None, None);
    seed(&mut svm, &sponsor, currency, epoch);
    // These are requested addresses only: no verification/commitment state or C
    // computation exists in this freshly seeded epoch.
    let p = Proof {
        data: vec![],
        hint: 0,
        commitment: [0; 32],
        transcript: [0; 32],
        address: Address::new_from_array([93; 32]),
        recipient,
    };
    let commitment = Address::new_from_array([94; 32]);
    let call = pda_tip_authorize(
        &sponsor, currency, epoch, &p, commitment, 2, None, true, false,
    );
    let prefix = advance_epoch_instruction(&sponsor, currency, Some(epoch), 2, Some(epoch));
    let result = svm.send_transaction(pda_tip_transaction(&svm, &sponsor, vec![prefix, call]));
    let failure = result.unwrap_err();
    println!(
        "{}",
        json!({"old_prework_hook":{"error":format!("{:?}",failure.err),"logs":failure.meta.logs,"proof_exists":svm.get_account(&p.address).is_some(),"count":state::<solana::NativeEpoch>(&svm,epoch).count}})
    );
    assert!(svm.get_account(&p.address).is_none());
    assert!(svm
        .get_account(&pda_tip_consent_address(claim_address(epoch, recipient)))
        .is_none());
    // Distinguishing desired pre-work acceptance is RED on the old hook.
    assert!(
        !result_is_prework_approval(&svm, epoch, recipient),
        "old hook stays post-proof only"
    );
}
#[test]
fn native_pda_prework_receipt_authenticates_before_work_and_has_bounded_lifetime() {
    for token in [
        anchor_spl::token::Token::id(),
        anchor_spl::token_2022::Token2022::id(),
    ] {
        let mut svm = LiteSVM::new();
        let payer = Keypair::new();
        svm.airdrop(&payer.pubkey(), 5_000_000_000).unwrap();
        let controller = ADVANCE_PROXY;
        let recipient = Address::find_program_address(&[b"tip-recipient"], &controller).0;
        svm.airdrop(&recipient, 5_000_000).unwrap();
        svm.add_program(
            controller,
            include_bytes!("../../../target/deploy/coremine_advance_proxy.so"),
        )
        .unwrap();
        svm.add_program(
            coremine_token_gate::ID,
            include_bytes!("../../../target/deploy/coremine_token_gate.so"),
        )
        .unwrap();
        svm.add_program(
            solana::id(),
            include_bytes!("../../../target/deploy/solana.so"),
        )
        .unwrap();
        time(&mut svm, 100, 10);
        let mut params = parameters([97; 32]);
        params.epoch_budget = 5;
        params.earliest_start = 100;
        let currency = currency_address(&payer, &params);
        let mint = mint_address(currency, &params.genesis);
        send(
            &mut svm,
            &payer,
            None,
            create_for_token(&payer, &mint, params, token),
        );
        let epoch = start(&mut svm, &payer, currency, 1, None, None);
        let receipt = pda_work_receipt(currency, epoch, recipient);
        let prefix = || {
            ix(
                solana::instruction::CheckEpochAdvance {},
                solana::accounts::CheckEpochAdvanceAccountConstraints {
                    currency,
                    latest_epoch: Some(epoch),
                    slot_hashes: solana_sdk_ids::sysvar::slot_hashes::id(),
                },
            )
        };
        seed(&mut svm, &payer, currency, epoch);
        let seeded = svm.clone();
        let e: solana::NativeEpoch = state(&svm, epoch);
        for (name, tip, sign, clock) in [
            ("unsigned", 2, false, 101),
            ("zero", 0, true, 101),
            ("over-budget", 6, true, 101),
            ("deadline", 2, true, e.commit_deadline as i64),
        ] {
            let mut bank = seeded.clone();
            time(&mut bank, clock, 20);
            let before = bank.get_balance(&payer.pubkey()).unwrap();
            let call = pda_work_call(&payer, currency, epoch, recipient, tip, None, sign);
            // Explicit Check cannot silently advance the tested work-window boundary.
            let control_prefix = if name == "deadline" {
                advance_epoch_instruction(&payer, currency, Some(epoch), 2, Some(epoch))
            } else {
                prefix()
            };
            let transaction = pda_tip_transaction(&bank, &payer, vec![control_prefix, call]);
            let packet = wincode::serialize(&transaction).unwrap().len();
            let refusal = bank.send_transaction(transaction).unwrap_err();
            assert!(bank.get_account(&receipt).is_none());
            assert_eq!(before - bank.get_balance(&payer.pubkey()).unwrap(), 5000);
            assert_eq!(state::<solana::NativeEpoch>(&bank, epoch).count, 0);
            assert_eq!(
                state::<solana::NativeCurrency>(&bank, currency).latest_epoch,
                1
            );
            println!(
                "{}",
                json!({"pda_prework_refused":{"case":name,"token":token.to_string(),"error":format!("{:?}",refusal.err),"packet_bytes":packet,"compute_units":refusal.meta.compute_units_consumed,"fee":5000}})
            );
        }
        let call = pda_work_call(&payer, currency, epoch, recipient, 2, None, true);
        let transaction = pda_tip_transaction(&svm, &payer, vec![prefix(), call]);
        let packet = wincode::serialize(&transaction).unwrap().len();
        let before = svm.get_balance(&payer.pubkey()).unwrap();
        let result = svm.send_transaction(transaction).unwrap();
        let data: solana::NativePdaWorkConsent = state(&svm, receipt);
        let account = svm.get_account(&receipt).unwrap();
        assert_eq!(
            before - svm.get_balance(&payer.pubkey()).unwrap(),
            5000 + account.lamports
        );
        assert_eq!(data.currency, currency);
        assert_eq!(data.epoch, epoch);
        assert_eq!(data.recipient, recipient);
        assert_eq!(data.controller, controller);
        assert_eq!(data.rent_recipient, payer.pubkey());
        assert_eq!(data.seed, e.seed);
        assert_eq!(data.proof_deadline, e.proof_deadline);
        assert_eq!(state::<solana::NativeEpoch>(&svm, epoch).count, 0);
        println!(
            "{}",
            json!({"pda_prework_created":{"token":token.to_string(),"packet_bytes":packet,"compute_units":result.compute_units_consumed,"state_bytes":account.data.len(),"rent":account.lamports,"payer_debit":before-svm.get_balance(&payer.pubkey()).unwrap(),"epoch":epoch.to_string(),"recipient":recipient.to_string()}})
        );
        // Rotate the genuine bank blockhash: exercise account reinitialization,
        // rather than a transaction-signature cache AlreadyProcessed refusal.
        svm.expire_blockhash();
        let replay = pda_work_call(&payer, currency, epoch, recipient, 2, None, true);
        let before_replay = svm.get_balance(&payer.pubkey()).unwrap();
        let refused = svm
            .send_transaction(pda_tip_transaction(&svm, &payer, vec![prefix(), replay]))
            .unwrap_err();
        println!(
            "{}",
            json!({"pda_prework_reinitialization":{"token":token.to_string(),"error":format!("{:?}",refused.err),"logs":refused.meta.logs}})
        );
        assert!(!format!("{:?}", refused.err).contains("AlreadyProcessed"));
        assert!(
            refused
                .meta
                .logs
                .iter()
                .any(|line| line.contains("already in use")),
            "{:?}",
            refused.meta.logs
        );
        assert_eq!(svm.get_account(&receipt).unwrap(), account);
        assert_eq!(
            before_replay - svm.get_balance(&payer.pubkey()).unwrap(),
            5000
        );
        let close = ix(
            solana::instruction::CloseNativePdaWork {},
            solana::accounts::CloseNativePdaWorkAccountConstraints {
                currency,
                receipt,
                refund: payer.pubkey(),
                instructions: solana_sdk_ids::sysvar::instructions::id(),
            },
        );
        for boundary in [e.proof_deadline - 1, e.proof_deadline] {
            let mut bank = svm.clone();
            time(&mut bank, boundary as i64, 40);
            let advance = advance_epoch_instruction(&payer, currency, Some(epoch), 2, Some(epoch));
            assert!(bank
                .send_transaction(pda_tip_transaction(
                    &bank,
                    &payer,
                    vec![advance, close.clone()]
                ))
                .is_err());
            assert_eq!(bank.get_account(&receipt).unwrap(), account);
        }
        time(&mut svm, (e.proof_deadline + 1) as i64, 41);
        let advance = advance_epoch_instruction(&payer, currency, Some(epoch), 2, Some(epoch));
        let before = svm.get_balance(&payer.pubkey()).unwrap();
        let result = svm
            .send_transaction(pda_tip_transaction(&svm, &payer, vec![advance, close]))
            .unwrap();
        assert!(svm.get_account(&receipt).is_none());
        let next_rent = svm
            .get_account(&epoch_address(currency, 2))
            .unwrap()
            .lamports;
        assert_eq!(
            svm.get_balance(&payer.pubkey()).unwrap() as i128 - before as i128,
            account.lamports as i128 - next_rent as i128 - 5000
        );
        let latest = epoch_address(currency, 2);
        let prefix = ix(
            solana::instruction::CheckEpochAdvance {},
            solana::accounts::CheckEpochAdvanceAccountConstraints {
                currency,
                latest_epoch: Some(latest),
                slot_hashes: solana_sdk_ids::sysvar::slot_hashes::id(),
            },
        );
        let call = pda_work_call(&payer, currency, epoch, recipient, 2, None, true);
        let result_late = svm
            .send_transaction(pda_tip_transaction(&svm, &payer, vec![prefix, call]))
            .unwrap_err();
        assert!(svm.get_account(&receipt).is_none());
        println!(
            "{}",
            json!({"pda_prework_closed":{"token":token.to_string(),"refunded_rent":account.lamports,"new_epoch_rent":next_rent,"compute_units":result.compute_units_consumed,"late_recreate":format!("{:?}",result_late.err)}})
        );
    }
}

#[test]
fn native_pda_prework_authority_domain_and_refund_refusals() {
    for token in [
        anchor_spl::token::Token::id(),
        anchor_spl::token_2022::Token2022::id(),
    ] {
        let mut svm = LiteSVM::new();
        let payer = Keypair::new();
        let wallet = Keypair::new();
        svm.airdrop(&payer.pubkey(), 5_000_000_000).unwrap();
        svm.airdrop(&wallet.pubkey(), 1_000_000).unwrap();
        let controller = ADVANCE_PROXY;
        let recipient = Address::find_program_address(&[b"tip-recipient"], &controller).0;
        svm.airdrop(&recipient, 5_000_000).unwrap();
        svm.add_program(
            controller,
            include_bytes!("../../../target/deploy/coremine_advance_proxy.so"),
        )
        .unwrap();
        svm.add_program(
            coremine_token_gate::ID,
            include_bytes!("../../../target/deploy/coremine_token_gate.so"),
        )
        .unwrap();
        svm.add_program(
            solana::id(),
            include_bytes!("../../../target/deploy/solana.so"),
        )
        .unwrap();
        time(&mut svm, 100, 10);
        let mut params = parameters([98; 32]);
        params.epoch_budget = 5;
        params.earliest_start = 100;
        let currency = currency_address(&payer, &params);
        let mint = mint_address(currency, &params.genesis);
        send(
            &mut svm,
            &payer,
            None,
            create_for_token(&payer, &mint, params, token),
        );
        let epoch = start(&mut svm, &payer, currency, 1, None, None);
        let unseeded = svm.clone();
        seed(&mut svm, &payer, currency, epoch);
        let mut foreign = parameters([99; 32]);
        foreign.epoch_budget = 5;
        foreign.earliest_start = 100;
        let other_currency = currency_address(&payer, &foreign);
        let other_mint = mint_address(other_currency, &foreign.genesis);
        send(
            &mut svm,
            &payer,
            None,
            create_for_token(&payer, &other_mint, foreign, token),
        );
        let other_epoch = start(&mut svm, &payer, other_currency, 1, None, None);
        let receipt = pda_work_receipt(currency, epoch, recipient);
        let prefix = || {
            ix(
                solana::instruction::CheckEpochAdvance {},
                solana::accounts::CheckEpochAdvanceAccountConstraints {
                    currency,
                    latest_epoch: Some(epoch),
                    slot_hashes: solana_sdk_ids::sysvar::slot_hashes::id(),
                },
            )
        };
        for case in [
            "unseeded",
            "currency",
            "epoch",
            "recipient-receipt",
            "on-curve",
        ] {
            let mut bank = if case == "unseeded" {
                unseeded.clone()
            } else {
                svm.clone()
            };
            let mut call = pda_work_call(&payer, currency, epoch, recipient, 2, None, true);
            match case {
                "currency" => {
                    call.accounts[1].pubkey = other_currency;
                    call.accounts[4].pubkey = pda_work_receipt(other_currency, epoch, recipient);
                }
                "epoch" => {
                    call.accounts[2].pubkey = other_epoch;
                    call.accounts[4].pubkey = pda_work_receipt(currency, other_epoch, recipient);
                }
                "recipient-receipt" => {
                    call.accounts[4].pubkey = pda_work_receipt(currency, epoch, wallet.pubkey())
                }
                "on-curve" => {
                    call.accounts[3].pubkey = wallet.pubkey();
                    call.accounts[3].is_signer = true;
                    call.accounts[4].pubkey = pda_work_receipt(currency, epoch, wallet.pubkey());
                    call.data = anchor_lang::solana_program::hash::hash(
                        b"global:forward_native_wallet_work",
                    )
                    .to_bytes()[..8]
                        .to_vec();
                    call.data.extend(
                        solana::instruction::AuthorizeNativePdaWork {
                            tip: 2,
                            payee: None,
                        }
                        .data()[8..]
                            .iter(),
                    );
                }
                _ => {}
            }
            let control = if case == "unseeded" {
                advance_epoch_instruction(&payer, currency, Some(epoch), 2, None)
            } else {
                prefix()
            };
            let instructions = [
                solana_compute_budget_interface::ComputeBudgetInstruction::set_compute_unit_limit(
                    1_400_000,
                ),
                control,
                call.clone(),
            ];
            let signers: Vec<&dyn Signer> = if case == "on-curve" {
                vec![&payer, &wallet]
            } else {
                vec![&payer]
            };
            let tx = VersionedTransaction::try_new(
                VersionedMessage::Legacy(Message::new_with_blockhash(
                    &instructions,
                    Some(&payer.pubkey()),
                    &bank.latest_blockhash(),
                )),
                &signers,
            )
            .unwrap();
            let before = bank.get_balance(&payer.pubkey()).unwrap();
            let result = bank.send_transaction(tx).unwrap_err();
            let error = format!("{:?}", result.err);
            if case == "unseeded" {
                assert!(error.contains("Custom(6008)"), "{error}");
            }
            if case == "on-curve" {
                assert!(error.contains("Custom(6019)"), "{error}");
            }
            assert!(bank.get_account(&receipt).is_none());
            assert!(bank.get_account(&call.accounts[4].pubkey).is_none());
            assert_eq!(state::<solana::NativeEpoch>(&bank, epoch).count, 0);
            assert_eq!(
                before - bank.get_balance(&payer.pubkey()).unwrap(),
                if case == "on-curve" { 10000 } else { 5000 }
            );
            println!(
                "{}",
                json!({"pda_prework_authority_refused":{"case":case,"token":token.to_string(),"error":error,"fee":result.meta.fee,"CU":result.meta.compute_units_consumed}})
            );
        }
        let call = pda_work_call(&payer, currency, epoch, recipient, 2, None, true);
        svm.send_transaction(pda_tip_transaction(&svm, &payer, vec![prefix(), call]))
            .unwrap();
        let original = svm.get_account(&receipt).unwrap();
        let e: solana::NativeEpoch = state(&svm, epoch);
        time(&mut svm, (e.proof_deadline + 1) as i64, 50);
        let close = ix(
            solana::instruction::CloseNativePdaWork {},
            solana::accounts::CloseNativePdaWorkAccountConstraints {
                currency,
                receipt,
                refund: wallet.pubkey(),
                instructions: solana_sdk_ids::sysvar::instructions::id(),
            },
        );
        let before = svm.get_balance(&payer.pubkey()).unwrap();
        let wallet_before = svm.get_balance(&wallet.pubkey());
        let advance = advance_epoch_instruction(&payer, currency, Some(epoch), 2, Some(epoch));
        let refusal = svm
            .send_transaction(pda_tip_transaction(&svm, &payer, vec![advance, close]))
            .unwrap_err();
        assert_eq!(svm.get_account(&receipt).unwrap(), original);
        assert_eq!(svm.get_balance(&wallet.pubkey()), wallet_before);
        assert_eq!(before - svm.get_balance(&payer.pubkey()).unwrap(), 5000);
        assert_eq!(
            state::<solana::NativeCurrency>(&svm, currency).latest_epoch,
            1
        );
        println!(
            "{}",
            json!({"pda_prework_authority_refused":{"case":"redirected-refund","token":token.to_string(),"error":format!("{:?}",refusal.err),"fee":refusal.meta.fee}})
        );
    }
}

#[test]
fn native_pda_helper_requires_real_controller_cpi_not_funding_or_an_unsigned_call() {
    strict_helper();
    let mut mine =
        Mine::currency([141; 32], anchor_spl::token::Token::id(), |_| {}).with_advance_proxy();
    let recipient = Address::find_program_address(&[b"tip-recipient"], &ADVANCE_PROXY).0;
    mine.svm.airdrop(&recipient, 5_000_000).unwrap();
    let epoch = mine.seeded_epoch();
    let p = proof(&mine.svm, &mine.payer, mine.currency, epoch, recipient);
    mine.open_proof_window(epoch);
    refuses(
        &mut mine.svm,
        &mine.payer,
        begin(&mine.payer, mine.currency, epoch, &p),
        6022,
    );
    let expires = u64::try_from(mine.svm.get_sysvar::<Clock>().unix_timestamp)
        .expect("fixture time must be nonnegative")
        .checked_add(3600)
        .expect("fixture helper expiry overflow");
    let unsigned = register_pda_helper_instruction(
        mine.currency,
        recipient,
        mine.payer.pubkey(),
        expires,
        3,
        false,
    );
    let failure = mine
        .svm
        .send_transaction(transaction(&mine.svm, &mine.payer, None, unsigned))
        .unwrap_err();
    assert!(format!("{:?}", failure.err).contains("MissingRequiredSignature"));
    let record = helper_address(mine.currency, recipient, mine.payer.pubkey());
    assert!(mine.svm.get_account(&record).is_none());
    let register = register_pda_helper_instruction(
        mine.currency,
        recipient,
        mine.payer.pubkey(),
        expires,
        3,
        true,
    );
    send(&mut mine.svm, &mine.payer, None, register);
    let authorized: solana::NativeHelper = state(&mine.svm, record);
    assert_eq!(authorized.currency, mine.currency);
    assert_eq!(authorized.recipient, recipient);
    assert_eq!(authorized.helper, mine.payer.pubkey());
    assert_eq!(authorized.max_claims, 3);
    send(
        &mut mine.svm,
        &mine.payer,
        None,
        begin_with(&mine.payer, mine.currency, epoch, &p, Some(record)),
    );
    assert_eq!(state::<solana::NativeHelper>(&mine.svm, record).used, 1);
}
