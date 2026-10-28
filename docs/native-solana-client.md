# Native Solana miner and client

The client uses pinned `@anchor-lang/core@2.0.0-rc.2` and Solana Kit 8.3.0 with
an IDL generated from the actual native program. It operates on one already seeded
currency/epoch/recipient statement. The native GMP miner performs the sequential
work and builds the real proof; the client records the commitment, releases proof
data only after matching finalized-boundary observations, uploads and advances
all 64 primality witnesses plus RSA2048 verification, admits the claim, collects
after the fixed proof deadline and optionally recovers progress/claim/commit rent.

## Build and exercise the client

From the repository root:

```
uv sync --frozen
make -C perp_miner
npm --prefix solana ci --ignore-scripts
npm --prefix solana run check
npm --prefix solana test
cargo build-sbf --arch v2 --manifest-path solana/programs/solana/Cargo.toml --sbf-out-dir solana/target/deploy
cargo +1.97.1 test --manifest-path solana/Cargo.toml --test native_client -- --nocapture
```

The integration test sends actual Kit-signed wire transactions to a persistent
local SVM through an IPC adapter. Currency, epoch, seed, commitment, proof progress
and claim state are created by real instruction handlers. It restarts separate
Node processes after commitment and partial upload, kills the submitting process
with SIGKILL after a transaction commits but before the response is accepted, then
reconciles the saved signature before continuing. Kernel file locks exclude a second
worker on the same journey, while independent journey directories do not contend.
The final restart after state closure produces no further transactions or mint.
A fresh worker presented with the expired closed epoch refuses to mine it.

The test checks exactly 104 committed transactions: three shared setup transactions
plus 101 commitment/proof/admission/collection/closure submissions. Of those 101,
89 advance proof progress; begin and five uploads bring the proof path to 95;
commitment, admission and collection bring it to 98; three account closures bring
it to 101. The actual token account and token mint both contain 5 minor units, matching
the cumulative mining counter and one collected claim. Simulation requests and
failed/lost RPC responses are not counted as committed transactions.

The current tests control local Clock/SlotHashes and use a public-factor modulus
and short work length. They do **not** qualify the example 14-second proof window
for live operation. No local SVM elapsed time is a network latency or throughput
measurement. The client refuses further proof work once it observes the unchanged
deadline; it never changes deployment windows or substitutes a signer for proof
verification.

The initial client requires a POSIX host with `flock`, Node>=22.12 and the native
miner's GMP/compiler prerequisites. `flock` locks an inherited descriptor whose
open-file description is shared by the parent and an active C computation. Parent
SIGKILL closes only its own copy; a surviving C child retains the lease until its
completion, so restart cannot race that child's saved-value writes.
It does not rely on unsafe stale-PID-file deletion or a shared process-global lock.
Original failed checks and corrected controls are retained with the client evidence.

## Mine with the worker command

`solana/client/worker.ts` is the Solana mining entrypoint: one command and one
config file mine epoch after epoch from a state root (start or seed the epoch when
due, commitment, proof, collection and rent cleanup), with the user's own keypair
and endpoints and no coordinator or hosted service. From `solana/`:

```sh
npm --silent run worker -- start --config /absolute/private/worker.json
npm --silent run worker -- resume --config /absolute/private/worker.json
npm --silent run worker -- status --config /absolute/private/worker.json
npm --silent run worker -- stop --config /absolute/private/worker.json
```

```json
{
  "version": 1,
  "rpcUrls": ["https://rpc-one.example", "https://rpc-two.example"],
  "keypairPath": "id.json",
  "currency": "<currency address>",
  "recipient": "<reward recipient address>",
  "deploymentManifest": "deployment.json",
  "budget": { "maximumFeeLamports": "100000", "maximumRentLamports": "100000000",
    "reserveLamports": "1000000", "maximumPriorityMicroLamports": "0" },
  "minerExecutable": "../perp_miner/build/perp-miner",
  "stateRoot": "state",
  "pollIntervalMs": "2000",
  "epochLimit": "10"
}
```

(`--silent` keeps npm's banner off stdout, which carries only the JSON document;
`node --import tsx client/worker.ts start --config <file>` is equivalent.)
Relative paths resolve against the config file's directory. Numbers are canonical
unsigned decimal strings; `pollIntervalMs`, `epochLimit` (stop once this many
epochs of the state root have finished; absent, mine until stopped) and
`requestBudget` (`{ "requests": "100", "intervalMs": "10000" }`: at most that many RPC
requests per interval over both endpoints, a request beyond it waits; a transport's own
retries of a busy answer follow the endpoint's Retry-After instead; absent, unpaced) are
optional. The run's request count is reported as `rpcRequests` in the final status document
and on each `epoch_finished` line. The keypair is a Solana CLI
64-byte JSON array file that must be a regular file owned by the user with mode
0600 or stricter. The optional public `payer` must equal that keypair's address on `start` and
`resume`; `quote` uses it to select worker history and helper quota without reading the keypair.
The deployment manifest is the `admission` object printed by
`npm run prepare:deployment` plus the trusted executable `programs` pins
(`NativeDeploymentAdmissionV1`); its currency must be the configured one. The two
RPC URLs must be distinct: the first carries reads and submissions, both supply the
finalized boundary and admission observations.

Before anything is signed the worker refuses, with one JSON document
`{"status":"refused","reason":...}`, each failed preflight check. The exit code is 1
for the two refusals that waiting cures (`rpc_unavailable` and `state_root_locked`), so
systemd restarts the worker. It is 2 for every other refusal, which stays stopped until an
operator looks (`workerExitCode` in `client/worker.ts`):

| `reason` | Check |
| --- | --- |
| `invalid_arguments`, `invalid_config` | the command line and config shape |
| `keypair_permissions`, `invalid_keypair` | a private, readable 64-byte keypair file |
| `signer_not_possessed` | the private key produces the file's public key |
| `miner_unavailable`, `state_root_unsafe` | an executable miner; a private (0700) state root or a parent to create it in |
| `no_worker_state` | `resume` only: the state root holds a worker state left by an earlier `start` |
| `state_root_mismatch`, `invalid_worker_state` | an existing worker state was made for this currency, payer, recipient, deployment manifest and budget, and is well formed |
| `state_root_locked` | no other live worker holds the state root (a kernel `flock`, released when its holder exits, even on SIGKILL) |
| `invalid_deployment_manifest` | a version 1 manifest pinning the configured currency |
| `rpc_unavailable`, `rpc_genesis_disagrees`, `genesis_mismatch` | both endpoints answer for the manifest's chain |
| `deployment_not_admitted` | finalized program, Gate, mint and currency state match the manifest's pins on both endpoints |
| `fee_cap_exceeded` | the chain's fee for a one-signer transaction at the full compute limit and the priority cap is within `maximumFeeLamports` |
| `insufficient_funds` | the payer holds `103 × maximumFeeLamports + maximumRentLamports + reserveLamports`: one epoch's transactions at the fee cap (101, or 103 when the atomic cleanup falls back to three closes; `client/native-constants.ts` derives the count from the IDL's proof constants), the rent cap and the reserve |

