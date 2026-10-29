# `economy`: EDGE-1 journal and quotes (phase 1)

Authority: `docs/ECONOMY.md` (EDGE-1). This module implements issue 01 (the economic event
journal, ECONOMY §11), issue 02 (the quote service, ECONOMY §3.1 and §3.11) and ticket 03
(journal v2: the full event contract and the custody projection), ticket 08 (the
economy owner: injected clock, genesis capital, accounts, book commands and boundary
events), ticket 09 (the EDGE ledger: epoch buckets, activation and lazy settlement),
ticket 10 (the hourly model inputs, the buffer and the house band), ticket 11 (the daily
close: half rule, repayment, split, genesis stake, reward index, F_anc, funded floor and
distribution claims), ticket 13 (admission A1–A8 and the Lundberg certificate), ticket 14
(the treasury: costs, runway, healthy hour, fund refill, sweep and standby room) and ticket 18
(the adapter contract, wired into American Roulette and XXXtreme Lightning Roulette, by
ticket 19 into Baccarat and Dragon Tiger, by ticket 20 into Lightning and Golden Wealth
Baccarat, by ticket 21 into Craps (`src/craps/economy.rs`), by ticket 22 into Blackjack
and Lightning Blackjack and by ticket 23 into Dream Catcher and Mega Ball).

| Path | Contents |
| --- | --- |
| `units.rs`, `ratio.rs`, `hash.rs` | `Cents`, `Edge`, identity newtypes; exact `i128` rationals; SHA-256 over canonical JSON |
| `journal/events.rs` | typed events (the full ECONOMY §11 set) and the envelope |
| `journal/ledger.rs` | deterministic projection: state, errors and the per-event dispatch |
| `journal/books.rs` | book lifecycle: accept, add stake, advance a contract, settle, finalize, void |
| `journal/custody.rs` | the custody buckets of ECONOMY §2 and every cash event |
| `journal/edge.rs` | the EDGE ledger: pending buckets, activation into S, close records, lazy settlement and the `EdgeView` projection |
| `journal/mod.rs` | idempotent apply, gap buffer, quarantine, checkpoints |
| `journal/store.rs` | the JSON-lines log: durable applied index and shared fixture format |
| `journal/split.rs` | close step 3 as one pure function (`daily_split`): the half rule, the repayments in seniority order, X, the treasury part, the genesis stake and R, the index step and the exact carry |
| `journal/model.rs` | model state (K0, A, B, B*, `R_W`, F_anc, funded floor, averages), the band and the derived `hour_closed` / `epoch_closed` |
| `journal/buffer.rs` | the hourly model inputs of ECONOMY §3.3: per-draw capped risk (books grouped by draw key), the e7/e90/p/w averages, the 720-hour cumulant ring, B* and its smoothing, the 2,160-hour accepted-C history |
| `journal/exposure.rs` | what admission reads: open books with draw key and frozen terms, the hour's max profit per table, K at the hour's start, `LedgerState::capacity` |
| `admission/` | `decide` (the whole commit verdict), `admit` (A1–A6, A8), the draw risk of A5/A6, and the live stake limits |
| `clock.rs` | the injected `Clock` (`SystemClock`, `ScriptedClock`) and the genesis `Timeline` of hours and epochs |
| `adapter.rs` | the adapter contract (D76): the shared `Wallet`, `Wallet::play` (validate, quote, commit, draw, settle in one call), `Wallet::commit` / `add_stake` / `settle` for a book drawn over several calls (Blackjack), the `TargetLimits` `validate_book` hook and refusal status text |
| `journal/treasury.rs` | the treasury's projection: trailing CHIPS cost, the 540-day runway, the healthy-hour test, the refill and sweep an hour end owes, cumulative sweeps and cost subsidies, the standby room and the §10 `TreasuryView` |
| `owner/` | `Economy`: genesis, accounts, cash and book commands, distribution claims, the treasury's hour-end steps 2 and 6 with an injectable cost stream, and the D12 hour-end and close pipelines |
| `quote/` | `QuoteService`, embedded registry, per-game domains, remaining-shoe laws, Craps windows, the `validate_book` hook |

Every amount is an integer number of cents or an exact rational; nothing uses floating
point, so the logic ports to the onchain program (`docs/ONCHAIN.md`).

## Shared event-log format (Rust ↔ Python oracle)

A log is UTF-8 JSON lines. Line 1 is the header; every other line is one envelope, in
sequence order. The Rust journal (`journal::store`) writes it, `DurableJournal` appends to
it, and the Python oracle reads it with `research/economics/model/sim/sim/fixture_log.py`.

```json
{"format":"edge-economy-log","version":2,"atomic_per_chip":100}
{"seq":1,"event_id":"american-roulette:book-1:accepted","predecessor":null,"payload_hash":"a48c…","event":{"type":"accepted",…}}
```

