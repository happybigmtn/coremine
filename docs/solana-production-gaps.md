# Solana: what remains before mainnet

Status on 2026-10-20, after the localnet production rehearsal and the devnet deployment of
ticket 15 (`.scratch/autonomous-mining/issues/15-*.md`). Each item gives the gap and then the
next action. Nothing here authorizes a mainnet deployment. That needs its own decision by G, who runs the project,
an independent audit and the inputs listed below.

## 1. A modulus with unknown factors

Anyone who knows the factorization of the modulus N can compute every epoch's result without
doing the sequential work, and take every reward. A deployed currency's modulus can never be
changed. Every configuration before ticket 15 used a test modulus whose factors are public.
The devnet and localnet rehearsal profiles use the RSA Factoring Challenge number RSA-2048.

| Option | Trust assumption | Cost and status | Verdict |
| --- | --- | --- | --- |
| **RSA-2048 challenge number** | RSA Security destroyed the factors when it generated the number. Per the archived challenge FAQ, as quoted on Wikipedia: "generated on a computer with no network connection of any kind. The computer's hard drive was subsequently destroyed so that no record would exist, anywhere, of the solution". | Free, published, 617 digits, 2048 bits, unfactored. The $200,000 prize was listed as open in RSA Security's May 2001 announcement. | Usable now. The trust is in one company's 2001 procedure, which nobody can audit. Ethereum researchers call it "trusted-in-theory-but-ok-in-practice" (J. Drake, ethresear.ch/t/minimal-vdf-randomness-beacon/3566). Zcoin used it for its accumulator, as does the cambrian/accumulator library. |
| **Multi-party ceremony** (distributed RSA modulus generation) | At least one participant was honest, and the protocol and its code are correct. | Protocols exist: Boneh–Franklin 1997; Frederiksen et al., CRYPTO 2018 (eprint 2018/577); Chen et al., CRYPTO 2020 (eprint 2020/370); Diogenes, IEEE S&P 2021 (eprint 2020/374), which generates a 2048-bit modulus among 1,000 parties in 4 minutes passive or 22 minutes active. The one large planned run, by the Ethereum Foundation and the VDF Alliance, was abandoned. Its MPC was attacked ("DogByte", RWC 2021), the EF statement of 2023-09-18 is at ethresear.ch/t/16670, and no modulus was ever published. | Strongest trust, but we would have to organize it, audit its code and publish the transcript. There is no off-the-shelf ceremony modulus to adopt. |
| Class groups of imaginary quadratic fields (as in Chia) | No trusted setup. | Needs a different verifier: form composition and reduction, with no Solana syscall. Recommended sizes are much larger (Dobson–Galbraith–Smith, eprint 2020/196). | Not compatible with the current program. It would be a new verifier and a new cost study. |
| RSA UFOs (Sander 1999) | No trusted setup. | Needs moduli of about 65,000 to 98,000 bits (ethresear.ch/t/generating-rsa-ufos/3401). | Impractical on chain. |

Classical attacks: the record moved to RSA-260 (862 bits) on 2026-09-03 (cognition.com/blog/factoring-rsa-260). By that report RSA-2048 is still about a billion times harder than RSA-1024. Quantum attacks: Gidney (arXiv 2505.15917, 2025) estimates 2048-bit RSA in under a week with under a million noisy qubits. NIST IR 8547 (draft) disallows 112-bit RSA after 2035. Any RSA-based currency has a quantum shelf life. Whoever factors N first can then mint every epoch's reward at once.

