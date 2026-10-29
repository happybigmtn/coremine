# AUD-004: continuous native Lightning Blackjack earn → spend

Prepared 2026-10-12 from source and retained ordinary receipts. This is a test/loader implementation guide, not an executed test result. Only this document was written; no source, existing ledger, Cargo, Git or browser state changed. [The follow-up](lightning-carry-followup.md) already distinguishes ordinary continuous browser evidence from its two successful **spend-only** native replays.

## Feasibility and minimal boundary

The current typed API is sufficient for a continuous two-hand native App test without RNG or a settlement-policy change. Create **one** `lightning_blackjack::app::App::new`, preload the producer's recorded cards followed by the spender's into `app.cards.table.replay_cards(Vec<Card>)` **once**, and drive both through the public keyboard/tick API. `blackjack::rules::Table::replay_cards` sets `replay_only=true`: exhausted recorded cards error rather than shuffle. It replaces only the private card queue, not balance, round, Lightning carry, eligibility, processed-round guard, book or history.

Do not create a spender `App::capture_replay`: that constructor initializes `carried_multiplier` and `eligible_limit` from the spender fixture and thereby bypasses the transition under test. Do not assign either field between these hands. `App::new` has `fixture=None`, so its private single-witness `replay_used` flag does not prevent a second hand. Neither embedded standard CardsApp nor outer Lightning App needs a replay fixture installed for the test; their replay-only card queue still prohibits random fallback.

`CaptureFixture::load/validate` currently validates a **single Stand hand**, including fee, exact dealer cards, gross/net and next carry. Use it for both newly observed spender projections and independently sourced producer projections, then add explicit chain-boundary checks. A CLI `--replay` invocation currently cannot execute both: `App::capture_replay` intentionally rejects a second start. This plan therefore separates the immediate native App/host test from any later packaged two-hand replay admission.

## Exact ordinary producers, not guessed cards

Raw files remain private. These fields were extracted from each `network.json` events[67]/events[75], using `event.response.payloadData → payload.details`; no round/session/account identifiers need be copied into a public fixture. Event64 binds the intended Main+LightningFee request,66 the post-debit balance994,74 the settlement balance996. Event75 supplies resolved `seatCards`, ordered dealer `first/hidden/rest`, decisionsMade, accepted payout and earned multiplier/paidFee. Event90 of the following hand confirms those earned values, accepted LightningMain+LightningFee and a fresh private round identity. This is independently captured for each session.

| Field (integer cents unless stated) | Session1 producer, actual round3 | Session2 producer, actual round3 |
|---|---|---|
| Network path | `research/evidence/catalog-comparison/lightning-carry/session-1/network.json` | `research/evidence/catalog-comparison/lightning-carry/session-2/network.json` |
| Network SHA256 | `df92f46533ff89a512e625b228c19fc680a8720c9408b0478837b28b3f1654f7` | `bc343cd1dcf288df0df0ddcc8ed69323669b6083ae3b0535d8939617fd62f032` |
| Initial / stake / fee / after place | 99600 /100 /100 /99400 | 99600 /100 /100 /99400 |
| Player cards | QH, TC (20) | QC, 3D (13) |
| Dealer cards in order | 7C, QD (17) | 6H, JC, QC (bust26) |
| Recorded decision | Stand | Stand |
| Incoming multiplier / eligible | null /0 | null /0 |
| This hand's next quotes | [2,3,4,5,6,8] | [2,4,5,6,10,15] |
| Gross / net / final | 200 /0 /99600 | 200 /0 /99600 |
| Earned multiplier / eligible | 5 /100 | 2 /100 |
| Following spender fixture | `ordinary-carried-five-loss-001.json` | `ordinary-carried-two-win-001.json` |

The spender fixtures are private under `research/evidence/catalog-comparison/lightning-carry/`. Their SHA256 values are respectively `294c84a204af6ca330cad694a8a0618f2224952b0cd653229ec693cfd10d7057` and `40e35488e9cc310af4dc39ad6321d2efa5160a3fe16b9785a15f10885326afb3`.

Exact combined draw queues, opening order player/dealer/player/dealer followed by dealer draws:

```text
five-loss: QH 7C TC QD | QD TC 8C 4S 5H
two-win:   QC 6H 3D JC QC | KC 5H QS TH JS
```

Do not invent a new 6× spender; the second chain **earns** 6× after spending2×. No 6× spend is established here. The actual session1 quote array for the producer must be used: its20 category earns5×, whereas the old default sample would earn6×.

## Concrete Rust test guide

Suggested named test: `ordinary_producer_then_spender_preserves_earned_carry_without_reinitialization`, in `tests/lightning_blackjack.rs`. The following core is intended to use existing fixture/key helpers; the producer helper may build a `CaptureFixture` from the table above or load a new sanitized producer fixture.

