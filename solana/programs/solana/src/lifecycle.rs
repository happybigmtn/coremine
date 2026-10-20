//! The epoch lifecycle: which phase an epoch is in at a time, when each
//! epoch-scoped account retires, and the closed-epoch predicate.
//!
//! An epoch starts unseeded. Once seeded it moves through three phases, set by
//! its two deadlines (`commit_deadline = start + work_window`,
//! `proof_deadline = commit_deadline + proof_window`):
//!
//! | phase  | time                                   | allows                                   |
//! |--------|----------------------------------------|------------------------------------------|
//! | commit | `now < commit_deadline`                | commitments, roots, PDA pre-work receipts |
//! | proof  | `commit_deadline <= now < proof_deadline` | proof upload and steps, root paths, admission |
//! | final  | `proof_deadline <= now`                | collection and retirement                 |
//!
//! Epoch-scoped accounts copy the epoch's `proof_deadline` as their `expires`
//! (or `proof_deadline`). Each closes only to its original payer, at the time
//! below; most retire once the proof window is over:
//!
//! | account                                   | retires when                                   |
//! |-------------------------------------------|------------------------------------------------|
//! | commitment, root record, root path (ADR 0002) | `now >= expires`                           |
//! | claim                                     | `now >= expires` and collected                 |
//! | tip terms                                 | `now >= expires` and settled                   |
//! | PDA pre-work receipt (ADR 0001)           | `now > proof_deadline`, strictly               |
//! | PDA tip consent                           | consumed by its admission, never standalone    |
//! | proof (verification)                      | any time, by its original payer only           |
//! | epoch                                     | past its proof deadline (seeded or void), every claim collected, neither the latest nor the last seeded epoch |
//!
//! Neither an epoch account nor any of these can be recreated afterwards: an
//! epoch is created only as `latest_epoch + 1`, and every commit- or proof-phase
//! instruction needs the live epoch account.
use crate::NativeEpoch;
use anchor_lang::prelude::*;

/// An epoch's phase at a time.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Phase {
    /// Started, but its starting block hash has not been fixed into a seed.
    Unseeded,
    /// Before the commit deadline: work and commitments.
    Commit,
    /// From the commit deadline to the proof deadline: proofs and admission.
    Proof,
    /// From the proof deadline: collection and retirement.
    Final,
}

/// The phase of `epoch` at `now`.
pub fn phase(epoch: &NativeEpoch, now: u64) -> Phase {
    if epoch.seed == [0; 32] {
        Phase::Unseeded
    } else if now < epoch.commit_deadline {
        Phase::Commit
    } else if now < epoch.proof_deadline {
        Phase::Proof
    } else {
        Phase::Final
    }
}

/// The epoch accepts commitments, roots and PDA pre-work receipts: it is
/// seeded and in its commit phase. `now` is read only for a seeded epoch.
pub fn in_commit_window(epoch: &NativeEpoch, now: impl FnOnce() -> Result<u64>) -> Result<bool> {
    Ok(epoch.seed != [0; 32] && phase(epoch, now()?) == Phase::Commit)
}

/// The epoch accepts proofs, root paths and admissions.
pub fn in_proof_window(epoch: &NativeEpoch, now: u64) -> bool {
    phase(epoch, now) == Phase::Proof
}

/// The epoch's claims may be collected.
pub fn is_final(epoch: &NativeEpoch, now: u64) -> bool {
    phase(epoch, now) == Phase::Final
}

/// The commit window has ended, seeded or not. The next epoch may start then,
/// or earlier when this one is unseeded and its starting hash has expired
/// (`start_epoch`); an unseeded epoch's seed may be fixed only before it.
pub fn commit_window_over(commit_deadline: u64, now: u64) -> bool {
    now >= commit_deadline
}

/// A record whose lifetime ends with the proof window (`expires` is the
/// epoch's proof deadline) is still usable.
pub fn live(expires: u64, now: u64) -> bool {
    now < expires
}

/// A commitment, root record, root path, collected claim or settled tip
/// terms may retire: the proof window has closed (ADR 0002).
pub fn retired(expires: u64, now: u64) -> bool {
    !live(expires, now)
}

/// A PDA pre-work receipt may retire: strictly after the proof deadline
/// (ADR 0001), so it stays immutable through the whole proof window.
pub fn receipt_retired(proof_deadline: u64, now: u64) -> bool {
    now > proof_deadline
}