Sources were gathered on 2026-10-20 (research summary in the ticket's notes). The RSA Labs FAQ wording was read through Wikipedia's quotation, because the archive was unreachable from here. Checking it against an archived copy is part of the next action.

**Next action (G's decision):** choose between RSA-2048 now, with its trust assumption stated in the README, and a ceremony. A ceremony needs a protocol choice (Diogenes or Chen et al. 2020), an implementation audit, recruited participants and a published transcript. Until that decision, mainnet waits on it. The devnet rehearsal shows RSA-2048 works end to end: the program accepts it, the miner proves with it and the verifier admits the proofs.

## 2. Independent audit

The mining program (about 682 KB of SBPF), the Gate program, the TypeScript client and worker, and the native miner have had internal reviews only. That includes this ticket's code review.

**Next action:** commission an external audit of `solana/programs/solana`, `solana/programs/token-gate`, the proof verifier and the client's admission and transaction safety (`solana/client/native-client.ts`, `transactions.ts` and `worker.ts`). Fix its findings test-first. Then rebuild and re-pin. The audited commit becomes the release commit.

## 3. Program identities, builds and immutability

- Current source uses devnet Mine `268W6TkyreGKyVjEzk4K5DuTCkHa6LuFwP5i1UFgxDNm` and Gate `B1kRq3cphfz2eBeBkDQoyUy6m2EBjzuTjnGeEk2tHZqU`, matching `solana/deployments/devnet.json`. Read-only queries proved both devnet accounts executable and their upgrade authority equal to the unchanged founder; the exact deployed binary/version is unverified. **Next:** the owner generates and holds separate mainnet program keypairs (offline, backed up), and a mainnet release gets their IDs.
- Builds are SBPF v2 (`--arch v2`). SIMD-0500, "Disable deployment of SBPF v0, v1 and v2 programs", is inactive on devnet now but active by default on a 4.3 `solana-test-validator`. Once it activates on a cluster, a v2 program there can no longer be deployed or upgraded. **Next:** build and qualify `--arch v3` (SBPF v3 is active on devnet), and rerun the cost measurements and the rehearsal with it before mainnet.
- Compute headroom: on the devnet feature set, the heaviest proof verifier step (`advance_native_proof`) used 1,242,160 compute units, 88.7 % of the 1.4 M per-transaction limit. A future runtime cost change, or the v3 build, could push it over the limit, and then no proof could complete. **Next:** measure the v3 build. Add a CI check that fails if the step rises above the measured 1.25 M. Split the step if the margin has to grow.
- Reproducible builds (`solana/tools/build-sbf.sh` pins `--arch v2` and platform tools v1.57; `anchor build` cannot, see [native claim gas](native-claim-gas.md)): the release artifact's SHA-256 is pinned in every worker's manifest. **Next:** build the release in a pinned container (solana-verify or an equivalent) so that anyone can rebuild the pinned hash from the release commit.
- Final state: the rehearsal shows `set-upgrade-authority --final` works. The worker admits only the final pins, and both the CLI and the chain refuse an upgrade ("Account is immutable"). **Next:** on mainnet, deploy with the authority kept, verify, then finalize in the same session. Publish the final pins with the release.

## 4. Key management

- Deployer, program keypairs and the founder: today these are plain files on one workstation. **Next:** for mainnet, use a hardware wallet or an offline machine for the deployer and founder. Generate the program keypairs offline. Do the deploy-and-finalize sequence from a fresh, minimal host. Record who holds what.
- Miner keys: each worker key is a 0600 file on its host and pays fees. That is acceptable for small balances. **Next:** document a top-up policy. Keep each miner's balance to a few days of fees and rent, set by the worker's `budget`. Rewards go to a separate recipient address, which can be a cold address because the worker never needs its private key.
- The worker's recipient key, when generated on the host (as on the devnet VPS), is a hot key. **Next:** on mainnet the recipient is an address the miner provides, not a key generated on the host.

## 5. RPC and infrastructure

- The worker requires two RPC endpoints as independent observers of finalized boundaries. Free devnet options are poor. `api.devnet.solana.com` and `devnet.rpcpool.com` are the same operator (Triton nyc252) and share one rate limit. OnFinality's public endpoint answers about one request in several seconds. Ankr, dRPC and Helius need keys. **Next:** for mainnet, use two paid providers from different operators. That is an owner input: accounts and keys.
- Rate limits. Ticket 15 made two changes. The worker now retries HTTP 429, 502, 503 and 504, and reports each retry as an `rpcRetry` line. Its deployment admission now reads program code in full only once per run (and every 10 minutes); on other ticks it reads the code accounts sliced to 4 KB. Even so, nine workers on api.devnet each logged about 9 rate-limited retries a minute, all with Retry-After 10 s. A proof step took about 12 to 15 s, so the 96-step upload took about 20 to 23 minutes. **Next:** keyed RPC providers and a longer `pollIntervalMs` while waiting. Fewer reads per step landed with the admitted-deployment session (`client/admitted-deployment.ts`): one admission per tick at most (none on a waiting tick within 60 s of the last), endpoint 0 read once per admission, and one fenced `getMultipleAccounts` for currency, epoch, Clock and claim; over the fake chain a waiting tick went from 11 requests to 2, a submitting tick from 29 to 13 and a cold journey open from 42 to 6. A worker can also pace itself under a provider's limit with the optional `requestBudget`. Not yet measured on devnet.

- Liveness when an epoch account is closed: `close_native_epoch` is permissionless once an epoch is fully collected (or has no claims) and its proof deadline has passed. A worker that resumed a journey whose epoch account was gone used to fail its deployment admission on every tick (admission read the epoch account), exit `mining_failed` and, under systemd, restart in a loop with its own proof and commitment rent still locked. **Done (client):** the client states the closed-epoch predicate (`epochClosedV1` in `client/admitted-deployment.ts`, the program's `lifecycle::epoch_closed`): epoch `number` is closed when `0 < number <= latest_epoch` and its canonical PDA holds no Mine-owned `NativeEpoch` (no account, or lamports sent to the emptied address); an absent latest epoch is an inconsistent or lagging read and refuses. A journey whose epoch closed reopens, reconciles any pending transaction without resending, closes what it holds through the cleanup ladder and reports `closed` (collected) or `expired`; an uncollected claim under a closed epoch refuses as inconsistent. Nobody closes epochs today (no sweeper); that remains open.

## 6. Monitoring and operations

**Next:**
1. Export `worker.ts status` per host on a timer: totals, budget left, newest epoch.
2. Alert on `refused` exits (systemd `RestartPreventExitStatus=2` leaves the unit failed), on the balance falling below two epochs' requirement, on no `epoch_finished` for two epoch lengths, and on more than N retries an hour.
3. Run `tools/reconcile.ts` daily against the chain and alert on any check that is false.
4. Watch the program accounts' hashes against the published pins.

## 7. Economics and windows

- Locked rent: every epoch account a worker starts locks about 2.03 M lamports on devnet (about 400 bytes at 5,080 lamports per byte). The worker never closes them, although `close_native_epoch` is permissionless and refunds the starter once the epoch is fully collected. **Next:** have the worker close the finished epochs it started, or ship a sweeper. That recovers all epoch rent and makes the per-epoch cost fees only.
- Windows: the work window must hold the slowest miner's computation plus seeding and commit inclusion. The proof upload (96 finalized steps) must finish inside the work window if a worker is to mine consecutive epochs, because the next epoch's journey opens only once the proof is admitted. On devnet, with public RPC, the upload took about 20 to 23 minutes against a 15-minute work window. The workers therefore mined every other epoch (1, 3, 5 ...), while their own proof transactions started the epochs in between and locked their rent. **Next:** set the mainnet T and windows from a benchmark on the target miner hardware (`perp-miner benchmark`) and from the measured proof-upload time on mainnet RPC, with the margin rule in `perp_miner/README.md`.
- Funds check: **Done.** `EPOCH_TRANSACTIONS` is derived from the IDL constants in `client/native-constants.ts` (since `b9999a4`).

## 8. Cross-chain and governance

The shared EVM/Solana currency (ticket 13) waits on G's bridge choice. Mainnet Solana is also gated by the README's trust warning: no owner, pause or repair path, and its own authorization.

## 9. Found by the independent review of 2026-10-21

See `docs/reviews/2026-10-21-independent-review.md`.

- **S-1: collection no longer depends on a token account's current owner.** Under classic SPL
  Token, `SetAuthority(AccountOwner)` reassigns an associated token account. A payee or
  recipient who reassigned theirs used to block a claim for good, together with the epoch's
  close and its rent.
  - **Fixed in v1.1.0-devnet:** collection is bound to the canonical address, the mint and
    the token program.
  - **Devnet:** live after the coordinator runs `solana/tools/devnet-r3.sh upgrade`.
- **G-1: the Gate's clock ceiling is now anchored at creation.**
  - `create_currency` stores `earliest_start = max(the profile's, its own clock)`, in both
    the Mine and the Gate.
  - Before this, every profile set 0, which left the Gate's independent ceiling at the whole
    mined lifetime from the first second.
  - **Fixed in v1.1.0-devnet** for currencies created after the upgrade. The r2 currency
    keeps the value it was created with.
  - Workers pin the created currency through `createdCurrencyAdmissionV1`, which accepts a
    later anchored start and nothing else.
- **Token metadata.** The mint authority is a Gate PDA, so only the Gate can attach Metaplex
  metadata, and wallets show CORE as unknown. **Next:** add an additive, founder-gated,
  one-shot `create_metadata` instruction to the Gate before finalizing it.
- **Program surface.** The feasibility-harness instructions (`software_*`,
  `initialize_verification`, `write_verification`, `verify_software_chunk`,
  `measure_modexp`) ship in the production program. **Next:** put them behind a cargo
  feature in the mainnet build.

## 10. The team allocation (r3 and later)

**Gap: the mainnet profile needs the final 15/35/50 allocation.** G decided on 2026-10-27
(12:42 PM ET): 15% team, 35% investors, 50% public mining. Not yet built:
- a mainnet currency profile whose allocation is 50% of supply (15% team + 35% investors)
  against a 50% mined lifetime;
- **vesting in proportion to public emission** for both team (15%) and investors (35%) (G,
  11:44 AM and 12:42 PM ET): when X% of the public 50% has been mined, X% of the team share
  and X% of the investor share are vested. No cliff, no linear schedule, nothing minted at
  creation, so r3's mint-at-creation team claim must not carry into mainnet;
- recipient lists are reserved for G;
- `solana/tools/team-allocation.ts` builds only the 50/50 profile with one Merkle leaf to the
  team wallet; it needs a 15/35 vest-with-emission mode (or replacement) before mainnet.

The rest of this section describes the devnet r3 test profile (50/50), not the final
allocation. From r3 on, half of a currency's total supply is a **team allocation**. The supply works
like this:
- **Total:** `mined_lifetime + airdrop_ceiling`, with `airdrop_ceiling == mined_lifetime`.
- **Team half:** the ceiling is one Merkle leaf that pays everything to the team wallet,
  claimed once, right after creation.
- **Public half:** the mining schedule is unchanged.
- **No expiry:** claims no longer close after the first era (the Mine's
  `claim_native_airdrop` and its staged form). This differs from the EVM `CoreToken`, which
  still closes its airdrop once the mine leaves the first era.

**Trust implication.** The team controls half of all CORE that can ever exist. For years it
also controls most of the CORE in circulation: after the first era, mining has issued at
most `3,500 × 1,000 = 3,500,000` CORE against a 6,999,999.9545 CORE allocation. Holders and
players must trust the team's use of it. This is the opposite of the "no premine" property
of pure proof-of-work coins, and it must be stated wherever CORE is offered.

**Before mainnet:**
- Make the team wallet a multisig (for example Squads), with named signers, a threshold
  that no single person meets, and keys on separate hardware.
- Publish an allocation policy: vesting or lock-ups, what the team may use coins for, and
  how spending is disclosed.
- Consider claiming into a vesting or escrow program, which the Gate's leaf can pay to (its
  ATA), instead of a hot wallet.

On devnet the team wallet is `4w2z16hq5f6jQs5qPm4Fo4ekqrKbmQ4pDRnL54cmGYjT`, whose key is
held by the coordinating machine.

The worker pins for the current devnet programs are in
`solana/deployments/devnet-manifest.json`, written by `devnet-r3.sh manifest`. The r2 pins are
kept in `devnet-r2-manifest.json`. Publish a new manifest with every upgrade.
