# Reference miner: one delay computation, saved, resumed, committed and proved

`perp-miner` is the open miner program of `docs/specs/prrp/token-and-mining.md`, section 4, as far as tickets 16
and 183 take it: given a seed, a mining epoch number, a recipient address and the fixed values of a mine, it
computes the base, runs the delay computation on one processor core while saving intermediate values to disk,
forms the commitment with a relay tip and a payee, and builds the proof from the saved values. Stopped and started
again, it goes on from the last saved value. It prints one JSON object per step.

## What a miner gives away, and when

**Only the commitment is given to a relayer before the commitment deadline.** With it go the epoch number and a
statement of the tip and the payee, which the relayer cannot check. **A relayer that asks for more is asking for
the means to take the reward**: the result `y`, the work fingerprint `w`, the proof value, and any saved
intermediate value are each enough.

Why. The commitment is `c = hash("PRRP-tip" ‖ w ‖ tip ‖ payee)`, and `w = hash("PERP-commit" ‖ chain number ‖
mining contract address ‖ epoch ‖ recipient ‖ y)` is a hash of public values and `y`. The proof check binds `y` to
`w` and not to the tip. Whoever holds `w` or `y` while commitments are still accepted can record a second
commitment over the same work, with the tip set to the whole reward and itself as payee, and prove against that
one once the miner's proof is public. A saved value gives `y` by squaring, and the proof value comes with `y`.
`c` reveals none of them, and once the deadline has passed nothing more can be recorded.

So, before the commitment deadline, nothing this program prints is computed from the result except `c`:

- `run` computes and commits. It prints the commitment and never the result, whatever it is given.
- `prove` is the request for the result and the proof. It gives them only when the release rule below allows it,
  and otherwise refuses, names the condition that failed and says when to ask again.
- The file of saved values holds what must not be shown. The program prints its path, never its contents. Do not
  copy it to another machine, attach it to a report or put its directory on a shared disk before the deadline.
  Until the commitment deadline it is as secret as the result: its last value is the result itself, or fewer
  than one spacing of squarings from it, and whoever reads it can commit with a payee of their own and prove
  first. `mine_epoch.py`, `mine_through_aggregator.py` and `keep_mining.py` make the directory with mode 0700,
  start `perp-miner` with a umask that makes the file 0600, and refuse a directory that another account can
  enter or that the user does not own. `perp-miner` itself, run by hand too, makes the directory with mode 0700
  and the file with mode 0600 whatever the umask of the shell, and stops rather than write through a symbolic
  link ("Saved values and resuming" below, ticket 252). It does not change a directory that is already there:
  give it one that only you can enter.
- The base `g`, which the program does print, is saved value 0. Anyone computes it from the public statement; it
  is not derived from the result.

The program writes no log, opens no connection and starts no other program. What it prints goes to standard
output; keeping that output away from others until the deadline is for whoever runs it.

The constructions are those of the specification, byte for byte as `docs/specs/perp-mining-vectors/README.md`
describes them. The program is written in C on the GMP library and shares no code with the Python reference model
(`perp_reference/`), so its agreement with the published vectors is a second implementation agreeing with the first.

## Status and limits

- **Research code that nobody has reviewed.** It does not run in constant time. A passing check records implemented
  behaviour; it is not readiness to deploy and authorizes no signing or use of capital.
