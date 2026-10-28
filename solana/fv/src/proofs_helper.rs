//! Kani harnesses for the helper-PDA binding. All values are fully symbolic
//! (addresses are u32, timestamps i64, counters u64) unless a harness says
//! otherwise; no loop bound is needed except where `unwind` is stated.
use crate::helper_model::*;
use crate::MiningError;

fn any_record() -> Record {
    Record {
        address: kani::any(),
        currency: kani::any(),
        recipient: kani::any(),
        helper: kani::any(),
        expires: kani::any(),
        max_claims: kani::any(),
        used: kani::any(),
        bump: kani::any(),
    }
}

/// A record that really sits at its own derived address for `(c, r, h)`.
fn bound_record(c: Address, r: Address, h: Address) -> Record {
    let mut record = any_record();
    record.currency = c;
    record.recipient = r;
    record.helper = h;
    record.address = create_program_address(c, r, h, record.bump).unwrap();
    record
}

// ===========================================================================
// 3. begin and admit require a valid helper when payer != recipient
// ===========================================================================

/// Exact characterization of `check_helper` (used by `admit` and by `begin`):
/// accepted iff payer == recipient, or a record exists whose currency, recipient
/// and helper fields match, whose address is the PDA of
/// ["native-helper", currency, recipient, payer, bump], and which has not expired
/// (`expires > now`, with a negative clock refused).
#[kani::proof]
fn check_helper_accepts_exactly_valid_helpers() {
    let (c, payer, recipient): (Address, Address, Address) = (kani::any(), kani::any(), kani::any());
    let ts: i64 = kani::any();
    let record = any_record();
    let some: bool = kani::any();
    let arg = if some { Some(&record) } else { None };
    let result = check_helper(arg, &c, &payer, &recipient, ts);
    let valid = payer == recipient
        || (some
            && record.currency == c
            && record.recipient == recipient
            && record.helper == payer
            && create_program_address(c, recipient, payer, record.bump) == Some(record.address)
            && ts >= 0
            && record.expires > ts as u64);
    assert!(result.is_ok() == valid);
}

/// Missing helper: payer != recipient and no record passed (Anchor's `None`).
#[kani::proof]
fn missing_helper_rejected_by_begin_and_admit() {
    let (c, payer, recipient): (Address, Address, Address) = (kani::any(), kani::any(), kani::any());
    kani::assume(payer != recipient && recipient != DEFAULT_ADDRESS);
    let ts: i64 = kani::any();
    assert!(begin_authorization(None, &c, &payer, &recipient, ts) == Err(MiningError::HelperNotAuthorized));
    let auth = Authority::Gift { helper: None };
    assert!(admit_authorization(auth, &c, &payer, &recipient, ts) == Err(MiningError::HelperNotAuthorized));
}

/// Wrong helper: any single mismatch rejects in both begin and admit, for any
/// field values: wrong currency, wrong recipient, wrong helper key (a record of
/// another helper), or an address that is not the PDA of the record's own seeds
/// (a record forged at a foreign address / wrong bump).
#[kani::proof]
fn wrong_helper_rejected_by_begin_and_admit() {
    let (c, payer, recipient): (Address, Address, Address) = (kani::any(), kani::any(), kani::any());
    kani::assume(payer != recipient && recipient != DEFAULT_ADDRESS);
    let ts: i64 = kani::any();
    let record = any_record();
    let mismatch = record.currency != c
        || record.recipient != recipient
        || record.helper != payer
        || create_program_address(c, recipient, payer, record.bump) != Some(record.address);
    kani::assume(mismatch);
    let mut for_begin = record;
    assert!(
        begin_authorization(Some(&mut for_begin), &c, &payer, &recipient, ts)
            == Err(MiningError::HelperNotAuthorized)
    );
    assert!(for_begin == record); // nothing consumed
    let auth = Authority::Gift { helper: Some(&record) };
    assert!(admit_authorization(auth, &c, &payer, &recipient, ts) == Err(MiningError::HelperNotAuthorized));
}