The per-transaction fee, rent and reserve checks of the mining budget still apply
to every later submission, and the fee cap and funds checks above are repeated
before each new epoch's journey opens. While they fail, the worker writes a
`refusing` line on stderr, finishes its open journeys and opens no new one; it
opens the next one as soon as the check passes again (for example after a top-up),
and when no journey is left open it exits 2 with `"status":"refused"` and that
reason. A journey transaction that the fee cap or the funds do not allow (an exact
fee above `maximumFeeLamports`, or a balance below the fee, the refundable rent and
the reserve) ends the run at once with exit 2, `"status":"refused"`,
`fee_cap_exceeded` or `insufficient_funds` and the `journey`: nothing was signed,
and `resume` continues that journey once the budget or the balance allows it. Each epoch is mined in its own journey directory,
`<stateRoot>/journeys/0001`, `0002`, ..., whose journals make every step durable and
idempotent. Journeys overlap: once the newest one has its proof admitted and only
waits for the proof deadline to collect, the next epoch's journey opens, so the
worker can mine consecutive epochs (a sequential worker would miss the next epoch's
commitment window while it waited to collect). `<stateRoot>/worker-state-v1.json`
records the open journeys and every finished one; it changes only when a journey
opens or finishes. A worker killed at any point is restarted with `resume` (or
`start`): it reopens every open journey where its journals stopped, without
re-sending a transaction or skipping a claim, and continues. An epoch that ended
before its claim was collected (for example after a long outage) is recorded as
`expired` and mining moves on.

Mining reports progress as JSON lines on stderr (`progress`, `retry`, and
`epoch_finished` per finished journey) and ends with one JSON document on stdout:
exit 0 with `"status":"stopped","reason":"epoch_limit_reached"` and the `epochs`
list (`journey`, `epoch`, `epochNumber`, `outcome` of `collected` or `expired`); exit
2 with `"status":"paused"` when journey control paused an open journey (a restart cannot
resume it); or exit 1
with `"status":"failed","reason":"mining_failed"` after ten consecutive failed steps
of one journey (each step rereads chain state and its journal, so a transient
observation is retried and a retained failure ends the run); exit 2 with a
budget refusal as above; or exit 0 with `"status":"stopped","reason":"stop_requested"`
after a stop. Every result after preflight also lists the open journeys (`active`).