/// The epoch account itself may retire: it is past its proof deadline, seeded
/// or void, every admitted claim was collected, and it is neither the
/// currency's latest nor its last seeded epoch (the next epoch's start reads
/// both). `now` is read only once the numbers allow it.
pub fn epoch_retirable(
    epoch: &NativeEpoch,
    latest_epoch: u64,
    last_seeded_epoch: u64,
    now: impl FnOnce() -> Result<u64>,
) -> Result<bool> {
    Ok(epoch.number != latest_epoch
        && epoch.number != last_seeded_epoch
        && retired(epoch.proof_deadline, now()?)
        && epoch.collected_count == epoch.count)
}

/// The closed-epoch predicate. Epoch `number` of a currency is closed if and
/// only if `0 < number <= latest_epoch` and its canonical PDA
/// (`native-epoch`, currency, number) holds no Mine-owned `NativeEpoch`
/// (`account` is `None`). Every such number was created, and only
/// `close_native_epoch` removes one, so a closed epoch is past its proof
/// deadline with every admitted claim collected (a void, never-seeded epoch
/// had none). It was never the latest or last seeded epoch when it closed, so
/// through the program `number == latest_epoch` with no account cannot occur;
/// a client should treat that read as inconsistent. A lamport transfer to the
/// empty address does not reopen an epoch.
pub fn epoch_closed(latest_epoch: u64, number: u64, account: Option<&NativeEpoch>) -> bool {
    number > 0 && number <= latest_epoch && account.is_none()
}

#[cfg(test)]
mod tests {
    use super::*;
    use anchor_lang::prelude::Address;

    fn epoch(number: u64, seeded: bool) -> NativeEpoch {
        NativeEpoch {
            currency: Address::new_from_array([1; 32]),
            number,
            start_slot: 10,
            start_time: 100,
            commit_deadline: 110,
            proof_deadline: 124,
            budget: 5,
            count: 2,
            collected_count: 2,
            rent_recipient: Address::new_from_array([2; 32]),
            seed: if seeded { [3; 32] } else { [0; 32] },
            digest: [0; 32],
            previous_seed: [0; 32],
            previous_digest: [0; 32],
            bump: 255,
            padding: [0; 7],
        }
    }

    #[test]
    fn phases_change_exactly_at_each_deadline() {
        let seeded = epoch(1, true);
        assert_eq!(phase(&epoch(1, false), 100), Phase::Unseeded);
        assert_eq!(phase(&epoch(1, false), 130), Phase::Unseeded);
        assert_eq!(phase(&seeded, 109), Phase::Commit);
        assert_eq!(phase(&seeded, 110), Phase::Proof);
        assert_eq!(phase(&seeded, 123), Phase::Proof);
        assert_eq!(phase(&seeded, 124), Phase::Final);
        assert!(commit_window_over(110, 110) && !commit_window_over(110, 109));
    }

    #[test]
    fn records_retire_at_the_proof_deadline_and_receipts_strictly_after() {
        assert!(live(124, 123) && !live(124, 124));
        assert!(!retired(124, 123) && retired(124, 124));
        assert!(!receipt_retired(124, 124) && receipt_retired(124, 125));
    }

    fn at(time: u64) -> impl FnOnce() -> Result<u64> {
        move || Ok(time)
    }

    #[test]
    fn commit_window_needs_a_seed_and_reads_the_clock_only_then() {
        assert!(in_commit_window(&epoch(1, true), at(109)).unwrap());
        assert!(!in_commit_window(&epoch(1, true), at(110)).unwrap());
        let unread = || -> Result<u64> { panic!("the clock is not read for an unseeded epoch") };
        assert!(!in_commit_window(&epoch(1, false), unread).unwrap());
    }

    #[test]
    fn an_epoch_retires_only_past_its_deadline_collected_and_superseded() {
        let mut closing = epoch(1, true);
        assert!(epoch_retirable(&closing, 3, 2, at(124)).unwrap());
        assert!(!epoch_retirable(&closing, 3, 2, at(123)).unwrap());
        assert!(!epoch_retirable(&closing, 1, 0, at(124)).unwrap());
        assert!(!epoch_retirable(&closing, 3, 1, at(124)).unwrap());
        // A void epoch, never seeded and with no claims, retires too.
        assert!(epoch_retirable(&epoch(1, false), 3, 2, at(124)).unwrap());
        closing.collected_count = 1;
        assert!(!epoch_retirable(&closing, 3, 2, at(124)).unwrap());
    }

    #[test]
    fn an_epoch_is_closed_only_when_created_and_gone() {
        let open = epoch(2, true);
        assert!(epoch_closed(3, 2, None));
        assert!(epoch_closed(3, 3, None));
        assert!(!epoch_closed(3, 2, Some(&open)));
        assert!(!epoch_closed(3, 4, None), "a future epoch is not closed");
        assert!(!epoch_closed(3, 0, None), "epoch numbers start at one");
        assert!(!epoch_closed(0, 1, None), "no epoch has started");
    }
}