- **`perp-miner` reads no chain, loads no key and sends nothing.** What the release rule needs to know of the
  chain (the commitment deadline, and what each endpoint reports) is passed in by the caller; the comparison of
  endpoints that supplies it is `perp_services/endpoint_comparison.py` (ticket 190). The one thing the program
  reads for itself is this machine's clock. Reading the epoch, recording the commitment, submitting the proof and
  collecting are done by `mine_epoch.py` beside it (ticket 40, "On a chain" below), on the local chain or a chain
  with a checked configuration. Mining
  every epoch, with the proof of one built while the next is computed, is `keep_mining.py` (ticket 47, "Left
  running" below). Handing the commitment to an aggregator is `mine_through_aggregator.py` (ticket 50, "Through an
  aggregator" below). The benchmark is `perp-miner benchmark` (ticket 52, "The benchmark" below). Relayers that
  carry proofs are later tickets (187, 75).
- **The release rule guards against an endpoint that lies, not against a wrong deadline.** The commitment deadline
  is an argument. A caller that passes a deadline earlier than the real one gets the result early.
- **The codes of a withheld release are this program's own**, except `endpoints_disagree` (`interfaces.md`,
  section 4) and `endpoint_not_trusted` (ticket 190's): `deadline_not_reached`, `boundary_not_settled`,
  `clock_behind` and `no_boundary_block` have no row in the specification's table yet.
- **How the wait is derived from the hash is this program's reading.** The specification says the wait is derived
  from `hash(recipient ‖ epoch number)` and gives the range; the encoding and the reduction are stated below.
- **Checked only with the throwaway test modulus**, whose factors are public. That says nothing about the real
  modulus or the setup assumption.
- **Four builds, of which one has never been started.** `build_artifacts.py` builds the program for Linux on
  Intel and AMD, Linux on ARM and macOS on Apple processors, and a container image ("The published builds"
  below). The Intel and AMD build was run on one Intel processor, the ARM build only under processor emulation,
  the image with bubblewrap and not with Docker, and the macOS build not at all. Nothing is published.
- **The delay computation squares in Montgomery form; the proof still divides.** A build from the Makefile uses
  GMP's limb routines (`mpn_sqr`, `mpn_addmul_1`); the published builds use OpenSSL's Montgomery multiplication in
  assembly ("The arithmetic path" below). The proof is built with GMP's general multiplication and division
  (`mpn_sqr`, `mpn_mul_n`, `mpn_tdiv_qr`) as before, so against a faster computation it is a larger fraction.
  Every measurement in this file dated before ticket 178 is of the earlier program, which divided after every
  squaring, and so is the calibration record of ticket 52.
- **The spacing of saved values and the digit width are provisional choices** (below). Every run says so in its
  first line (`"spacing_is_provisional": true`).
- `T`, `R`, the epoch number and the chain number must be below 2^63. The specification allows 256 bits; no planned
  value comes near.

## Building and checking

Needs `make`, a C compiler and GMP with its header.

    make -C perp_miner                         # writes perp_miner/build/perp-miner
    python -B -m unittest discover -s tests -p 'test_perp_miner.py'

    python -B -m unittest discover -s tests -p 'test_perp_miner_tip_terms.py'

    python -B -m unittest discover -s tests -p 'test_perp_miner_arithmetic.py'

The first check builds the program into a temporary directory and compares its output with every proof vector of
`docs/specs/perp-mining-vectors/vectors.json` except `long-by-factors`, whose 2^30 squarings take about twenty
minutes on one core; `PERP_MINER_LONG=1` adds it. The second compares the commitment, the default tip and the
break-even count with `tip-vectors.json`, searches everything the program prints before the deadline for the
result, the fingerprint, the proof value and every saved value, and tests each rule about time. For that run, and for anything long, set `TMPDIR` to a directory
on a disk: the saved values of 2^30 squarings at the default spacing are 114,532,608 bytes.

## On a chain: one epoch by the miner's own transactions

Mine interface version 2 requires the recipient's consent for a paid relay tip. The client command
`mine --recipient-key-file <private file>` signs the chain number, mine address, epoch, tip and payee before
starting computation. It refuses a paid tip when that key is absent or belongs to another recipient.
`commit --recipient-key-file <private file>` can sign new terms for a fallback relayer. The signature stays
with the commitment and goes to the relayer with the proof. A tip of zero needs no recipient key and anyone
may mine as a gift. The native `perp-miner` is the arithmetic worker: it holds no wallet key and sends no
transaction; authorization belongs to the client that calls it. The direct command below always offers zero.

    python -B perp_miner/mine_epoch.py --settings <chain settings file> --mine 0x<mine> --recipient 0x<address> \
        --sending-key-file <file> --dir <directory for saved values>

`mine_epoch.py` mines one epoch and ends with the collected coins at the recipient, using no service. It joins three
things and decides nothing of its own about them: `perp-miner` (which computes, forms the commitment, and holds the
wait rule and the release rule), the chain's settings file and the comparison of the user's endpoints
(`perp_services/`). Until a release, the result exists only inside `perp-miner` and its file of saved values.

- **The local chain, or a chain through its checked configuration.** It refuses, with `not_a_local_chain` and
  before it reads the key file or opens a connection, a settings file that names neither the local chain with
  endpoints on this machine nor a chain that a named configuration lists in `configurations/checked-chains.json`,
  with every fact of the shipped settings file listed there (only the endpoints are the user's: an anvil fork of
  the chain on loopback, or HTTPS). The PRRP configuration lists chain 998 with
  `perp_services/chains/hyperevm-testnet.json`. See `perp_services/sending_chains.py`. Admission is no authorization to spend anything.
- **Keys.** The recipient is an address; the program has no option that takes a key of the recipient and refuses a
  sending key whose address is the recipient's. `--sending-key-file` holds the key of the separate address that
  pays for the transactions. It is read once, never printed, and on a local chain it is a throwaway key. The
  file must be a plain file of this user's with mode 0600 and one name; a file others can read, a symbolic link
  or a file with a second name is refused (`invalid_field`), as the relayer and the liquidator refuse it.
- **Version check.** The first thing it reads from the mine is `INTERFACE_VERSION()`; anything but the version it
  was built for (2) ends the run with `version_mismatch` and nothing sent.
- **Starting an epoch and fixing its seed** (`decentralized-operation.md`, section 4.1). When a start is due and
  nothing has started it waits the seconds `perp-miner wait-rule` derives for its recipient and the epoch to be
  started, in the range of the settings file, and if the start is still due sends `advance()`. When that
  transaction started the epoch it sends `advance()` again at once, for the next block. When it sees an epoch
  without a seed that it did not start, it waits its derived seconds for that epoch and sends `advance()` if the
  seed is still missing. When another party has done both it sends neither. After the commitment deadline the next
  epoch's start is due: the program sends it as `advance()`, by the same rule, before its proof, and never lets a
  single `prove` carry it, because a refused `prove` undoes the start. The mine's `mine` entry point (ticket 202),
  whose start stands whatever becomes of its parts, is not used by this program; `keep_mining.py` uses it.
- **The commitment** has a tip of zero and the zero address as payee, and is recorded directly with
  `recordCommitment`.
- **Seed checks.** The starting block's hash, asked of every endpoint, and the seed are read before computing and
  again just before the commitment is sent and just before the proof is sent. If either changed, the program
  prints `seed_changed`, deletes the saved values of the old seed and looks at the latest epoch afresh. It does not
  yet judge whether enough of the work window remains: a commitment that comes too late is refused by the mine
  (`work_window_closed`) and the run ends.
- **Releasing the proof.** While the proof window is open the program asks the comparison of endpoints whether a
  settled block at or after the commitment deadline exists (`deadline_passed`). A refusal there
  (`endpoints_disagree`, `endpoint_not_trusted`) is reported and `perp-miner` is not asked for anything. When the
  comparison answers yes, the program hands the block it compared to `perp-miner prove` as every endpoint's report,
  and the release rule above decides, with this machine's clock, which `perp-miner` reads itself. Only a release
  returns the result and the proof to `mine_epoch.py`, which sends them in one `prove` transaction and prints
  neither. If the proof window closes first, the run ends with `outside_proof_window` and no proof sent.
- **Collecting.** When the mine reports the epoch final it sends `collect` for its recipient.
- **Reads and transactions.** Every read of the mine goes through the comparison of endpoints at the latest block
  all of them have; while they disagree the program waits and says so. A transaction is simulated first
  (`eth_estimateGas`), and one the mine would refuse is not sent. Its gas limit is the estimate with a quarter of it
  more, and at least 200,000 more, never above the largest kind of block of the settings file, and it is bid at twice the price the node
  reports: the policy of `perp_services/transaction_sender.py`, which every program here (the aggregator and
  `keep_mining.py` included) sends through, and which a check before signing asks what a transaction would cost
  at most. It is handed to the first endpoint that takes it and awaited there. When no receipt has come after `--receipt-seconds` the program prints `sent_unconfirmed`
  with `sent_unknown` and goes on waiting for the receipt: a commitment's until the commitment deadline, a
  proof's until the proof deadline. If the deadline passes and the chain shows neither the receipt nor what the
  transaction was for, the run ends with `sent_unconfirmed` and `sent_unknown`, never with `commitment_missing`
  or `proof_invalid`, which are said only of a transaction whose receipt was read. A hand-over to which an
  endpoint gave no answer is treated the same way: the endpoint may hold the transaction, which is waited for by
  the hash computed here. Not built here: replacing a pending transaction at a higher gas price, comparing a receipt
  across endpoints at a settled block (what follows a transaction is read through the comparison instead), and the
  proof-margin rule, which has nothing to decide for a single proof sent as soon as it is released.
  `keep_mining.py` has the first and the last.

Steps it prints, one JSON object per line, beside those of `perp-miner run`, which it passes on unchanged
(`start`, `terms`, `base`, `resume`, `saved`, `result`):

| `step` | Fields | Meaning |
|---|---|---|
| `mine` | `interface_version`, `chain_id`, `mine`, `token`, `recipient`, `sender`, `endpoints`, `answers`, `recipient_key_loaded` | What the run is for. `answers` is `compared` with two or more endpoints and `unverified` with one |
| `wait` | `before`, `epoch`, `wait_seconds` | The derived wait before a `start` or a `seed` of that epoch |
| `sent` | `action`, `transaction`, `block_number`, `code`, `sent` | One transaction: `advance`, `record_commitment`, `prove` or `collect`; `code` is `executed`, `refused_on_chain` or `sent_unconfirmed` |
| `seed` | `epoch`, `start_block`, `start_block_hash`, `seed`, `commit_deadline`, `proof_deadline` | What the work depends on |
| `seed_changed` | `epoch`, `old_start_block`, `old_start_block_hash`, `old_seed`, `start_block`, `start_block_hash`, `seed`, `discarded_saved_values_file` | The check found another starting block or seed; the last three of the chain's values are `null` when the epoch is no longer there |
| `committed` | `epoch`, `commitment`, `tip`, `payee` | The mine holds the commitment |
| `waiting` | `code`, `try_again`, `detail`, `sent`, and from the release also `released`, `try_again_at` | Said once per reason: the endpoints disagree, the release is withheld (the codes of the release rule), or the epoch is not final yet |
| `released` | `epoch`, `commit_deadline`, `clock`, `boundary_block`, `boundary_hash`, `boundary_timestamp`, `endpoints`, `answers` | The release rule allowed the proof; what it was answered from. Never the result |
| `proved` | `epoch`, `recipient`, `tip`, `paid_to` | The mine holds a verified claim |
| `collected` | `epoch`, `recipient`, `reward`, `tip_paid`, `recipient_balance` | Base units as decimal strings |
| `done` | | Exit status 0 |
| `refused` | `code`, `detail`, `sent`, and what the code needs | Ends the run with exit status 2. `sent` is `nothing_sent`, `sent_known` or `sent_unknown` (`interfaces.md`, section 4). `not_a_local_chain`, `refused_in_simulation` and, in `waiting`, `epoch_not_final` are this program's own codes |

Checked by a local-chain script that reads this output and the chain:

    python -B -m unittest discover -s tests -p 'test_perp_miner_local_chain.py'      # about three minutes
    python -B scripts/perp_miner_local_chain.py                                      # one run, printed

## Through an aggregator: no commitment transaction of the miner's own

    python -B perp_miner/mine_through_aggregator.py --settings <chain settings file> --mine 0x<mine> \
        --recipient 0x<address> --sending-key-file <file> --dir <directory for saved values> \
        --aggregator http://127.0.0.1:<port> [--aggregator ...] [--tip <base units> --recipient-key-file <file>] [--payee 0x<address>] \
        [--fallback-cutoff-seconds 300]

`mine_through_aggregator.py` is `mine_epoch.py` with one step changed: the commitment is handed to an aggregator,
which records it with many others in one `recordLeaves`. An aggregator is any party that does that. The reference
one is `perp_services/aggregator.py`; the mine does not know it, and anyone starts another with no permission
step. It cannot approve or reject work. It can fail to deliver, so nothing it answers is believed.

- **A tip the mine would refuse.** Before anything is computed the program reads the mine's `maxTip()` and
  ends with `tip_above_maximum` when `--tip` is above it: the tip is inside the commitment, so the proof of such
  a commitment could never be accepted.
- **What the aggregator is given.** The epoch, the commitment, and a statement of the tip and the payee, which it
  cannot check. Never the work fingerprint or the result. The reference aggregator refuses a submission that
  carries any other field.
- **The path comes from the chain.** The miner looks for its commitment in the `LeavesRecorded` events of the
  epoch through the endpoints of its settings file, takes its position from the list, rebuilds its path, and
  checks both against the root the mine shows recorded (`rootRecorded` and `commitmentUnderRoot`). It asks the
  aggregator for nothing after the commitment is taken, and the aggregator may be switched off once it has
  posted. `committed` then carries `under_root: true`, the root, the position, the path, `path_from: "chain"`
  and whether the block that recorded the root is settled by the rule of the settings file; when the fallback
  cutoff is too near to wait for that, the path counts from the root's first inclusion and `settled` is false.
- **A bare root.** An aggregator that records with `recordRoot` keeps its leaves to itself. No event lists the
  commitment, so the miner asks that aggregator for the path, checks it against the recorded root in the same
  way, and prints `warning` with the code `path_only_at_aggregator`: the path exists only where the aggregator
  keeps it.
- **The fallback cutoff.** If the commitment is not on the chain by the fallback cutoff (five minutes before the
  commitment deadline unless `--fallback-cutoff-seconds` says otherwise), or no aggregator took it, the miner
  prints `fallback`, hands the commitment to the next aggregator it was given, and records it itself with
  `recordCommitment` if the sending address holds enough of the gas token. With no gas it prints `waiting` with
  the code `commitment_not_recorded`, `needs: ["another_relayer", "gas"]` and the amount of the gas token that
  would do, looks again at every block, and ends with `refused` and the same fields if the deadline passes.
- **Aggregators in order.** `--aggregator` may be given several times. The commitment goes to the first that
  takes it; the others are tried when one refuses or does not answer, and again at the fallback cutoff.
- **The tip.** `--tip` is offered out of the reward; the default is none. A positive tip needs
  `--recipient-key-file`, read with the same private-file checks as the sending key, and a key matching
  the recipient. The miner signs the chain number, mine, epoch, tip and payee before starting computation.
  A missing or different recipient key refuses with `tip_not_authorized`; a zero tip needs no key. Without `--payee`, a tip above zero
  names the payee the first aggregator that answers publishes, and is refused (`invalid_field`, field `payee`) before computing when none does. An aggregator is paid only when a miner names it,
  and its terms say whether it requires that. The tip is paid at collection, up to the whole reward.
- **Before it computes** the miner prints one `relayer` step for each aggregator: its address, its terms as the
  aggregator states them, the tip and the payee. `carried` is always `null`: whether a commitment is carried is
  not known until the chain shows it.
- **The proof and the collection** are the sending key's own transactions, as in `mine_epoch.py`. Carrying proofs
  is the open relayer of ticket 187.
- **The chains of `mine_epoch.py`**, and an aggregator is spoken to on this machine, or over HTTPS on a checked chain:
  the call goes to the address its URL names, through no proxy from the environment (`http_proxy` and the like are
  not used), and a redirect is not followed.

The reference aggregator's calls, its policy file and its rules are at the head of `perp_services/aggregator.py`.
In short: it takes a commitment for the epoch whose work window is open and answers at once; it posts on a
schedule after the start of the epoch and a last time at its intake cutoff; it limits its intake by total bytes,
total count and count for each source, never for each recipient, and drops exact duplicates; it publishes the
schedule, the intake cutoff and the fallback cutoff in its terms; and when a start is due and nothing has started
it sends `advance()` first, because a recording that would have to start an epoch is refused and undone.

Checked by:

    python -B -m unittest discover -s tests -p 'test_perp_aggregator.py'       # about three minutes
    python -B scripts/perp_aggregator_local_chain.py                           # two miners through one aggregator

The mine in those runs is the test contract `MineWithALeavesLimit`. HyperEVM's chain layer leaves the largest
list of `recordLeaves` unset until it is measured on the chain, so a mine built over it refuses every list, and
the reference aggregator does not start against such a mine.

## Left running: every epoch, with the proof of one built while the next is computed

    python -B perp_miner/keep_mining.py [start] --settings <chain settings file> --mine 0x<mine> \
        --recipient 0x<address> --sending-key-file <file> --dir <directory for saved values> \
        [--epochs <n>] [--highest-gas-price <wei>] [--collections-per-call <n>] [--seconds-per-squaring <s>] \
        [--least-margin-percent <p>] [--non-local-chain-id <chain number>]
    python -B perp_miner/keep_mining.py status --dir <directory>
    python -B perp_miner/keep_mining.py stop --dir <directory> [--wait-seconds <s>]

**`keep_mining.py` is the EVM mining worker**: the one entrypoint that starts, resumes, reports on and stops
mining on an EVM chain. `mine_epoch.py` (one epoch) and `mine_through_aggregator.py` remain for what they show;
an agent or a user who wants to mine runs this one.

`keep_mining.py` is `mine_epoch.py` kept going (ticket 47). Everything said above about local chains, keys, the
version check, the comparison of endpoints and the release rule holds for it unchanged; it is the same code. It
looks at the chain every `--poll-seconds` and at each look does what is due: it starts the computation of the
latest epoch as soon as that epoch has a seed, asks `perp-miner prove` for the proof of an earlier epoch once
that epoch's commitment deadline has passed (beside the computation, which is not stopped for it), and sends what
is ready. Without `--epochs` it runs until it is stopped; with it, it takes that many epochs, proves and collects
them, and ends.

### Before anything is signed

After the version check and before its first transaction, the worker checks the deployment and the money:

- **Code.** Every endpoint must show code at the mine and at its token. An address without code ends the run
  with `refused`, code `no_code`, the `field` (`mine` or `token`) and the address.
- **Funds.** The sending key must hold enough of the gas token for one epoch's transactions at the highest gas
  price this run would bid (`--highest-gas-price`, or `--highest-gas-price-multiple` times the price the endpoint
  reports now): a start and a seed fix by `advance()`, and a `mine` call that carries a proof, a commitment and
  as many collections as one call takes, at the gas limits the program would give them. Less ends the run with
  `refused`, code `insufficient_funds`, and the `balance`, `gas`, `highest_gas_price` and `needed` it compared.
  The check is made once, at the start; a key that runs low later meets the endpoint's own refusal (`not_sent`).

When both hold it prints `preflight` with what it found, and `plan`.

### Stop, status and starting again

The directory given with `--dir` (mode 0700, as above) is the worker's. Beside the saved values it holds:

- `worker.lock`, locked by the one worker that runs with the directory, for as long as it runs. A second start
  with the same directory is refused (`already_running`). The computing program does not inherit the lock.
- `worker.json`, the worker's state, written at each look when it has changed (to a new file that then replaces
  the old one): the chain, mine and recipient, how many epochs it has taken, the latest epoch, the outstanding
  claims, its totals (`committed`, `proved`, `collected`, `unpaid_work`, `not_committed`, `abandoned`, `skipped`
  and `reward_collected`) and every job: the epoch, its phase, seed, deadlines, commitment and the path of its
  saved values. Nothing in it is computed from a result before it is released except the commitment, which is
  public once recorded. A directory whose state is of another chain, mine or recipient is refused, and so is
  one whose state this version did not write (another version, or a job without every field): `start` and
  `status` each print `refused` with `invalid_field` for `dir`.
