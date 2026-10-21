//! A faulty mine owns/signs its own currency PDA but cannot bypass the separate
//! real token gate. No result from this bank counts as genuine proof acceptance.
use anchor_lang::{
    bytemuck, prelude::Address, programs::System, Id, InstructionData, ToAccountMetas,
};
use anchor_v2_testing::{
    litesvm::LiteSVM, Keypair, Message, Signer, VersionedMessage, VersionedTransaction,
};
use coremine_faulty_mine as faulty;
use coremine_token_gate as gate;
use serde_json::json;

const GENESIS: [u8; 32] = [7; 32];
fn mint_address(currency: Address) -> Address {
    Address::find_program_address(
        &[gate::MINT_SEED_V2, currency.as_ref(), &GENESIS],
        &gate::id(),
    )
    .0
}

fn build_transaction(
    svm: &mut LiteSVM,
    payer: &Keypair,
    extra: Option<&Keypair>,
    instruction: anchor_lang::solana_program::instruction::Instruction,
) -> VersionedTransaction {
    svm.expire_blockhash();
    let message = Message::new_with_blockhash(
        &[instruction],
        Some(&payer.pubkey()),
        &svm.latest_blockhash(),
    );
    let mut signers = vec![payer];
    if let Some(extra) = extra {
        signers.push(extra);
    }
    VersionedTransaction::try_new(VersionedMessage::Legacy(message), &signers).unwrap()
}
fn instruction<T: InstructionData, A: ToAccountMetas>(
    program: Address,
    data: T,
    accounts: A,
) -> anchor_lang::solana_program::instruction::Instruction {
    anchor_lang::solana_program::instruction::Instruction::new_with_bytes(
        program,
        &data.data(),
        accounts.to_account_metas(None),
    )
}
fn state(svm: &LiteSVM, supply: Address) -> gate::NativeSupply {
    *bytemuck::from_bytes(&svm.get_account(&supply).unwrap().data[8..])
}
fn time(svm: &mut LiteSVM, timestamp: i64) {
    let mut clock: solana_clock::Clock = svm.get_sysvar();
    clock.unix_timestamp = timestamp;
    svm.set_sysvar(&clock);
}
fn destination(payer: Address, mint: Address, token_program: Address) -> Address {
    Address::find_program_address(
        &[payer.as_ref(), token_program.as_ref(), mint.as_ref()],
        &anchor_spl::associated_token::AssociatedToken::id(),
    )
    .0
}
fn mint(
    payer: &Keypair,
    currency: Address,
    supply: Address,
    mint: Address,
    token_program: Address,
    amount: u64,
) -> anchor_lang::solana_program::instruction::Instruction {
    instruction(
        faulty::id(),
        faulty::instruction::MintWithoutWork { amount },
        faulty::accounts::MintWithoutWorkAccountConstraints {
            payer: payer.pubkey(),
            currency,
            supply,
            mint,
            destination: destination(payer.pubkey(), mint, token_program),
            token_program,
            associated_token_program: anchor_spl::associated_token::AssociatedToken::id(),
            system_program: System::id(),
            gate_program: gate::id(),
        },
    )
}
fn refuse(
    svm: &mut LiteSVM,
    payer: &Keypair,
    instruction: anchor_lang::solana_program::instruction::Instruction,
    code: u32,
) {
    let transaction = build_transaction(svm, payer, None, instruction);
    let failure = svm.send_transaction(transaction).unwrap_err();
    assert!(
        format!("{:?}", failure.err).contains(&format!("Custom({code})")),
        "{failure:?}"
    );
    println!(
        "{}",
        json!({"independent_token_refusal":{"expected_code":code,"error":format!("{:?}",failure.err),"units":failure.meta.compute_units_consumed}})
    );
}
fn attempt_setup(
    token_program: Address,
    schedule: gate::SupplySchedule,
) -> (
    LiteSVM,
    Keypair,
    Address,
    Address,
    Address,
    anchor_v2_testing::litesvm::types::TransactionResult,
) {
    let mut svm = LiteSVM::new();
    let payer = Keypair::new();
    svm.airdrop(&payer.pubkey(), 5_000_000_000).unwrap();
    svm.add_program(
        faulty::id(),
        include_bytes!("../../../target/deploy/coremine_faulty_mine.so"),
    )
    .unwrap();
    svm.add_program(
        gate::id(),
        include_bytes!("../../../target/deploy/coremine_token_gate.so"),
    )
    .unwrap();
    time(&mut svm, 80);
    let identity = [71u8; 32];
    let currency = Address::find_program_address(
        &[b"native-currency", payer.pubkey().as_ref(), &identity],
        &faulty::id(),
    )
    .0;
    let supply =
        Address::find_program_address(&[b"native-supply", currency.as_ref()], &gate::id()).0;
    let mint = mint_address(currency);
    let initialize = instruction(
        faulty::id(),
        faulty::instruction::InitializeCurrency {
            identity,
            genesis: GENESIS,
            schedule,
        },
        faulty::accounts::InitializeCurrencyAccountConstraints {
            payer: payer.pubkey(),
            currency,
            supply,
            mint,
            token_program,
            system_program: System::id(),
            gate_program: gate::id(),
        },
    );
    let transaction = build_transaction(&mut svm, &payer, None, initialize);
    let result = svm.send_transaction(transaction);
    if let Ok(measured) = &result {
        println!(
            "{}",
            json!({"independent_token_initialize":{"compute_units":measured.compute_units_consumed,"bytes":svm.get_account(&supply).unwrap().data.len(),"rent_lamports":svm.get_account(&supply).unwrap().lamports,"token_program":token_program.to_string()}})
        );
    }
    (svm, payer, currency, supply, mint, result)
}
fn setup(
    token_program: Address,
    schedule: gate::SupplySchedule,
) -> (LiteSVM, Keypair, Address, Address, Address) {
    let (svm, payer, currency, supply, mint, result) = attempt_setup(token_program, schedule);
    result.unwrap();
    (svm, payer, currency, supply, mint)
}
fn schedule() -> gate::SupplySchedule {
    gate::SupplySchedule {
        epoch_budget: 9,
        work_window: 10,
        era_length: 3,
        earliest_start: 100,
        airdrop_ceiling: 7,
        decimals: 2,
    }
}

