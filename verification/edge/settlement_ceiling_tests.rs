// Native regression examples for the retained bounded Kani obligation.
#[cfg(test)]
mod fv_ceiling_native {
    use super::*;
    use crate::economy::{hash::Digest, units::{Epoch, Multiplier, Tranche}};

    fn record() -> BookRecord {
        BookRecord {
            account: AccountId(7), table: GameId::AmericanRoulette, run: None,
            quote_id: unsafe { std::mem::zeroed::<Digest>() },
            stake: Cents(100), added_stake: Cents(20), max_contingent_stake: Cents(100),
            fees: Cents(10), max_profit: Cents(100), raw_cost: Some(Ratio::ZERO),
            credit: Ratio::ZERO, credit_floor: SubAtomic::ZERO, credit_dust: Ratio::ZERO,
            multiplier: Multiplier::ONE, epoch: Epoch(0), contract: None, carry_booked: false,
            status: BookStatus::Accepted, draw_plan: None, dragon_continuation: None,
            baccarat_continuation: None, boosted_continuation: None,
            blackjack_continuation: None, blackjack_actions: vec![],
        }
    }
    fn event(gross: i64, paid: i64, queued: i64) -> Settled {
        Settled { book: BookId(1), gross: Cents(gross), paid_now: Cents(paid),
            queued: Cents(queued), tranche: Tranche(0), earned_carry: None }
    }
    #[test]
    fn ceiling_and_split_reject_invalid_and_accept_boundary() {
        let r = record();
        assert!(check_settlement(&event(230, 130, 100), &r).is_ok());
        assert!(matches!(check_settlement(&event(230, 130, 99), &r),
            Err(DomainError::SettlementBounds { detail: "paid now + queued must equal gross", .. })));
        assert!(matches!(check_settlement(&event(231, 131, 100), &r),
            Err(DomainError::SettlementBounds { detail: "profit above the max profit frozen at acceptance", .. })));
    }
}
