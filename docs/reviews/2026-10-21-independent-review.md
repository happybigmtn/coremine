# Independent review of Coremine, 2026-10-21

**Reviewer:** an independent Claude agent (Opus 5.5), starting from a clean memory, with no
part in writing this code.
**Subject:** `main` at `b9999a4`. The devnet release `solana-devnet-r2` is this commit plus
the program-ID commit `6373948`.
**Owner's questions:**
- Review the whole repository.
- Could it be made better in any way?
- Is it actually innovative?
- What is needed to use the coin in the owner's Solana casino games?

## 1. Method

- **Fixed point.** The empty tree. The repository's first commit (`18bfc95`) adds only a
  `.gitignore`. A `/code-review` run pointed at that commit reviewed just that one file:
  four low findings (§3.5). The whole tree was therefore reviewed by area, against the
  empty tree.
- **Five independent sub-reviews.** Each started from a clean context and read the code, the
  README and the docs. The five areas were:
  1. the Solana mining program;
  2. the token Gate and the IDLs;
  3. the TypeScript client and worker;
  4. the EVM contracts, the Python services, the native miner and repository hygiene;
  5. a "how could this be better" pass focused on game integration.
- **Separate research pass.** One more agent researched prior art on the web for the
  innovation assessment (§5).
- **Verification.** Every finding below was checked in the code by the sub-reviewer, and
  again by the lead reviewer before any fix. A claim that did not hold up is listed as a
  correction (§3.6).
- **What ran:**
  - TypeScript: `npx tsc --noEmit` is clean, and `npm test` passed 142 of 142. One test
    failed once while another agent was rebuilding `perp-miner`, then passed when rerun.
  - The native miner builds with no warnings under `-Wall -Wextra`. Its output matched
    Python's `pow` for 15 values of T and spacing and 9 moduli. SIGKILL followed by a
    resume was exercised.
  - Python: the stand-in tests pass. About 140 tests need Foundry, which this machine lacks,
    and Foundry's path was hard-coded (P7, now fixed).
  - Both programs build with `cargo build-sbf --arch v2`.
- **Devnet reads.** The live programs and mint were read from devnet, and nothing was sent:
  - The deployed mining program is byte-identical to the r2 build (SHA-256 `f869c1dd…`,
    672,000 bytes zero-padded to the 682,456-byte allocation).
  - The Gate equals `474cdff0…`.
  - The mint passes the new `verifyCoin` check (§6).

## 2. Summary

Coremine is careful, heavily tested engineering. The security-critical paths held up under
independent reading:

- the Wesolowski verifier and its Fiat–Shamir prime;
- the binding of recipient to work, which makes copying proofs impossible;
- the mint authority held by the Gate PDA, with two independent supply ceilings and
  conservation checks after each CPI;
- the deadlines, the double-collect guards and the rent refunds.

No critical finding turned up. Supply cannot be inflated, and rewards cannot be stolen.

The verified defects are medium or low. Most are operational and sit in the worker:

- a tight polling loop that explains the devnet rate limiting;
- exit codes that could leave a fleet node stopped for good;
- a reconcile race;
- an EVM worker that discarded a finished epoch on an RPC outage.

One program-level griefing path exists: an associated token account (ATA) owner can be
reassigned under classic SPL Token, and that blocks a claim from ever being collected.
Fixing it needs a program upgrade.

For casino games, the gap was not in the programs. It was the missing consumer surface: no
published addresses on `main`, no helper for checking the mint, reading balances or moving
coins into a game vault, no current worker manifest, and no integration guide. This
review's follow-up adds all of these (§6).

## 3. Findings

**Severity:** C = critical, H = high, M = medium, L = low, I = informational.
**Status:** where each finding stands after the follow-up work on 2026-10-21/22.

### 3.1 Solana mining program (`solana/programs/solana`)