- `worker.stop`, the request to stop.

`stop --dir <directory>` writes the request and sends SIGTERM to the worker that holds the lock, then waits up to
`--wait-seconds` (60) for it to end. The worker looks for the request at every look; it stops its computing
program, saves its state, prints `stopped` and ends with status 0. `stop` prints one line, `stop`, with
`was_running`, `pid` and `stopped`, and ends with status 1 when the worker had not ended in time. A request made
while no worker runs is cleared by the next start.

`status --dir <directory>` prints one line, `status`: whether a worker is `running` and its `pid`, whether a stop
was requested, whether the last run `stopped` or `finished`, the latest epoch, the epochs taken, the jobs with
their phase (`computing`, `computed`, `committed`, `proving`, `over`, `lost`) and deadlines, the outstanding
claims and the totals. It reads only the directory; it opens no connection.

**Starting again.** A start with a directory an earlier run left unfinished, stopped or killed, takes that run up.
A computing program the earlier run left running is stopped first (`stale_computation_ended`). Then, for every job
that was not over, the chain decides (`resumed` with the `phase`, or `not_resumed` with the reason):

- a claim the mine has verified is collected like any outstanding one;
- a commitment the mine holds is proved once its commitment deadline has passed, inside its proof window, though
  the work window is long closed;
- a commitment the mine does not hold is sent while the epoch is the latest and its work window is open;
- a computation that was running is started again while its epoch is the latest in its work window, and the
  computing program goes on from its saved values;
- otherwise (`work_window_closed`, or `seed_changed` when the epoch's seed is not the one computed on) the saved
  values are deleted and nothing more is done for it.

`--epochs` counts the epochs of the unfinished run across its restarts; a run that ended with `done` is not taken
up, and the next start begins afresh. A kill between a transaction and the next save is covered by the chain:
what was sent is read back from the mine. A proof that was pending when the worker was killed may be sent again
by the next start; the mine skips the second one (`already_verified`), at the cost of its gas.

### Not a local chain

Without more, the worker sends transactions only on the local chain on this machine or on a chain through its
checked configuration (as `mine_epoch.py`): a settings file of any other chain number, or with an endpoint off this
machine, is refused (`not_a_local_chain`) before the key file is read.
`--non-local-chain-id <chain number>` is the explicit opt-in: it must give the chain number of the settings file
again, and any other number is refused the same way. It admits only a chain number that is neither the local one
nor one with a checked configuration (a file of a checked chain must still match its checked facts), and its
endpoints must still use HTTPS, or HTTP on this machine. The opt-in changes nothing else; every check above holds.
Running on a public chain needs a mine deployed with a modulus whose factors nobody knows, the deployment's own
measured margins and gas figures, and its own authorization: this program, its tests and its opt-in authorize no
deployment, signing or use of capital.

**A proof that misses its window earns nothing.** The work of that epoch is lost whole: there is no late proof,
no partial reward and nothing carried over. The program says so when it happens (`unpaid_work`, with the reason)
and goes on with the next epoch. The same holds for a commitment that is not recorded before the commitment
deadline (`not_committed`).

### One transaction an epoch, or two

The mine's `mine(commitment, proof, collections)` can carry, in one transaction, the commitment for the latest
epoch `L`, the proof for `L − 1` and collections for older epochs. Whether one machine can use it that way is a
matter of timing. Let

- `c` be the seconds after the start of `L` at which this machine has its commitment for `L` ready,
- `m` the proof margin (`miner.proof_margin_seconds` of the settings file: 900 seconds until measured for a chain),
- `P` the proof window, and
- `d` the seconds by which `L` was started after the commitment deadline of `L − 1`.

The proof deadline of `L − 1` falls `P − d` seconds after the start of `L`, so the proof and the commitment can
share a call only if

    c + m ≤ P − d

**A machine of the reference speed sends two transactions an epoch at the default margin**: it has `c` at 0.8 of
the work window, 2,880 seconds, and with `m` = 900 and `P` = 3,600 the left side is 3,780, above 3,600 whatever
`d` is. It sends `mine` with the proof and the collections as soon as the proof is built, and the commitment by
itself, with `recordCommitment`, when the computation ends. A machine sends the single call only if it is at least
`0.8 × W / (P − d − m)` times as fast as the reference (1.07 times when the epoch started on time), or on a chain
whose measured margin is at most `P − 0.8 × W − d` (720 seconds less the lateness). Nothing in this program or its
documentation says that a miner sends one transaction an epoch; what it sends depends on the four quantities
above, and the second transaction costs the 21,000 gas of a transaction beside the commitment's own.

How the program decides, at every look at which it holds a released proof that it has not sent:

1. **The margin.** `perp-miner proof-margin-rule` is asked with the later of the chain's time and this machine's
   clock. When the time left before that epoch's proof deadline is at or below the margin, the proof is sent at
   once, with the collections that are due, and with the commitment only if that happens to be ready. Whatever
   was predicted, a proof is never held past this point: saving the gas of a transaction never takes precedence
   over a deadline.
2. **The commitment is ready.** The proof, the commitment and the collections go in one call.
3. **No later epoch has started.** The start of the next epoch is then due. The program waits the seconds the wait
   rule derives for its recipient and then sends `mine` carrying the proof, which starts the epoch whatever becomes
   of the proof. If it has no proof in hand when its wait is over it sends `advance()`. It never uses a single
   `prove` for this.
4. **A later epoch has started.** The program predicts `c` and holds the proof for the shared call only if
   `c + m ≤ P − d` holds with the prediction. Otherwise the proof is sent now and the commitment follows by itself.

**The prediction of `c` is made from this machine's measured speed.** The speed is the computing time the
computing program reports in the `result` of the last epoch it computed (`compute_seconds`), divided by the
squarings of that run. A run that made fewer than half of the squarings, as one resumed from saved values near the
end of its computation does, leaves the speed as it was: its time is mostly starting and checking the saved
values. `--seconds-per-squaring` supplies a figure for the time before the first epoch is computed.
`c` is the time after the start of `L` at which the computation began (or the present moment, while it has not
begun) plus that speed times `T`. With no measurement there is no prediction, and the proof is not held. The
prediction can be wrong, for example when the machine is slowed during an epoch; rule 1 is what then sends the
proof in time. The program prints the quantities with every proof it sends (`timing`).

A commitment that is ready while a proof is still being built waits for it, though not past the margin before the
commitment deadline.

### What else it does

- **Collections.** A call carries the collections that are due: final epochs in which the recipient has a verified
  claim not yet collected, oldest first, at most `--collections-per-call` of them and never more than the mine's
  `maxCollections()`. At the start it looks back `--look-back` epochs (24) for claims left from an earlier run. A
  collection names its own epoch, so a void epoch or a failed collection does not hold up an older reward: one
  that the mine skips (`collection_skipped`) stays outstanding and is first in the next call. While a proof is
  coming, collections wait for it; when none is, they are sent in a `mine` of their own.
- **A composition that would not fit a block.** The gas limit of a `mine` call is set by the program (below).
  When it is above the gas limit of the smallest kind of block in the settings file, the commitment is left out
  and sent by itself; if the proof with its collections still does not fit, the proof is sent alone
  (`does_not_fit`).
- **Replacing a pending transaction.** The first bid is the gas price the endpoint reports, and never more than
  the user's highest price, `--highest-gas-price` (without it, `--highest-gas-price-multiple`, 8, times the price
  reported when the transaction is first sent). The replacements, same sender and nonce, are evenly spaced in time
  and rise by one constant factor, so that the last one bids the highest price at a stated moment: for a call
  with a proof, the proof deadline less the margin, or half of the time left when the margin is already reached;
  for a commitment, half of the time left before the commitment deadline; the earlier of the two for a call with
  both. There are `--replacement-steps` (6) of them, or as many fewer as it takes for each to be above the bid
  before it by the least increase of the settings file (`stuck_transaction_replacement`, 10%). The schedule
  follows the clock and not the price it sees. When the proof deadline passes with the call still pending at the
  highest price, the proof is reported as `unpaid_work` with the code `gas_price_above_highest`, the bids and the
  price the endpoint reports, and the program goes on. The pending transaction keeps its nonce: later transactions
  wait behind it and are included after it, which is how one sending key behaves on a chain and is not hidden here.
  That holds while an endpoint still shows the transaction. Once its replacements are used up the program asks
  every endpoint at every look whether it counts a waiting transaction of the sender at that nonce and whether
  it shows any of the bids by its hash; when none does, on the chain or waiting, the transaction will get no
  receipt, and the program lets it go (`dropped`): its nonce is free for the next transaction, and
  a commitment, proof, start, seed or collection it carried is sent again while its window is open. The next
  transaction takes the lowest nonce that the node does not count and no pending transaction holds, so the
  nonce given back is filled though a later transaction is still pending, and no gap stays in front of it. An
  endpoint that does not answer leaves the transaction pending, and a receipt that could not be read at a look
  gives nothing up at that look: a commitment or a proof whose deadline has passed is reported as lost, and its
  saved values removed, only once a look has read that there is no receipt. A hand-over to which no endpoint answered is held as
  pending too (`sent` with `sent_unconfirmed`), by the hash computed here.