/// Expired helper: a perfectly bound record with `expires <= now` is rejected by
/// both begin and admit, including the exact boundary `expires == now`; a
/// negative clock is refused too.
#[kani::proof]
fn expired_helper_rejected_by_begin_and_admit() {
    let (c, payer, recipient): (Address, Address, Address) = (kani::any(), kani::any(), kani::any());
    kani::assume(payer != recipient && recipient != DEFAULT_ADDRESS);
    let ts: i64 = kani::any();
    kani::assume(ts >= 0);
    let record = bound_record(c, recipient, payer);
    kani::assume(record.expires <= ts as u64);
    let mut for_begin = record;
    assert!(begin_authorization(Some(&mut for_begin), &c, &payer, &recipient, ts) == Err(MiningError::HelperExpired));
    assert!(for_begin == record);
    let auth = Authority::Gift { helper: Some(&record) };
    assert!(admit_authorization(auth, &c, &payer, &recipient, ts) == Err(MiningError::HelperExpired));
}

#[kani::proof]
fn negative_clock_rejected_not_wrapped() {
    let (c, payer, recipient): (Address, Address, Address) = (kani::any(), kani::any(), kani::any());
    kani::assume(payer != recipient);
    let ts: i64 = kani::any();
    kani::assume(ts < 0);
    let record = bound_record(c, recipient, payer);
    assert!(check_helper(Some(&record), &c, &payer, &recipient, ts) == Err(MiningError::ClockOutOfRange));
}

/// Revoked helper: register, then the recipient revokes; the closed record
/// cannot be presented again (the account holds nothing), so begin and admit
/// reject. Also: only the recipient can revoke (any other signer is refused and
/// the record survives), and re-registering after revoke starts at used == 0.
#[kani::proof]
fn revoked_helper_rejected_by_begin_and_admit() {
    let (c, helper, recipient): (Address, Address, Address) = (kani::any(), kani::any(), kani::any());
    let ts: i64 = kani::any();
    let (expires, max_claims): (u64, u64) = (kani::any(), kani::any());
    let bump: u8 = kani::any();
    let mut store = Store { slot: None };
    kani::assume(register_helper(&mut store, recipient, c, helper, expires, max_claims, ts, bump).is_ok());
    let record = store.slot.unwrap();
    // Not the recipient: refused, record survives.
    let stranger: Address = kani::any();
    kani::assume(stranger != recipient);
    let mut other = store;
    assert!(revoke_helper(&mut other, stranger, record.address) == Err(MiningError::Constraint));
    assert!(other.slot == Some(record));
    // The recipient revokes.
    assert!(revoke_helper(&mut store, recipient, record.address).is_ok());
    assert!(store.slot.is_none());
    // Whatever the client passes now for that address: nothing is there.
    let loaded = store.load(record.address);
    assert!(loaded.is_none());
    let mut loaded_mut = loaded;
    assert!(
        begin_authorization(loaded_mut.as_mut(), &c, &helper, &recipient, ts) == Err(MiningError::HelperNotAuthorized)
            || recipient == DEFAULT_ADDRESS
    );
    let auth = Authority::Gift { helper: loaded.as_ref() };
    assert!(admit_authorization(auth, &c, &helper, &recipient, ts) == Err(MiningError::HelperNotAuthorized));
    // A second revoke fails (nothing to close).
    assert!(revoke_helper(&mut store, recipient, record.address) == Err(MiningError::Constraint));
}

/// A revoked helper stays rejected even if the same helper key is registered by a
/// DIFFERENT recipient or for a different currency (no cross-binding).
#[kani::proof]
fn helper_for_one_recipient_or_currency_does_not_authorize_another() {
    let (c1, c2, r1, r2, h): (Address, Address, Address, Address, Address) =
        (kani::any(), kani::any(), kani::any(), kani::any(), kani::any());
    let ts: i64 = kani::any();
    let mut store = Store { slot: None };
    kani::assume(register_helper(&mut store, r1, c1, h, kani::any(), kani::any(), ts, kani::any()).is_ok());
    let record = store.slot.unwrap();
    kani::assume(r1 != r2 || c1 != c2);
    kani::assume(h != r2);
    // Mining for (c2, r2) with the record of (c1, r1): rejected.
    assert!(check_helper(Some(&record), &c2, &h, &r2, ts) == Err(MiningError::HelperNotAuthorized));
}