| Field | Meaning |
| --- | --- |
| `seq` | global monotonic sequence, from 1, no gaps in a complete log |
| `event_id` | unique ID chosen by the emitter (1–128 bytes, no control characters) |
| `predecessor` | `event_id` of the envelope at `seq − 1`; `null` only at `seq` 1 |
| `payload_hash` | lowercase hex SHA-256 of the compact JSON of `event` |
| `event` | the typed payload; `type` is the snake_case event kind |

**Scale.** The local default and the public `to_jsonl/from_jsonl/read_log/write_log`
compatibility helpers use 100 atomic units per CHIP. `DurableJournal::open` binds the
header's integer unit to the validated unit of its trusted `Genesis`; it supports units
above `u32` without narrowing. A matching unit alone does not authenticate the full
deployment policy. Every fixture consumer must compute at the declared scale (ECONOMY
§2: floors do not commute with a change of scale). Configured owner constants, scaled
native contracts and comprehensive onchain parity remain separate acceptance gates.

**Canonical JSON.** Payloads are encoded compactly with fields in declaration order, maps
in key order, rationals as strings `"n/d"` (or `"n"` when integral, always reduced with a
positive denominator), integers as JSON integers and digests as hex strings. Python
reproduces the hash with
`hashlib.sha256(json.dumps(event, separators=(",", ":"), ensure_ascii=False).encode())`
on the parsed object, because `json.loads` keeps key order.

**Version.** The format is version 2 (ticket 03: the full event contract). A log of any
other version is refused with `StoreError::Version`, which names the found and the expected
version; old logs are regenerated, never migrated.

**Identities.** `BookId` (`book` in every event) is the commitment ID of ECONOMY §11: one
accepted book, one ID, for its whole life. `table` on `accepted` is the game (D53); `run`
names the Bounded Run and round index the book belongs to, or is `null` for a book placed on
its own.

**Event kinds** (ECONOMY §11):

| `type` | Fields | Cash effect in the projection |
| --- | --- | --- |
| `deposited` / `withdrawn` | account, amount, source (`external`, `faucet`, `genesis`) | outside ↔ available; a withdrawal never exceeds available |
| `accepted` | book, account, table, run, the full sealed `quote`, multiplier (hundredths), epoch, draw key, rule margins (A1–A6: `{"unit":"cents","value":…}` for A1–A4, `{"unit":"scaled","value":…}` for A5 and A6; empty for a forced book) | available → locked (stake + fees) |
| `refused` | account, model ID, reason (A1–A8 or a D55 refusal reason), live limit present exactly when the reason is numeric | none |
| `stake_added` | book, amount, kind (`split`, `double`, `insurance`) | available → locked, within the quote's `max_contingent_stake` |
| `contract_advanced` | book, state {point, working} | none; Craps books only, while unsettled |
| `settled` | book, gross, paid now, queued, tranche | locked released; fees and losing stake → house cash; profit paid now ← house cash; queued → the claimant's entry and tranche debt, never into a sealed tranche |
| `finalized` | book, epoch, units (κ·C frozen at acceptance) | none (credit only); no boost field, the ledger derives it |
| `voided` | book, epoch (the open epoch), units (always 0), refund (= locked principal and fees) | locked → available |
| `queue_paid` | tranche, amount, source (`income`, `fund`, `treasury`, `note`, `standby`, `operator`, `donation`) | house cash → the tranche's paid-but-unpulled credits; names the head (the oldest tranche still owed) only |
| `capital_event` | kind (with `note` for note kinds), amount, counterparty | between the counterparty and the bucket the kind names (below) |
| `coupon_issued` | note, lender, units | none (EDGE to the lender, a separate issuance line) |
| `hour_closed` | hour, queue {debt, head}, band, buffer B, μ̂, μ̂_slow, v̂ (fixed point 10¹⁸) | none; every field must equal what the ledger derives (D81) |
| `epoch_closed` | epoch, buffer target and achieved, floor, X, treasury part, holder part, retained, index, carry (10⁻¹⁸ cents), underwater, next m, Û₅⁺ (exact ratio, `null` when Û₅ = ∞), budget room (EDGE atomic units, exact ratio), pro-rata fraction f_e | house cash → treasury (treasury part) and → the holder pool (holder part); retained stays in house cash as R; refused while close step 3 still owes a repayment |
| `cost_paid` | component, amount, currency (`chips`, `sol`), payer (`treasury`, `operator`), modelled | treasury CHIPS → outside; treasury SOL → outside (refused above the treasury's SOL); operator and SOL costs never touch custody |
| `claimed` | account, amount, source (`distribution` or `tranche` w) | the holder pool or tranche w's paid-but-unpulled credits → available; a distribution claim is bounded by the account's claimable credits, ⌊accrued/10¹⁸⌋ − claimed; a tranche claim needs w sealed (its hour ended) and is bounded by ⌊owed·P_w/T_w⌋ − claimed of the claimant's own entry in w |
| `swept` | amount | treasury → outside (the operator) |
| `sol_donated` | amount (lamports) | outside → the treasury's SOL; never custody, never a COREMINE figure (CM-08) |
| `policy_activated` | policy hash, effective epoch, and `genesis` (the genesis instant, Unix seconds) on the genesis activation only | none; `genesis` is set once, at effective epoch 0, and fixes the origin of every hour and epoch |
| `admission_halted` / `admission_resumed` | reason (`security`, `stop_admission`, `policy`), until (hour) | none; no `accepted` while halted |

There is no `cashed_out` event: a Blackjack Cash Out is a `settled` with its cash-out gross.

**Model inputs** (ticket 10, ECONOMY §3.3). The projection derives them from the events
alone: `accepted` adds the book's frozen C to the open hour (rounded down at scale 10¹⁸ per
cent) and keeps the book's capped draw risk (its exact law within the max profit, otherwise
the two-point bound of §3.4 with mean C, or 0 for an unpriced book) under its draw key;
`settled` is the draw and adds its variance and 81-point cumulant to the open hour. Books on
one draw key are one draw: several books use the two-point bound on `[−ΣM, Σg⁺]` with mean
ΣC, each `settled` adding the joint risk of the books drawn so far less what the draw already
added; `voided` takes the C back out.
Applying `hour_closed` h closes every hour after the last closed one (skipped hours as empty
hours), moves e7, e90, p and w, the 720-hour ring, `R_W`, B* and B, and then requires the
event's B, μ̂, `μ̂_slow`, v̂ and band to equal the derived ones. `LedgerState::model_after_hour`
gives steps 4–6 of the same hour end the new B and T. The band's Stalled test reads the
2,160-hour accepted-C history: a queue whose head is ≥ 720 hours older than the hour, with
`180·C(168 h) < 7·C(2,160 h)`. `research/economics/model/sim/buffer_parity.py` writes
`tests/fixtures/economy/buffer-parity.json` from the simulator's own `C2Buffer`, and
`tests/economy_buffer.rs` matches it within 10⁻⁹ on the conservative side.