```rust
use craps_terminal::{
    blackjack::rules::Phase,
    lightning_blackjack::{app::App, capture::CaptureFixture},
    shell::TerminalGame,
};
use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
use std::time::Duration;

fn press(a: &mut App, code: KeyCode) {
    a.key(KeyEvent::new(code, KeyModifiers::NONE));
}
fn menu(a: &mut App, mnemonic: char) {
    press(a, KeyCode::Char('b'));
    press(a, KeyCode::Char(mnemonic));
    press(a, KeyCode::Enter);
}
fn advance_until(a: &mut App, ready: impl Fn(&App) -> bool) {
    // Bounded deterministic presentation ticks, not a wall-clock sleep.
    for _ in 0..64 {
        if ready(a) { return; }
        a.tick(Duration::from_millis(100));
    }
    assert!(ready(a), "native presentation did not reach expected state");
}
fn run_stand(a: &mut App) {
    press(a, KeyCode::Char(' '));
    advance_until(a, |a| !a.cards.busy() && a.cards.table.phase == Phase::Player);
    assert!(!a.cards.dealer_public(1));
    menu(a, 's'); // Stand through the native decision menu.
    advance_until(a, |a| !a.cards.busy() && a.cards.table.phase == Phase::Settled);
}

fn run_chain(producer: CaptureFixture, spender: CaptureFixture, reduced: bool) {
    producer.validate().unwrap();
    spender.validate().unwrap();
    assert_eq!(producer.final_balance_cents, spender.initial_balance_cents);
    assert_eq!(producer.next_multiplier, spender.current_multiplier);
    assert_eq!(producer.next_eligible_cents, spender.initial_eligible_cents);
    assert_eq!(producer.current_multiplier, None);
    assert_eq!(producer.initial_eligible_cents, 0);

    let mut queue = producer.card_sequence().unwrap();
    queue.extend(spender.card_sequence().unwrap());
    let mut a = App::new(0, reduced);
    a.cards.table.balance = producer.initial_balance_cents; // initialize once
    a.cards.table.round = 2; // captured slice begins at actual round3
    a.cards.table.replay_cards(queue).unwrap(); // single injection; no RNG fallback
    assert!(a.fixture.is_none());
    assert_eq!(a.lightning.carried_multiplier, 1);
    assert_eq!(a.lightning.eligible_limit, 0);

    for (index, f) in [&producer, &spender].into_iter().enumerate() {
        // Captured public offer input differs by hand; never overwrite carry.
        a.lightning.quotes = f.next_quotes;
        assert_eq!(a.cards.table.balance, f.initial_balance_cents);
        let multiplier = a.lightning.carried_multiplier;
        let eligible = a.lightning.eligible_limit;
        menu(&mut a, 'm'); // chip0 is the captured $1 denomination
        assert_eq!(a.cards.table.seats[0].stakes, [100, 0, 0]);
        assert_eq!(a.lightning.pending_fee, 100);
        assert_eq!(a.cards.table.balance, f.after_place_balance_cents);
        assert_eq!(a.lightning.allocated_lightning, if index == 0 { 0 } else { 100 });
        assert_eq!(a.lightning.carried_multiplier, multiplier);
        assert_eq!(a.lightning.eligible_limit, eligible);
        run_stand(&mut a);
        assert_eq!(a.cards.table.round, 3 + index);
        assert_eq!(a.lightning.processed_round, 3 + index);
        assert_eq!(a.lightning.round_multiplier, f.current_multiplier.unwrap_or(1));
        assert_eq!(a.lightning.round_lightning, if index == 0 { 0 } else { 100 });
        assert_eq!(a.lightning.round_stake, 100);
        assert_eq!(a.lightning.round_fee, 100);
        assert_eq!(a.cards.table.balance, f.final_balance_cents);
        assert_eq!(a.cards.table.last_gross, f.gross_cents);
        assert_eq!(a.cards.table.last_net, f.net_cents);
        assert_eq!(a.lightning.carried_multiplier, f.next_multiplier.unwrap_or(1));
        assert_eq!(a.lightning.eligible_limit, f.next_eligible_cents);
        assert_eq!(a.lightning.pending_fee, 0);
        assert_eq!(a.lightning.allocated_lightning, 0);
        assert_eq!(a.cards.table.history.len(), index + 1);
        assert_eq!(a.cards.table.history.last().unwrap().1, f.net_cents);
        let fee = a.cards.table.settlements.iter()
            .filter(|s| s.label == "Lightning Fee").collect::<Vec<_>>();
        assert_eq!(fee.len(), 1);
        assert_eq!((fee[0].stake, fee[0].gross, fee[0].net), (100, 0, -100));
        assert_eq!(a.cards.table.settlements.iter().map(|s| s.gross).sum::<i64>(), f.gross_cents);
        assert_eq!(a.cards.table.settlements.iter().map(|s| s.net).sum::<i64>(), f.net_cents);
    }
    let settled = a.cards.table.balance;
    a.tick(Duration::from_secs(10));
    a.decision(craps_terminal::blackjack::rules::Decision::Stand);
    assert_eq!(a.cards.table.balance, settled); // processed-round guard, no second credit
}
```