- **Seed checks.** The latest epoch's seed is read at every look, and the starting block's hash and the seed are
  read again just before a commitment is sent and just before a proof is sent. When either has changed the
  program stops the computation, prints `seed_changed`, deletes the saved values of the old seed and takes the
  epoch up afresh, if enough of the work window remains by its measured speed (`skipped` when not). Nothing
  computed from the old seed is sent.
- **Saved values** of an epoch are deleted when its claim is verified or its proof is given up.
- **The margin of the first full epoch.** The benchmark's verdict is provisional, so the program measures the
  real thing. When the first delay computation it made from beginning to end is finished, it prints
  `speed_margin`: the seconds from starting the computing program to its result, by this machine's clock, and
  what that leaves of the work window, in percent of the window. `below` says whether that is under
  `--least-margin-percent` (10 unless given; a trial value). A machine of the reference speed leaves 20. After
  the first report the step is printed again only for an epoch that is below the percentage. It is a report and
  changes nothing the program does: an epoch whose computation does not finish in its window is `abandoned`
  as before. The time is the clock's, so it includes whatever else the core was doing, the proof of the epoch
  before among it when the two share a core. A computation that was resumed is not measured.
- **The gas limit of `mine`.** A node's estimate comes out too low for a call whose items are skipped rather than
  failed. The limit is what the items before the last are expected to use, plus the least gas of an item and the
  reserve the mine keeps for each item still to report (both read from the mine), with 5% of headroom. The
  expected uses are the figures of ticket 202's record: 130,000 for the advance, 120,000 for the first collection
  and 70,000 for each further one, 40,000 for a commitment. **They were measured on a local node at Cancun's
  prices and on no public chain.**

### Steps it prints

Beside the steps of `mine_epoch.py`, whose fields are unchanged (`sent` gains `gas_price`, `replacements` and
what the transaction carried):

| `step` | Fields | Meaning |
|---|---|---|
| `plan` | `proof_margin_seconds`, `collections_per_call`, `block_gas_limit`, `epochs`, `highest_gas_price`, `seconds_per_squaring`, `least_margin_percent` | What the run will go by |
| `speed_margin` | `epoch`, `seconds_needed`, `work_window`, `margin_percent`, `least_margin_percent`, `below`, `first_full_epoch` | After the first computation made from beginning to end, and after any later one that is below the percentage: what it left of the work window |
| `outstanding` | `epochs`, `looked_back` | Verified claims found uncollected at the start |
| `submitted` | `action`, `nonce`, `gas`, `gas_price`, `highest_gas_price`, `reach_highest_at`, `replacements_planned`, `transaction`, and `proof_epoch`, `commitment_epoch`, `collections`, `start`, `seed`, `reason` as they apply | A transaction was handed to an endpoint; `sent` follows when the chain has included it |
| `replaced` | `action`, `nonce`, `gas_price`, `highest_gas_price`, `transaction`, `replaces`, `replacements_left` | A pending transaction was sent again at the next price of its schedule |
| `dropped` | `action`, `nonce`, `code`, `sent`, `transactions`, `detail`, and the parts it carried | A pending transaction whose replacements are used up and which no endpoint shows any more: its nonce is free again and its parts are sent again while their windows are open |
| `not_sent` | `action`, `code`, `reason`, `sent` | A call the mine would refuse, or one that every endpoint answered by refusing |
| `holding` | `epoch`, `held_for`, `not_past` | A released proof is held, for the `shared_call` or for the miner's `own_wait` before a start; never past `not_past`, the proof deadline less the margin |
| `timing` | `epoch`, `proof_epoch`, `c`, `m`, `P`, `d`, `shares_a_call`, `sent`, `reason`, `seconds_per_squaring` | With every proof sent: the quantities of the condition, whether it held, and why the proof went now (`margin_reached`, `commitment_ready`, `start_due`, `no_shared_call`). `c` is the prediction, or the measured value when the commitment went in the same call |
| `does_not_fit` | `block_gas_limit`, `proof_epoch`, `commitment_epoch`, `collections`, `sent`, `gas` | The composition wanted, and what was sent in its place |
| `skipped`, `abandoned` | `epoch`, `code`, and the seconds left and needed | An epoch not taken up for want of time, or a computation that did not finish in its window |
| `not_committed` | `epoch`, `commit_deadline`, `code`, and the bids when a transaction carried it | The commitment was not recorded in time: nothing can be proved for that epoch |
| `unpaid_work` | `epoch`, `what`, `code`, `detail`, `proof_deadline`, and `highest_gas_price`, `last_gas_price`, `gas_price_seen`, `transactions` when a transaction carried it | The proof was not verified inside its window; the epoch earns nothing |
| `collection_skipped` | `epoch`, `recipient`, `code` | The mine skipped a collection; it stays outstanding |
| `preflight` | `mine_code_bytes`, `token_code_bytes`, `gas_price_seen`, `sender`, `balance`, `gas`, `highest_gas_price`, `needed` | The deployment and the funds were checked before anything was signed |
| `stale_computation_ended` | `pid` | A computing program an earlier run of the directory left running was stopped |
| `resumed` | `epoch`, `phase`, `commit_deadline`, `proof_deadline`, and `commitment` | A job of an earlier run is taken up |
| `not_resumed` | `epoch`, `code`, `commit_deadline`, `proof_deadline` | A job of an earlier run that can no longer be finished; its saved values are deleted |
| `stopped` | `epoch`, `taken`, `jobs`, `detail` | The run ended on a stop request; a later start goes on from its state |
| `status` | see "Stop, status and starting again" | The answer of `keep_mining.py status` |
| `stop` | `requested`, `was_running`, `pid`, `stopped` | The answer of `keep_mining.py stop` |

`speed_margin`, `holding`, `timing`, `does_not_fit`, `skipped`, `abandoned`, `not_committed`, `unpaid_work`, `collection_skipped`, `dropped`,
`preflight`, `stale_computation_ended`, `resumed`, `not_resumed`, `stopped`, `status`, `stop`,
`gas_price_above_highest`, `not_included`, `not_enough_work_window`, `no_code`, `insufficient_funds`,
`already_running` and `seed_changed` as a reason are this program's own names and have no row in the
specification's table yet.

### How many delay computations a faster machine completes

If the reference machine needs a fraction `u` of the work window for one delay computation, a pipeline `k` times
as fast completes

    floor(k / u)

delay computations in one work window, one for each recipient address, and each earns a full share of the
epoch's budget. The formula has no upper end: a pipeline twice as fast again completes twice as many, and nothing
in the rules or in this program limits what fast hardware gains.

Evaluated on what has been measured. `u` is 0.8 by the specification. The one machine measured with this program
is that of "Measurements" below, one core of an Intel Core i9-10850K: 1,244 ns per squaring with proving at
0.104 of computing, over 2^30 squarings. The reference machine has not been measured; the specification's
estimate for it is 1,386 ns per squaring with proving between 0.09 and 0.13 of computing. Against that estimate

    k = (1,386 × (1 + h)) / (1,244 × 1.104)      1.10 at h = 0.09,  1.14 at h = 0.13
    floor(1.10 / 0.8) = floor(1.14 / 0.8) = 1

so that machine completes one delay computation a window. The formula gives 2 from `k` = 1.6, 3 from `k` = 2.4
and 10 from `k` = 8. The range across the supported processors is not measured: one processor has been, on one
day, computing and then proving, not both at once. The complete job, both at once on one core, is what
`perp-miner benchmark` measures ("The benchmark" below, with the record of this same machine); ticket 178 covers
the other platforms.

### Limits

- **The proof margin is not measured for any chain.** Measuring it, and the replacement schedule that goes with
  it, on a public chain belongs to the measurements before a deployment.
- **No relayer.** Every transaction is the sending key's own, with a tip of zero.
- **A receipt is read from the endpoint that took the transaction**, and what the transaction left behind is then
  read through the comparison of endpoints. A block replaced after a proof was included is noticed only for the
  latest epoch's seed; the program does not prove an epoch a second time because its proof's block was replaced.
- **One sending key, one pending queue.** A transaction stuck at the user's highest price holds back the ones
  after it for as long as an endpoint shows it; one that no endpoint shows any more is let go (`dropped`).
- **The local node must price as the contracts were built**, at Cancun. Anvil 1.8.3 left at its default prices
  one call of the built-in modular exponentiation at 522,240 gas where Cancun prices it at 87,040 (2,048-bit base
  and modulus, 256-bit exponent). That is above the most gas the mine gives one item, so every proof in a `mine`
  call is skipped (`BuiltInOperationFailed`). The local-chain script starts its nodes with `--hardfork cancun`
  for that reason.
- **One epoch is computed at a time**, for one recipient, and the proof is built by a second process: two cores
  are busy for the minutes a proof takes.

### Checked by

    python -B -m unittest discover -s tests -p 'test_perp_miner_keeps_mining.py'       # about seven minutes
    python -B -m unittest discover -s tests -p 'test_perp_miner_documentation.py'
    python -B scripts/perp_miner_keeps_mining.py                                       # the three timing runs

The first runs eleven scenes at once, each on a local chain of its own, with the windows of the real configuration
scaled to short epochs: a work window and a proof window of 40 seconds for 3,600, a margin of 10 for 900. The
script paces the miner by holding back the computing program's result (`scripts/perp_miner_pace.py`), starts the
epochs at a chosen lateness, and stands in for the fee market. What the three timing runs showed is in the
ticket's file, `docs/tickets/perp/47-miner-proves-one-epoch-while-computing-the-next.md`. The scene `restarted`
stops the real worker with `stop` after its first commitment and kills it with SIGKILL after the work window of
its second epoch has closed, starting it again each time; every committed epoch is proved once and collected. The
same file checks the preflight refusals, `status` and `stop` on a worker left running (no computing program is
left behind), and the opt-in for a chain that is not local, each as a user runs them, one command at a time.

The third compares results at lengths that cross saved values and end between two with Python's own arithmetic,
and what `perp-miner arithmetic` says of the processor with what the system says.

## The published builds: one for each platform, an image, and their manifest

    python -B perp_miner/build_artifacts.py --out perp_miner/build/artifacts [--fetch]

One run of the build script writes an index directory. Nothing in it is published: it stays in the build output,
and `artifact_index.py serve` answers for it on 127.0.0.1 only.