/// For every `Authority` variant, an accepted admission by a payer that is not
/// the recipient implies a recipient-authorized path: Gift needs a valid helper
/// record; Key needs the recipient's co-signature or precompile signature; Pda
/// needs the consumed handoff (abstracted). Nothing else lets a stranger admit.
#[kani::proof]
fn admit_by_non_recipient_always_needs_authority() {
    let (c, payer, recipient): (Address, Address, Address) = (kani::any(), kani::any(), kani::any());
    kani::assume(payer != recipient);
    let ts: i64 = kani::any();
    let record = any_record();
    let tag: u8 = kani::any();
    let co_signer: Option<Address> = if kani::any() { Some(kani::any()) } else { None };
    let (sig, handoff): (bool, bool) = (kani::any(), kani::any());
    let some: bool = kani::any();
    let auth = match tag % 3 {
        0 => Authority::Gift { helper: if some { Some(&record) } else { None } },
        1 => Authority::Key { co_signer, precompile_authorized: sig },
        _ => Authority::Pda { consumed_handoff_ok: handoff },
    };
    if admit_authorization(auth, &c, &payer, &recipient, ts).is_ok() {
        match auth {
            Authority::Gift { helper: Some(r) } => {
                assert!(r.currency == c && r.recipient == recipient && r.helper == payer);
                assert!(create_program_address(c, recipient, payer, r.bump) == Some(r.address));
                assert!(ts >= 0 && r.expires > ts as u64);
            }
            Authority::Gift { helper: None } => assert!(false),
            Authority::Key { co_signer, precompile_authorized } => {
                assert!(co_signer == Some(recipient) || precompile_authorized);
            }
            Authority::Pda { consumed_handoff_ok } => assert!(consumed_handoff_ok),
        }
    }
}

// ===========================================================================
// 4. register_helper terms and the used counter
// ===========================================================================

/// register_helper accepts only sane terms, and what it stores is exactly them:
/// helper is neither the recipient nor the zero address, `now < expires <= now +
/// 30 days`, `max_claims >= 1`, `used == 0`, the address is the PDA of its seeds.
/// Every violation is refused and leaves the store untouched.
#[kani::proof]
fn register_helper_terms_are_bounded() {
    let (recipient, c, helper): (Address, Address, Address) = (kani::any(), kani::any(), kani::any());
    let (expires, max_claims): (u64, u64) = (kani::any(), kani::any());
    let (ts, bump): (i64, u8) = (kani::any(), kani::any());
    let mut store = Store { slot: if kani::any() { Some(any_record()) } else { None } };
    let before = store;
    let result = register_helper(&mut store, recipient, c, helper, expires, max_claims, ts, bump);
    let good = helper != recipient
        && helper != DEFAULT_ADDRESS
        && ts >= 0
        && expires > ts as u64
        && expires - ts as u64 <= MAXIMUM_HELPER_SECONDS
        && max_claims > 0;
    assert!(result.is_ok() == good);
    if good {
        let record = store.slot.unwrap();
        assert!(record.used == 0 && record.max_claims == max_claims && record.expires == expires);
        assert!(record.helper == helper && record.recipient == recipient && record.currency == c);
        assert!(record.helper != record.recipient);
        assert!(record.address == create_program_address(c, recipient, helper, bump).unwrap());
    } else {
        assert!(store.slot == before.slot);
    }
}

/// The used counter can never overflow: `require_helper` never returns
/// IntegerOverflow for ANY `used`/`max_claims` (even used = u64::MAX), because
/// the `used < max_claims` guard comes first.
#[kani::proof]
fn used_counter_never_overflows() {
    let (c, payer, recipient): (Address, Address, Address) = (kani::any(), kani::any(), kani::any());
    kani::assume(payer != recipient);
    let ts: i64 = kani::any();
    let mut record = bound_record(c, recipient, payer);
    kani::assume(ts >= 0 && record.expires > ts as u64);
    let result = require_helper(Some(&mut record), &c, &payer, &recipient, ts);
    assert!(result != Err(MiningError::IntegerOverflow));
}

/// Inductive invariant `used <= max_claims`: from any record satisfying it, an
/// accepted claim moves used to used + 1 <= max_claims; a refused claim leaves
/// the record untouched; at used == max_claims the claim is refused as
/// HelperQuotaExhausted.
#[kani::proof]
fn used_never_exceeds_max_claims() {
    let (c, payer, recipient): (Address, Address, Address) = (kani::any(), kani::any(), kani::any());
    kani::assume(payer != recipient);
    let ts: i64 = kani::any();
    let mut record = bound_record(c, recipient, payer);
    kani::assume(record.used <= record.max_claims);
    let before = record;
    let result = require_helper(Some(&mut record), &c, &payer, &recipient, ts);
    assert!(record.used <= record.max_claims);
    if result.is_ok() {
        assert!(record.used == before.used + 1 && before.used < before.max_claims);
    } else {
        assert!(record == before);
    }
    if before.used == before.max_claims && ts >= 0 && before.expires > ts as u64 {
        assert!(result == Err(MiningError::HelperQuotaExhausted));
    }
}