Capital kinds: `genesis_floor`, `donation`, `note_deposit`, `standby_lend` and
`operator_queue_advance` bring cash from outside into house cash; `note_repay`,
`standby_repay` and `operator_queue_repay` return it; `fund_prefund` and `treasury_prefund`
fill the queue fund and the treasury from outside; `fund_refill` moves treasury → queue
fund; `fund_lend`/`fund_repay` and `treasury_advance`/`treasury_repay` move cash between
those buckets and house cash. Lend and repay kinds track the outstanding advance per class
(fund, treasury, standby, operator queue advance), and note kinds the principal per note; a
repayment never exceeds what is outstanding. `operator_cost_subsidy` records a cost the
operator paid from outside custody.

**Custody projection** (ECONOMY §2, §12 invariant 1). `LedgerState` keeps per-account
available and locked CHIPS and queued winnings per tranche (a tranche claim draws only on
the claimant's own entry in that tranche); `custody` keeps house cash (with R as its permanent part), the
queue fund, treasury CHIPS, outstanding advances, the holder pool (`distribution_credits`:
every holder part paid in, less the distribution claims) and the holder carry inside it
(10⁻¹⁸ cents), and the external-in and external-out totals; `LedgerState::holder_pool`
splits the pool into the accounts' claimable credits, the carry and the dust; `tranches` keeps T_w, P_w and the
pulled part per tranche, from which queue debt (a claim on house cash, not custody) and the
paid-but-unpulled credits derive; `notes` keeps principal per note; `clock` keeps the open
epoch (0 before the first close), the posted m (1.00 before the first close), the index and
the last hour end. After every event:

```
external_in − external_out = Σ available + Σ locked + house cash + treasury + queue fund
                             + holder pool + paid-but-unpulled tranche credits
holder pool · 10¹⁸ = Σ claimable · 10¹⁸ + holder carry + holder dust   (10⁻¹⁸ cents)
```

`accepted`, `finalized` and `voided` must name the open epoch, and `accepted` must carry the posted m
(100 ≤ m ≤ 125). `settled` never queues principal (D67): queued ≤ max(0, gross − stake),
where stake counts added stake, and gross ≤ stake + fees + the frozen max profit. The
semantics of hour ends, closes, the queue, backstops and the boost (tickets 08–17) build on
these shapes.

**The owner** (ticket 08). `owner::Economy` is the one writer: at genesis it records the
EDGE-1 local policy (with the genesis instant), K0 = 500,000, the 60,000 fund prefund and the
19,440 treasury prefund from the operator account (`AccountId(0)`), then opens the player
account with a 1,000 CHIP faucet deposit. Before every command it reads its injected clock and
emits every hour end, and the close after each hour end that ends an epoch, in the D12 order.
Hours and epochs are half-open from g = 00:00 UTC of the genesis date. Event IDs are
`<kind>-<seq>`. The binary's durable log is `$EVOLUTION_ECONOMY_LOG`, else
`$XDG_DATA_HOME/evolution-terminal/economy.jsonl`, else
`~/.local/share/evolution-terminal/economy.jsonl` (`owner::economy_log_path`).

**The payout queue** (ticket 12; ECONOMY §3.5). Each account keeps one entry {owed, claimed}
per tranche, and each tranche T_w, P_w and the pulled part. The owner harvests after every
settlement and at hour end step 1: all house cash pays the head, oldest tranche first, one
`queue_paid` (source `income`) per tranche, so a losing stake retires the head at once. A
tranche is sealed when its hour ends; `Economy::pull` then credits ⌊owed·P_w/T_w⌋ − claimed
as `claimed` from tranche w. `Economy::queue_view` gives the §10 data: per entry the window,
rank (1 = head tranche, plus one per earlier tranche still owed), amount ahead (the unpaid
debt of earlier tranches), owed, due, claimed and claimable; the head tranche's paid and
unpaid amounts and age (seconds since its window opened); total queue debt; and the income
harvested in the current hour and the 23 before it.

**The treasury** (ticket 14; ECONOMY §3.12, D110). At hour end step 2 the owner charges the
hour's cost from its cost stream (by default the modelled 1.5 CHIP an hour; `Economy::with_costs`
injects any other, including zero): the treasury pays what it holds as `cost_paid` (payer
treasury, modelled), and any shortfall is an `operator_cost_subsidy` capital event followed by
a `cost_paid` with payer operator. House cash never moves. The runway is
`18 · max(trailing cost, 108,000 ¢)` (540 days of the larger of the trailing 30-day cost and
the 36 CHIP/day forecast), the trailing window being the open hour and the 719 closed hours
before it, CHIPS costs of both payers. At step 6, only at a healthy hour (queue 0, no note or
advance outstanding, E ≥ A + R; `LedgerState::is_healthy`), `LedgerState::treasury_moves`
refills the queue fund to 60,000 from the spare above the runway (`fund_refill`) and then
sweeps the treasury above runway + ⌈B/2⌉ (`swept`), B being the hour's buffer. The standby
room is max(25,000, sweeps − subsidies) − standby outstanding, never below 0
(`LedgerState::standby_room`); `LedgerState::treasury_view` gives the §10 figures.

