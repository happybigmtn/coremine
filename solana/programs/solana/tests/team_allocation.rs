//! The r3 split: half of a currency's total supply is a team allocation, issued once through the
//! Gate's creation-time airdrop (a single Merkle leaf, so the root is the leaf), and half is mined
//! on the unchanged public schedule. Total supply = mined_lifetime + airdrop_ceiling, and r3 sets
//! airdrop_ceiling == mined_lifetime.
mod common;
use common::*;

/// Epoch budget 5, era length 2: the mined lifetime is (5 + 2 + 1) * 2 = 16 base units.
const MINED_LIFETIME: u64 = 16;
const CREATED_AT: i64 = 1_000;

struct Split {
    svm: LiteSVM, founder: Keypair, miner: Keypair, team: Address,
    currency: Address, mint: Address, token_program: Address,
}

fn team_claim(s: &Split, payer: &Keypair, recipient: Address, amount: u64) -> Instruction {
    let airdrop = solana::instructions::airdrop::airdrop_address(&s.currency);
    ix(solana::instruction::ClaimNativeAirdrop { recipient_address: recipient, amount, position: 0, path: vec![] },
        solana::accounts::ClaimNativeAirdropAccountConstraints {
            payer: payer.pubkey(), currency: s.currency, supply: supply_address(s.currency), airdrop,
            claim: Address::find_program_address(&[coremine_token_gate::AIRDROP_CLAIM_SEED_V3, airdrop.as_ref(),
                recipient.as_ref()], &coremine_token_gate::ID).0,
            mint: s.mint, destination: destination_for_token(s.mint, recipient, s.token_program),
            token_gate_program: coremine_token_gate::ID, token_program: s.token_program,
            system_program: System::id() })
}

fn mint_supply(svm: &LiteSVM, mint: Address) -> u64 {
    u64::from_le_bytes(svm.get_account(&mint).unwrap().data[36..44].try_into().unwrap())
}

/// A currency created at CREATED_AT with an earliest start already past (0), whose single
/// airdrop leaf pays the whole ceiling (== the mined lifetime) to the team wallet.
fn split(token_program: Address) -> Split {
    let mut svm = LiteSVM::new();
    let founder = Keypair::new();
    let miner = Keypair::new();
    let team = Keypair::new().pubkey();
    for payer in [&founder, &miner] { svm.airdrop(&payer.pubkey(), 5_000_000_000).unwrap(); }
    svm.add_program(coremine_token_gate::ID, include_bytes!("../../../target/deploy/coremine_token_gate.so")).unwrap();
    svm.add_program(solana::id(), include_bytes!("../../../target/deploy/solana.so")).unwrap();
    time(&mut svm, CREATED_AT, 10);
    let parameters = solana::CurrencyParameters { epoch_budget: 5, era_length: 2, earliest_start: 0,
        airdrop_ceiling: MINED_LIFETIME, ..parameters([5; 32]) };
    let currency = currency_address(&founder, &parameters);
    let mint = mint_address(currency, &parameters.genesis);
    let root = coremine_token_gate::leaf_v3(&parameters.genesis, &currency, &mint, &team, MINED_LIFETIME,
        parameters.decimals);
    let create = ix(solana::instruction::CreateCurrencyV3 { parameters, airdrop_root: root },
        solana::accounts::CreateCurrencyV3AccountConstraints { payer: founder.pubkey(), currency, mint,
            supply: supply_address(currency), airdrop: solana::instructions::airdrop::airdrop_address(&currency),
            token_gate_program: coremine_token_gate::ID, token_program, system_program: System::id(),
            mining_program: solana::id() });
    let tx = transaction(&svm, &founder, None, create);
    svm.send_transaction(tx).unwrap();
    Split { svm, founder, miner, team, currency, mint, token_program }
}