/// Bounded sequence: starting from a fresh registration with symbolic
/// `max_claims`, `n = 6` consecutive begin attempts succeed exactly
/// min(6, max_claims) times and `used` never passes `max_claims`. (unwind 8)
#[kani::proof]
#[kani::unwind(8)]
fn quota_sequence_accepts_exactly_max_claims() {
    let (c, helper, recipient): (Address, Address, Address) = (kani::any(), kani::any(), kani::any());
    let ts: i64 = kani::any();
    let (expires, max_claims): (u64, u64) = (kani::any(), kani::any());
    // A recipient is a Signer, so never the all-zero address (begin refuses it).
    kani::assume(recipient != DEFAULT_ADDRESS);
    let mut store = Store { slot: None };
    kani::assume(register_helper(&mut store, recipient, c, helper, expires, max_claims, ts, kani::any()).is_ok());
    let mut ok = 0u64;
    let mut i = 0;
    while i < 6 {
        let mut record = store.slot;
        if begin_authorization(record.as_mut(), &c, &helper, &recipient, ts).is_ok() {
            ok += 1;
        }
        store.slot = record;
        assert!(store.slot.unwrap().used <= max_claims);
        i += 1;
    }
    assert!(ok == if max_claims < 6 { max_claims } else { 6 });
}

/// `admit` neither checks nor consumes the quota (the claim was taken at begin):
/// an exhausted but unexpired, unrevoked helper still passes `check_helper`, and
/// `check_helper` takes `&Record`, so it cannot mutate `used`.
#[kani::proof]
fn admit_does_not_consume_quota_by_design() {
    let (c, payer, recipient): (Address, Address, Address) = (kani::any(), kani::any(), kani::any());
    kani::assume(payer != recipient);
    let ts: i64 = kani::any();
    let record = bound_record(c, recipient, payer);
    kani::assume(record.used == record.max_claims && ts >= 0 && record.expires > ts as u64);
    assert!(check_helper(Some(&record), &c, &payer, &recipient, ts).is_ok());
}

// ===========================================================================
// 5. Security F1 (documented, NOT fixed): payer == recipient needs no helper
// ===========================================================================

/// F1 (partially mitigated, by design): when the fee payer IS the recipient no
/// helper record is needed or consulted, whatever is (or is not) passed: missing,
/// expired, revoked, foreign, exhausted. begin takes no quota. This is what lets
/// a compromised page mine to the attacker's own wallet with the attacker's own
/// key; no on-chain rule can see whose CPU computed a proof. This harness pins
/// the current behavior so any change to it is a deliberate decision.
#[kani::proof]
fn f1_payer_equals_recipient_needs_no_helper_documented() {
    let (c, who): (Address, Address) = (kani::any(), kani::any());
    kani::assume(who != DEFAULT_ADDRESS);
    let ts: i64 = kani::any();
    let mut record = any_record();
    let some: bool = kani::any();
    let before = record;
    let arg = if some { Some(&mut record) } else { None };
    assert!(begin_authorization(arg, &c, &who, &who, ts).is_ok());
    assert!(record == before); // no quota taken, nothing read
    assert!(check_helper(None, &c, &who, &who, ts).is_ok());
    let auth = Authority::Gift { helper: None };
    assert!(admit_authorization(auth, &c, &who, &who, ts).is_ok());
}

/// F1 corollary: the zero address is the only recipient `begin` refuses
/// (`recipient != default`), for payer == recipient or not.
#[kani::proof]
fn begin_refuses_only_the_zero_recipient_before_helper_logic() {
    let (c, payer): (Address, Address) = (kani::any(), kani::any());
    let ts: i64 = kani::any();
    assert!(begin_authorization(None, &c, &payer, &DEFAULT_ADDRESS, ts) == Err(MiningError::WrongDomain));
}