| # | Sev | Finding | Status |
| --- | --- | --- | --- |
| S-1 | M | **Collection checks the *current* owner of the destination token account, which a classic-Token holder can change.** `settlement.rs` (tipped route: `destination.owner() == claim.recipient`, `payee.owner() == terms.paid_to`) and `native.rs` (`associated_token::authority = recipient` on an existing account) both read the current owner field. Under classic SPL Token, `SetAuthority(AccountOwner)` reassigns an ATA's owner, and the address stays occupied. **Failure:** in the open-relay tip route (`payee = None`), whoever submits the admission becomes `paid_to`. They can reassign their ATA, which blocks `collect_native_tip` for good, and then hold the recipient's share hostage. A side effect is that `collected_count < count` forever, so `close_native_epoch` never succeeds and the epoch rent is stuck. Token-2022 ATAs, which are ImmutableOwner, are not affected. | **Fixed on branch `program/ata-owner-reassignment`** (`2e346f7`, `e0f5f90`; pushed, not merged).
- Collection binds the recipient's and the payee's accounts by their canonical ATA address,
  mint and token program. The untipped route creates the account when it is absent.
- The fix was test-first: `tests/ata_owner_reassignment.rs` has 3 classic-Token tests
  (untipped, open-relay tip, named payee). They fail on the old build with errors 2012 and
  6020, and pass on the new build, which then closes the epoch.
- Every suite passes, including `native_client` 45/45, with its worker kill-and-resume
  journeys.
- Collect costs about 50 CU less.
- New `solana.so` with placeholder IDs: `e32c8ac2…`.
- **Needs a devnet upgrade (coordinator).** |
| S-2 | I | The feasibility-harness instructions (`initialize_verification`, `write_verification`, `software_*`, `verify_software_chunk`, `measure_modexp`) ship in the production program. They touch no mining state, but they add IDL surface and attack surface, and their accounts have no close instruction. | Put them behind a cargo feature at the next redeploy, for mainnet. |
| S-3 | I | **Compute headroom.** The heaviest verifier step uses about 1.24–1.26 M CU against the 1.4 M limit (88.7 %). | This is production gap §3. Add a CI guard and measure the v3 build. |

**Checked and sound:**
- **Verifier.** Operands are range-checked (`1 < g, y ≤ N/2`, `0 < π ≤ N/2`). The challenge
  prime ℓ is hash-derived over the domain, the modulus id, the epoch, the seed, T, the
  recipient, g, y and the hint, with the top bit set and ℓ ≡ 3 mod 4. Miller–Rabin uses
  64 hash-determined bases. `r = 2^T mod ℓ`, and the check `π^ℓ·g^r ≡ ±y` folds the ±1
  classes correctly.
- **Proof state machine.** It cannot skip a step. Uploads append at `expected_offset`, and
  `verified` is set only in CHECK.
- **Deadlines and claims.** The windows are consistent, so the claim count is frozen before
  any collection. `collected` is a flag, so there is no double-collect. Every close is
  time-gated and refunds to the address stored at creation.
- **Supply.** Two independent ceilings, the Mine's and the Gate's, then exact conservation
  checks after each CPI. The equal-split dust stays unminted.

### 3.2 Token Gate and IDLs (`solana/programs/token-gate`, `solana/idl`)

| # | Sev | Finding | Status |
| --- | --- | --- | --- |
| G-1 | M | **The Gate's independent clock ceiling does nothing when `earliest_start` is far in the past.** `mined_ceiling` counts windows from `supply.earliest_start`. Every shipped profile, devnet included, sets `earliestStart: 0`, so at today's clock (about 1.79e9 s) the ceiling is already the whole mined lifetime. The ceiling is the backstop against a buggy or maliciously upgraded mining program, and here it backs nothing. Today the honest Mine still limits issuance through per-epoch budgets. This is a hole in defence in depth, not a live exploit. | **Program change (coordinator / next currency):** anchor the ceiling at `max(earliest_start, creation time)`. The devnet currency's value is immutable. **Mainnet profile rule (no code):** set `earliestStart` to the planned launch time and create the currency just before it. A client-side refusal was rejected because it would break every local profile, and creation time is known only on chain. Recorded in `docs/solana-production-gaps.md`. |
| G-2 | L | The airdrop claim receipt is keyed by recipient, not by leaf, so a recipient who appears twice in a tree can claim only once. The tokens are stranded, not minted. | Enforce one leaf per recipient in whatever builds the tree. Documented. |
| G-3 | I | In the IDL, `token_gate_program` has no fixed `address` in `create_currency_v2/v3` and the airdrop claims. This is safe at runtime, because `Program<TokenGateProgram>` checks the ID. | Client-only. Deferred. |