#[test]
fn separate_token_gate_refuses_faulty_mine_above_clock_bound_and_burns_never_reopen_allowance() {
    for token_program in [
        anchor_spl::token::Token::id(),
        anchor_spl::token_2022::Token2022::id(),
    ] {
        let (mut svm, payer, currency, supply, token) = setup(token_program, schedule());
        assert_eq!(state(&svm, supply).mined_lifetime, 48);
        let mint_account = svm.get_account(&token).unwrap();
        assert_eq!(mint_account.owner, token_program);
        assert_eq!(&mint_account.data[4..36], supply.as_ref());
        for timestamp in [99, 100, 109] {
            time(&mut svm, timestamp);
            refuse(
                &mut svm,
                &payer,
                mint(&payer, currency, supply, token, token_program, 1),
                6002,
            );
            assert_eq!(state(&svm, supply).mined_total, 0);
            assert!(svm
                .get_account(&destination(payer.pubkey(), token, token_program))
                .is_none());
        }
        // Even a signed real mine PDA cannot bypass the gate's mint authority.
        let mut direct = mint(&payer, currency, supply, token, token_program, 1);
        direct.data = faulty::instruction::MintDirectlyWithoutGate { amount: 1 }.data();
        let raw = build_transaction(&mut svm, &payer, None, direct);
        let failure = svm.send_transaction(raw).unwrap_err();
        assert!(
            format!("{:?}", failure.err).contains("Custom(4)"),
            "{failure:?}"
        );
        assert_eq!(state(&svm, supply).mined_total, 0);
        time(&mut svm, 110);
        refuse(
            &mut svm,
            &payer,
            mint(&payer, currency, supply, token, token_program, 10),
            6003,
        );
        let transaction = build_transaction(
            &mut svm,
            &payer,
            None,
            mint(&payer, currency, supply, token, token_program, 9),
        );
        svm.send_transaction(transaction).unwrap();
        assert_eq!(state(&svm, supply).mined_total, 9);
        let recipient = destination(payer.pubkey(), token, token_program);
        let burn = if token_program == anchor_spl::token::Token::id() {
            anchor_spl::token::spl_token::instruction::burn_checked(
                &token_program,
                &recipient,
                &token,
                &payer.pubkey(),
                &[],
                3,
                2,
            )
            .unwrap()
        } else {
            anchor_spl::token_2022::spl_token_2022::instruction::burn_checked(
                &token_program,
                &recipient,
                &token,
                &payer.pubkey(),
                &[],
                3,
                2,
            )
            .unwrap()
        };
        let transaction = build_transaction(&mut svm, &payer, None, burn);
        svm.send_transaction(transaction).unwrap();
        assert_eq!(state(&svm, supply).mined_total, 9);
        time(&mut svm, 119);
        refuse(
            &mut svm,
            &payer,
            mint(&payer, currency, supply, token, token_program, 3),
            6003,
        );
        time(&mut svm, 120);
        let transaction = build_transaction(
            &mut svm,
            &payer,
            None,
            mint(&payer, currency, supply, token, token_program, 9),
        );
        svm.send_transaction(transaction).unwrap();
        assert_eq!(state(&svm, supply).mined_total, 18);
        for (timestamp, ceiling) in [
            (129, 18),
            (130, 27),
            (139, 27),
            (140, 31),
            (219, 47),
            (220, 48),
            (2400, 48),
        ] {
            time(&mut svm, timestamp);
            assert_eq!(
                gate::mined_ceiling(&state(&svm, supply), timestamp as u64).unwrap(),
                ceiling
            );
        }
        let transaction = build_transaction(
            &mut svm,
            &payer,
            None,
            mint(&payer, currency, supply, token, token_program, 30),
        );
        svm.send_transaction(transaction).unwrap();
        assert_eq!(state(&svm, supply).mined_total, 48);
        refuse(
            &mut svm,
            &payer,
            mint(&payer, currency, supply, token, token_program, 1),
            6003,
        );
        let mint_account = svm.get_account(&token).unwrap();
        let recipient_account = svm.get_account(&recipient).unwrap();
        let outstanding = u64::from_le_bytes(mint_account.data[36..44].try_into().unwrap());
        let balance = u64::from_le_bytes(recipient_account.data[64..72].try_into().unwrap());
        assert_eq!((outstanding, balance), (45, 45));
        assert_eq!(state(&svm, supply).mined_total - outstanding, 3);
        // A faulty mine cannot replace the immutable snapshot or reset its counter.
        let supply_before = svm.get_account(&supply).unwrap().data;
        let currency_before = svm.get_account(&currency).unwrap().data;
        let mint_before = svm.get_account(&token).unwrap().data;
        let initialize_again = instruction(
            faulty::id(),
            faulty::instruction::InitializeCurrency {
                identity: [71; 32],
                genesis: GENESIS,
                schedule: schedule(),
            },
            faulty::accounts::InitializeCurrencyAccountConstraints {
                payer: payer.pubkey(),
                currency,
                supply,
                mint: token,
                token_program,
                system_program: System::id(),
                gate_program: gate::id(),
            },
        );
        let transaction = build_transaction(&mut svm, &payer, None, initialize_again);
        let failure = svm.send_transaction(transaction).unwrap_err();
        println!(
            "{}",
            json!({"token_gate_reset_refused":format!("{:?}",failure.err)})
        );
        assert_eq!(svm.get_account(&supply).unwrap().data, supply_before);
        assert_eq!(svm.get_account(&currency).unwrap().data, currency_before);
        assert_eq!(svm.get_account(&token).unwrap().data, mint_before);
        println!(
            "{}",
            json!({"independent_token_gate":{"token_program":token_program.to_string(),"ever_mined":48,"burned":3,"outstanding":outstanding,"reserved_airdrop":7,"proof_acceptance_in_this_faulty_bank":false}})
        );
    }
}

