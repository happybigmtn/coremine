
#[cfg(kani)]
mod fv_ceiling_conservation {
    use super::*;
    use crate::economy::{hash::Digest, units::{Epoch, Multiplier, Tranche}};
    fn record(stake: i64, added: i64, fees: i64, max_profit: i64) -> BookRecord {
        BookRecord { account: AccountId(7), table: GameId::AmericanRoulette, run: None,
            quote_id: unsafe { std::mem::zeroed::<Digest>() }, stake: Cents(stake), added_stake: Cents(added),
            max_contingent_stake: Cents(100), fees: Cents(fees), max_profit: Cents(max_profit),
            raw_cost: Some(Ratio::ZERO), credit: Ratio::ZERO, credit_floor: SubAtomic::ZERO,
            credit_dust: Ratio::ZERO, multiplier: Multiplier::ONE, epoch: Epoch(0),
            contract: None, carry_booked: false, status: BookStatus::Accepted, draw_plan: None,
            dragon_continuation: None, baccarat_continuation: None, boosted_continuation: None,
            blackjack_continuation: None, blackjack_actions: vec![] }
    }
    fn event(gross: i64, paid: i64, queued: i64) -> Settled {
        Settled { book: BookId(1), gross: Cents(gross), paid_now: Cents(paid),
            queued: Cents(queued), tranche: Tranche(0), earned_carry: None }
    }
    #[kani::proof]
    fn settlement_ceiling_and_split_partition() {
        assert!(check_settlement(&event(230, 130, 100), &record(100,20,10,100)).is_ok(),
                "valid nonzero-fee added-stake queue witness");
        let stake: u8 = kani::any(); let added: u8 = kani::any();
        let fees: u8 = kani::any(); let maximum: u8 = kani::any();
        let gross: u16 = kani::any(); let paid: u16 = kani::any(); let queued: u16 = kani::any();
        kani::assume(stake > 0 && stake <= 100 && added <= 100 && fees <= 100 && maximum <= 100);
        kani::assume(gross <= 400 && paid <= 400 && queued <= 400);
        let r = record(i64::from(stake), i64::from(added), i64::from(fees), i64::from(maximum));
        let e = event(i64::from(gross), i64::from(paid), i64::from(queued));
        if check_settlement(&e, &r).is_ok() {
            assert!(u32::from(paid) + u32::from(queued) == u32::from(gross), "accepted split conserves gross");
            assert!(u32::from(gross) <= u32::from(stake) + u32::from(added) + u32::from(fees) + u32::from(maximum), "accepted gross bounded by locked and frozen maximum");
        }
    }
}