**The SOL runway** (CM-08; ECONOMY §3.12 "Two currencies"). The treasury's SOL is kept in
lamports (`Lamports`, a type with no arithmetic against `Cents`) outside custody:
`sol_donated` funds it, a `cost_paid` in SOL with payer treasury draws on it and is refused
when it is short, and an operator's SOL payment is recorded without a capital event (it is
not a COREMINE subsidy and does not move the standby room). SOL costs of both payers fill
their own trailing 720-hour window. `TreasuryView::sol` states the SOL runway: the balance,
the trailing SOL cost, 540 days of it, and the whole days the balance lasts at it (`None`
while there is no SOL cost; no SOL forecast exists). Nothing converts between the two
runways and no price is read (`tests/economy_no_price_input.rs`).

`u128` fields (`Scaled`, the close's `index`) are JSON integers; they are read through
`serde_json::Number` because serde cannot buffer a `u128` inside a tagged event.

**Replay rules.** Applying an envelope is idempotent: a repeat with the same hash is a
duplicate; the same `event_id` with another payload, a second event on a taken `seq`, a
predecessor that is not the head, a payload whose hash does not match, or an event that
breaks a ledger rule is quarantined and changes nothing; a `seq` beyond the head is buffered
until the gap fills. An `event_id` is applied at most once (D66): one that arrives at another
`seq` after it was applied, or reaches the head from the buffer, is quarantined as
`duplicate_event_id`, and of two
buffered envelopes sharing an ID the later `seq` is quarantined at once. Replaying a log from
genesis, from any checkpoint, reordered or with duplicates gives the same state.

**Genesis.** A journal is created with the deployment's `Genesis` (profile, κ and the genesis
policy hash, from `Genesis::of(&Policy)`); the log does not record it, so the opener supplies
it. `accepted` is refused as `QuoteInconsistent` (D64) unless its credit is κ·C for an
earning book with C > 0 and 0 otherwise, its eligibility suits the profile (no
`testnet_only` on mainnet), and its policy hash is the active one: the latest
`policy_activated` effective at the open epoch, or the genesis hash before any. The journal
never loads the quote registry; `QuoteService::verify` re-quotes a sealed quote from its own
terms (`QuoteRequest::from_terms`) where the registry is at hand (admission, replay tests).