#[test]
fn independent_token_schedule_rejects_unsupported_units_and_overflow_without_partial_accounts() {
    let mut cases = Vec::new();
    let mut invalid = schedule();
    invalid.epoch_budget = 0;
    cases.push((invalid, 6000));
    let mut invalid = schedule();
    invalid.work_window = 0;
    cases.push((invalid, 6000));
    let mut invalid = schedule();
    invalid.era_length = 0;
    cases.push((invalid, 6000));
    let mut invalid = schedule();
    invalid.decimals = 20;
    cases.push((invalid, 6000));
    let mut invalid = schedule();
    invalid.epoch_budget = u64::MAX;
    cases.push((invalid, 6003));
    let mut invalid = schedule();
    invalid.airdrop_ceiling = u64::MAX;
    cases.push((invalid, 6003));
    let mut invalid = schedule();
    invalid.earliest_start = i64::MAX as u64;
    cases.push((invalid, 6000));
    for (invalid, code) in cases {
        let (svm, _, currency, supply, mint, result) =
            attempt_setup(anchor_spl::token::Token::id(), invalid);
        let failure = result.unwrap_err();
        assert!(
            format!("{:?}", failure.err).contains(&format!("Custom({code})")),
            "{failure:?}"
        );
        assert!(svm.get_account(&currency).is_none());
        assert!(svm.get_account(&supply).is_none());
        assert!(svm.get_account(&mint).is_none());
    }
}

