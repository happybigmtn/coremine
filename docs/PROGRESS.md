# Claim cadence lane

Base: f4c83e9b180aecc2d1948848b4f407c80d76ef99; branch crypto/claim-cadence-20261027.

Done: reused the reference schedule and cost model; implemented local/server cadence, signed-record fallback, persisted selections, pre-journey and selection gates, helper lifetime quota/expiry, read-only quote/status, cost caches and journaled compute limits. Default selections are tracked without adding chain reads. Unpriced quotes return no reward figures or reward warnings under binding ruling 4.

Verification: focused emitted-JavaScript behavior checks and source emission passed; scope and whitespace checks passed. Added native admission, signature/fallback, quote reader/command and journal tests for the full suite. See docs/evidence/claim-cadence-local.json for evidence and limits.

Next: wrapper installs the pinned dependencies, runs npm test and npm run check in solana, then runs tests/claim-cost-devnet.ts on miner-06 outside the sandbox. The live check writes a guarded read-only quote receipt. The batching canary comparison remains outside this lane.

Environment: the checkout initially lacked tracked files and blob objects. Recovered files were checked against the pinned tree's Git blob hashes. Local Git review needs GIT_ALTERNATE_OBJECT_DIRECTORIES=/tmp/claim-cadence-source/.git/objects; the wrapper must restore/use that object cache before committing. Shell DNS/network and pinned npm dependencies are unavailable here.

Commit and result.json belong to the wrapper under the final task instruction. No pushes, RPC writes, keypair files, Rust/IDL changes or build-artifact changes were made. Existing job evidence was preserved.

## Return follow-up

Pinned dependencies were installed in this worktree. Cadence records now require the recipient's signature; a regression check first reproduced acceptance of a fee payer's signature. Additional checks exercise the worker gate across clusters, helper account decoding and quota/expiry boundaries, and the pinned account sizes.

The lane's local unit command is `cd solana && node --import tsx --test tests/cadence-rulings.test.ts tests/cadence-native.test.ts tests/cadence-record.test.ts tests/claim-cost.test.ts tests/claim-cost-cache.test.ts tests/claim-cost-reader.test.ts tests/advance-planner.test.ts tests/transactions.test.ts tests/docs-sync.test.ts`. It passed, as did `cd solana && npm run check`. The runner output is in `/tmp/claim-cadence-return-tests-final.tap`; TypeScript check output is in `/tmp/claim-cadence-return-check-final.log`.

A guarded read-only devnet quote was run inside this sandbox, with the receipt at `docs/evidence/claim-cadence-devnet-sandbox.json`. It records the measured fee, priority, rent, emission, claimant mean, planner estimate, and RPC methods. The current pinned IDL specifies a 160-byte commitment account, so the measured rent is 15,199,360 lamports; the design's 15,036,800 baseline assumes a 128-byte commitment. The integration check verifies the rent components against fresh RPC reads and retains the old baseline in the receipt. The requested outside-sandbox run remains for the wrapper.

The earlier environment limitations above describe the previous run: the pinned dependencies and network reads are now available. Full unfiltered `npm test` would execute pre-existing `worker.test.ts` and `create-currency.test.ts` cases that write keypair files, contrary to this lane's rules. Do not run those cases for this lane. Git review still requires `GIT_ALTERNATE_OBJECT_DIRECTORIES=/tmp/claim-cadence-source/.git/objects`; the wrapper must hydrate the missing objects before its commit.

The wider command `cd solana && NODE_OPTIONS='--test-skip-pattern=^worker|^create-currency' npm test` was also run. It exposed pre-existing deployment-window assertions that expect the old verifier count; the same assertions fail on a clean copy of the pinned base. The native child-lock test also requires the absent `perp_miner/build/perp-miner` executable. Logs are `/tmp/claim-cadence-return-filtered-suite-final.tap` and `/tmp/claim-cadence-return-base-deployment.tap`. These other-lane failures and the missing executable were left unchanged.

## Sol review follow-up

Cadence admission read failures now defer only new admissions, report `admission_deferred`, and continue active journey ticks. Quote derives the expected worker binding from the requested public config and manifest instead of trusting the persisted binding. Regressions cover active-claim continuation and unrelated/matching quote histories without loading credentials.

Fresh verification: `cd solana && node --import tsx --test tests/cadence-rulings.test.ts tests/claim-cost-reader.test.ts` passed; `cd solana && npm run check` passed. Full `cd solana && npm test` ran the new regressions successfully and retained only the four inherited failures documented above: two deployment-window assertions, the absent native miner executable, and the worker budget expectation. No inherited failure was changed or suppressed.

## Helper payer follow-up

Quote accepts an optional public `payer` config field, validates matching helper history without reading credentials, and reports helper quota even when no state exists. An explicitly configured payer is checked against the signer on start/resume; omitting it preserves existing helper-worker behavior. Regressions cover distinct payer/recipient history, mismatched public identity, quota without saved state, and signer mismatch.

Targeted quote and worker-state regressions, documentation sync, and `npm run check` pass. The final full `npm test` run passes the new regressions and retains only the four inherited failures documented above. Scope and whitespace checks pass; no credentials, signing, deployment or RPC writes were used.