**EDGE accumulators** (D63, ECONOMY §2 Units, §3.1 Entitlements). C stays exact inside each
`accepted`. At acceptance each book's κ·C is floored once to an integer count of 10⁻¹⁸
atomic units (`credit_floor`), with the loss below one such unit kept as `credit_dust`; the
account's `pending_credit`, `accumulator` and `coupons` are `u128` counts at that scale and
its finalized raw C a signed `i128` one. Finalization adds `credit_floor` to the accumulator
and issues `⌊accumulator / 10¹⁸⌋ − issued` atomic units, so `issued` always equals
`⌊accumulator / 10¹⁸⌋`. Coupon units are floored the same way.

**EDGE ledger** (ticket 09; D07, D96; ECONOMY §3.10). The atomic units an issue completes
join the account's pending bucket of the open epoch (at most two buckets), and the floored
credit joins that epoch's global total. Applying `epoch_closed` for e first activates epoch
e − 1's total (S = ⌊Σ activated credit / 10¹⁸⌋, never decreasing), then records
`{index_at_close, f_e, S, S_v share, carry}` in `supply.closes`. No close visits an
account: a finalization, a coupon or a claim first settles the account (its eligible units
and then its activated buckets add `units·(I − checkpoint)` exactly to its accrual, in
10⁻¹⁸ cents, and the buckets become eligible with checkpoint I), and
`Economy::edge` / `Journal::edge` settle a copy and return pending buckets, earned,
eligible, claimable distributions (⌊accrued/10¹⁸⌋ − claimed), S and ownership (hundredths of
a basis point, `None` at S = 0) at the head sequence.

**Daily close** (ticket 11; D04, D05, D07, D09, D11, D15, D104; ECONOMY §3.2–§3.4, §11).
`LedgerState::daily_split` computes close step 3 from the projection: with an empty queue,
A by the half rule, the floor A + R, the repayments (notes oldest first, then the fund,
treasury, standby and operator queue advances, each `min(avail, outstanding)`), X, the
treasury part X − ⌊X/2⌋, the holders' ⌊H·S/(S + S_v)⌋ (H from epoch 1,825; 0 at S = 0),
the retained rest (added to R) and the index step with its exact carry; a step that would
overflow the `u128` index refuses the split. Locally payables are 0, because books settle at
the draw. The owner journals the repayments as capital events, then `epoch_closed`, which
the projection re-derives (D81) and applies: activation, A, the custody moves, the index,
then the healthy test (queue 0, nothing owed, E ≥ A + R ⇒ F_anc := A + R) and the funded
floor min(floor, max(funded floor, E)), which hour ends and capital events also update.
`Economy::claim` pays claimable distribution credits into available CHIPS as `claimed`
with source distribution; it refuses a non-positive amount or one above the claimable
credits without journaling anything.