#[test]
fn independent_token_exact_u64_lifetime_limit_does_not_wrap_or_reopen_after_burn() {
    for token_program in [
        anchor_spl::token::Token::id(),
        anchor_spl::token_2022::Token2022::id(),
    ] {
        let mut edge = schedule();
        edge.epoch_budget = 1u64 << 63;
        edge.era_length = 1;
        edge.airdrop_ceiling = 0;
        edge.decimals = 19;
        let (mut svm, payer, currency, supply, token) = setup(token_program, edge);
        assert_eq!(state(&svm, supply).mined_lifetime, u64::MAX);
        time(&mut svm, 860);
        let transaction = build_transaction(
            &mut svm,
            &payer,
            None,
            mint(&payer, currency, supply, token, token_program, u64::MAX),
        );
        svm.send_transaction(transaction).unwrap();
        assert_eq!(state(&svm, supply).mined_total, u64::MAX);
        refuse(
            &mut svm,
            &payer,
            mint(&payer, currency, supply, token, token_program, 1),
            6003,
        );
        let recipient = destination(payer.pubkey(), token, token_program);
        let burn = anchor_spl::token_2022::spl_token_2022::instruction::burn_checked(
            &token_program,
            &recipient,
            &token,
            &payer.pubkey(),
            &[],
            1,
            19,
        )
        .unwrap();
        let transaction = build_transaction(&mut svm, &payer, None, burn);
        svm.send_transaction(transaction).unwrap();
        refuse(
            &mut svm,
            &payer,
            mint(&payer, currency, supply, token, token_program, 1),
            6003,
        );
        assert_eq!(state(&svm, supply).mined_total, u64::MAX);
        let mint = svm.get_account(&token).unwrap();
        assert_eq!(
            u64::from_le_bytes(mint.data[36..44].try_into().unwrap()),
            u64::MAX - 1
        );
    }
}

