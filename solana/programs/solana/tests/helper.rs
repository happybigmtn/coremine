//! Recipient-authorized helper keys: a payer other than the recipient needs the
//! recipient's signed `register_helper` record to begin and to admit a proof.
mod common;
use common::*;

// Custom error codes: the first variant is 6000 (see `MiningError`).
const NOT_AUTHORIZED: u32 = 6022;
const EXPIRED: u32 = 6023;
const QUOTA_EXHAUSTED: u32 = 6024;
const TERMS_INVALID: u32 = 6025;

struct World {
    mine: Mine,
    epoch: Address,
    helper: Keypair,
    wallet: Keypair,
}

fn world(founder: u8) -> World {
    strict_helper();
    let mut mine = Mine::currency_founded_by(
        Keypair::new_from_array([founder; 32]),
        [130; 32],
        anchor_spl::token::Token::id(),
        |parameters| {
            parameters.epoch_budget = 5;
            parameters.era_length = 2;
        },
    );
    let epoch = mine.seeded_epoch();
    let helper = Keypair::new_from_array([founder + 1; 32]);
    let wallet = Keypair::new_from_array([founder + 2; 32]);
    mine.svm.airdrop(&helper.pubkey(), 2_000_000_000).unwrap();
    mine.svm.airdrop(&wallet.pubkey(), 2_000_000_000).unwrap();
    World { mine, epoch, helper, wallet }
}

fn now(svm: &LiteSVM) -> u64 {
    let clock: Clock = svm.get_sysvar();
    clock.unix_timestamp as u64
}

/// Registers `helper` for the wallet, valid for `seconds` from the bank's clock.
fn register(w: &mut World, seconds: u64, max_claims: u64) -> Address {
    let expires = now(&w.mine.svm) + seconds;
    let instruction = register_helper_instruction(
        &w.wallet,
        w.mine.currency,
        w.helper.pubkey(),
        expires,
        max_claims,
    );
    send(&mut w.mine.svm, &w.wallet, None, instruction);
    helper_address(w.mine.currency, w.wallet.pubkey(), w.helper.pubkey())
}

/// A committed proof for the wallet, made by the helper key, with the proof
/// window open.
fn helper_proof(w: &mut World) -> (Proof, Address) {
    let p = proof(&w.mine.svm, &w.helper, w.mine.currency, w.epoch, w.wallet.pubkey());
    let commitment = commitment(&mut w.mine.svm, &w.helper, w.mine.currency, w.epoch, &p);
    w.mine.open_proof_window(w.epoch);
    (p, commitment)
}

#[test]
fn a_registered_helper_mines_for_the_wallet_end_to_end() {
    let mut w = world(40);
    let record = register(&mut w, 3600, 2);
    let (p, committed) = helper_proof(&mut w);
    let (currency, epoch) = (w.mine.currency, w.epoch);
    upload_with(&mut w.mine.svm, &w.helper, currency, epoch, &p, Some(record));
    let used: solana::NativeHelper = w.mine.state(record);
    assert_eq!((used.used, used.max_claims), (1, 2));
    w.mine.verify(epoch, &p);
    // Admission without the record is refused; with it the claim is the wallet's.
    refuses(
        &mut w.mine.svm,
        &w.helper,
        admit(&w.helper, currency, epoch, &p, committed),
        NOT_AUTHORIZED,
    );
    send(
        &mut w.mine.svm,
        &w.helper,
        None,
        admit_with(&w.helper, currency, epoch, &p, committed, Some(record)),
    );
    let claim: solana::NativeClaim = w.mine.state(claim_address(epoch, w.wallet.pubkey()));
    assert_eq!(claim.recipient, w.wallet.pubkey());
    // Admission does not spend quota.
    assert_eq!(w.mine.state::<solana::NativeHelper>(record).used, 1);
}

