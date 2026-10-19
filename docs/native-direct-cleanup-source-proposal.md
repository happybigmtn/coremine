# Direct cleanup composition — source candidate, 2026-10-18

Baseline: `c1628f75c4441a84e67132c618f65b21e459c6de`.
This mining-currency candidate is **UNRUN**: no compiler, formatter, tests,
SVM, signing, RPC or other target execution was performed in its source-only
phase. Independent affected Standards and funds/spec reviews are required.

`NativeClientOptions.cleanupMode = "atomic-direct-v1"` opts a direct zero-tip
journey into one post-collection cleanup transaction. Omitted or `independent`
retains the existing route. Paid tips and aggregate roots are refused for this
option; their distinct expiry, shared-root and refund rules remain unchanged.
The option changes submission policy, not the immutable mining statement or
checkpoint format. An existing pending transaction is always reconciled first,
even when the caller changes its cleanup policy after restart.

`submitDirectCleanup` reads the progress, collected claim and direct commitment
at finalized commitment with a monotonic context fence. All three must still
exist, match the journey, and pass their original expiry/refund requirements.
Each existing close instruction receives its own immediately adjacent
same-currency `checkEpochAdvance`. The transaction uses the existing measured-CU,
priority-cap, packet-limit, unsigned-simulation and fsynced signed-wire journal.
Successful completion records one `close-direct-v1` action. It does not invent
three successful transaction records.

An unsigned `SimulationRefused` selects the original first independent closure.
That route retains its existing automatic-advance fallback. Partially closed
journeys also use the independent route. An RPC error, signed pending wire or
finalized transaction failure never authorizes clearing/replacing the journal.
Finalized failures continue to stop for explicit diagnosis. No program handler,
IDL, account layout, verifier, proof/work, minting, reward or supply rule changes.

The bundle is atomic. It does **not** implement section 3.8 independent batch-item
failure isolation: a failed close rolls back all closes in that transaction.
The required native batch family remains open. The independent route stays
available; a racing bundle can incur a failed-attempt fee, which must be counted.

## Unrun acceptance sources

Four added `direct_cleanup_*` tests in the existing owned-SVM `native_client`
transport cover Classic and Token Extensions, each with the unchanged full
RSA2048/64-round proof and actual miner. The atomic cases require one journaled
cleanup, lost committed reply followed by SIGKILL/restart, no duplicate effect,
the original token/supply/count results, and 102 rather than 104 successful sends
including the same three setup sends. The unsigned-refusal cases require the
old three independent closures, including a crash after their first committed
closure, with the original 104-send count.

`cleanup-controls` builds an actual wrong-refund second close. Its test handler
executes the signed transaction in a genuine fork of the already-collected bank:
the required refusal is at instruction 5 after the first close was invoked.
Every nonpayer account's data/owner/rent must be unchanged, and the payer debit
must equal the failure fee. This failed fork's fees are reported separately from
the successful journey, not silently counted as free or as a live-bank send.
The fallback control reuses that real refusal through the client simulation
seam; it makes no claim that the program accepted the wrong-refund bundle.

Deferred commands, requiring separately eligible local validation:

```
cd solana
node_modules/.bin/tsc --noEmit
cargo +1.97.1 test --offline --locked -p solana --test native_client direct_cleanup_ -- --nocapture
cargo +1.97.1 test --offline --locked -p solana --test native_client -- --nocapture
node --import tsx --test tests/transactions.test.ts
```

Use the canonical heavy slot and pinned cached dependencies. Compilation and
runtime/ABI compatibility are unverified. The packet/CU/fee/rent outcomes and
fault controls must genuinely pass before any cost claim. The old direct Classic
cleanup receipts returned 15,199,360 lamports and consumed 15,000 fee lamports;
a 10,000-local-lamport reduction is a target, **not a measured saving**. Compare
both Token programs' complete claim and epoch costs, signatures, failed/recovery
attempts, setup, persistent allocation and peak refundable capital separately.
No peak-capital saving or live fee/inclusion/timing result is asserted.

The original usage/cyber refusals and specific `123`/`238`/`SERVER`/`211` holds
remain. This candidate grants no continuous worker, external/live RPC, native
experiment/window replay, real key/funds, public deployment or remote action.
Native EVM, real Anchor-v2 Solana and conserved shared-supply delivery remain
required. EVM modexp scratch work is a separate subsequent candidate.