#[test]
fn creation_splits_the_total_supply_half_team_allocation_half_mined() {
    for token_program in [anchor_spl::token::Token::id(), anchor_spl::token_2022::Token2022::id()] {
        let s = split(token_program);
        let currency: solana::NativeCurrency = state(&s.svm, s.currency);
        let supply: coremine_token_gate::NativeSupply = state(&s.svm, supply_address(s.currency));
        assert_eq!((currency.mined_lifetime, currency.airdrop_ceiling), (MINED_LIFETIME, MINED_LIFETIME));
        assert_eq!((supply.mined_lifetime, supply.airdrop_ceiling), (MINED_LIFETIME, MINED_LIFETIME));
        // G-1: an earliest start already past is anchored at creation, in the Mine and the Gate alike.
        assert_eq!((currency.earliest_start, supply.earliest_start), (CREATED_AT as u64, CREATED_AT as u64));
        assert_eq!(mint_supply(&s.svm, s.mint), 0);
    }
}

#[test]
fn the_team_claims_exactly_the_ceiling_once_right_after_creation_and_mining_adds_only_its_schedule() {
    for token_program in [anchor_spl::token::Token::id(), anchor_spl::token_2022::Token2022::id()] {
        let mut s = split(token_program);
        let team_ata = destination_for_token(s.mint, s.team, s.token_program);
        // Anyone may pay for the claim; the coins go only to the team wallet's ATA.
        let founder = s.founder.insecure_clone();
        let ata = tip_ata(&founder, s.team, s.mint, s.token_program);
        send(&mut s.svm, &founder, None, ata);
        // A wrong amount is not the leaf; nothing is minted.
        let short = team_claim(&s, &founder, s.team, MINED_LIFETIME - 1);
        refuses(&mut s.svm, &founder, short, 6008);
        // The whole allocation, at once, in the second the currency exists.
        let whole = team_claim(&s, &founder, s.team, MINED_LIFETIME);
        send(&mut s.svm, &founder, None, whole.clone());
        assert_eq!(token_amount(&s.svm, team_ata), MINED_LIFETIME);
        assert_eq!(mint_supply(&s.svm, s.mint), MINED_LIFETIME);
        let airdrop: coremine_token_gate::NativeAirdropV3 =
            state(&s.svm, solana::instructions::airdrop::airdrop_address(&s.currency));
        assert_eq!(airdrop.airdropped_total, MINED_LIFETIME);
        // Exactly once: the permanent receipt refuses a second claim.
        s.svm.expire_blockhash();
        refuses(&mut s.svm, &founder, whole, 6007);
        assert_eq!(mint_supply(&s.svm, s.mint), MINED_LIFETIME);

        // Public mining is untouched by the allocation: one genuine epoch pays its whole budget (5).
        let miner = s.miner.insecure_clone();
        let epoch = start(&mut s.svm, &miner, s.currency, 1, None, None);
        seed(&mut s.svm, &miner, s.currency, epoch);
        let p = proof(&s.svm, &miner, s.currency, epoch, miner.pubkey());
        let commitment_address = commitment(&mut s.svm, &miner, s.currency, epoch, &p);
        let e: solana::NativeEpoch = state(&s.svm, epoch);
        time(&mut s.svm, e.commit_deadline as i64, 12);
        upload(&mut s.svm, &miner, s.currency, epoch, &p);
        let mut sequence = 0;
        while state::<solana::NativeVerification>(&s.svm, p.address).core.verified != 1 {
            send(&mut s.svm, &miner, None, advance(s.currency, epoch, &p, sequence));
            sequence += 1;
        }
        send(&mut s.svm, &miner, None, admit(&miner, s.currency, epoch, &p, commitment_address));
        time(&mut s.svm, e.proof_deadline as i64, 13);
        send(&mut s.svm, &miner, None,
            collect_for_token(&miner, s.currency, epoch, s.mint, miner.pubkey(), s.token_program));
        assert_eq!(token_amount(&s.svm, destination_for_token(s.mint, miner.pubkey(), s.token_program)), 5);
        let currency: solana::NativeCurrency = state(&s.svm, s.currency);
        let supply: coremine_token_gate::NativeSupply = state(&s.svm, supply_address(s.currency));
        // The counters stay separate: mining counts only mined coins, against the mined lifetime.
        assert_eq!((currency.mined_total, supply.mined_total), (5, 5));
        assert!(currency.mined_total <= currency.mined_lifetime);
        assert_eq!(mint_supply(&s.svm, s.mint), MINED_LIFETIME + 5);
        assert!(mint_supply(&s.svm, s.mint) <= currency.mined_lifetime + currency.airdrop_ceiling);
    }
}