| File | For | Target |
|---|---|---|
| `artifacts/perp-miner-0.2.0-linux-x86_64` | Linux on 64-bit Intel and AMD processors | `x86_64-linux-musl`, static |
| `artifacts/perp-miner-0.2.0-linux-aarch64` | Linux on 64-bit ARM processors | `aarch64-linux-musl`, static |
| `artifacts/perp-miner-0.2.0-macos-arm64` | macOS on Apple processors | `aarch64-macos` |
| `artifacts/perp-miner-0.2.0-image-linux-amd64.oci.tar`, and `image/` as an OCI image layout | Windows, through Docker Desktop; any system that runs Linux containers | `linux/amd64` |
| `manifest.json` | each artifact with its hash, its target, its arithmetic path and how it was checked | |

**The inputs are pinned by hash**, and the script compares each before it unpacks anything: the Zig toolchain
0.15.2 (its C compiler and linker, and the C library of each target), GMP 6.3.0 and OpenSSL 3.5.9 (of which only
`crypto/bn/asm` is used). They are looked for in `--cache` (`~/.cache/coremine-miner-build`) and fetched from their
publishers only with `--fetch`. The build runs on Linux on a 64-bit Intel or AMD processor, takes about a minute,
and starts from an empty work directory every time. It also uses the `make`, `m4`, `perl` and `nm` of the machine,
which are not pinned; the manifest records their versions.

**Two clean runs give the same hashes.** That was compared on one machine, with the two runs in directories of
different depth. Whether another machine gives the same hashes has not been tried. The image is built without a
time, a user or compression, so it is the same file too, and its manifest digest is in `manifest.json`.

**The three checks.** After building, the script puts each artifact it can run through `artifact_checks.py`:

1. the vector check of ticket 16: every proof vector but `long-by-factors`, comparing the base, the result, the
   work fingerprint, the hint, the prime and the proof value;
2. the resume check: a run of 1,000,000 squarings killed after 200,000 and started again, which must go on from
   a saved value, square exactly what was left, and give the result and the proof the reference model gives;
3. the benchmark of ticket 52 in its one-minute form at a length of 1,900,000,000 (inside the planning range;
   `T` is not set), whose verdict must be the rule's answer to the figures it printed.

`python -B perp_miner/artifact_checks.py <program>` runs the three on any one program.

What was run, on the one machine available (an Intel Core i9-10850K, which has MULX and ADX and no AVX-512), and
recorded in `docs/research/perp-expansion/miner-artifacts/manifest.json`:

**The recorded source hash changed with ticket 252**, from `b907dd81729b7539d8801436055bde7c33f7f8511c81ae28542e15cd7d3c553c`
to `f00894d63219816e1cd32e2d5c22d69a4171ef64a5543c6ed58ffe26ab0baeba`, because `src/miner.c` now makes its directory
with mode 0700 and its file of saved values with mode 0600 whatever the file-creation mask, and stops at a symbolic
link in the file's place. No arithmetic, no construction and no output field changed. The manifest was not edited:
every artifact was built again from the new source by one run of the build script with its checks, and that run's
manifest replaced the one of ticket 178 (which is in the history at commit `4b5afab`), so all four artifact hashes
and the image digest are new. That run's benchmark shared its processor core with other jobs (core share 0.870,
against 0.998 in ticket 178's run), so its timing in the table is slower for that reason and says nothing about
the change; the timings of each arithmetic path further down are ticket 178's and were not taken again.

| Artifact | How it was run | Vector check | Resume check | Benchmark |
|---|---|---|---|---|
| Linux, Intel and AMD | on this processor | passed; again on each slower path of the build; and again under qemu's model of a processor with no MULX, ADX or AVX (`qemu64`), where the program took the path without them by itself | passed | passed: 702 ns a squaring with 0.870 of the core (608 ns computing alone), proving 0.260 of computing, 1,017 ns for the complete workload, margin 46.3% against 1,900,000,000 squarings; provisional. Ticket 178's run of the earlier source, with 0.998 of the core: 487 ns, 0.263, 616 ns, margin 67.5% |
| Linux, ARM | **under processor emulation** (qemu-aarch64 11.1.1), not on an ARM processor | passed | passed | passed as a check of the command. **Its timing is not a measurement of ARM speed** and is labelled so in the manifest |
| macOS, Apple | **built, not run**: no Apple machine was available | not run | not run | not run |
| Container image | from a clean pull of the local index, **started with bubblewrap, not with Docker** | passed | passed, with the saved values on a mounted directory | not asked of the image |

**"Built, not run" is evidence still missing.** The manifest lists every such artifact at its end, under
`evidence_still_missing_before_the_notice_that_precedes_a_deployment`, with the reason. Today that is the macOS
build. `other_limits_of_this_evidence`, just before it, says what the runs that were made do not show: the ARM
build has run only under emulation, the image has not been pulled or started by Docker and not on Windows, and
no full-length run with a calibrated length was made on any processor (a gate before a mainnet proposal, with no
ticket). The script ends with status 1 if a check that was made did not pass.

**For the package of ticket 117.** `artifact_index.artifact_for(<index directory>, <platform>)` gives the file
for `linux-x86_64`, `linux-aarch64`, `macos-arm64` or `container-linux-amd64` after comparing its hash with the
manifest's, and refuses a file whose hash is another. The package takes its miner from there and builds none.

**Licences of what is linked in.** GMP is under the LGPL version 3 or the GPL version 2, OpenSSL's assembly under
the Apache License 2.0, the C library of the Linux builds (musl) under the MIT licence. The Linux builds link GMP
statically. Publishing a build means shipping the notices and meeting the LGPL's terms for a statically linked
program; that is for whoever publishes, and nothing here does.

### The arithmetic path

    perp-miner arithmetic

prints one object: the path this run would use for the delay computation (`delay_computation`), the paths the
build has (`paths_in_this_build`), the versions of GMP and OpenSSL, and what of this processor bears on the choice
(`processor_has_mulx_and_adx`, `processor_has_avx512_ifma`; `null` on ARM).

| Path | Where | What it is |
|---|---|---|
| `openssl_montgomery_assembly_mulx_adx` | the Intel and AMD build, on a processor with MULX and ADX (Intel from 2014 or 2015, AMD from 2017) | OpenSSL's `bn_mul_mont`, the routine written for those two instructions |
| `openssl_montgomery_assembly_without_mulx_adx` | the Intel and AMD build, on any other processor | the same function, the routine for the plain multiply instruction |
| `openssl_montgomery_assembly_armv8` | the ARM builds, Linux and macOS | OpenSSL's `bn_mul_mont` for 64-bit ARM |
| `montgomery_squaring_on_gmp_limb_routines` | every build; the only path of a build from the Makefile | Montgomery's reduction written here on GMP's `mpn_sqr` and `mpn_addmul_1` |

**No path uses vector instructions, and there is none for AVX-512 IFMA.** A processor that has the newest vector
instructions runs the path of one that has not. This is the specification's "faster arithmetic path available on
processors without the newest vector instructions": the published program is as fast as the open assembly for
ordinary multiply instructions, and it does not use the published code that is faster still on the processors
that have AVX-512 IFMA (about 350 ns a squaring on a 2018 laptop chip, by its authors' figure in
`docs/research/perp-expansion/core-time-mining/hardware-and-sybil-economics.md`). Whoever runs such code
privately on such a processor is faster than this program there.

`PERP_MINER_ARITHMETIC=no_mulx_adx` or `=gmp` in the environment makes a run take that slower path, for checking
it; any other value is refused. The numbers do not depend on the path: the vector check passes on each.

Measured by the one-minute benchmark on one core of the Intel Core i9-10850K, 2026-10-11, the machine running
other jobs, one run each:

| Path | Computing, per squaring | Proving, as a fraction of computing | Complete workload, per squaring |
|---|---|---|---|
| `openssl_montgomery_assembly_mulx_adx` | 487 ns | 0.263 | 616 ns |
| `openssl_montgomery_assembly_without_mulx_adx` (asked for with `PERP_MINER_ARITHMETIC`) | 790 ns | 0.160 | 919 ns |
| `montgomery_squaring_on_gmp_limb_routines` (asked for) | 1,036 ns | 0.121 | 1,164 ns |
| the program before ticket 178: GMP, a division after every squaring (ticket 52's one-minute run) | 1,219 ns | 0.103 | 1,347 ns |

The proving fraction rose because the proof was not made faster: it still takes about the same time, against a
computation that takes less than half. Building the proof with the same assembly is not done.

### On Windows: one command

Windows is served by the container image, which Docker Desktop runs as a Linux container. With the image in a
registry, one command in PowerShell computes and commits, keeping the saved values in the folder `coremine-miner`
beside where it is typed:

    docker run --rm -v "${PWD}\coremine-miner:/data" <registry>/coremine/miner:0.3.0 run --dir /data/values --chain-id <id> --mine 0x<20 bytes> --modulus 0x<256 bytes> --squarings <T> --rounds <R> --epoch <n> --seed 0x<32 bytes> --recipient 0x<20 bytes>

Everything after the image's name is an argument of `perp-miner` as described under "Running `perp-miner`". The
image holds the Intel and AMD program and nothing else; `/data` is where it expects a folder of the machine, and
a run stopped and started again with the same command goes on from the values saved there. Leave `--cpu` to the
program when benchmarking in a container.

This example names the current 0.3.0 source build; the historical 0.2.0 image above remains unchanged.
`<registry>` is wherever the image is published, which is for the owner and has not happened. From the local
index on the same machine it is `localhost:<port>`, after `python -B perp_miner/artifact_index.py serve
perp_miner/build/artifacts --port <port>`.

**This command has not been run with Docker or on Windows.** On the machine that built the image the Docker
service was not available to the build. What was done instead: the image was pulled from the local index over
the registry protocol by `artifact_index.pull_image`, every digest checked, its layers unpacked into an empty
directory, and its entry point started by bubblewrap with a directory mounted at `/data`; there it passed the
vector check and the resume check. Docker's own client (`docker buildx imagetools inspect`, which needs no
service) read the image's manifest from the local index and resolved the tag to the digest that was built; it
pulls no layer and starts nothing.

### What the macOS build does differently

macOS cannot keep a process to one processor core, so there `benchmark` refuses `--cpu`, runs its two threads
wherever the system puts them, prints `"kept_to_one_core":false` and marks every verdict provisional: the time
per squaring and the proving fraction are still each thread's own processor time, but a neighbour on the core no
longer shows in the core share. None of this has been run.

## The benchmark: can this machine meet the deadline

    perp-miner benchmark --modulus 0x<256 bytes> --squarings <T> --dir <directory on a disk> \
                         [--window <seconds>] [--seconds <duration>] [--cpu <number>] \
                         [--rounds <R>] [--spacing <S>] [--digit-bits <k>]

    perp-miner benchmark ... --seconds 60          # the one-minute form: the same verdict, provisional

The benchmark does the complete sustained job of a miner left running, on one processor core: it computes one
delay computation and saves its values while the delay computation before it is proved on the same core. It
first computes the one that will be proved, alone (`prepared`). Then it starts the proof in a second thread and
the next computation in the first, both kept to one core (`--cpu`, or the core the program happens to be on), and
measures until both are done. It works on a statement of its own (chain 0, the zero address, epochs 0 and 1),
reads no chain, loads no key, prints no value of either computation and deletes its saved values at the end.

