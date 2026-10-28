//! O2: "admit's helper is not bound to begin's payer". Can a different signer admit
//! someone else's in-flight claim, steal or redirect the reward, grief it, or burn
//! the helper's `used` count?  Verdict: no.  These tests drive the helper model
//! (`helper_model.rs`, mirroring `helper.rs` and `admission.rs::admit`) through the
//! begin -> admit flow with a second signer, and assert the attempt fails or is harmless.
//!
//! Production facts the flow below mirrors (worktree of `1248a9e`):
//! * `begin_native_proof` stores `core.authority = payer` and `rent_recipient = payer`
//!   (`native.rs:558,566`) and fixes `recipient` for the life of the proof.
//! * `admit_native_proof` takes ANY `payer: Signer` (`native.rs:833`) but checks
//!   `check_helper(helper, currency, payer, proof.recipient)` (`admission.rs:91-97`):
//!   the admitting signer must BE the recipient or hold the recipient's valid record.
//! * The admit `helper` account is not `mut` (`native.rs:844`) and `check_helper` never
//!   writes it, so admit cannot consume `used`.
//! * The claim is a PDA of (epoch, `verification.recipient`) (`native.rs:841`) and the
//!   reward is minted only to the ATA of `claim.recipient` (`native.rs:874`); the
//!   claim's `rent_recipient` is the admitting payer, who also paid that rent
//!   (`native.rs:702`, `init_if_needed payer = payer`).
use coremine_gas_fv::helper_model::*;
use coremine_gas_fv::MiningError;

const CURRENCY: Address = 1;
const RECIPIENT: Address = 10; // R: the wallet being mined for
const HELPER_A: Address = 20; // A: R's helper, begins the proof
const HELPER_B: Address = 21; // B: another of R's helpers
const STRANGER: Address = 30; // S: authorized by nobody
const NOW: i64 = 1_000;

struct Verification { authority: Address, recipient: Address, rent_recipient: Address }
#[derive(Default, Debug)]
struct Claim { recipient: Option<Address>, rent_recipient: Option<Address>, admitted: bool }

fn register(recipient: Address, helper: Address) -> Store {
    let mut s = Store { slot: None };
    register_helper(&mut s, recipient, CURRENCY, helper, 5_000, 3, NOW, 255).unwrap();
    s
}
fn record(recipient: Address, helper: Address) -> Record {
    register(recipient, helper).slot.unwrap()
}
/// begin: authorization (consumes quota), then the stored fields.
fn begin(payer: Address, recipient: Address, rec: Option<&mut Record>) -> Result<Verification, MiningError> {
    begin_authorization(rec, &CURRENCY, &payer, &recipient, NOW)?;
    Ok(Verification { authority: payer, recipient, rent_recipient: payer })
}
/// admit by `signer` (Gift route), then `register_claim`.
fn admit(signer: Address, v: &Verification, helper: Option<&Record>, claim: &mut Claim) -> Result<(), MiningError> {
    admit_authorization(Authority::Gift { helper }, &CURRENCY, &signer, &v.recipient, NOW)?;
    assert!(!claim.admitted);
    *claim = Claim { recipient: Some(v.recipient), rent_recipient: Some(signer), admitted: true };
    Ok(())
}

#[test]
fn a_stranger_cannot_admit_a_helpers_in_flight_proof() {
    let mut a_rec = record(RECIPIENT, HELPER_A);
    let v = begin(HELPER_A, RECIPIENT, Some(&mut a_rec)).unwrap();
    let mut claim = Claim::default();
    // no record at all
    assert_eq!(admit(STRANGER, &v, None, &mut claim), Err(MiningError::HelperNotAuthorized));
    // A's record presented by S: record.helper != payer
    assert_eq!(admit(STRANGER, &v, Some(&a_rec), &mut claim), Err(MiningError::HelperNotAuthorized));
    // S's own record for a different recipient
    let other = record(99, STRANGER);
    assert_eq!(admit(STRANGER, &v, Some(&other), &mut claim), Err(MiningError::HelperNotAuthorized));
    assert!(!claim.admitted && claim.recipient.is_none());
}

#[test]
fn admit_by_another_authorized_signer_cannot_redirect_or_burn_quota() {
    let mut a_rec = record(RECIPIENT, HELPER_A);
    let b_rec = record(RECIPIENT, HELPER_B);
    let v = begin(HELPER_A, RECIPIENT, Some(&mut a_rec)).unwrap();
    assert_eq!((v.authority, a_rec.used), (HELPER_A, 1)); // begin took exactly one claim from A's quota
    let (a_used, b_used) = (a_rec.used, b_rec.used);
    // B (also authorized by R) admits A's proof: allowed, but the reward is still R's.
    let mut claim = Claim::default();
    admit(HELPER_B, &v, Some(&b_rec), &mut claim).unwrap();
    assert_eq!(claim.recipient, Some(RECIPIENT), "reward recipient is fixed at begin");
    assert_ne!(claim.recipient, Some(HELPER_B));
    assert_eq!((a_rec.used, b_rec.used), (a_used, b_used), "admit never touches `used`");
    // The proof's rent still refunds to A, and B paid (and later recovers) only the claim rent.
    assert_eq!((v.authority, v.rent_recipient), (HELPER_A, HELPER_A));
    assert_eq!(claim.rent_recipient, Some(HELPER_B));
}

#[test]
fn the_recipient_may_always_admit_and_the_reward_stays_theirs() {
    let mut a_rec = record(RECIPIENT, HELPER_A);
    let v = begin(HELPER_A, RECIPIENT, Some(&mut a_rec)).unwrap();
    let mut claim = Claim::default();
    admit(RECIPIENT, &v, None, &mut claim).unwrap();
    assert_eq!(claim.recipient, Some(RECIPIENT));
    assert_eq!(a_rec.used, 1);
}

#[test]
fn nobody_can_begin_a_proof_for_a_recipient_without_that_recipients_record() {
    let mut a_rec = record(RECIPIENT, HELPER_A);
    // S cannot use A's record (used count stays), cannot use none, cannot name R.
    assert!(begin(STRANGER, RECIPIENT, Some(&mut a_rec)).is_err());
    assert!(begin(STRANGER, RECIPIENT, None).is_err());
    assert_eq!(a_rec.used, 0, "a stranger cannot burn A's quota");
    // S mining for itself needs nothing and pays itself.
    let v = begin(STRANGER, STRANGER, None).unwrap();
    assert_eq!(v.recipient, STRANGER);
}

#[test]
fn quota_is_only_consumed_by_the_holders_own_begin() {
    let mut a_rec = record(RECIPIENT, HELPER_A);
    for expected in 1..=3 {
        begin(HELPER_A, RECIPIENT, Some(&mut a_rec)).unwrap();
        assert_eq!(a_rec.used, expected);
    }
    assert_eq!(begin(HELPER_A, RECIPIENT, Some(&mut a_rec)).err(), Some(MiningError::HelperQuotaExhausted));
    assert_eq!(a_rec.used, 3);
}