**Checked and sound:**
- **Only the Mine can mint.** Every minting instruction requires the currency signer, which
  is a PDA of the Mine checked against `seeds::program`.
- **The mint is a fixed PDA:**
  - classic or Token-2022;
  - no freeze authority;
  - decimals and token program re-checked on every use.
- **Supply cannot be recycled.** `mined_total` is a counter that only goes up, so burning
  tokens frees no room to mint more.
- **Airdrop Merkle proofs** are domain-separated and position-bound. Staged proofs cannot be
  spoofed.
- **Trust note.** Until the upgrade authority is set to none, the program upgrade
  authorities are in effect the mint authority:
  - the Mine's is bounded by `mined_lifetime`;
  - the Gate's is unbounded.

### 3.3 TypeScript client and worker (`solana/client`)

| # | Sev | Finding | Status |
| --- | --- | --- | --- |
| T-1 | M | **The worker never sleeps during the "committed" phase.** `"committed"` was missing from `WAITING` in `worker.ts`. From the moment the commitment lands until the commit deadline (the whole 900 s work window on devnet), rounds ran back to back: a `flock` process, a journal load, a snapshot RPC and a commitment fetch each time. That is several requests a second per node on shared public endpoints. It is consistent with the runbook's record of a 429 every 6–7 s per worker. | **Fixed** on `fix/worker-committed-poll`, with test `tests/worker-pacing.test.ts`. |
| T-2 | M | **A brief RPC outage can stop a fleet node for good.** Preflight refusals `rpc_unavailable` and `state_root_locked` exited 2. `coremine-worker.service` sets `RestartPreventExitStatus=2`, so the unit stayed down after a restart met a flaky endpoint, or met a `status` or `stop` call that was holding the lock. | **Fixed** on `fix/worker-exit-codes`. `workerExitCode` is now the one decision: exit 1 for transient refusals, exit 2 for operator refusals. |
| T-3 | L/M | **A paused journey made systemd restart the worker every 60 s for ever.** It exited 1, so every restart ran a full preflight that could never succeed. | **Fixed** on the same branch: a paused journey now exits 2. |
| T-4 | L/M | **`reconcile()` could record a landed transaction as expired.** It read the status before the finalized bank. If the transaction finalized between the two reads, or the first read hit a lagging node, it was dropped. Its action and fee then went unrecorded, so `tools/reconcile.ts` totals would mismatch. Nothing was sent twice. | **Fixed** on `fix/reconcile-expiry-order`: the status is read again after the bank, and the branch adds a test. |
| T-5 | L | **`stop` during a first start's preflight answers `not_running`,** because the state root does not exist yet, and the worker then goes on to mine. The systemd SIGTERM path is not affected. | Open. Low. Create and lock the state root before preflight. |
| T-6 | I | **A hung HTTP request ignores the stop signal.** The transport is not given the stop signal, so a hung request lasts up to undici's 300 s timeout, which is longer than `TimeoutStopSec=150`. | Open. Journals make the resulting SIGKILL recoverable. |

**Checked and sound:**
- **Sending.** The exact signed wire is fsynced and renamed into place before it is sent,
  so a resend uses the same bytes and cannot double-spend.
- **Budget.** It is enforced on the exact message being signed.
- **Locking.** Locks are kernel `flock`s that the miner process inherits.
- **Keys.** Keypair files must be 0600, not symlinks, and owned by the user. No secret is
  ever logged.
- **Config.** Validation is strict.

### 3.4 EVM, Python services, native miner

