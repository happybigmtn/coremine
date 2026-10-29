#[cfg(test)]
mod fv_queue_funding_conservation {
    use super::*;
    use crate::economy::{
        journal::ledger::Genesis,
        quote::policy::{Policy, Profile},
    };

    fn fixture(owed: i64, paid: i64, claimed: i64, cash: i64, inflow: i64) -> LedgerState {
        let policy = Policy::edge1(Profile::Testnet);
        let mut state = LedgerState::new(Genesis::of(&policy).expect("valid fixture policy"));
        state.tranches.insert(
            Tranche(0),
            TrancheRecord {
                owed: Cents(owed),
                paid: Cents(paid),
                claimed: Cents(claimed),
            },
        );
        state.custody.house_cash = Cents(cash);
        state.queue_inflow.insert(Tranche(0), Cents(inflow));
        state
    }

    fn pay(state: &mut LedgerState, amount: i64, source: FundingSource) -> Result<(), DomainError> {
        state.pay_queue(&QueuePaid {
            tranche: Tranche(0),
            amount: Cents(amount),
            source,
        })
    }

    #[test]
    fn funding_conserves_custody_and_reduces_debt_for_bounded_states() {
        let sources = [
            FundingSource::Income,
            FundingSource::Fund,
            FundingSource::Treasury,
            FundingSource::Note,
            FundingSource::Standby,
            FundingSource::Operator,
            FundingSource::Donation,
        ];
        let mut witness = fixture(80, 20, 10, 100, 7);
        pay(&mut witness, 30, FundingSource::Income).expect("positive funding witness accepted");
        assert_eq!(witness.tranches[&Tranche(0)].paid, Cents(50));
        assert_eq!(witness.queue_inflow[&Tranche(0)], Cents(37));
        for owed in 1..=8 {
            for paid in 0..=owed {
                for claimed in 0..=paid {
                    for cash in 0..=8 {
                        for amount in 0..=8 {
                            for source in sources {
                                let mut state = fixture(owed, paid, claimed, cash, 3);
                                let before = state.clone();
                                let result = pay(&mut state, amount, source);
                                if amount <= owed - paid && amount <= cash {
                                    assert!(result.is_ok(), "valid funding rejected: {owed} {paid} {claimed} {cash} {amount} {source:?}");
                                    assert_eq!(
                                        state.custody.house_cash.0,
                                        cash - amount,
                                        "funding house debit"
                                    );
                                    assert_eq!(
                                        state.tranches[&Tranche(0)].paid.0,
                                        paid + amount,
                                        "funding tranche credit"
                                    );
                                    assert_eq!(state.tranches[&Tranche(0)].owed.0, owed);
                                    assert_eq!(state.tranches[&Tranche(0)].claimed.0, claimed);
                                    assert_eq!(state.queue_debt().unwrap().0, owed - paid - amount);
                                    assert_eq!(
                                        state.unpulled_tranche_credits().unwrap().0,
                                        paid - claimed + amount
                                    );
                                    assert_eq!(
                                        state.custody.house_cash.0
                                            + state.unpulled_tranche_credits().unwrap().0,
                                        cash + paid - claimed,
                                        "funding custody conservation"
                                    );
                                    let expected_inflow = if matches!(source, FundingSource::Income)
                                    {
                                        3 + amount
                                    } else {
                                        3
                                    };
                                    assert_eq!(state.queue_inflow[&Tranche(0)].0, expected_inflow);
                                } else {
                                    assert!(result.is_err(), "invalid funding accepted");
                                    assert_eq!(state, before, "rejection changed ledger state");
                                }
                            }
                        }
                    }
                }
            }
        }
    }

    #[test]
    fn wrong_head_negative_and_inflow_overflow_are_atomic() {
        let mut state = fixture(80, 20, 10, 100, 7);
        state.tranches.insert(
            Tranche(1),
            TrancheRecord {
                owed: Cents(10),
                paid: Cents(0),
                claimed: Cents(0),
            },
        );
        let before = state.clone();
        assert!(state
            .pay_queue(&QueuePaid {
                tranche: Tranche(1),
                amount: Cents(1),
                source: FundingSource::Income
            })
            .is_err());
        assert_eq!(state, before, "wrong-head rejection must be atomic");
        assert!(pay(&mut state, -1, FundingSource::Income).is_err());
        assert_eq!(state, before, "negative rejection must be atomic");
        state.queue_inflow.insert(Tranche(0), Cents(i64::MAX));
        let before = state.clone();
        assert!(pay(&mut state, 1, FundingSource::Income).is_err());
        assert_eq!(state, before, "inflow overflow rejection must be atomic");
    }
}