#[test]
fn a_wrong_recipient_is_rejected() {
    let mut w = world(50);
    let record = register(&mut w, 3600, 2);
    let stranger = Keypair::new_from_array([99; 32]);
    let p = proof(&w.mine.svm, &w.helper, w.mine.currency, w.epoch, stranger.pubkey());
    commitment(&mut w.mine.svm, &w.helper, w.mine.currency, w.epoch, &p);
    w.mine.open_proof_window(w.epoch);
    let (currency, epoch) = (w.mine.currency, w.epoch);
    // No record at all for this recipient.
    refuses(
        &mut w.mine.svm,
        &w.helper,
        begin(&w.helper, currency, epoch, &p),
        NOT_AUTHORIZED,
    );
    // The wallet's record does not authorize the helper for another recipient.
    refuses(
        &mut w.mine.svm,
        &w.helper,
        begin_with(&w.helper, currency, epoch, &p, Some(record)),
        NOT_AUTHORIZED,
    );
    // A key the wallet never named cannot use the wallet's record either.
    let other = Keypair::new_from_array([98; 32]);
    w.mine.svm.airdrop(&other.pubkey(), 1_000_000_000).unwrap();
    let mine_for_wallet = proof(&w.mine.svm, &other, currency, epoch, w.wallet.pubkey());
    refuses(
        &mut w.mine.svm,
        &other,
        begin_with(&other, currency, epoch, &mine_for_wallet, Some(record)),
        NOT_AUTHORIZED,
    );
}

#[test]
fn an_expired_helper_is_rejected() {
    let mut w = world(60);
    // Open the proof window, register for a few seconds, then let them pass.
    let e: solana::NativeEpoch = w.mine.state(w.epoch);
    let (p, committed) = {
        let p = proof(&w.mine.svm, &w.helper, w.mine.currency, w.epoch, w.wallet.pubkey());
        let c = commitment(&mut w.mine.svm, &w.helper, w.mine.currency, w.epoch, &p);
        (p, c)
    };
    w.mine.open_proof_window(w.epoch);
    let record = register(&mut w, 4, 2);
    let (currency, epoch) = (w.mine.currency, w.epoch);
    // Valid for the beginning, then past expiry (still inside the proof window).
    upload_with(&mut w.mine.svm, &w.helper, currency, epoch, &p, Some(record));
    w.mine.verify(epoch, &p);
    let clock: Clock = w.mine.svm.get_sysvar();
    time(&mut w.mine.svm, clock.unix_timestamp + 6, clock.slot + 10);
    assert!(now(&w.mine.svm) < e.proof_deadline);
    refuses(
        &mut w.mine.svm,
        &w.helper,
        admit_with(&w.helper, currency, epoch, &p, committed, Some(record)),
        EXPIRED,
    );
    // An expired record also refuses a new begin.
    let second = Proof {
        transcript: [9; 32],
        address: Address::find_program_address(
            &[
                b"native-proof",
                currency.as_ref(),
                epoch.as_ref(),
                w.helper.pubkey().as_ref(),
                &[9; 32],
            ],
            &solana::id(),
        )
        .0,
        ..p
    };
    refuses(
        &mut w.mine.svm,
        &w.helper,
        begin_with(&w.helper, currency, epoch, &second, Some(record)),
        EXPIRED,
    );
}

#[test]
fn a_claim_beyond_max_claims_is_rejected() {
    let mut w = world(70);
    let record = register(&mut w, 3600, 1);
    let (p, _) = helper_proof(&mut w);
    let (currency, epoch) = (w.mine.currency, w.epoch);
    send(
        &mut w.mine.svm,
        &w.helper,
        None,
        begin_with(&w.helper, currency, epoch, &p, Some(record)),
    );
    assert_eq!(w.mine.state::<solana::NativeHelper>(record).used, 1);
    // A second proof account (any transcript) needs a second claim of quota.
    let second = Proof {
        transcript: [9; 32],
        address: Address::find_program_address(
            &[
                b"native-proof",
                currency.as_ref(),
                epoch.as_ref(),
                w.helper.pubkey().as_ref(),
                &[9; 32],
            ],
            &solana::id(),
        )
        .0,
        ..p
    };
    refuses(
        &mut w.mine.svm,
        &w.helper,
        begin_with(&w.helper, currency, epoch, &second, Some(record)),
        QUOTA_EXHAUSTED,
    );
    // Registering again, which only the wallet can do, resets the quota.
    let again = register(&mut w, 3600, 2);
    assert_eq!(again, record);
    assert_eq!(w.mine.state::<solana::NativeHelper>(record).used, 0);
    send(
        &mut w.mine.svm,
        &w.helper,
        None,
        begin_with(&w.helper, currency, epoch, &second, Some(record)),
    );
}