| # | Sev | Finding | Status |
| --- | --- | --- | --- |
| P1 | M | **`keep_mining.py` counted an RPC outage as a simulation refusal.** Three loops of HTTP 429, about 3 s, marked the job dead, deleted its saved values and lost the epoch. | **Fixed** on `fix/evm-commit-outage`. Only a refusal in simulation by the mine now counts as an attempt. |
| P2 | L | A crash between sending a commitment and saving state can lose that epoch. | Open. Save before `submit`, and fsync the directory. |
| P3 | L | A malformed revert payload from the RPC (`bytes.fromhex` on untrusted data) crashes the worker. State is saved, so a restart resumes. | Open. |
| P4 | L | The worker trusts the transaction hash the endpoint returns instead of `signed.hash`. | Open. |
| P5 | L | `perp-miner` subprocess calls have no timeout, and a hung `prove` skips the deadline check. | Open. |
| P6 | L | Address parsing accepts whitespace, so a 19-byte address gets through from the CLI. | Open. |
| P7 | L | **Hard-coded `/home/r/.foundry/bin/{anvil,forge}`** made about 140 tests fail on every other machine. | **Fixed** on `fix/foundry-paths`: `$ANVIL`/`$FORGE`, then PATH, then `~/.foundry/bin`. |
| C1 | L | The `snprintf` truncation of the values-file path is not checked. The result is wasted work, never a wrong result. | Open. |
| C2 | L | `strtoull` accepts `" 10"`, `"+5"` and `" -0"`. | Open. |
| S1 | I | A batch refuses a `tipAuthorization` longer than 65 bytes that a single `prove` accepts. | Documentation. |

**Checked and sound:**
- **Proof checking.** The Solidity Wesolowski verifier, its range checks and its hand-written
  256-byte arithmetic.
- **Commitments.** Commitment binding and Merkle domain separation.
- **Collection.** It is reentrancy-safe, and the ceiling arithmetic is correct.
- **The native miner.** Its Montgomery arithmetic, its resume after SIGKILL and its memory
  safety.

### 3.5 The `/code-review` run on the root commit

Four low findings, all in `.gitignore`:
- The commit message for `18bfc95` describes a "Papertrade strategy research simulator"
  that was never committed.
- `data/` and `results/` have no leading slash, so they ignore every directory of that name
  at any depth.
- `.claude/` ignores shared Claude Code project config as well as personal settings.

Only the `.gitignore` entries are worth changing, and only when someone next edits the file.

### 3.6 Corrections to sub-review claims

- **"The devnet modulus's factors are public."** False. `solana/configs/devnet-rehearsal.json`
  carries the RSA-2048 challenge number (`0xc7970cee…`), whose factors are unknown. Only
  the local profiles use the public test modulus.
- **"`EPOCH_TRANSACTIONS` (103) is still hard-coded."** Stale documentation. Since
  `b9999a4` it is derived from the IDL constants in `client/native-constants.ts`.
  `docs/solana-production-gaps.md` §7 is corrected.

## 4. How it could be better (`/better`)

Each item is marked with its priority. 🎲 marks items needed for casino games.

**Done in this follow-up:**
- 🎲 **P0: publish the devnet deployment on `main`.** Done: `solana/deployments/devnet.json`
  and `COREMINE_DEVNET`. Before this, the addresses were only in a Markdown table and in
  evidence files, and `main`'s IDLs and `declare_id!` carry placeholder IDs.
- 🎲 **P0: a consumer API.** Done: `solana/client/game-kit.ts`. Before this,
  `solana/client` exported 22 low-level `…V1`/`…V3` modules and had no entry point. The kit
  covers checking the coin, balances, exact amount conversion, vault deposit and payout
  instructions, and worker config, spawn, status and stop. It is tested against LiteSVM.
- 🎲 **P0: a current worker manifest.** Done: `solana/deployments/devnet-manifest.json`.
  The only manifest in the repository pinned the first devnet build, which the in-place r2
  upgrade replaced. That left no game operator able to start a worker.
- 🎲 **P0: an integration guide.** Done: `docs/game-integration.md`. It covers the vault
  patterns (an operator wallet, or a program PDA with CPI payouts), crediting deposits at
  finalized commitment once per signature, and the trust caveats.

**Still open:**
- 🎲 **P1: token metadata (needs a Gate upgrade).** The mint authority is a Gate PDA, so
  nobody can attach Metaplex metadata unless the Gate signs. Wallets show "Unknown token".
  Add a one-shot, founder-gated `create_metadata` instruction to the Gate. It is additive
  and must land before the upgrade authority is finalized. **Coordinator.**