#[test]
fn external_mine_owned_keypair_cannot_initialize_gate_without_canonical_mine_pda() {
    let mut svm = LiteSVM::new();
    let payer = Keypair::new();
    let currency = Keypair::new();
    svm.airdrop(&payer.pubkey(), 5_000_000_000).unwrap();
    svm.add_program(
        gate::id(),
        include_bytes!("../../../target/deploy/coremine_token_gate.so"),
    )
    .unwrap();
    time(&mut svm, 80);
    // Mine itself is not installed or invoked. System program ownership alone
    // does not make this externally signable account a Mine-controlled PDA.
    let create = solana_system_interface::instruction::create_account(
        &payer.pubkey(),
        &currency.pubkey(),
        svm.minimum_balance_for_rent_exemption(16),
        16,
        &solana::id(),
    );
    let create = build_transaction(&mut svm, &payer, Some(&currency), create);
    svm.send_transaction(create).unwrap();
    assert_eq!(
        svm.get_account(&currency.pubkey()).unwrap().owner,
        solana::id()
    );
    assert!(currency.pubkey().is_on_curve());
    let supply =
        Address::find_program_address(&[b"native-supply", currency.pubkey().as_ref()], &gate::id())
            .0;
    let mint = mint_address(currency.pubkey());
    let initialize = instruction(
        gate::id(),
        gate::instruction::InitializeSupplyV2 {
            founder: payer.pubkey(),
            identity: [71u8; 32],
            genesis: GENESIS,
            schedule: schedule(),
        },
        gate::accounts::InitializeSupplyV2AccountConstraints {
            payer: payer.pubkey(),
            currency: currency.pubkey(),
            supply,
            mint,
            token_program: anchor_spl::token::Token::id(),
            system_program: System::id(),
        },
    );
    svm.expire_blockhash();
    let message = Message::new_with_blockhash(
        &[initialize],
        Some(&payer.pubkey()),
        &svm.latest_blockhash(),
    );
    let signed = VersionedTransaction::try_new(
        VersionedMessage::Legacy(message),
        &[&payer, &currency],
    )
    .unwrap();
    let result = svm.send_transaction(signed);
    println!(
        "{}",
        json!({"external_mine_owned_signer_probe":{"gate_initialized_without_mine_execution":result.is_ok(),"supply_created":svm.get_account(&supply).is_some(),"mint_created":svm.get_account(&mint).is_some()}})
    );
    let failure = result.expect_err(
        "Externally signable Mine-owned account must not be admitted as canonical Mine currency",
    );
    assert_eq!(
        format!("{:?}", failure.err),
        "InstructionError(0, InvalidSeeds)"
    );
    assert!(svm.get_account(&supply).is_none());
    assert!(svm.get_account(&mint).is_none());
}

// Review finding G-1: a schedule whose earliest start is already past (every shipped profile
// sets 0) used to leave the Gate's clock ceiling at the whole mined lifetime from the first
// second. The Gate anchors the ceiling at creation instead, so a faulty or upgraded mine is
// bounded by the windows that have elapsed since the currency existed.
#[test]
fn gate_clock_ceiling_is_anchored_at_creation_when_the_earliest_start_is_past() {
    for token_program in [
        anchor_spl::token::Token::id(),
        anchor_spl::token_2022::Token2022::id(),
    ] {
        let mut stale = schedule();
        stale.earliest_start = 0;
        // Created at clock 80 (attempt_setup), work window 10, epoch budget 9, era length 3.
        let (mut svm, payer, currency, supply, token) = setup(token_program, stale);
        assert_eq!(state(&svm, supply).earliest_start, 80);
        for timestamp in [80, 89] {
            time(&mut svm, timestamp);
            refuse(&mut svm, &payer, mint(&payer, currency, supply, token, token_program, 1), 6002);
        }
        // One window after creation the ceiling is one epoch budget, not the lifetime (48).
        time(&mut svm, 90);
        refuse(&mut svm, &payer, mint(&payer, currency, supply, token, token_program, 10), 6003);
        let accepted = build_transaction(&mut svm, &payer, None, mint(&payer, currency, supply, token, token_program, 9));
        svm.send_transaction(accepted).unwrap();
        assert_eq!(state(&svm, supply).mined_total, 9);
        // A future earliest start is kept as given.
        let (svm, _, _, supply, _) = setup(token_program, schedule());
        assert_eq!(state(&svm, supply).earliest_start, 100);
    }
}