#[test]
fn payer_equal_to_recipient_needs_no_helper() {
    let mut w = world(80);
    let wallet = Keypair::new_from_array([82; 32]);
    let (currency, epoch) = (w.mine.currency, w.epoch);
    // The founder pays and is the recipient: no record, no helper account.
    let me = w.mine.payer.pubkey();
    let (p, committed) = w.mine.committed_proof(epoch, me);
    w.mine.open_proof_window(epoch);
    w.mine.upload(epoch, &p);
    w.mine.verify(epoch, &p);
    send(
        &mut w.mine.svm,
        &w.mine.payer,
        None,
        admit(&w.mine.payer, currency, epoch, &p, committed),
    );
    let claim: solana::NativeClaim = w.mine.state(claim_address(epoch, me));
    assert_eq!(claim.recipient, me);
    let _ = wallet;
}

#[test]
fn register_terms_are_bounded_and_only_the_recipient_revokes() {
    let mut w = world(90);
    let (currency, helper) = (w.mine.currency, w.helper.pubkey());
    let t = now(&w.mine.svm);
    // Expired already, zero quota, and a term beyond the 30-day cap are refused.
    for (expires, max_claims) in [(t, 1), (t + 60, 0), (t + 31 * 24 * 3600, 1)] {
        refuses(
            &mut w.mine.svm,
            &w.wallet,
            register_helper_instruction(&w.wallet, currency, helper, expires, max_claims),
            TERMS_INVALID,
        );
    }
    let record = register(&mut w, 3600, 3);
    // Only the recipient revokes: the helper's attempt is refused.
    w.mine.svm.expire_blockhash();
    let tx = transaction(&w.mine.svm, &w.helper, None, revoke_helper_instruction(helper, record));
    assert!(w.mine.svm.send_transaction(tx).is_err());
    let before = w.mine.svm.get_balance(&w.wallet.pubkey()).unwrap();
    send(
        &mut w.mine.svm,
        &w.wallet,
        None,
        revoke_helper_instruction(w.wallet.pubkey(), record),
    );
    assert!(w.mine.svm.get_account(&record).map_or(true, |a| a.lamports == 0));
    assert!(w.mine.svm.get_balance(&w.wallet.pubkey()).unwrap() > before);
}

const WRONG_DOMAIN: u32 = 6007;
const TIP_NOT_AUTHORIZED: u32 = 6019;

#[test]
fn revoking_a_helper_stops_the_admission_of_an_already_begun_proof() {
    let mut w = world(100);
    let record = register(&mut w, 3600, 2);
    let (p, committed) = helper_proof(&mut w);
    let (currency, epoch) = (w.mine.currency, w.epoch);
    upload_with(&mut w.mine.svm, &w.helper, currency, epoch, &p, Some(record));
    w.mine.verify(epoch, &p);
    // The wallet changes its mind between begin and admit.
    send(
        &mut w.mine.svm,
        &w.wallet,
        None,
        revoke_helper_instruction(w.wallet.pubkey(), record),
    );
    // Without the record the payer is no longer authorized...
    refuses(
        &mut w.mine.svm,
        &w.helper,
        admit_with(&w.helper, currency, epoch, &p, committed, None),
        NOT_AUTHORIZED,
    );
    // ...and the closed record cannot be presented in its place.
    w.mine.svm.expire_blockhash();
    let tx = transaction(
        &w.mine.svm,
        &w.helper,
        None,
        admit_with(&w.helper, currency, epoch, &p, committed, Some(record)),
    );
    assert!(w.mine.svm.send_transaction(tx).is_err());
    assert!(w.mine.svm.get_account(&claim_address(epoch, w.wallet.pubkey())).is_none());
}