**The floor is given as arguments**: `--squarings`, the length `T` of one delay computation, and `--window`, the
work window `W` in seconds (3,600 unless given). The floor is `W / T`: the most time one squaring may take, with
the proving and everything else on the core counted in, for one delay computation an epoch to fit the window.
`T` is not set (the specification's planning range is 1.84 to 1.91 billion), so a verdict is only as good as the
`T` it was given.

What it prints in the `benchmark` step:

| Field | Meaning |
|---|---|
| `computing_ns_per_squaring` | `t`: the processor time of the computation, saving included, over its squarings, measured while the proof was built on the same core. `computing_alone_ns_per_squaring` is the same for the computation made alone before it |
| `proving_fraction` | `h`: the processor time of building the proof (the search for the hint, the proof from the saved values, the check) over that of the computation it proves, at the full length `T` |
| `proving_fraction_at_measured_length`, `proof_seconds`, `proof_multiplications` | The same fraction as measured at the length of this run, the processor time of the proof, and the multiplications and squarings it made |
| `core_share` | The processor time of the two threads over the time that passed on the clock: 1 when they had the core to themselves, about a half when one other busy process shared it |
| `workload_ns_per_squaring` | The time per squaring under the complete workload: `t × (1 + h) / core_share` |
| `elapsed_ns_per_squaring`, `seconds`, `measured_squarings` | The time that passed on the clock from the start of the second computation until it and the proof were both done, over the squarings of the run. At the full length it equals `workload_ns_per_squaring` |
| `floor_ns_per_squaring` | `W / T` |
| `margin_percent` | `100 × (1 − workload / floor)`: what is left of the floor. Negative when the machine is too slow |
| `verdict` | `clears_the_floor` when the workload is at or under the floor, `below_the_floor` otherwise |
| `form`, `provisional` | `full` and `false` for the full-length run; `one_minute` for `--seconds 60` and `shortened` for any other duration, both `true` |
| `kept_to_one_core` | `true` on Linux. `false` on macOS, where the two threads cannot be kept to one core; `provisional` is then `true` at any length |

The exit status is 0 for either verdict; 2 after `refused`.

**The margin of the reference machine is 20.** By the calibration rule the reference machine needs `u` = 0.8 of
the window, so against the `T` its own figures give it has a fifth of the floor left. A machine with a margin
near zero misses the deadline whenever anything else takes the core for a moment, and a missed deadline earns
nothing for that epoch.

`perp-miner benchmark-rule --computing-ns <t> --proving-fraction <h> --squarings <T> [--window <W>]
[--core-share <s>]` is the same arithmetic answered from its arguments, without measuring anything.

### The full-length form and the one-minute form

Without `--seconds` the run is the full length: `T` squarings alone and then `T` more beside the proof of the
first, about two work windows on a machine near the floor. Nothing is scaled and the verdict is not provisional.

With `--seconds` the same job is cut to a length that takes about that long in all, in whole spacings. A short
proof is not a small copy of a long one: of its `T / k + w × 2 × 2^k` multiplications the second part is the same
at every length (1,638,400 at the defaults), so the fraction measured on a short run is too high. The program
therefore takes the measured time per multiplication of the short proof and the count a proof of the full length
makes, and reports that as `proving_fraction`; the fraction as measured is beside it. **The verdict of every
shortened run is provisional** (`"provisional": true`): the scaling is an estimate, a short run's saved values
fit in the processor's cache where a full run's do not, and a minute says nothing of what the machine does in
its worst hour. `--seconds 60` is the one-minute form of the specification. `keep_mining.py` checks the verdict
against the real thing in its first full epoch (`speed_margin`, above).

A duration too short for one proof at the spacing is refused (`invalid_field`, `seconds`); for runs of a few
seconds pass a small spacing, for example `--spacing 64 --digit-bits 8`.

### What the benchmark does not show

- **One core, one moment.** It measures the core it ran on while it ran. Another process on that core, or on the
  other hardware thread of the same physical core, shows in `core_share` or in `t`; the record below has a run
  with a second process on the core.
- **A thread, where the miner left running uses a process.** `keep_mining.py` builds a proof in a second
  process, which the system may put on another core. The benchmark holds both to one core, which is the job the
  calibration rule describes and the stricter of the two.
- **The proving fraction covers building the proof**, not the reads of the chain, the transactions or the
  program that drives them.
- **Linux only.** Keeping to one core uses `sched_setaffinity`; the builds for other platforms are ticket 178.
- **The test modulus** in every run recorded here. The time of the arithmetic depends on the size of the modulus
  and not on its value, which is an expectation and has not been measured against the real modulus.

### Calibrating `T`: the script and the record

    python -B scripts/perp_miner_calibrate.py --out <record.json> [--seconds <duration>] [--one-minute yes] \
        [--shared-seconds <duration>] [--cpu <number>] [--reference-machine "<statement>"]

The length of the delay computation is fixed by measuring the published miner on the reference machine, one
core of a 2015 desktop processor, doing the complete sustained job:

    T = u × W / (t × (1 + h))        u = 0.8, W = 3,600 seconds, and u × (1 + h) must not exceed 1

The script builds the miner, picks the least busy core, runs the benchmark on it with the core to itself, runs
it twice more for `--shared-seconds` (alone, and with a second process that never yields pinned to the same
core), and writes a record: the processor, every run as the benchmark printed it, `t`, `h` and the `T` the
formula gives for that machine, and what sharing the core did to the verdict. A record that exists gains the
machine as a further entry.

**Whether a machine is the reference machine is a statement of the person running the script**
(`--reference-machine`), because it cannot be read from the machine. Without it the record says that `T` remains
unset and why, and the figure is that machine's own. With it, `T` is reported as measured only from a
full-length run with the core to itself. In no case does the script write a configuration: fixing `T` for a
deployment is a separate recorded decision.

### The record so far: one machine, not the reference machine, and `T` unset

`docs/research/perp-expansion/miner-calibration/record.json`, written by the script on 2026-10-11 with
`--seconds 600 --one-minute yes --shared-seconds 60`. One machine was available: one core of an Intel Core
i9-10850K (2020), Linux x86-64, gcc 16.2.1 `-O2`, GMP 6.3.0, the test modulus, the defaults `S` = 2,400 and
`k` = 12, on processor 8, whose physical core was idle before the runs while the machine as a whole was running
other jobs (load average 2 to 4). **It is not the reference machine, so `T` remains unset**; the record says so
and why. Verdicts are against `T` = 1,900,000,000, a planning figure, which makes the floor 1,894.7 ns.

| Run | Squarings measured | `t` | `h` at full length | `h` as measured | Core share | Workload | Margin | Verdict |
|---|---|---|---|---|---|---|---|---|
| Ten minutes, core to itself | 232,605,600 | 1,224.3 ns | 0.1083 | 0.1116 | 0.9985 | 1,358.8 ns | 28.3% | clears the floor, provisional |
| One minute, core to itself | 22,845,600 | 1,223.5 ns | 0.1026 | 0.1451 | 0.9985 | 1,351.0 ns | 28.7% | clears the floor, provisional |
| One minute again, core to itself | 22,804,800 | 1,226.4 ns | 0.1030 | 0.1458 | 0.9986 | 1,354.6 ns | 28.5% | clears the floor, provisional |
| One minute, a second process on the core | 22,742,400 | 1,217.0 ns | 0.1027 | 0.1455 | 0.5330 | 2,517.7 ns | −32.9% | below the floor, provisional |

- **What the formula gives for this machine**: from the ten-minute run, `T` = 0.8 × 3,600 / (1,224.251572 ns ×
  1.108255) = 2,122,668,221, with `u × (1 + h)` = 0.887. That is this machine's figure from a shortened run. It is
  not the calibrated `T` and goes into no configuration.
- **A second process on the core changes the verdict.** The same one-minute job on the same core went from
  clearing the floor with 28.5% to spare to missing it by 32.9%: the two threads had 0.533 of the core in place
  of 0.999, and the time per squaring of the workload rose from 1,354.6 to 2,517.7 ns. `t` and `h`, which are
  processor time, did not move; the clock did. One busy neighbour on the core is enough to lose every epoch.
- **The one-minute form agreed with the ten-minute run to within half a point of margin** here (28.5% and 28.7%
  against 28.3%), with `h` scaled to 0.103 where the longer run gives 0.108. That is one machine on one day.
- **No full-length run has been made**, on this machine or any other: the longest is these 232,605,600 squarings,
  about an eighth of the planning length. The proving fraction at full length is therefore an estimate in every
  row. Full-length runs on Intel, AMD and ARM processors are a gate before a mainnet proposal
  (`deployment-and-gates.md`, section 6, gate 2), and the measurement on the reference machine is what fixes `T`
  before a test-network deployment.

### Checked by

    python -B -m unittest discover -s tests -p 'test_perp_miner_benchmark.py'       # about two minutes
    python -B -m unittest discover -s tests -p 'test_perp_miner_calibration.py'     # about one minute
    python -B -m unittest discover -s tests -p 'test_perp_miner_speed_margin.py'    # about two minutes, local chains

## Running `perp-miner`

    perp-miner run --chain-id 31337 --mine 0x<20 bytes> --modulus 0x<256 bytes> --squarings <T> --rounds <R> \
                   --epoch <n> --seed 0x<32 bytes> --recipient 0x<20 bytes> --dir <directory for saved values>

Tip terms, both optional: `--tip <base units>` (the relay tip in token base units, a whole number in decimal,
default 0) and `--payee 0x<20 bytes>` (the address the tip is paid to, default the zero address). A tip of zero
with the zero address offers nothing; a tip above zero with the zero address is paid to whoever submits the proof.
`--budget <base units>` (the budget of the epoch) makes the `terms` step report the break-even count. The mine
refuses a proof whose tip is above the first-era budget; this program does not know that budget and does not check.

`run` stops after the commitment. To get the result and the proof, after the commitment deadline:

    perp-miner prove <the same arguments> --commit-deadline <unix seconds> --settled-blocks <k> \
                     --boundary-report <number>:0x<hash>:<timestamp>:<latest> [--boundary-report ...] \
                     [--trusted-endpoint yes]

`prove` finishes the computation if it is not finished, prints the same steps as `run`, and then applies the
release rule. Give one `--boundary-report` for each endpoint (at most 16): the number, hash and timestamp of the
block that endpoint shows at or after the deadline, and the number of the latest block it shows.
`--settled-blocks` is the setting of the chain's settings file for a settled block. The Python drivers pass the
reports of `EndpointComparison.deadline_passed` as they are (`mine_epoch.release_rule_arguments`): each
endpoint's own latest block, never one computed from the setting, so this check is of what the endpoints showed. `prove` takes no clock: it
reads this machine's.

For a settings file using `chain_tag`, version 0.3.0 instead takes `--settled-tag safe` (or
`finalized`) and one `--tag-boundary-report <number>:0x<hash>:<timestamp>:<certified_tag_height>`
per endpoint. The chain-facing client checks each boundary's canonical hash against that endpoint's
actual certified tag history immediately before invoking the worker. The fourth field is that
endpoint's tag height, which must cover the boundary; it is never an invented block depth.
Tag and block-count options cannot be mixed. The native worker has no network or key and cannot
certify these supplied reports itself. Tags concern accounting reads and proof release; prices and
transaction deadlines retain their existing rules.

Optional: `--spacing <S>` (squarings between saved values, default 2,400), `--digit-bits <k>` (default 12; the
spacing must be a multiple of it), `--report-every <squarings>` (how often a `saved` line is printed and the file is
forced to disk, default 16,777,216, rounded up to a multiple of the spacing), `--hint-from <j>` (where the search
for the hint starts, default 0; any passing hint is as good as another).

`perp-miner version` prints the program's name and version as one object, `{"step":"version","program":"perp-miner",
"version":"0.3.0"}`, and does nothing else. A release's compatibility manifest names the miner by it
(`scripts/perp_release_manifest.py`, ticket 198). Ticket 178 changed the arithmetic of the delay computation and
added the `arithmetic` command without raising the version, because the recorded compatibility manifest of the
test-network release then named 0.2.0 and what the program read and printed for a statement did not change.
Ticket 215 raises the source version to 0.3.0 for the explicit tag-certificate input and output. The published
0.2.0 artifacts and their measurements above remain historical artifacts; they do not implement this extension. A built
artifact is identified by its hash in the manifest of the artifacts, not by this number.

Exit status 0 after `done`; 2 after `refused` (the request cannot be served as stated, or the release rule
withholds the result); 1 after `failed` (a file or memory problem on this machine).

## Output

One JSON object per line on standard output, in this order. Field names are stable; later tickets add steps and
fields and do not rename these. Hashes, addresses and values modulo `N` are `0x` strings at the widths of the
vector description (32, 20 and 256 bytes); counts are JSON numbers.

| `step` | Fields | Meaning |
|---|---|---|
| `start` | `program`, `version`, `chain_id`, `mine`, `modulus_identifier`, `epoch`, `seed`, `recipient`, `squarings`, `rounds`, `spacing`, `spacing_is_provisional`, `digit_bits` | The statement as the program read it |
| `terms` | `tip`, `payee`, `paid_to`, `budget`, `break_even_count` | The terms the commitment will carry, before any commitment exists. Amounts are base units as decimal strings. `paid_to` is `nobody`, `payee` or `whoever_submits_the_proof`. `budget` and `break_even_count` are `null` unless `--budget` was given; the count is also `null` for a tip of zero |
| `base` | `h`, `g` | The hash `h` and the base `g` |
| `resume` | `resumed`, `saved_value`, `squarings_done`, `discarded_saved_values` | Whether saved values were found, the number of the saved value the run goes on from (value `k` is `g` squared `k × spacing` times), the squarings it stands for, and how many saved values were discarded as damaged |
| `saved` | `saved_values`, `squarings_done` | Printed every `--report-every` squarings: that many values are on disk, the base included |
| `result` | `commitment`, `squarings_this_run`, `compute_seconds`, `saved_values`, `disk_bytes`, `saved_values_file` | The commitment `c` with the tip and the payee of `terms`, the squarings and the time of this run, and the disk space the saved values use. The result itself is not here: `run` ends after this step |
| `release` | `y`, `fingerprint`, `tip`, `payee`, `commit_deadline`, `clock`, `boundary_block`, `boundary_hash`, `boundary_timestamp`, `endpoints` | Only from `prove`, and only when the release rule allows: the result in canonical form, the work fingerprint `w`, the terms a proof submission carries, and what the rule was answered from, this machine's clock included |
| `prime` | `hint`, `prime` | Only from `prove`, after `release`: the hint `j` and the prime `ℓ` it gives |
| `proof` | `pi`, `verified`, `proof_seconds`, `proof_fraction_of_computing` | Only from `prove`, after `release`: the proof value in canonical form; the time to build it, the search for the hint included; and that time as a fraction of the computing time |
| `done` | | |
| `refused` | `code`, `field`, `detail`; from the release rule also `try_again`, `try_again_at` | Ends the run. Codes: `invalid_field` (the code of `interfaces.md`, section 4), `proof_invalid` (the same list), two the contract tickets have not named yet, taken from the reference model: `base_zero_or_one`, `no_hint_passes`, and the codes of the release rule below |
| `failed` | `what`, `detail` | Ends the run |

`proof_fraction_of_computing` is `proof_seconds / (compute_seconds × squarings / squarings_this_run)`: the time to
build the proof against the time the whole computation takes at the speed this run measured. For an uninterrupted
run that is simply `proof_seconds / compute_seconds`. It is `null` when this run squared nothing.

The program prints a proof only after checking it against the verifier's equation (`π^ℓ × g^(2^T mod ℓ)` is `y`
or `N − y`); `verified` is always `true` in a `proof` line.

## The release rule

A proof contains the result, so handing one to a relayer or to the chain is a disclosure. `prove` releases the
result and the proof only when all of these hold; the rule is one pure function (`release_rule` in
`src/miner.c`), and `release-rule` answers it from arguments alone, the clock included:

    perp-miner release-rule --commit-deadline <unix seconds> --clock <unix seconds> --settled-blocks <k> \
                            [--boundary-report <number>:0x<hash>:<timestamp>:<latest>]... [--trusted-endpoint yes]

It prints `{"step":"release_rule","release":true|false,"code","field","detail","try_again","try_again_at"}`; the
last five are `null` when the answer is to release. The conditions, in the order they are examined, with the code
of the first that fails:

| Condition | Code when it fails | `try_again` |
|---|---|---|
| Some endpoint has reported a block | `no_boundary_block` | `next_block` |
| With one endpoint, the user has marked it as trusted (`--trusted-endpoint yes`) | `endpoint_not_trusted` | `when_endpoints_change`: add a second endpoint or mark this one |
| With two or more, every endpoint reports the same number, hash and timestamp. Marking as trusted excuses nothing here | `endpoints_disagree` | `next_block` |
| The block's timestamp is at or after the commitment deadline: it is the *boundary block* | `deadline_not_reached` | `next_block` |
| The boundary block is settled by the setting passed in: at every endpoint, `latest − number + 1 ≥ --settled-blocks`, the count `perp_services/endpoint_comparison.py` uses for the settings file's `block_count` rule | `boundary_not_settled` | `next_block` |
| This machine's own clock reads at or after the deadline | `clock_behind` | `when_clock_reaches_deadline`, with the deadline in `try_again_at` |

Without the second and third an endpoint could show an invented block dated after the deadline while the real
deadline is still open, receive the proof, and record a commitment of its own over the same work. Without the last
a set of endpoints that all lie could do the same. An endpoint that is one block ahead of another cannot be told
from one that invents a block, so a disagreement just after the deadline is expected and passes at the next block.

With `--settled-tag`, the settlement condition instead requires every supplied certified tag height to
cover the common boundary number. All trust, boundary agreement, deadline and own-clock conditions above
still apply. A successful tag-mode `release` additionally states `settled_rule` as an object with `rule`
`chain_tag` and the selected `tag`; block-count release output keeps its previous fields.

The program runs once and does not wait: `try_again` says when the caller should ask again. `prove` computes the
commitment before it applies the rule, so a refused `prove` has still printed `result`.

## The tip

    perp-miner tip --budget <base units> [--largest-count <m>] [--tip <base units>]

prints `{"step":"tip","budget","largest_count","default_tip","tip","tip_is_above_default","break_even_count"}`,
amounts as decimal strings.

- **The default largest tip** is `floor(budget(n) / (2 × max(1,000, m)))` base units, `m` being the largest count
  of verified claims in any of the last 24 final epochs and zero when there are none. One division, on base units,
  rounding down. In the first era with no history, at the PRRP configuration's budget: 20,833,333,333,333,333,333
  base units, 20.833333333333333333 PRRP. The caller supplies the budget and `m`; this program reads no chain.
- **The break-even count** is `floor(budget(n) / (tip + 1)) + 1`, for `--tip` or, without it, for the default: the
  smallest count of verified claims at which the tip takes the whole reward and the recipient receives nothing. At
  the default with no history it is 2,000. A tip of zero has none (`null`).

The default is a ceiling on what is offered, not a tip that `run` applies: `run` commits to the `--tip` it is
given and to zero when given none, and does not refuse a tip above the default. `tip_is_above_default` says when a
tip is; holding an offer to the ceiling unless the user overrides is for the caller that picks the relayer
(ticket 40 onward). History is not a lower bound on a reward: more claims than `m` make every reward smaller.

## The two rules about time

Both are pure functions that the later miner tickets call (`wait_seconds` and `send_proof_now` in `src/miner.c`),
each with a command that answers from its arguments alone.

**The wait rule.** When a start is due and no epoch has started, or an epoch is still without a seed, a miner with
gas waits before it sends, so that the miners do not all send at once:

    perp-miner wait-rule --recipient 0x<20 bytes> --epoch <n> [--least <seconds>] [--most <seconds>]

prints `{"step":"wait_rule","recipient","epoch","least","most","wait_seconds"}`. The wait is
`least + (hash(recipient ‖ epoch number) mod (most − least + 1))` whole seconds: Keccak-256 of the recipient's 20
bytes followed by the epoch number as 32 bytes, most significant byte first, read as one 256-bit number. It is the
same for the same recipient and epoch, lies in `least … most` with both ends included, and differs between
recipients. The range defaults to 0 to 30 seconds, HyperEVM's setting; Elysium's is 0 to 10. The range of a chain
comes from its settings file (ticket 190).

**The proof-margin rule.** A ready proof is not held back to share a transaction beyond a margin:

    perp-miner proof-margin-rule --now <unix seconds> --proof-deadline <unix seconds> [--margin <seconds>]

prints `{"step":"proof_margin_rule","seconds_left","margin","send_now"}`. `send_now` is `true` exactly when
`proof-deadline − now` is at or below the margin: the proof is then sent at once, in a transaction of its own.
The margin defaults to 900 seconds, 15 minutes, until it is measured for each chain. The rule says when;
`keep_mining.py` asks it at every look while it holds a proof, with the margin of the chain's settings file.

## Saved values and resuming

The saved values of one computation are one file in `--dir`, named `<h>-spacing-<S>.values`. `h` covers the chain,
the mine, the modulus, the epoch, the seed, `T` and the recipient, so another seed or another recipient is another
file, and a file is never used for a statement it does not belong to. The file is the saved values one after
another, 256 bytes each, most significant byte first: value 0 is `g`, value `k` is `g` squared `k × S` times.
The program deletes nothing: removing the files of an old seed or a finished epoch is for the caller (ticket 40).

On start the program takes the last whole value in the file and trusts it only if squaring the value before it
`S` times gives it again (and it is not 0 or 1, which square to themselves); otherwise it discards that value and
tries the one before. The first value must be `g`. This costs `S` squarings per value examined and catches a value
that was never fully written. It does not examine the rest of the file. A wrong value elsewhere would give a wrong
proof, which the program detects with its own check and reports as `refused` with `proof_invalid`; the remedy is to
delete the file and compute again, which the program does not do by itself.

The file is forced to disk (`fsync`) at every `saved` line and at the end of the computation. A killed process
loses at most the values written since the last `saved` line that are still in the program's own buffer; a machine
that loses power can also lose what the system had not yet written, which is what the check above is for.

One process per file: two runs of the same statement at the same spacing in the same directory at once are not
guarded against.

**Who can read the file** (ticket 252). The program sets the modes itself and does not leave them to the
file-creation mask of whoever starts it:

- A directory it makes (`--dir`, when it is not there; one level, not its parents) has mode 0700. A directory that
  is there already is the caller's and keeps its mode, so a directory that others can enter stays one: the file
  in it is still 0600, but its name and size are visible.
- The file of saved values has mode 0600: made so, and set so again at every start, so a file that an earlier
  version left readable by others is closed by the next run.
- If a symbolic link is where the file would be, the program prints
  `{"step":"failed","what":"open the file of saved values","detail":"a symbolic link is in its place, and the program does not write through one"}`,
  exits with status 1 and writes nothing: what the link points to is not created, trimmed or changed. Remove the
  link to go on. This is about the file. A `--dir` that is itself a link to a directory is followed, as is any link
  in the path above it.
- `benchmark` makes its `--dir` the same way, and the files of its own directory inside it are opened the same way.

Not covered: other accounts with the same user number or with administrator rights, access lists set on the
directory, backups, and a disk that someone else can read. The program holds no key, so none of this is about one.

## How the proof is built from the saved values

The proof value is `g^Q` with `Q = floor(2^T / ℓ)`. Take `Q` in digits of `k` bits (`--digit-bits`), which long
division produces one at a time from `2^(k×i) mod ℓ`. With the spacing `S = k × w`, digit number `w×a + c`
multiplies `(saved value a)^(2^(k×c))`, so

    g^Q = product over c = 0 … w−1 of ( product over a of (saved value a)^(digit w×a+c) )^(2^(k×c))

up to the last `T mod k` bits, which cost under `k` squarings and one small power of `g`. For each `c` the inner
product is one multiplication per saved value, into one of `2^k` buckets by digit value, and then at most `2 × 2^k`
multiplications to combine the buckets. The outer product costs `k` squarings per `c`. In all:

    about  T / k  +  w × 2 × 2^k  multiplications,   with  T / S + 1  saved values

So the spacing sets the disk space and the fixed cost `w × 2 × 2^k`, and the digit width sets the main cost `T / k`.
The specification's planning figure, "a value saved every 8 squarings, about 13% of the time of computing", is the
case `S = k = 8`. A wider spacing with the same digit width costs the same `T / k` and far less disk.

## The spacing: a provisional choice

**Defaults: a value saved every 2,400 squarings, digits of 12 bits. Both are provisional**, chosen from the
measurements below on one machine at lengths far short of the real one. The benchmark (ticket 52, above) measures
the complete sustained job at these defaults, computing one epoch while proving the previous one, and the
calibration record holds what it measured on that same machine. That does not settle the choice: it stays
provisional until the full-length job has been run on the reference machine, and `T` itself is not fixed yet.

### What a full-length computation needs (arithmetic, not a measurement)

Taking `T` = 1,900,000,000, inside the specification's planning range of 1.84 to 1.91 billion:

| | Formula | At the defaults (`S` = 2,400, `k` = 12) |
|---|---|---|
| Saved values | `floor(T / S) + 1` | 791,667 |
| Disk, one computation | 256 bytes each | 202,666,752 bytes (about 203 MB) |
| Disk, proving one epoch while computing the next (ticket 47) | two files | 405,333,504 bytes (about 405 MB) |
| Memory the program allocates | `2^k` buckets of 256 bytes | 1,048,576 bytes, plus a few kilobytes of working values |
| Memory for the file while proving | the file is read `w` = 200 times, so it has to stay in the system's file cache to be read at memory speed | up to 202,666,752 bytes of file cache, which the system can reclaim |
| Multiplications to prove | `T / k + w × 2 × 2^k` | 158,333,333 + 1,638,400 = 159,971,733 |

While computing, the program holds one value and a write buffer; it does not read the file.

The same arithmetic at other choices, for comparison (`T` = 1,900,000,000):

| `S` | `k` | Saved values | Disk, one computation | Multiplications to prove |
|---|---|---|---|---|
| 8 | 8 | 237,500,001 | 60,800,000,256 bytes | 237,500,000 + 512 |
| 8,192 | 8 | 231,934 | 59,375,104 bytes | 237,500,000 + 524,288 |
| 2,400 | 12 | 791,667 | 202,666,752 bytes | 158,333,333 + 1,638,400 |
| 8,196 | 12 | 231,821 | 59,346,176 bytes | 158,333,333 + 5,595,136 |
| 1,400 | 14 | 1,357,143 | 347,428,608 bytes | 135,714,285 + 3,276,800 |
| 1,600 | 16 | 1,187,501 | 304,000,256 bytes | 118,750,000 + 13,107,200 |

The first row is the specification's "about 60.8 billion bytes".

### Measurements

These are of the program before ticket 178, which divided after every squaring; "The arithmetic path" above has
the figures of the program as it is now.

2026-10-10, one core of an Intel Core i9-10850K (3.6 GHz, 2020; not the reference machine, which is a 2015
desktop processor), Linux x86-64, gcc 16.2.1 `-O2`, GMP 6.3.0, the test modulus, saved values on a disk. The
machine has 20 cores and was running other jobs (load average about 4). Each row is one run of
`perp-miner run` with 2^25 = 33,554,432 squarings; nothing was repeated, so differences of a few percent between
rows are within what one run can show.

| `S` | `k` | Computing | Per squaring | Disk used | Proving | Fraction of computing |
|---|---|---|---|---|---|---|
| 8 | 8 | 51.058 s | 1,522 ns | 1,073,742,080 bytes | 6.947 s | 0.136 |
| 2,400 | 8 | 41.806 s | 1,246 ns | 3,579,392 bytes | 6.639 s | 0.159 |
| 8,192 | 8 | 42.079 s | 1,254 ns | 1,048,832 bytes | 6.815 s | 0.162 |
| **2,400** | **12** | 41.952 s | 1,250 ns | 3,579,392 bytes | 5.416 s | **0.129** |
| 8,196 | 12 | 41.942 s | 1,250 ns | 1,048,320 bytes | 7.824 s | 0.187 |
| 1,400 | 14 | 41.959 s | 1,250 ns | 6,135,808 bytes | 5.853 s | 0.140 |
| 1,600 | 16 | 43.870 s | 1,307 ns | 5,368,832 bytes | 9.837 s | 0.224 |

The longest run, the vector `long-by-factors` reproduced by squaring at the defaults (`S` = 2,400, `k` = 12),
2^30 = 1,073,741,824 squarings, same machine and day, uninterrupted:

| Computing | Per squaring | Saved values | Disk used | Proving | Fraction of computing |
|---|---|---|---|---|---|
| 1,335.719 s | 1,244 ns | 447,393 | 114,532,608 bytes | 139.312 s | 0.104 |

Its result, hint (89) and proof value equal the vector's, which the reference model made from the factors.

### What the measurements do and do not show

- At `S = k = 8`, the specification's planning case, the fraction was 0.136 against a planning figure of about
  13%, but of a computation that itself took 22% longer than at the wider spacings, because it wrote a gigabyte
  of saved values. Against the 42 seconds the computation takes at a wider spacing, the same 6.9 seconds of
  proving are 0.166. With digits of 8 bits this program on this machine is therefore above the planning range of
  9% to 13% for `h`, not inside it; that is a measurement with untuned arithmetic and is reported as it is.
- Wider digits lower the main cost as the formula says, and raise the fixed cost. At 2^25 squarings the fixed
  cost is still a large part of every row with `k` above 8 (at `S` = 1,600 and `k` = 16 it is 13,107,200 of about
  15,200,000 multiplications), so this table cannot rank the wide digits for the full length. By the arithmetic
  above the full-length cost keeps falling to `k` = 16; whether the time does, with 16 MB of buckets, is not
  measured.
- The fixed cost `w × 2 × 2^k` matters at short lengths and not at full length: at the defaults it is 1,638,400
  multiplications whatever `T` is. For short computations (local chains with short epochs) pass a smaller spacing
  and digit width, for example `--spacing 64 --digit-bits 8`; the defaults are meant for the full length.
- No full-length run has been made. The longest run is 2^30 squarings, a little over half the planned length.
- These are timings of computing and then proving, one after the other, on a machine that was also running other
  jobs. The sustained job with both at once is the benchmark's measurement ("The benchmark" above).

## Independent native Solana domain

`native-run` and `native-prove` reuse this miner's GMP arithmetic, saved-value
validation and post-window release checks. Their required statement uses
`--genesis`, `--program`, `--currency`, `--seed` and `--recipient` as exact 32-byte
hex values, plus `--modulus`, `--squarings`, `--rounds 64`, `--epoch` and `--dir`.
The explicit native mode uses the versioned native transcript defined in
`docs/native-solana.md`; it does not convert 20-byte addresses. The current bounded
program accepts direct zero-tip commitments, so this mode refuses nonzero tips
and payees. Native tips/routes remain required later work.

`native-run` releases only the commitment. `native-prove` additionally requires
the existing confirmed-boundary release inputs and this machine's clock to pass.
The chain-facing client must derive those inputs from matching canonical finalized
Solana block observations, rather than fabricate them. Saved files are owner
read/write. Newly created directories have mode0700; an existing directory keeps
its permissions and the caller must ensure it is private. Saved-file names bind the complete native domain;
changing any deployment, epoch, seed or recipient cannot reuse another statement's
checkpoint. Kill/restart tests resume actual saved squarings and compare the C proof
with the independent Python native transcript oracle. Local short tests are not a
production workload or live-window performance qualification.

Native positive-tip commitments use `--tip <u64> --budget <u64>` with
`0 < tip <= budget`. An absent `--native-payee` means the authorized logical
proof submitter; `--native-payee 0x<64 hex digits>` binds an explicit32-byte
recipient, including the all-zero System address, with a presence tag. The
legacy EVM `--payee` remains20 bytes and retains its existing semantics. Native
zero-tip commitment bytes and output remain unchanged; its legacy zero-valued
20-byte `--payee` remains accepted. Native explicit routes require positive tips.
Saved work remains keyed by the immutable mathematical computation, so changing
terms reuses the same private values but creates a different commitment. A
client must separately bind immutable terms in its durable journey. Before the
finalized release boundary the worker still emits no result, fingerprint,
prime, hint or proof apart from the commitment itself.