`stop` asks the worker holding the state root to stop and returns once it has
exited: exit 0 with `"status":"stopped"` and `"reason":"stop_requested"`, or
`"not_running"` when no worker holds it (nothing is created). It writes
`<stateRoot>/stop-request-v1.json`, which the worker polls; SIGTERM or SIGINT to the
worker has the same effect. The worker finishes the step in progress, terminates a
running native miner (the miner leads its own process group, and the whole group
is ended and waited for, so nothing holding a journey's lease outlives the worker),
and exits; `start` or `resume` later continues every open journey. A new start
clears a stop request left for an earlier worker. If the worker has not exited
within two minutes, `stop` exits 1 with `"reason":"stop_timeout"` and leaves the
request in place.

`status` reports on the state root whether or not a worker runs (it reads, and never
changes, the worker state and journals; it refuses `no_worker_state` before a first
start). It needs the keypair and manifest to check the state root's binding. Exit 0
with one JSON document: `status` (`running` while a worker holds the state root,
otherwise `stopped`); `currentEpoch` (the newest open journey, or null) and `active`,
each with `journey`, `epoch`, `epochNumber`, committed `transactions`,
`failedTransactions`, `feeLamports`, whether a transaction is `pending` and its
`pendingSignatures` (sent, not yet journaled; it may have landed); `epochs` as
above; `totals` with `epochsCollected`, `epochsExpired`, committed `transactions`
(journal actions), `failedTransactions` (transactions that landed and failed, for example
just after an epoch boundary, and were retried), `feeLamports` (the exact quoted fee of
every landed transaction, failed ones included, recorded in the journals) and
`rewardTokens` (each collected epoch's finalized `budget / count`). Anyone may close a
fully collected epoch's account; when one is gone `rewardTokens` is left out and
`rewardsUnavailable` lists those epoch numbers instead;
and `budget` with the payer's finalized `balanceLamports`, `reserveLamports`,
`budgetLeftLamports` (balance above the reserve), `epochRequirementLamports` and
`newEpochFunded`. When the first RPC endpoint does not answer, whichever of
`rewardTokens` and `budget` it could not give is left out and `chainError` says why. While an idle state root is read, `status`
holds its lock for a moment, so a `start` at that instant refuses `state_root_locked`.

The simulator test runs the actual command as a separate process against two local
HTTP JSON-RPC URLs served from the owned LiteSVM bank, after the founder deploys the
offline-prepared v3 instruction. The test plays the cluster clock only: it produces
the starting block and moves time to each epoch's commitment and proof deadlines,
from chain state and the worker's own records. It checks each chain-dependent
refusal sends and simulates nothing and creates no state root. Then, with
`epochLimit` 2, it SIGKILLs the worker in the middle of the first epoch's proof and
restarts it with `resume`; makes the HTTP endpoint quote a fee above the cap, so the
worker refuses the journey's next transaction (`fee_cap_exceeded`) and exits, and
resumes it; makes the endpoint report a payer balance enough for the open journey
but not for a new epoch, and checks that the running worker refuses
(`insufficient_funds`) and opens no second journey while `status` reports it running
with `newEpochFunded` false, then restores the balance; holds the second epoch's
native miner in a wrapper and stops the worker once with SIGTERM and once with the
`stop` command, checking each time that the wrapper and its child have exited and
every journey lease is free, then continues with `start`. It checks that epochs 1
and 2 are both collected (the
second epoch was started and seeded by the protocol's required advance in the first
journey's first transaction after its commitment deadline). Every transaction the
run committed is exactly one journal action, none repeats, and each epoch has
exactly one claim. Rewards, fees and rent reconcile exactly: the recipient's token
account, the mint supply and `minedTotal` all equal two epoch budgets; the fees
equal 5000 lamports per committed transaction; and the payer's debit equals those
fees plus the rent still held in the epoch accounts the run started and the
recipient's token account (every commitment, proof and claim account was closed
back to the payer). `status` then reports the same totals: the committed
transactions, the ledger's fees, the minted rewards and the payer's balance. A
further `resume` of the finished state root sends nothing.
Both token programs:

```
cargo +1.97.1 test --manifest-path solana/Cargo.toml --test native_client native_worker_ -- --nocapture
```

The local-input refusals, argument errors, `stop` with no worker and `status`
without worker state are in `npm --prefix solana test` (`tests/worker.test.ts`). These local results use a public-factor modulus and
short windows; they authorize no public deployment or signing.

## Smoke-test the worker on a local validator

The simulator plays the cluster clock. This smoke test runs the same worker command
against a real `solana-test-validator` instead: real slots, SlotHashes, Clock and
finality. One command does the whole run and tears the validator down:

```sh
make -C perp_miner                       # the native miner
# solana/target/deploy/solana.so and coremine_token_gate.so must be built (see above)
cd solana
npm --silent run smoke:validator                # one epoch, about 17 minutes
npm --silent run smoke:validator -- --epochs 2  # two epochs
```

Prerequisites: the Agave release's `solana-test-validator` on `PATH` or in
`~/.local/share/solana/install/active_release/bin` (tested with 4.3.0), the two built
programs, the built miner and `npm ci`. Missing ones refuse at once with exit 2 and
`"status":"refused"` (`validator_unavailable`, `program_unavailable`,
`miner_unavailable`, `invalid_arguments`), before anything starts.

The command:

1. creates a private work directory (default `solana/target/local-validator-smoke/<time>`,
   or `--work-dir DIR`) with a fresh payer keypair (also the founder and the validator's
   genesis mint account) and a fresh reward recipient;
2. starts a validator bound to 127.0.0.1 on a free block of 40 ports, with `--ticks-per-slot 16`
   (about 110 ms slots, so a finalized dependency takes about 4 s instead of 13 s;
   `--ticks-per-slot 64` gives the default slot time) and the mining and Gate programs
   installed at genesis from `target/deploy` with the validator's `none` upgrade authority
   (which it stores as the system program address);
3. prepares the currency offline with `prepareNativeDeployment` (the example profile with a
   60 s work window, a 900 s proof window, T = 1000 squarings and declared window budgets
   that fit them, including 8 s per finalized proof dependency), and the founder signs and sends that one `create_currency_v3`
   instruction;
4. writes the deployment manifest: the prepared `admission` block, the mining and Gate pins
   rebuilt from the local `.so` files, and the token and associated-token program pins
   recorded from the validator it just launched (the release's bundled programs);
5. runs `worker.ts start` with two URLs for the one validator (`127.0.0.1` and `localhost`)
   and `epochLimit` set to `--epochs`, then `worker.ts status`;
6. reconciles against finalized chain state, stops the validator and deletes its ledger
   (`--keep-ledger` keeps it).

It prints one JSON document with `"status":"passed"` (exit 0) only when every check holds:
the requested epochs are collected (each epoch's `collectedCount` equals its `count`); the
recipient's token balance, the mint supply and `minedTotal` all equal the rewards
(`budget / count` per collected epoch), which equal `status`'s `rewardTokens`; the fees of
every transaction the payer signed after the deployment, read back with `getTransaction`,
equal `status`'s `feeLamports`, and the numbers that succeeded and failed equal its
`transactions` and `failedTransactions` (the validator purges its oldest slots after about 20 minutes at 16 ticks per slot,
so this history is read every 20 s while the worker runs, and once after); the payer's debit equals those fees plus the rent still held in the epoch accounts
the run started and the recipient's token account; and `status`'s balance is the chain's.
Otherwise it exits 1 with `"status":"failed"` and the reason (`worker_did_not_finish` with
the worker's own document, `reconciliation_failed` with the `checks`, or `smoke_failed`).
Progress goes to stderr as `smoke` lines; the work directory keeps `worker.log` (the
worker's progress lines), `validator.out`, the deployment artifact, the manifest, the
config and the state root. The keys are throwaway local keys.

Runs on 2026-10-19 (Agave 4.3.0, 16 ticks per slot), with no retried step:

| Run | Result | Transactions | Fees (lamports) | Epochs started | Rent held (lamports) |
| --- | --- | --- | --- | --- | --- |
| `--epochs 2`, 900 s proof window | passed in 1619 s | 203 | 1015000 | 22 | 63287280 |
| 1 epoch, 600 s proof window (earlier setting) | passed in 684 s | 103 | 515000 | 9 | 27095280 |

In the two-epoch run the second journey opened when the first one's proof was admitted
and mined epoch 11, the epoch open at that moment (it seeded it itself). The 96 proof-phase
submissions took about 9.7 minutes per epoch (about 6 s per finalized dependency), so the
earlier 600 s proof window left about one minute of margin, and less under load; the
default is now 900 s. Two observations from the real clock that the simulator does not
show: the protocol's required advance made the worker's own proof transactions start a
new epoch after each 60 s commitment deadline, so many more epochs were started than
mined, each holding its rent; and the atomic `close-direct-v1` cleanup was refused in
simulation in two of the three journeys, so the worker fell back to three separate
closes, two transactions more than the 101 that the funds check then budgeted per epoch
(it now budgets 103). An
earlier two-epoch run collected both epochs but failed reconciliation because the
validator had purged the first epoch's transactions before they were read; the history
is now read while the worker runs. None of this qualifies any window or cost for a public
network.

## Embedding

`solana/client/native-client.ts` exports `NativeMiningClient.open(options)` and
`tick()`. Callers supply actual Kit RPC objects, a Kit transaction signer, two
separately identified boundary providers, the currency/epoch/recipient addresses,
a private state directory, native miner executable and a priority-fee cap. The
module itself reads no private key file and prints no private proof or signer.
The caller owns endpoint selection and signer provisioning. Distinct configured
provider identities are a requirement, not proof of organizational independence;
the two local test transports deliberately observe one synthetic SVM bank.

The client checks the RPC genesis against the currency's immutable 32-byte genesis
domain. It binds the checkpoint to the program, immutable configuration, epoch,
seed, recipient and payer. Operational counters are excluded from that binding so
other miners and a later collection do not invalidate a legitimate restart.
Each tick rereads onchain state instead of assuming that a local receipt remains
canonical. Collection is observed at finalized commitment before its durable
completion marker permits rent cleanup.

Rent cleanup (`recoverRent`) climbs one ladder, `client/cleanup.ts`, for every journey kind
(direct, paid tip, PDA paid tip, aggregate, and aggregate with either tip). It answers the
next close from the journey's kind, the accounts it still holds (read together at the
journal's fence) and the Clock, one close per transaction, in the order root path, proof
progress, tip terms, claim, root or commitment, PDA pre-work receipt. Proof progress closes
at any time; root path, root and commitment once the proof window is over (ADR 0002); tip
terms and claim once collected and the window is over; the pre-work receipt only strictly
after the proof deadline (ADR 0001), the journey reporting `waiting-finality` until then. A
collected journey ends `closed`; an expired one (no claim admitted in its windows, including
one that missed its commit window) climbs the same ladder, holding no claim or tip terms, and
ends `expired`, so expired paid-tip, PDA and aggregate journeys no longer leave their rent
locked. The atomic direct cleanup (`atomic-direct-v1`) takes the ladder's eligibility and
order for its one transaction.

Anyone may close an epoch's account once every claim is collected and its proof deadline has
passed. A journey whose epoch was closed is finished, not refused: the closed-epoch predicate
(`epochClosedV1`, the program's `lifecycle::epoch_closed`) holds when the epoch number is
positive and at most the currency's latest epoch and its canonical PDA holds no Mine-owned
`NativeEpoch` (absent, or a System-owned account left by lamports sent to the address). The
selection then opens the journey from its recorded epoch number and seed; the journey
reconciles a pending transaction without resending it, climbs the cleanup ladder (the proof
deadline coming from the accounts it holds) and ends `closed` once collected or `expired`. An
absent latest epoch (an inconsistent or lagging read), or an uncollected claim under a closed epoch, refuses as an inconsistent
chain.

The journal is fsynced before a prepared signed transaction is sent. A lost response
keeps its exact signature and bytes. Restart queries that signature and may resend
the same wire. The journal remains pending through provisional confirmation and
fork rollback; only finalized success completes an action. A replacement is not
signed until the old lifetime has expired at finalized block height. The caller
then rereads state before choosing the next checked sequence or action. Finalized
failures are retained in the checkpoint, with one exception for mining journeys.
Each mining transaction carries a check/advance prefix built for one latest
epoch, and its signed bytes may land after a deadline or another caller moved
that epoch. When the failing top-level instruction is this program's
`check_epoch_advance` or `advance_epoch` prefix with `WrongDomain` (6007) or
`EpochAdvanceRequired` (6017), the atomic failure changed nothing but the fee.
The journal then drops that signature like an expired one, retains the failure
slot as its read fence, and the next tick rereads state before signing a
replacement. Checkpoints that already retain such a failure are not rewritten.
An epoch start or seed that lands second to another miner's (`start_epoch` with the
system program's `AccountAlreadyInUse`, `WrongDomain` or `WrongWindow`; `fix_seed` with
`WrongDomain`, `WrongWindow` or `SeedUnavailable`) is dropped the same way.

`client/refusals.ts` owns this classification for simulated and landed failures alike.
It names every refusal by the failing instruction's IDL name and the error's name, from
the exact instruction list the transaction compiled (compute budget included) or from the
signed wire, never from an instruction's position, and maps it to one reaction: `reread`
(landed lost race or stale prefix), `advance` (a simulated `check_epoch_advance` refusing
with `EpochAdvanceRequired`: the same action is rebuilt with `advance_epoch`, or for a PDA
admission the advance is sent alone), `wait-starting-hash` (a simulated `fix_seed` with
`SeedUnavailable`), `lost-race` (a simulated start or seed with a lost-race error, a race
only when the confirmed chain shows the other miner's step) or `keep`. `SimulationRefused`
carries the named refusal and its reaction; the reconcile tool labels transactions with the
same decoder.
Both finalized-success receipts and finalized expiry observations persist a
monotonic slot fence with the journal update. Account and Clock reads request
`minContextSlot` at that durable fence, including after restart, so a lagging RPC
pool member must catch up or refuse before a replacement upload can be prepared.
Expiry height and slot come from one finalized `getEpochInfo` bank observation.

Every instruction is simulated with unsigned wire bytes and signature verification
disabled, so the simulation endpoint receives no broadcastable authorization.
The final measured transaction is signed only after simulation succeeds. Every
instruction is given 10% measured compute headroom and refused if
that exceeds the transaction's 1.4-million limit. Priority fees use the recent 75th
percentile for the actual writable accounts, capped by the configured maximum.
No fee estimate guarantees inclusion. Checkpoints and saved values use owner-only
files/directories; unsafe links or broad directory permissions are refused by the
client. The separate arithmetic CLI's treatment of pre-existing directories is
documented in `perp_miner/README.md`.

The npm lock retains the required Anchor/Kit versions. A pinned TOML 4.2.0 override
repairs advisories in Anchor's transitive parser; a focused test checks the actual
Anchor configuration parse API. The original audit reported two high findings;
the corrected lock audit reports zero. This does not constitute independent review.

## Local journey pause, resume and status

`solana/client/checkpoint.ts` exports
`controlNativeJourneyV1({ directory, binding, kind, action })`. Its configured
TypeScript check and eleven local filesystem/API controls passed in the
[retained validation](../evidence/agent/native-journey-control-validation/outcome.md).
This is a finite local checkpoint operation; the complete durable agent entrypoint
remains unaccepted.

The caller supplies an existing private journey directory, the exact lowercase
64-hex immutable checkpoint binding, and one of `direct`, `paid-tip`,
`pda-paid-tip` or `aggregate`. The operation checks the corresponding existing
filename/version/kind and takes the same kernel lease used by `tick()` and C
computation. It refuses unsafe ownership, permissions, links, missing checkpoints,
wrong bindings and a busy journey. It does not create a bootstrap journey, select
an epoch or verify deployment admission. Paid authorization fields remain intact;
the ordinary `open()` validation still applies when embedding the client.

`action: "pause"` durably stores an optional boolean marker. An otherwise valid
`tick()` returns `"paused"` before pending reconciliation, chain reads, computation,
transaction signing or submission. Retained transaction failures still throw.
The operation cannot interrupt a running tick or a surviving C child: wait for the
lease to become available and explicitly retry the local control operation at a
safe boundary. This pause is not cancellation or a full process-stop facility.

A previously signed pending transaction **may still land while paused**. Pause
retains its exact wire, signature, lifetime, failure and finalized read fence;
it neither cancels the transaction nor declares it expired or complete. Resume
deletes only the pause marker and lets the existing reconciliation, window and
consent rules choose the next action. Missing markers keep existing behavior.
Pausing can miss immutable work/proof deadlines; resume does not extend them.

`action: "status"` leaves checkpoint bytes unchanged. The fixed JSON object labels
its evidence `"local-checkpoint-only"`; it exposes pause/pending/failure/collected
booleans, completed-action count and the stored minimum context slot. It excludes
wire bytes, signatures, proof/consent contents, failure text and action strings.
`pendingMayStillLand` remains true whenever pending bytes exist; this is a
conservative warning, not a lifetime observation. `locallyCollected` describes
only the stored marker, and `ready_to_mine` is always false. Status acquires the
lease and may create its private lock file; it performs no chain observation.

The eleven local controls cover all four journal formats, legacy optional-marker decoding,
redaction, lock exclusion, exact pending/failure/fence preservation, unsafe paths
and the paused public `tick()` boundary using a locally constructed test instance.
That last control intentionally bypasses `open()` solely to isolate the local
guard; it is not seeded-epoch or onchain admission evidence. No fee saving,
continuous worker, transport, key loader or full stop/resume orchestration is
established by those API controls.

### Proposed finite local command

`solana/client/journey-control.ts` adds a thin command over the same helper. This
command and its four proposed `tests/journey-control.test.ts` controls are
**SOURCE ONLY / UNRUN**. The earlier eleven API passes do not validate the command.
From `solana/`, the proposed invocation is:

```sh
node --import tsx client/journey-control.ts status \
  --directory /absolute/private/journey --binding "$BINDING" --kind direct
```

Supply the existing journey's exact lowercase 64-hex binding in `BINDING`; this
command does not discover or derive it. Choose the actual mining format
`direct`, `paid-tip`, `pda-paid-tip` or `aggregate`. Replace `status` with `pause`
or `resume` for that one local operation. All three flags are required exactly
once; unsupported actions, flags, extra positionals and option terminators are
refused. There is no `stop`, mining, bootstrap, airdrop or continuous mode.

The command emits one JSON line to stdout. Exit0 means the local helper returned;
it does not establish onchain success. Exit1 returns
`error: "local_journey_control_refused"` for a busy lease, missing/unsafe file,
wrong binding or another helper refusal. Exit2 returns
`error: "invalid_arguments"`. Error results omit raw exception messages and caller
arguments; every result keeps `ready_to_mine: false` and local-evidence labeling.
The command imports only the filesystem control helper and Node builtins; it
loads no signer, transport, native miner or program client.

The pending transaction, deadline and boundary-pause limitations above apply to
this command. Its proposed source controls cover strict/redacted arguments,
all four journal families, refusal without journal mutation, and the actual child
process command's single JSON line and exit codes. Typechecking and those four
tests need separately eligible validation after independent source review.

## Proposed per-transaction mining budget

The source candidate adds optional `NativeClientOptions.miningBudget` with native
u64 lamport fields `maximumFeeLamports`, `maximumRentLamports` and
`reserveLamports`. The fee cap must be positive; the priority cap is separately
checked as u64 micro-lamports. This prerequisite and its six proposed
`budgeted_native_` owned-local controls are **SOURCE ONLY / UNRUN**. It is not the
cold bootstrap-to-mining assembly or the complete owner42 entrypoint.

The policy is copied/frozen before admission reads and enters the immutable
journey binding. A budgeted journey cannot adopt an unbudgeted checkpoint or
change policy while retaining its pending wire. Existing callers that omit this
option keep their original binding and behavior. Budgeted signers must support
immutable partial signing and expose no modifying interface; the existing helper
checks exact final message bytes, actual fee quote and payer balance before
signing/journaling/sending and before rebroadcasting retained wire.
The allocation model assumes the current Mine/Gate/Token/ATA executables and
layouts; it does not supply the final entrypoint's executable-code admission.

For fixed native instructions, the client sums actual finalized rent quotes for
the possible account allocations from generated account sizes. The estimate
includes a native epoch only for an actual Advance fallback; that fallback gets
a new budget instead of reusing the check-only reservation. Commitment, proof,
root/path, claim/tip and associated token allocations are covered. Collection
supports the current base-layout Gate mint under both Token programs; other mint
layouts/owners refuse instead of assuming their account sizes. The extensions
associated account includes its required ImmutableOwner header. Already existing
accounts or simultaneous refunds are not credited, so this is a conservative
potential deposit, **not rent charged or consumed fees**. Quotes, cap overflow,
missing mint metadata and insufficient payer funds refuse without a new signed
submission. No fixed fee or invented rent default is used.

A `miningReservationV1` descriptor is saved in the same checkpoint update as the
pending signed transaction. It retains action and Advance context for restart;
resends re-query that allocation footprint and use the unchanged finalized
journal/read-fence helper. Missing/mismatched context stops with pending bytes
retained. Rent unavailability can therefore block reconciliation until that
observation is available; it never retires a wire or declares it expired. The
descriptor is private local journal state, not independent chain attestation.

Before each C computation, a balance preflight reserves the caller's fee cap plus
potential next-step account/epoch rent and reserve. The actual commitment/proof
bytes do not yet exist, so this cap buffer is not presented as an exact-message
fee quote. Each later submission is independently quoted. This policy does not
guarantee all future proof fees, impose a cumulative lifecycle spending cap,
qualify immutable windows, or extend them.

Budgeted PDA-controller mode explicitly refuses before work: its user-supplied
controller instruction may debit payer beyond these fixed allocations. Existing
unbudgeted authentic PDA mode remains supported; budgeted PDA and its future
transaction-debit bound remain required and open, with no trusted controller or
signer substitute. The full native/shared-supply and user-paid cost goals remain.

Proposed controls reuse unchanged programs/IDL/proof/miner, both Token programs,
real bank quotes and existing independent/atomic/root-paid recovery journeys.
They add pre-work rent/funds/signer/PDA refusal, immutable policy reuse and
pending-context refusal controls, plus an actual collection-message fee-cap
refusal before transaction signing. That fee control uses an already admitted
claim and does not claim that an unknown future proof fee was quoted before work.
Original balance/rent/supply/count/duplicate/rollback and lost-response assertions
remain. Future configured TypeScript and the six `budgeted_native_` tests require
separate eligible validation and independent affected reviews; none ran during
source authoring. No lifecycle saving or worker-readiness result is established.

## Window and confirmation qualification

The work window ends at `commitDeadline`: a commitment must be included before
that boundary. The client reconciles its signed submission through **finalized**
status and persists the resulting read fence before signing dependent work. Proof
release also waits for two providers to agree on a finalized boundary block and
for the local clock to reach the commitment deadline. Those recovery and
nondisclosure guarantees remain required.

The measured example has 104 ordered submissions: 3 setup, 1 commitment,
96 proof-phase submissions (1 begin, 5 uploads, 89 verifier advances and 1 admission),
1 collection and 3 rent closures. Its longest proof dependency chain is those
96 serial finalized submissions: every next upload/progress cursor is read behind
the preceding durable finality fence. They must all be included within
`commitDeadline <= now < proofDeadline`. There are 95 intervening finalized
write dependencies; final admission may become finalized after the deadline,
but its inclusion must precede it. Commitment finalization and the boundary
release guard can consume part of that proof window before the chain even begins.
These are counts for the measured fixture, not a universal proof-size bound.

Collection opens at `proofDeadline` and has no expiry; it does not need to fit in
the proof window. Rent closures follow their eligibility and finalized collection
state. The 10-second work / 14-second proof example is **unqualified for live use**.
Local SVM reports finalized immediately under controlled Clock inputs; its elapsed
runtime and 104-transaction resource count do not measure network confirmation
latency or prove this deadline feasible. Authorized live qualification must measure
the entire dependency chain, retries, two-provider boundary agreement and finality
with unchanged deadlines, journal retirement and read fences. No public run is
authorized by this clarification.

## Remaining native and shared acceptance

Owner: the dedicated Coremine implementation lane. Each row remains required;
local passing tests and private publication do not grant public deployment.

| Requirement | Current result | Next executable action / acceptance |
| --- | --- | --- |
| Native EVM kit, two independent currencies | Published; native restart/lifecycle tests pass | Preserve compatibility when PRRP later pins Coremine |
| Native32 proof/claim/token/rent path | Local full-predicate lifecycle/client pass; client recovery axes clear at e459eae | Complete the residual native semantics below and qualify actual windows |
| Automatic advance on state-changing actions | All ten existing paths pass bounded local gates; affected Standards and Spec axes clear at d145f1c/eac76d9, evidence74159f7 | Preserve exact all-entry mapping; roots/leaves/batches/combined families and live windows remain required |
| Repeated seed fix | Idempotent before/after later epochs; explicit epoch axes clear at 5db4a72/8c66c27 | Preserve seed/count/era through action composition |
| Early void after starting-slot hash expiry | Actual retained-history boundary controls and explicit epoch axes clear at 5db4a72/8c66c27 | Preserve early replacement without counting void; missing/zero hash is not expiry |
| Classic and Token Extensions compatibility | Created mints pass both program/Kit paths; affected axes clear at 19c83df | Preserve compatibility and conservation through subsequent native changes |
| Independent token-side emission ceiling | Separate mint-authority gate and Mine/Kit controls have scoped independent reviews and local results | Review immutable snapshots/counters, faulty-mine refusal, burn accounting and exact conservation |
| Deployment immutability and code/version admission | No public deployment qualified | Prepare actual immutable-loader/code-hash controls; verify unsigned artifacts and admission |
| Native tips and authorization | Additive co-sign/real Ed25519 consent, payee routing and clipped payout pass local controls; see [tip slice](native-tip-routing.md) | Scoped tip Source/DATA reviews are clear; authentic PDA self-authorization and durable paid-tip client remain required |
| Native commitment roots/routes and batch semantics | Reviewed root/leaf handlers and corrected finite aggregate recovery gate; see [aggregate client](native-aggregate-client.md) | Affected aggregate review, external delivery/fallback and isolated batch failure semantics remain required |
| Native airdrop | Reviewed v3 immutable-root and depth-32 both-token local handler results; permanent recipient receipts | The finite [durable v3 client](native-airdrop-client.md) adds a separate full-depth recovery journey with its own affected source/result packet; mining Kit results remain distinct |
| Automatic multi-epoch worker progression | One configured seeded epoch | Use completed advance semantics; interrupted continuation across epochs |
| Native runtime boundary matrix | Covered selected limits/windows and invalid proofs | Complete every exact boundary, overflow, replay, closure and contention criterion |
| Public workload/window/operating qualification | 14-second example unqualified | Measure authorized actual scheduling and full workload before choosing deployment parameters |
| Shared currency across EVM/Solana | Not implemented; native supplies independent | Select a real authenticated interoperability mechanism, then conserve global supply with domain/replay/failure recovery tests |

Scoped independent-token and tip reviews are complete. The finite durable airdrop
client requires its own affected reviews. Deployable native configuration/window
requirements, code/version admission, remaining native claim families and a
multi-epoch worker remain required. Shared supply follows as a separate mode
and must not turn the native independent supplies into one implied global supply.

## Finite epoch caller source proposal

`stepNativeEpochV1(options)` is the finite start/seed seam before the single-epoch
client. Its source-only phase adds no worker loop, endpoint factory, key loader or
miner invocation. The caller supplies an existing RPC and transaction signer,
currency, expected genesis, private directory, priority-price cap, total-message
fee cap, refundable epoch-rent cap and balance reserve. Lamport budgets are separate
from the priority cap's micro-lamports per CU. The function uses a dedicated
`epoch-bootstrap-v1.json` journal and the existing file lock/finalized-wire helper;
it never overwrites a mining journey's pending record.

A call reconciles an existing pending transaction before choosing any new action.
Otherwise it reads finalized canonical currency/epoch/Clock state, waits for the
start time or a produced starting block, and submits at most one generated
`startEpoch` or `fixSeed` instruction. Missing/unavailable starting hashes are an
unsigned refusal and explicit waiting state. This first caller does not classify
retained-history expiry to trigger early replacement before the commitment
boundary; it can wait until the normal deadline instead. The onchain early-void
rule remains unchanged; complete worker liveness remains a later criterion.

A submitted or finalized instruction is not seed evidence. A later call must read
an actual nonzero canonical seed through its finalized read fence while the
commitment window remains open before returning `seeded-epoch` and
`nextAction: open-single-epoch`. Every return retains `ready_to_mine: false`.
The caller must still supply the single-epoch client's recipient, boundary providers
and admission context. No public deployment/code-admission or work-window
qualification is implied.

The optional `DurableTransactions` submission budget quotes the exact final
unsigned message, including its required signatures and selected CU/priority
instructions, before signing. Unknown fees, cap violations or insufficient
payer balance for fee plus refundable rent plus reserve refuse. Pending-wire
resends quote that same immutable message again; finalized retirement needs no
new payment authorization. These checks observe the configured RPC and cannot
reserve the payer's balance against concurrent outside spending. Existing users
without this optional policy retain their prior behavior.

As authored in this source-only slice, new controls and compilation are UNRUN.
Proposed API tests cover policy refusal without transport/journal effects, exact
quoted-message identity, unknown/capped fees, rent/reserve balance equality,
no-sign/no-send refusal, same-wire resends and finalized retirement. Required
follow-up is a real owned-SVM currency created by existing handlers: no epoch →
start → produced block → seed → finalized handoff, both token programs, competing
start/idempotent seed, missing/expired hashes, canonical-domain refusals and
lost-response/restart/fence recovery with genuine payer/rent equations. Its IPC
adapter must return actual fee/rent/balance observations; a guessed fee constant
is not a substitute. Full agent-entrypoint, continuous/live/external-RPC, shared
supply and public acceptance remain separate, with original holds intact.


The finite epoch caller and optional submission-budget path require an immutable
`TransactionPartialSigner`. Modifying wallets, including a wallet exposing both
partial and modifying methods, are refused before their signing methods run.
Every signer attached to a budgeted message is checked. The quoted compiled
message is privately copied; budgeted signing uses that exact compiled transaction,
and signed message bytes must match the copy before a journal entry or broadcast.
Legacy unbudgeted helper callers retain their existing signer compatibility.
The initial signer correction was authored source-only. Its later retained
configured-typecheck and14API-test result is in
`evidence/agent/native-epoch-api-unit-validation/`; that bounded offline result
does not grant worker or program-runtime acceptance.


The original finite-bootstrap IPC controls were authored SOURCE ONLY, then
passed in the bounded owned-bank result at
`evidence/agent/native-epoch-ipc-validation/` (d29, clarified8b). That result
belongs to its frozen3a Source, not to later source changes. The two
`finite_epoch_bootstrap_` Rust tests select eight fixed phases in the existing
Node IPC fixture, with both token programs. New-mode setup creates a currency
through `createCurrencyV2` and leaves it without an epoch. Only
`stepNativeEpochV1` submits start/seed; the old manual setup remains confined to
old mining journeys. New-mode execution skips the native-miner build and every
mining/proof/client tick path.

The proposed controls retain real bank fee/rent admission, no-sign/no-send
fee/reserve/rent-cap refusals, fsynced lost-start/lost-seed reply recovery after
process SIGKILL, same-start-slot pending results, and finalized read fences before
handing off the actual nonzero seeded account. Distinct new-journal callers
observe the existing epoch and seeded no-op; this is not a simultaneous
simulation-to-submission race benchmark. Payer debits must equal actual fees plus
net rent; epoch rent is checked against its genuine handler-created data length.
Wrong genesis and payer-bound checkpoint reuse must refuse. No work or minting
occurs in these controls.

LiteSVM does not produce consensus blocks. The fixture retains the actual
starting-bank hash, rotates its blockhash cache, and controls Clock/SlotHashes to
represent later-block availability, absent starting hash and genuinely expired
retained history. Real handlers derive the seed; no program-account or seed bytes
are fabricated. The original3a caller returned waiting-starting-hash for both
unavailable and predeadline-expired history; its original expired-input WAIT
trace remains immutable evidence. The early-replacement candidate below changes
that behavior and is UNRUN. Controlled snapshot finality is not independent-provider or
public consensus finality. A seeded-epoch response still has ready_to_mine=false;
the full durable worker, later epochs/status/resume/stop, live work/proof windows
and shared/public acceptance remain separate.

Prospective validation, not executed: configured offline TypeScript checking,
then the pinned host `cargo test --offline --locked --jobs 2 --manifest-path
solana/programs/solana/Cargo.toml --test native_client finite_epoch_bootstrap_
-- --test-threads=1 --nocapture`, using the admitted unchanged SBF inputs and
cached Node/Kit dependencies. A separately eligible bounded local phase and both
original affected Source/DATA votes are required. All original refusal and
external/continuous/live/RPC/public-operation holds remain intact.


The finite caller candidate now selects early `startEpoch` only for an unseeded
latest epoch while finalized canonical SlotHashes contains no starting-slot
entry and its nonempty oldest retained slot is strictly newer. The read verifies
owner/executable/size/count/order/context and refuses future entries. Empty,
missing or zero hash and null block lookup do not authorize expiry; malformed or
unavailable metadata refuses before signing. Because the pinned sysvars helper
uses a u32 array prefix, this candidate composes existing Kit codecs with the
actual u64 SlotHashes length prefix. No program, proof, work or supply rule is
changed. The existing commit-deadline path still starts the next epoch regardless
of history availability; it does not wait until the previous proof deadline.

New `finite_epoch_replacement_` tests propose both-token early-void and
seeded-at-deadline cases, with ten/twelve fixed phases respectively. They check
old epoch bytes and proof deadlines, unchanged seeded emission place on void,
new account fee/rent and no-sign cap refusals, response-loss/restart/fences,
canonical new seed and no mint/count duplication. The older eight-phase test
source/result remains pinned in3a/8b; its expired WAIT case is moved to the new
positive replacement case rather than claimed unchanged or reused as a pass.
New missing/zero/equality/empty and bad/future/stale metadata controls remain
negative; synthetic null block observations are not an expiry oracle.

All early-replacement source/typecheck/runtime controls are UNRUN. Prospective
eligible commands: configured offline `tsc --noEmit`, followed by the pinned host
`cargo test --offline --locked --jobs 2 --manifest-path
solana/programs/solana/Cargo.toml --test native_client finite_epoch_
-- --test-threads=1 --nocapture` (two existing bootstrap and four replacement
controls). No runtime allocation is supplied by this proposal. Real full proof
and old proof-window mining remain unchanged and are not rerun by these caller
controls. Simultaneous stale-plan races, full durable worker/later general
lifecycle/status/resume/stop, live windows, shared-supply/public and PRRP pin
remain separate unaccepted criteria. Original held scopes persist.


## Finite cold-start selection assembly — source proposal

`stepNativeMiningV1(options)` connects the finite epoch caller to one selected
mining journey. The caller supplies existing transports, signer, currency,
expected genesis, recipient, private root directory and a mandatory
`miningBudget`. It provides no epoch override. This API adds no transport factory,
key loader, polling or worker loop. Every proposed new control below is UNRUN;
the prior six budget journeys are separately retained at
`evidence/agent/native-mining-budget-validation/`.

Each call holds the root directory's existing kernel/file lease. Before selection,
`stepNativeEpochV1` operates in the `bootstrap` subdirectory with the same payer,
priority cap, maximum transaction fee, potential epoch-rent cap and reserve.
A pending, missing-hash, delayed-start or failed bootstrap never opens the miner.
The bootstrap result exposes its durable finalized `minimumContextSlot`;
a submitted start/seed is still not evidence of a seed. The assembly independently
rereads the canonical epoch and immutable currency configuration at that fence,
requires a nonzero seed and a finalized Clock strictly before the commitment
deadline for first selection, and saves `active-epoch-v1.json` before opening work.
The selector binds genesis/program/Gate/currency configuration, recipient, payer,
financial policy, route/authorization/aggregate plan and cleanup policy. Its selected
epoch address/number/seed are permanent for that private directory.

After selection the caller reads that epoch, even if a newer epoch is discovered
or the original work window has closed. It never calls bootstrap again in that
directory and never replaces a prior mining pending wire, proof or collection.
The selected journey remains in `mining`, using its original checkpoint format,
consent verification, financial guard, signed-wire reconciliation and full proof.
One call performs one existing `tick`; it may run that tick's finite C operation.
An optional second read-fence argument on `open` and the epoch caller preserves
old default behavior and passes real context forward; the mining floor is saved
only under its existing tick lease. No supplied readiness flag admits work.
A mining directory without a selection is refused rather than silently adopted.
Use existing local journal controls on the mining subdirectory; these do not cancel
an already signed pending transaction or interrupt a surviving C process.

A closed or expired selected journey stays selected; rotating to another epoch or
recovering an abandoned local directory requires a separately designed explicit
lifecycle. This finite API is not the whole one-command agent worker. In particular,
budgeted arbitrary PDA controllers, executable/mint-layout admission before work,
full deployment/RPC/key/funds admission, later-epoch autonomy, continuous operation,
full lifecycle costs, shared supply and live-window/public qualification remain
required. Key-mode exact recipient message authorization remains enforced before
computation by the existing client. Permissionless bootstrap preparations may incur
bounded fees before the mining authorization is checked; no such fee is hidden or
credited as rent. No program, IDL, seed rule, work window, proof or emission changes.

Two proposed `finite_cold_mining_` Rust controls drive both token programs through
actual create-without-epoch → finite start → controlled later SlotHashes → finite
seed → finalized selection → authentic RSA2048/T1000/all64MR work/proof → actual
ATA+claim collection → atomic cleanup and restart in one bank per token program.
They retain uncertain committed replies/SIGKILL, context-fence rejection,
exact payer fee/rent equations, reward/supply/claim counts and wrong-refund rollback.
New source assertions check no epoch/work on fee/funds/rent refusal, waiting without
a seed, permanent selection under a later latest epoch, refusal of an explicit epoch
override, and preservation/reconciliation of an older pending proof wire.
Controlled LiteSVM Clock/history is not consensus block production or independent
endpoint finality. No target import, strict check, compiler, miner, SVM or signing
has run for this proposal. Future eligible validation: configured pinned strict
TypeScript first; then `cargo test --offline --locked --jobs 2 --manifest-path
solana/programs/solana/Cargo.toml --test native_client finite_cold_mining_
-- --test-threads=1 --nocapture`, with exact admitted artifacts/full miner inputs.
Both original affected reviews and an eligible finite validation assignment remain
prerequisites. All original provider refusals and held external/continuous/live/
window/public scopes remain intact; Root alone integrates/remotes.


## Caller-pinned deployment admission (Source proposal)

`deploymentAdmission` opts `stepNativeMiningV1`, `stepNativeEpochV1` and
`NativeMiningClient.open` into actual finalized account observations before any
bootstrap transaction signing/submission or native computation. This is an additive
client option; absent-option callers retain their historical behavior and do not
acquire deployment-admission guarantees. `validateNativeStartupDataV1` still only
compares supplied data and always reports runtime admission pending.

The trusted deployment manifest supplies genesis, exact currency/mint/token program,
minor-unit decimals and `immutableCurrencySha256`, plus all four Mine/Gate/token/ATA
executable pins. Each pin has an explicit loader owner, full Program-account
`accountSha256` and `codeSha256`; upgradeable-loader pins also supply canonical
ProgramData address, its full allocated-account SHA256 and expected upgrade authority
(or null). Hashes are lowercase `0x`-prefixed SHA256. Code means raw allocated ELF
bytes for legacy loaders, or all allocated bytes after the pinned loader's45-byte
ProgramData metadata, including trailing padding. A build-template/raw-file hash need
not match a deployed allocated account. Only the two legacy BPF loaders and the
upgradeable loader are supported; other loaders fail closed. Pins must come from a
trusted deployment decision, never be populated as expected values from the RPC
being checked. One module, `client/executable-pin.ts`, owns these loader layouts:
`executablePinFromChainV1` computes a pin from the account bytes a chain holds (with the
local build and intended upgrade authority for a program the deployer built: the chain
must hold exactly that code, zero padded), `verifyExecutablePinV1` checks account bytes
against a pin, and `loaderV3AccountsV1` writes the accounts loader v3 holds for a build.
The deployment-manifest and smoke tools compute pins with it and admission verifies with
it, so a written pin is one admission accepts. A program made `--final` keeps its former
authority's 32 bytes after the None tag; its pin hashes them as the chain holds them.
`nativeDeploymentCurrencyHashV1` canonically hashes decoded native
currency configuration with bigint values in decimal strings and the four operational
counters omitted; use it only on trusted deployment configuration when preparing pins.

A run admits through one `NativeAdmittedDeploymentV1` (`client/admitted-deployment.ts`),
which the worker's preflight creates and every journey shares. It owns the pins, the
transports (each request through them is counted, `requests`, and paced by an optional
request budget), the verified program code, the re-admission cadence and a monotonic
finalized fence: no admission or snapshot is served from a bank older than the highest
finalized slot it has seen, whatever fence a caller passes. An admission
(`admit`) reads every distinct endpoint once: a primary that is also a boundary endpoint
is one endpoint. Between admissions it hands out fenced snapshots (`snapshot`): the
currency, the epoch, the Clock and any other accounts in one `getMultipleAccounts` of the
primary at or above the caller's fence, the currency checked against the pinned immutable
configuration and the epoch against the opened journey's anchor. A tick that only
observes reads one snapshot and admits again only when the last admission is older than
`readmitIntervalMs` (default 60 s); every signature (new or resent) and every native
computation follows an admission made in the same tick or bootstrap step. Busy answers
(HTTP 429/502/503/504) are retried in one layer, the transport: the worker's transports
wait them out until a stop, so its step retries (`RETRIES`) never repeat a busy request.
Over the fake chain of `tests/admitted-deployment.test.ts` a waiting tick sends 2
requests (11 before the session), a pending tick 3 (16), a tick that records the
commitment 13 (29, two admissions), and opening a journey cold 6 (42, six admissions)
and once selected 3 (20).
`admitNativeDeploymentV1` is a one-off admission over a fresh session.

An admission reads each distinct provider's genesis and one
finalized `getMultipleAccounts` snapshot. The two existing boundary identities and
transports must differ; that does not prove independent infrastructure. Snapshots
must meet the durable minimum slot and agree in context slot and all account bytes
and metadata. The snapshots are read together; while their context slots
differ (a live cluster finalizes new slots during the reads) they are reread, up to
10 rounds, and identical slots with different accounts refuse at once. Missing, stale,
replaced, unsupported or disagreeing observations refuse without signing or computation. It verifies executable/loader/ProgramData
links, hashes and authority, native state owners/discriminators/layouts and canonical
currency/supply/selected-epoch PDAs, full pinned immutable currency configuration,
Gate schedule, fixed82-byte initialized mint, selected token owner, decimals, Gate
mint authority, absent freeze authority and bounded supply. Existing stored mint
addresses remain exact; no legacy account is relabeled as a newer mint version.

Verified decoded snapshots supply bootstrap/open/selection data; subsequent per-action
currency/epoch reads must preserve their immutable work configuration. Passing a
good code snapshot cannot authorize computation on different later-read work bytes.
Pins are defensively copied and enter selection, bootstrap and mining journal
bindings. Adding, removing or changing admission cannot adopt an old checkpoint or
pending wire. Admitted bootstrap resends and mining signatures, resends and native work
recheck against the persisted finalized floor. A changed deployment blocks progress;
a previously signed pending transaction can still land. Observation is not an atomic
code pin at future inclusion: a caller-pinned non-null upgrade authority retains its
upgrade power, and cooperating or dishonest RPC providers remain a trust boundary.
Use an immutable deployment policy when that power is unacceptable. Fee-message,
reserve, actual rent and balance guards, consent and full proof verification remain
separate and unchanged. Budgeted arbitrary-PDA-controller debit remains refused.

At the original Source82d proposal, new controls in `tests/startup.test.ts` were
unrun mocked API proposals. Actual correction-stage mock/static outcomes are retained
separately in its evidence; a strict typecheck is only static evidence. Existing loader/token/bank receipts carry
only their original exact scope, not execution of this new admission seam. The owned
bank IPC fixture does not yet implement `getMultipleAccounts` for this option; actual
same-bank positive/negative integration requires its separately reviewed finite
fixture extension and eligible runtime stage. No worker loop, transport factory,
key loader, deployment or public operation is added. Owner42's complete direct
user-paid worker, durable later epochs and whole-worker status/resume/stop without a
coordinator/API/aggregator remain unaccepted. Both native families, full security,
shared supply and complete setup/failure/recovery/refundable-rent cost remain required.


The admitted mining client anchors the opened epoch's immutable work fields as a
hash before loading its bound journal. A refresh must match that anchor before it
can save a new read floor or reconcile a pending wire; agreeing refreshed batch
and single reads cannot replace it. Bootstrap may observe an unseeded canonical
epoch and its later initial seed before selection/open; an already opened or
persistently selected work epoch cannot change seed or immutable terms. Legacy
absent-admission behavior remains unchanged.

Mint supply measures outstanding tokens, whereas Mine/Gate mined totals count
cumulative issuance. Legitimate holder burns can reduce outstanding supply below
those totals. Admission retains exact cumulative Mine/Gate equality and the mined
lifetime ceiling, and bounds outstanding supply above by cumulative mined issuance
plus the immutable airdrop ceiling. A burn does not reduce cumulative counters,
reopen issuance capacity or authorize new minting. These predicates have
mock-only API regressions for both token programs; real burn execution retains its
separate existing `token_gate.rs` evidence scope.

## Prepare a currency deployment offline

`npm run prepare:deployment -- path/to/profile.json` (from `solana/`) reads a public
profile such as `configs/example-local-profile.json` or one of the named configurations
`configs/prrp-local.json` and `configs/copper-local.json`, and prints one unsigned
`create_currency_v3` instruction. It opens no wallet, signs nothing and makes no RPC
call. The founder signs and sends the printed instruction separately.

The profile names the founder, token program, genesis hash, identity, name, symbol,
modulus, decimal units, supply schedule, work and proof windows, airdrop ceiling and
airdrop Merkle root. The mint, supply and airdrop accounts are program addresses
derived from it; a profile that still names a mint key is refused. Windows must
exceed the declared conservative work and proof budgets, which include 95 finalized
dependencies. Passing that check never qualifies the windows for live use. A positive
airdrop ceiling needs a nonzero root, because no proof can claim against a zero root.

The printed artifact includes an `admission` block with the genesis, currency, mint,
token program, decimals and immutable currency hash that `admitNativeDeploymentV1`
pins. Add the four program executable pins from separately trusted artifacts to form
the complete deployment manifest. The local SVM tests
`prepared_deployment_admission_{classic,extensions}_inputs` deploy the prepared
instruction and admit the resulting currency with that manifest. The example profile
uses the public test modulus and is for local planning only.