- **P1: CI.** There is no `.github/`. Add a workflow for:
  - `tsc` and `npm test`;
  - `cargo test` for the programs;
  - `cargo build-sbf` with an artifact-hash check;
  - a compute-unit regression guard;
  - `make -C perp_miner`;
  - pytest with Foundry.
- **P1: an epoch sweeper and rent recovery.** `close_native_epoch` is permissionless, but
  nothing calls it. Each epoch account locks about 2.03 M lamports. Add
  `tools/sweep.ts`, or have the worker close the epochs it started.
- **P1: monitoring.** Production gaps §6 is still a list of next steps:
  - an exporter for `worker.ts status`;
  - a scheduled `tools/reconcile.ts`;
  - a balance-floor alert;
  - a watcher that checks the deployed program hashes against their pins.
- **P1: epoch cadence.** On public RPC, a proof upload takes longer than the work window,
  so workers mine every other epoch. The next currency needs wider windows, or keyed RPC
  and the T-1 fix.
- **P2: archive `evidence/`.** It holds about 2,767 files and 85 MB. 862 of them contain
  absolute `/home/r/…` paths. Move it to release assets or a separate repository, behind an
  index.
- **P2: other repository tidying:**
  - Stop tracking `.scratch/`.
  - Index `docs/` with a `docs/README.md`, and move the source proposals to an archive.
  - Rename `tutorial/`, which actually holds the vendored OpenZeppelin library that every
    Foundry remapping depends on.
  - Cut versioned CHANGELOG sections.
  - Add pytest to a dev dependency group.
- **P2: program clean-up at the next redeploy:**
  - put the feasibility instructions behind a feature (S-2);
  - qualify the `--arch v3` build before SIMD-0500 activates;
  - make builds reproducible with `solana-verify`;
  - move the duplicated token-program constants into one module.

## 5. Innovation assessment

### What the mechanism is

Coremine is checked here against its code, not its prose.

- **Sequential work.** Each epoch has an unpredictable seed, from SlotHashes chained with
  the previous epoch. Each recipient computes `y = g^(2^T) mod N`. The base `g` is a hash
  that includes the **recipient**, so every identity runs its own squaring chain and
  results cannot be copied.
- **Commit, then prove.** The miner commits to `H(…, recipient, y)` before the commit
  deadline. It then proves with a **Wesolowski** proof, not a Pietrzak one. The prover
  supplies a 16-bit hint so that the hash-to-prime lands on a prime, and the chain only
  tests primality.
- **On-chain verification.** The proof is verified by a resumable, multi-transaction state
  machine: one init, five payload uploads and 89 steps of about 1.25 M CU each, roughly
  85.7 M CU per proof. All of it is software big-number arithmetic. The feature-gated
  `sol_big_mod_exp` syscall is avoided on purpose.
- **Reward.** After the proof deadline, every verified claim gets `floor(budget / count)`.
  The budget halves each era. It is minted through a separate Gate whose PDA is the mint
  authority.

### (a) Genuinely novel or uncommon

1. **An RSA-2048 Wesolowski verifier as an on-chain, resumable state machine on Solana.**
   - No public precedent turned up, in one transaction or in many.
   - The nearest prior work is on the EVM. Lee et al. (2024) optimise *Pietrzak*
     verification to about 2 M gas, and they and others note that Wesolowski's
     hash-to-prime is the obstacle there.
   - Solana's own "VDF", Proof of History, is a SHA-256 hash chain, not a group VDF.
   - The engineering is real: the prover's prime hint, a cursor PDA that carries the work
     across transactions, sequence-checked inputs, and deliberately avoiding a syscall that
     has had a metering bug.
   - This is a novelty of systems engineering, not of cryptography.
2. **Lottery-free, equal-split emission per verified sequential computation.**
   - Bitcoin and EIP-918 mineable tokens pay a lottery to the first valid solution.
   - Ore v1/v2 paid per hash that met a difficulty, from a fixed rate.
   - Coremine fixes each epoch's issuance and divides it equally among every proof that was
     committed in time and verified. Payouts have no variance, there is no race to be
     first, and pools are unnecessary.
   - Uncommon: no prior token was found that uses a VDF this way, though one cannot be ruled
     out. VDFs in blockchains normally serve randomness beacons, leader election or
     timestamping.

### (b) Known techniques, applied competently

