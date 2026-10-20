//! The Mine's emission schedule and the Token Gate's independent issuance cap
//! agree. The Gate deliberately shares no code with the Mine, so this compares
//! the two implementations on currencies the deployed programs created.
mod common;
use common::*;
use solana::emission::{Schedule, LAST_ERA};

#[test]
fn mine_and_gate_mined_ceilings_agree_in_every_era_and_past_the_lifetime() {
    for (identity, epoch_budget, era_length, work_window) in [
        (130u8, 5u64, 2u64, 10u64),
        (131, 41_666_666_666, 3500, 10),
        (132, 1, 3, 7),
        (133, (1 << 61) - 1, 1, 1),
        (134, 1_000_003, 5, 60),
    ] {
        let mine = Mine::currency([identity; 32], anchor_spl::token::Token::id(), |parameters| {
            parameters.epoch_budget = epoch_budget;
            parameters.era_length = era_length;
            parameters.work_window = work_window;
        });
        let config: solana::NativeCurrency = mine.state(mine.currency);
        let supply: coremine_token_gate::NativeSupply = mine.state(supply_address(mine.currency));
        let schedule = Schedule::of(&config);
        // Creation already refuses a Mine lifetime the Gate disagrees with.
        assert_eq!(config.mined_lifetime, supply.mined_lifetime);
        assert_eq!(schedule.lifetime().unwrap(), u128::from(supply.mined_lifetime));
        let start = config.earliest_start;
        let mut times = vec![0, start.saturating_sub(1)];
        // Each era's first, second and last window (fewer when an era is shorter),
        // at its first and last second, through the last era with a budget and two
        // eras past it: from era LAST_ERA on, the Gate returns its stored lifetime
        // where the Mine sums every era.
        let mut windows = vec![0, 1.min(era_length - 1), era_length - 1];
        windows.dedup();
        for era in 0..=LAST_ERA + 2 {
            for &window in &windows {
                for second in [0, work_window - 1] {
                    times.push(start + (era * era_length + window) * work_window + second);
                }
            }
        }
        times.extend([start + 1_000 * era_length * work_window, i64::MAX as u64]);
        for time in times {
            let gate = coremine_token_gate::mined_ceiling(&supply, time).unwrap();
            assert_eq!(
                schedule.mined_ceiling(time).unwrap(),
                gate,
                "budget {epoch_budget}, era length {era_length}, work window {work_window}, time {time}"
            );
        }
        assert_eq!(
            schedule.mined_ceiling(i64::MAX as u64).unwrap(),
            supply.mined_lifetime,
            "the ceiling reaches the lifetime"
        );
    }
}