Run both independently captured chains for `reduced=false` and `true`, not one producer paired with both spenders. The guide is uncompiled; root owns executable source/test changes and serialized Cargo validation. The start counter2 records where this slice begins, not a claim that rounds1/2 were replayed.

Add hand identity assertions: exact public player cards after opening, exact final dealer vector parsed from fixture, settlement `hand=Some(0)` label WIN for the producer, and WIN/LOSS for the spender. The winning spender main row must be `(stake100,gross300,net200)` plus fee row `(100,0,-100)`, yielding total net100/final99700. The losing spender main row is `(100,0,-100)` plus the fee loss, yielding net-200/final99400. Producer main row is `(100,200,100)` plus fee loss, net0/final99600. These literals are independently captured expectations, not a recomputation using the implementation's multiplier formula.

## Visible continuous journey, public gating and carry checks

The typed state test must also render through TestBackend at132×40 and64×22 at producer placed/open/public-decision/settled, spender placed/open/public-decision/settled. Assert the target-associated fee/qualified portion and stable financial summaries, not only total balances. Producer placement must show qualified portion0; after its receipt, the next book inherits Carry5× or2× with eligibility$1. Spender placement shows qualified portion$1 and active$2. It must not show the newly earned6× before the winning spender's settlement; quotes may publicly advertise a potential6× without the **Carry** badge changing.

In normal motion, assert the pending opening's dealer hole face stays private; opening/decision menus never change balance or carry. Capture the producer's fee-inclusive result before a new deal clears its card-core settlement vector. Both losing and winning final receipts must expose the fee row. Opening a chip or bet popup only highlights until Enter; held Enter does not duplicate the fee. Try editing/undo during busy reveal and assert no mutation; Enter/Space intentionally skip, so test those separately. A host F1 switch between earn and spend must preserve earned state and bankroll and must not advance an inactive reveal.

After each settlement, last fee100 and processed-round identity must be stable under repeated render/tick/resize and skip. At the end, attempts to play an unintended third hand must fail on the exhausted recorded queue with unchanged round and no random hand; if testing this at App level, compare money immediately before/after **failed start**, since placing a third book legitimately debits funds first. Empty-queue setup is not needed: both combined queues are consumed exactly by these Stand hands.

## Fixture integration and packaged policy still needed

1. Root can add two sanitized producer fixtures using the exact fields above and existing schema1. Source links should cite their respective private events64/67/75 and network hashes. Producer quotes must remain per-hand input; do not alter global `OBSERVED_QUOTES` to fit one session.
2. Admit the two existing spend projections and new producer projections by exact bytes/hash. Their normal-demo status reflects the captured cards/receipts; the native card queue is an ordinary-capture-linked deterministic replay, not live Evolution server execution or recovered RNG.
3. For a packaged continuous `--replay` journey, add a distinct validated **chain** fixture/schema (or separately identified CLI mode), containing exactly the ordered producer/spender hand projections and captured initial round2. Validate each hand, the adjacent balance/carry/eligible boundaries, and exact length/allowed decisions before entering terminal mode. Initialize initial funds/carry once; subsequent hands must check state against the next fixture, never assign it. Feed captured quote offers at each round boundary and advance a cursor only on successful commitment. Reject alternate bets/decisions, exhaustion and any unsupported hand rather than fall back to local generation. Existing single-witness replay refusal must remain intact.
4. A nested single-hand `fixture` swap in a settled App is insufficient because its private `replay_used` stays true; resetting App wholesale is incorrect because it destroys the very handoff under test. A raw `.fixture=None` bypass may be appropriate in this independent native test, but it must not be presented as a guarded production CLI chain replay.
5. Only after that CLI contract exists, capture the actual two-hand keyboard sequence through installed REA6.2/process schemas on the exact new binary with all chain input hashes bound. Preserve the prior spend-only process evidence separately. Continuous App/host test passing alone does not establish packaged two-hand admission or full parity.

No rule change is required by these two observed transitions. Remaining ordinary branches stay open: exact6× spend, lower/higher eligible stakes and mixed Main/LightningMain, pushes/naturals, split/double/insurance, cancellation/rebet/reload and quote probabilities. The no-carry normalization1/eligibility0 after the5× loss is the terminal equivalent of source null/null; this test must not infer broader retention rules from that one loss.