- **Repeated squaring mod N:** Rivest–Shamir–Wagner time-lock puzzles (1996).
- **Wesolowski proofs (2018/2019)** with Fiat–Shamir hash-to-prime and the standard hint
  nonce, binding the full transcript into the challenge (Boneh–Bonneau–Bünz–Fisch 2018).
- **Commit-reveal against front-running,** with the recipient bound into the work itself.
  This is the correct choice.
- **Seeds from recent block hashes,** chained across epochs.
- **Standard practice on both chains:** halving schedules, a PDA mint authority, checked
  CPIs, rent-refund clean-up and immutable deployment.
- **Proof of sequential work** in general (Mahmoody–Moran–Vadhan 2013; Cohen–Pietrzak 2018).
  Coremine chose a group VDF for short proofs, at the price of a group of unknown order.

### (c) Weaknesses against prior art

1. **A trusted setup that cannot be changed.**
   - Soundness rests on nobody knowing the factors of N. The candidate is the RSA-2048
     challenge number, which rests on RSA Labs' claim in 2001 that the factors were
     destroyed.
   - The VDF Alliance / Ethereum Foundation ceremony meant to remove that trust was
     abandoned.
   - Chia's class-group VDF needs no trusted setup. Neither do hash-based proofs of
     sequential work. drand trades it for a threshold-honest committee.
   - Whoever factors N can mint every future epoch's reward.
2. **A quantum shelf life.** Shor's algorithm breaks RSA groups. Gidney (2025) estimates
   2048-bit RSA in under a week with under a million noisy qubits. Hash-based work (Ore's
   Equix/Keccak, proofs of sequential work) has no such cliff.
3. **Fairness is "one sequential computation per claim", not "one person per claim".**
   - Someone with k pipelines gets k claims.
   - A squarer k× faster than the target rate can compute several identities' chains one
     after another inside one work window.
   - T is fixed for ever while hardware improves; faster RSA squaring is exactly what the
     VDF Alliance's ASIC work set out to build.
   - In equilibrium, claims grow until `budget/count` equals the marginal cost of a
     core-window plus fees. It is throughput PoW, quantised in units of T, and cheap cloud
     cores or ASICs set the price.
4. **Chain load per Sybil identity.**
   - One claim costs about 98 transactions and about 85.7 M CU, against Ore's
     single-transaction hash check. Even Ore v1's light transactions congested Solana.
   - There is no cap on claims per epoch, so 1,000 claims would mean about 85 billion CU.
   - The heaviest step uses 88.7 % of the transaction limit, so a future repricing could
     make proofs impossible for a program that cannot be changed.
5. **Minor:**
   - A slot leader can grind the seed slightly; that buys a head start of milliseconds.
   - Division dust stays unminted.
   - Nobody sweeps closed epochs.

For context: Ore's current version (v3) has dropped hash mining for a game in which players
deploy SOL on a 5×5 board. Coremine's real comparisons are Ore v1/v2, EIP-918 and VDF
research.

### Verdict

Coremine applies known cryptography carefully, and it is well tested:

- RSW time-lock squaring with Wesolowski proofs;
- commit-reveal with the recipient bound into the work, which correctly prevents copying;
- a halving emission behind a separate mint gate.

**One piece is genuinely new:** a full RSA-2048 Wesolowski verifier running as a
multi-transaction state machine on Solana, which has no public precedent that this review
found. **One design choice is uncommon:** fixed, lottery-free emission per epoch, split
equally among proofs committed in time.

The headline fairness idea does not survive the economics. Rewards scale with the number of
parallel squaring pipelines, and with raw squaring speed. The design also takes on three
liabilities that the best prior art avoids:

- an unauditable trusted modulus that can never be changed;
- RSA's quantum shelf life;
- tens of millions of compute units of chain load per Sybil identity.

It is a credible, well-built demonstration of on-chain RSA-group VDF verification, and a
workable emission mechanism for a coin shared by the owner's games. As a fairer
proof-of-work design it is not clearly better than prior art.

### Sources