**Underwater boost** (ticket 16; D07, D13, D14, D65, D111; ECONOMY §3.7, §11 close step 6).
A book accepted with credit > 0 asks for its boost base b = ⌊(m − 1)·C·10¹⁸⌋ (sub-atomic);
Σ sums the open epoch's books and a void in the same epoch takes b back out. Close step 6
(`LedgerState::boost_close`) runs the underwater test on the state after the split (armed ∧
(queue > 0 ∨ 2E < funded floor), E = cash − queue), keeps the episode (onset epoch, the
hour-based stall ⌈deficit·24/μ̂_slow⌉, `None` when μ̂_slow = 0; the peak of max(deficit,
queue); the extra allocated; reset at the second consecutive calm close), takes room_e =
min(peak deficit − episode allocation, ⌊S/20⌋ − the last 29 closes' allocations), f_e =
`edge_math::pro_rata(room, Σ)`, allocates ⌈f_e·Σ⌉ and posts m =
`edge_math::posted_multiplier(Û₅⁺, k)` while underwater, Û₅⁺ = `edge_math::unit_value_up`.
A book finalized after its acceptance close adds ⌊f_a·b⌋ to its finalization credit; one
finalized in its own epoch adds b to its bucket's boost base, the close adds ⌊f_a·Σ base⌋
to that epoch's supply total, and the account's next touch issues ⌊f_a·base⌋ into the
bucket. `AccountView::boost` and `EdgeView::boost` count the boost issued.

**Durable log** (D73). `DurableJournal::open(path, genesis)` first validates the complete
header against the trusted Genesis unit and strictly replays every complete envelope.
Any header or replay refusal leaves existing bytes unchanged. After validation, it cuts
a torn trailing line back to the last newline, or writes the correctly bound header into
a missing or empty file, syncs, and reports the repair in an `OpenReport`. A missing path
uses exclusive creation. Callers must exclusively own the log throughout open and use;
the store does not lock out concurrent writers. Append or sync I/O failures retain the
existing uncertain-write contract.

Legacy cent logs may recover an incomplete JSON header with no complete newline. Complete
invalid headers and recognizable foreign headers are refused unchanged even without a
newline; non-cent logs refuse incomplete headers. Generic journals can omit owner genesis
events. `Economy::open` loads its quote configuration and validates owner policy,
`NoGenesis` and `IncompleteGenesis` conditions against the prepared replay before
committing a repair on that same file handle. Refused owner opens preserve existing bytes.

**The adapter contract** (ticket 18, D76, D80). `CasinoApp` owns one `Economy` behind a
shared `adapter::Wallet`; the binary opens the durable log on the system clock, tests pass an
in-memory journal on a `ScriptedClock`. A wired table's `balance` is a view refreshed from the
wallet on every key, tick and frame: the player's available CHIPS minus this table's
reservations. Placing, undoing, clearing, doubling and rebetting move reservations only and
write nothing. Space calls `Wallet::play`, which runs `Economy::submit` (the game's
`validate_book` hook, then quote and `commit`: `refused` `invalid_book` for a book the table
would not settle) and, once accepted, draws with the game's own generator, computes the gross
with its own rules and settles and finalizes in the same call. Until the reveal projects the
round the view hides the CHIPS paid at the draw (`paid_now`, not the gross: queued profit
never reaches available), so the balance never leaks a result. A refusal or an economy error
before acceptance leaves every chip reserved and shows on the status line in red. A failure
inside `settle`, after `accepted`, returns `Play::Unsettled` with a `Payable` (ECONOMY §11
"Payables"): the table drops its reservation (the stake is locked in the open book), reveals
the drawn round, shows the unsettled book in red, and its next Space settles that same book
with `Wallet::settle_payable` instead of committing anything new. Capture replays hold no
wallet, so they draw no chance and emit nothing.

Blackjack and Lightning Blackjack (ticket 22) commit one book per round at the deal
(`Wallet::commit`: every seat's Main, Perfect Pairs and 21+3, or the Lightning Main with its
equal fee, on the unseen shoe). A split, double or insurance is a `stake_added`
(`Wallet::add_stake`) inside the quote's `max_contingent_stake`; a decision that would exceed
it, or the available CHIPS, is disabled with its reason and refused in red. The book settles
(`Wallet::settle`) in the call that fixes its outcome: the deal when the opening cards decide
the round (no Ace up and a dealer natural, or a natural on every hand), otherwise the
decision that ends the players' turn, which completes the dealer's hand at once; a Cash Out
of the last open hand is that decision, so it writes one `settled` with the cash-out gross.
The gross is the table's own results plus, at Lightning, the boost the round redeems
(`Boost::addition`, the rule `Lightning::settle` applies). The dealer animation reveals the
drawn cards one by one and the view hides `paid_now` until it ends. `preview_quote(entry, chip)` and
`preview_book()` quote without committing for the bet-menu rows of ticket 25.

Lightning and Golden Wealth Baccarat (ticket 20) follow the same contract through the shared
`boosted_baccarat` table. Their quote requests carry the public unseen composition (the shoe
less every card seen; the face-down burn stays unseen), and Space reshuffles a short shoe
before it quotes, so the quoted shoe is the shoe the coup is dealt from. Their
`validate_book` hook is `boosted_baccarat::economy::rules`: whole CHIP from 1 CHIP, Player
and Banker 2,000, Tie 250 and each Pair 500 CHIP, every target once; the draw computes the
gross with `rules::pay`, the settlement `settle_book` runs after exactly those checks. The
Tie is disabled in the bet menu as "unavailable at current house capacity" while its live
limit (`Wallet::live_limit`) is below 1 CHIP.

Ticket 23 wires Dream Catcher and Mega Ball. Dream Catcher's Space draws the whole spin
chain (every 2×/7× segment up to the terminal number) inside `Wallet::play`, so one ticket is
one `accepted`, `settled`, `finalized`; continuation spins, automatic or manual, are reveal
only and debit nothing. Its hook is `TargetLimits` over the six numbers ($0.10 step, each
number's maximum); it earns 0 EDGE (cap basis open). Mega Ball's hook
(`mega_ball::economy::rules(cards)`) checks the offered price set, one price per round, the
card count, the 10,000 CHIP round stake (A7), each card's layout and that no card repeats, so
the drawn round's `capped_gross` cannot fail; settlement moves from the reveal into Play,
and the whole multi-card purchase goes to admission: under the two-point bound when the
shared cap cannot bind (`rules::cap_cannot_bind`, ticket 24), else refused at A6 with
"no exact multi-card law (shared cap may bind)" on the status line.

**Shoe games** (ticket 19, D72, D107). Baccarat and Dragon Tiger quote every coup on the
public unseen composition (`Table::unseen`: the fresh shoe minus every card dealt face up
since the shuffle; Baccarat's face-down burns stay in it). The shoe is readied before the
quote (`prepare_coup` / `prepare_round` reshuffle a short shoe there), and the draw only
deals the readied cards (`deal_coup` / `deal_round`), so a reshuffle never happens inside a
draw and the quoted composition is the shoe the coup is dealt from. Baccarat quotes exactly
`Submission.submitted`: Space runs the submission pass on a copy, commits the trimmed book,
and only an accepted book replaces the table; trimmed chips are released, never debited,
and a refusal leaves the whole preview book reserved. Its `validate_book` hook
(`baccarat::economy::BookRules`) accepts a book exactly when the submission pass would leave
it unchanged. Baccarat's view subtracts the reservations on all twelve shoes. Dragon Tiger
quotes a mixed main and tie book as one book on the same two cards. Side bets are
testnet-only: they earn 0 locally and A8 refuses them on the mainnet profile.

**Craps** (ticket 21; D28, D70, D103, D109). `craps::economy::Seat` splits each roll into
books of one horizon: one one-roll book (propositions, the Field and every working place,
lay and hardway bet), one book per new line contract and one per new odds attachment,
committed in that order through `Economy::submit` with the table's `rules()` hook. It draws
the dice once, then settles the one-roll book (an undecided removable leg returns gross =
stake), and settles a contract and its odds book in the roll that resolves them or writes
`contract_advanced` {point, working} for each roll they ride. While a contract is pending
every book of the table shares its draw key, so A3, A5 and A6 count it on every roll. A
refused book's bets come down; if nothing was admitted and no contract is pending, nothing is
rolled and only removable bets that already worked a roll come down. Accepted contracts and
odds are locked (no take-down, no second odds attachment). `App::preview_book()` returns the
quotes of every book the next roll would commit.

**Fixtures.** `tests/fixtures/economy/american-roulette-tracer.jsonl` is produced by
`tests/economy_tracer.rs` through the real adapter: genesis, then a win, a loss, a withdrawal
and a refused book (insufficient balance) through the casino's keyboard. A deliberate
change to quote terms or events regenerates it with
`UPDATE_ECONOMY_FIXTURES=1 cargo test --test economy_tracer`; the Python test
`research/economics/model/sim/tests/test_fixture_log.py` then replays it, re-derives every
quoted C from `wager-params-v2.json`, tracks available CHIPS and checks every payload hash.

## Admission

`Economy::commit` runs `admission::decide` against the state just before the book (ECONOMY
§3.4; ticket 13), in this order: the quote (`confirm` against the request, then `verify`
from its own terms: `stale_quote`, `quote_overflow`, `invalid_book`), `admission_halted`, A7's
table maxima (the game's `validate_book` hook through `commit_validated`, which also gives
`below_minimum_stake` and `invalid_book`, and the 10,000 CHIP Mega Ball round stake),
`insufficient_balance`, then A1, A2, A3, A4, A5, A6 and, on the mainnet profile, A8. The first
failure is written as `refused` with its live limit; otherwise `accepted` carries the room left
under A1–A6.

- **K** = max(25,000, E + ⌊3·`μ̂_slow`⌋) in cents (`LedgerState::capacity`); A2's base is K
  when the hour started (after genesis, each `hour_closed` and each `epoch_closed`). A table
  is a game (D53). A book is open from `accepted` to `settled` or `voided`; a void in its
  acceptance hour gives its max profit back to the hour's A2 total.
- **Draws.** A draw's members are the open books with the candidate's draw key, plus the
  candidate. One book uses its exact law; several use their exact joint law when their legs
  re-quote as one uncapped book on one table state, otherwise the two-point bound on
  `[−ΣM, Σg⁺]` with mean ΣC. A book without an exact law uses the two-point bound with its C,
  or for an unpriced book its §4 estimate (each leg's C or stake × the row's edge: its
  `edge_exact`, or the decimal estimate of a policy-estimate row read exactly). A Mega Ball
  book of several cards whose shared cap can bind is refused at A6.
- **Live limits.** A1–A6 refusals carry the largest stake the book's largest leg could take
  alone on the draw under that rule; A7 the maximum; A8 0. `Economy::live_limit` gives a target's largest stake under A1, A2, A5, A6 and
  A7 and the binding rule, or `Unavailable` below the game's minimum stake (D22).
- **Forced books.** `Economy::commit_forced` (local profile only) skips A1–A8, as the
  simulator's forced win does, so tests can reach a queue; its `accepted` has no margins.
- **Replay** (invariant 8): `admission::decide` is a pure function of the journal state, the
  quote service and the request, so replaying a request log reproduces every verdict and
  margin (`tests/economy_admission.rs`).
- **Independent onchain reference.** `admission::decide_independent` and
  `Economy::commit_independent_validated` sum per-book means, variances and cumulants for
  independent player/sequence seeds sharing a beacon target. The terminal uses the shared
  draw APIs above. Reference request envelopes carry
  `dependence: "independent_player_sequence"` and their replay selects this same API;
  numeric refusal limits use those same independent factors. The 1,200-request log in
  `tests/onchain_admission_log.rs` uses four wallets per target, mixed books and boundary
  probes; the LiteSVM differential replays it against the release ELF. At a declared atomic
  unit, `Economy::commit_independent_american` is the same independent entry under the
  atomic American table rules, freezing no chance; it generates the six-decimal funded log
  (`onchain/tests/vectors/funded-admission-differential-6dp.jsonl`) that the differential
  replays on a COREMINE mint (CM-82).

## Quotes

`QuoteService::quote(&QuoteRequest)` returns a sealed `Quote` whose `id` is the digest of
its terms: game, legs (family, ledger instance, law row, stake, fee, exact C, max profit,
horizon), stake, the maximum contingent stake the price covers (per Blackjack Main
7·Main + ⌊Main/2⌋: three splits to four hands, a double on each and insurance; per Lightning
Blackjack Main Main + ⌊Main/2⌋: one split or one double and insurance; zero for every other
family), exact book C (the signed sum of the legs, never clamped), stake and
all-in rates,
max profit (joint where the joint law is modelled, otherwise the sum of leg maxima), draw law
ID, model ID, law hash (digest of every law row and conditional law used), decision policy, policy hash,
information state (remaining shoe, Craps point), payout/rounding/cap policy, eligibility,
credit (κ·C or 0) and per-draw moments with the exact law. `QuoteService::confirm` refuses a
quote whose terms no longer reproduce (a dealt card, a changed weight or policy), and
`QuoteService::verify` does the same with the request rebuilt from the quote's own terms
(the Baccarat commission mode is read from its law rows). A book has
one horizon (`MixedHorizons` otherwise) and a resolved-life Craps contract is a book of its
own. `QuoteService::quote_valid` first runs the game's `ValidateBook::validate_book` hook
(stake quantum, minimum and maximum, A7 table maxima, Mega Ball prices); a failure is
`QuoteError::InvalidBook`, refused as `invalid_book`. `tests/economy_quote_settle_parity.rs`
checks every quote leg's net against each game's own settle function.

Sources are embedded at compile time: `research/economics/wager-ledger.json` (the roster),
`research/economics/model/inputs/wager-params-v2.json` (exact laws behind the ECONOMY §4 par
sheets) and `research/economics/models/mega_ball.json` (capped single-card edges). Attached
Craps odds use the families `TakeOdds` and `LayOdds` with the point as instance.

| Family | Price | EDGE (mainnet) |
| --- | --- | --- |
| American Roulette, XXXtreme (authored straights) | exact rows, floor per leg | earns |
| Craps line contracts | exact rows over the resolved life, one contract per book | earns |
| Craps props, place, lay, hardways | one roll on the shared 36-dice space (N = 1; removable bets wait at par) | earns |
| Craps odds | exact rows with cent truncation | earns only where C > 0 |
| Baccarat / Dragon Tiger mains | exact remaining-shoe class law | earns |
| Lightning / Golden mains and Tie | authored rows, fresh shoe only; Σ ⌊stake × capped profit multiple⌋ within the cap | earns |
| Mega Ball | per card while the return cap cannot bind; tabulated capped single card | earns |
| Blackjack main | unpriced (policy estimate) | not offered for value (testnet only) |
| Dream Catcher | exact rows up to 25 CHIP | no EDGE (cap basis open) |
| Shoe side bets, Lightning Blackjack | as available | not offered for value (testnet only) |

Open (reported in the issues): Lightning and Golden Wealth mains and the shoe side bets have
no remaining-shoe law yet, so they are unpriced after the first coup of a shoe; capped
multi-leg books (boosted Baccarat, Mega Ball) are unpriced when the cap can bind. Exact joint
laws exist for single legs and for American Roulette, XXXtreme (pocket × authored multiplier
class), one-roll Craps and Baccarat or Dragon Tiger main books; other multi-leg books report
`joint_law_not_modelled` (admission's two-point bound; for Mega Ball, several cards the
shared cap cannot bind, C = Σ price × the exact capped edge of `mega_ball.json`), and Mega
Ball books of several cards the cap can bind, or a single capped card,
`multi_card_bound_open` (refused at A6). The variance is `exact`, or, when `μ²` leaves
`i128` (a single Mega Ball card), the `upper_bound` `E[net²] − ⌊|μ|⌋²`, which exceeds it by
less than `2|μ| + 1` cents²; a law whose second moment leaves `i128` is `overflow`.