#[test]
fn a_helper_cannot_admit_a_tipped_claim_without_the_recipients_consent() {
    let mut w = world(110);
    let record = register(&mut w, 3600, 2);
    let (p, committed) = helper_proof(&mut w);
    let (currency, epoch) = (w.mine.currency, w.epoch);
    upload_with(&mut w.mine.svm, &w.helper, currency, epoch, &p, Some(record));
    w.mine.verify(epoch, &p);
    // The record covers only an untipped gift. A tip routes part of the
    // recipient's reward, so it needs the recipient's own authorization: the
    // helper as payer, with no co-signature or signed terms, is refused.
    for (tip, payee) in [(1, None), (1, Some(w.helper.pubkey()))] {
        refuses(
            &mut w.mine.svm,
            &w.helper,
            admit_tip(&w.helper, None, currency, epoch, &p, committed, tip, payee),
            TIP_NOT_AUTHORIZED,
        );
    }
    assert!(w.mine.svm.get_account(&claim_address(epoch, w.wallet.pubkey())).is_none());
}

#[test]
fn a_helper_cannot_be_the_recipient_or_the_default_key() {
    let mut w = world(120);
    let currency = w.mine.currency;
    let t = now(&w.mine.svm);
    for helper in [w.wallet.pubkey(), Address::default()] {
        refuses(
            &mut w.mine.svm,
            &w.wallet,
            register_helper_instruction(&w.wallet, currency, helper, t + 3600, 1),
            WRONG_DOMAIN,
        );
    }
}

#[test]
fn registering_again_replaces_the_terms_and_resets_the_count() {
    let mut w = world(130);
    let record = register(&mut w, 3600, 3);
    let (p, _) = helper_proof(&mut w);
    let (currency, epoch) = (w.mine.currency, w.epoch);
    send(
        &mut w.mine.svm,
        &w.helper,
        None,
        begin_with(&w.helper, currency, epoch, &p, Some(record)),
    );
    let before: solana::NativeHelper = w.mine.state(record);
    assert_eq!((before.used, before.max_claims), (1, 3));
    let again = register(&mut w, 7200, 5);
    assert_eq!(again, record);
    let after: solana::NativeHelper = w.mine.state(record);
    assert_eq!((after.used, after.max_claims), (0, 5));
    assert!(after.expires > before.expires);
}

/// A program-derived recipient cannot sign a top-level transaction, so nothing
/// can authorize a helper for it unless its controlling program calls
/// `register_helper` by CPI with the PDA as signer (`invoke_signed`). Until it
/// does, mining for it by a sponsor fails closed; it never silently succeeds.
#[test]
fn program_derived_recipients_fail_closed_without_a_cpi_registration() {
    let mut w = world(140);
    let (currency, epoch) = (w.mine.currency, w.epoch);
    let controller = Address::new_from_array([77; 32]);
    let pda = Address::find_program_address(&[b"treasury"], &controller).0;
    assert!(!pda.is_on_curve(), "a PDA has no private key");
    let p = proof(&w.mine.svm, &w.helper, currency, epoch, pda);
    commitment(&mut w.mine.svm, &w.helper, currency, epoch, &p);
    w.mine.open_proof_window(epoch);
    // The sponsor cannot begin: there is no record for the PDA.
    refuses(
        &mut w.mine.svm,
        &w.helper,
        begin(&w.helper, currency, epoch, &p),
        NOT_AUTHORIZED,
    );
    // Nor can anyone register one from outside: the recipient must sign, and no
    // transaction signature can stand for the PDA.
    let register = ix(
        solana::instruction::RegisterHelper {
            helper: w.helper.pubkey(),
            expires: now(&w.mine.svm) + 3600,
            max_claims: 1,
        },
        solana::accounts::RegisterHelperAccountConstraints {
            recipient: pda,
            currency,
            record: helper_address(currency, pda, w.helper.pubkey()),
            system_program: System::id(),
        },
    );
    w.mine.svm.expire_blockhash();
    // Building the transaction already fails: the PDA's signature cannot be made.
    let (svm, wallet) = (&w.mine.svm, &w.wallet);
    let signed = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
        transaction(svm, wallet, None, register)
    }));
    assert!(signed.is_err(), "no keypair can sign for a program-derived recipient");
    assert!(w
        .mine
        .svm
        .get_account(&helper_address(currency, pda, w.helper.pubkey()))
        .is_none());
    // The proof was never begun.
    assert!(w.mine.svm.get_account(&p.address).is_none());
}