- Rivest, Shamir, Wagner, *Time-lock puzzles and timed-release crypto* (1996): https://people.csail.mit.edu/rivest/pubs/RSW96.pdf
- Boneh, Bonneau, Bünz, Fisch, *Verifiable Delay Functions* (CRYPTO 2018): https://eprint.iacr.org/2018/601
- Wesolowski, *Efficient verifiable delay functions*: https://eprint.iacr.org/2018/623
- Pietrzak, *Simple Verifiable Delay Functions*: https://eprint.iacr.org/2018/627
- Mahmoody, Moran, Vadhan, *Publicly verifiable proofs of sequential work*: https://eprint.iacr.org/2011/553
- Cohen, Pietrzak, *Simple proofs of sequential work*: https://eprint.iacr.org/2018/183
- Lee, Gee, Lee, *Cost-Effective Verification for Pietrzak's VDF in Ethereum Smart Contracts* (2024): https://arxiv.org/abs/2405.06498
- Attias et al., *Implementation Study of Two Verifiable Delay Functions* (Tokenomics 2020): https://drops.dagstuhl.de/storage/01oasics/oasics-vol082-tokenomics2020/OASIcs.Tokenomics.2020.9/OASIcs.Tokenomics.2020.9.pdf
- Bonneau et al., *Proofs-of-delay and randomness beacons in Ethereum*: https://jbonneau.com/doc/BGB17-IEEESB-proof_of_delay_ethereum.pdf
- Gailly, Melissaris, Romailler, *tlock: practical timelock encryption from threshold BLS* (2023): https://eprint.iacr.org/2023/189
- drand / League of Entropy: https://drand.love
- Chia green paper (proof of space and time, class-group VDF): https://docs.chia.net/green-paper-abstract
- Solana whitepaper (Proof of History): https://solana.com/solana-whitepaper.pdf
- ethresear.ch, SHA-256-based VDF discussion: https://ethresear.ch/t/sha256-based-vdf/3054
- VDF Alliance: https://www.vdfalliance.org, and the EF statement on the abandoned ceremony: https://ethresear.ch/t/16670
- EIP-918 Mineable Token: https://eips.ethereum.org/EIPS/eip-918
- drillx (Equix + Keccak, Ore v2): https://github.com/regolith-labs/drillx
- Ore program: https://github.com/regolith-labs/ore
- Helius, *Ore: A New International Money*: https://www.helius.dev/blog/solana-builders-ore-a-new-international-money
- Blockworks on Ore v1 congestion: https://blockworks.co/news/solana-price-falls-ore-mining
- Solana syscall reference (`sol_big_mod_exp`): https://solana.com/docs/core/programs/syscall-reference
- Gidney, *How to factor 2048 bit RSA integers with less than a million noisy qubits* (2025): https://arxiv.org/abs/2505.15917

**Caveats on sources:**
- The Ore v3 details come from secondary sources.
- "No Solana precedent" means none turned up in searches on 2026-10-21. It does not prove
  that none exists.
- The links for RSW, Wesolowski, Chia, the PoH whitepaper and the VDF Alliance are standard
  references and were not refetched in this session.

## 6. Casino-game readiness

Being ready means one coin shared by all of the owner's Solana games. What exists after
this follow-up:

- **The coin, verified live** (read-only):
  - mint `81ocvU88…`, classic SPL Token, 6 decimals;
  - mint authority the Gate supply PDA `SP111Z12…`;
  - no freeze authority;
  - supply 125,999.999972 CMDEV on 2026-10-22.
- **The kit, `solana/client/game-kit.ts`:**
  - `verifyCoin`, `playerBalance`, `toBaseUnits` and `formatBaseUnits`;
  - `depositInstructions` and `payoutInstructions` (idempotent ATA creation plus
    `TransferChecked`);
  - `writeWorkerConfig`, `runWorker`, `spawnWorker`, `workerStatus` and `stopWorker`.
  - Tests run against LiteSVM (`tests/game-kit.test.ts`).
- **The guide, `docs/game-integration.md`:** vault patterns, crediting deposits, and a
  checklist before real money.

What still stands between this and real money:

- the modulus decision;
- an external audit;
- program upgrade authorities set to none;
- S-1 and G-1 fixed in the deployed programs;
- token metadata;
- keyed RPC.

These are listed in `docs/solana-production-gaps.md` and in the release notes of
`v1.0.0-devnet`.
