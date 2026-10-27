# Claim cadence lane

Base: f4c83e9b180aecc2d1948848b4f407c80d76ef99; branch crypto/claim-cadence-20261027.

Done: reused the reference schedule and cost model; implemented local/server cadence, signed-record fallback, persisted selections, pre-journey and selection gates, helper lifetime quota/expiry, read-only quote/status, cost caches and journaled compute limits. Default selections are tracked without adding chain reads. Unpriced quotes return no reward figures or reward warnings under binding ruling 4.

Verification: focused emitted-JavaScript behavior checks and source emission passed; scope and whitespace checks passed. Added native admission, signature/fallback, quote reader/command and journal tests for the full suite. See docs/evidence/claim-cadence-local.json for evidence and limits.

Next: wrapper installs the pinned dependencies, runs npm test and npm run check in solana, then runs tests/claim-cost-devnet.ts on miner-06 outside the sandbox. The live check writes a guarded read-only quote receipt. The batching canary comparison remains outside this lane.

Environment: the checkout initially lacked tracked files and blob objects. Recovered files were checked against the pinned tree's Git blob hashes. Local Git review needs GIT_ALTERNATE_OBJECT_DIRECTORIES=/tmp/claim-cadence-source/.git/objects; the wrapper must restore/use that object cache before committing. Shell DNS/network and pinned npm dependencies are unavailable here.

Commit and result.json belong to the wrapper under the final task instruction. No pushes, RPC writes, keypair files, Rust/IDL changes or build-artifact changes were made. Existing job evidence was preserved.
