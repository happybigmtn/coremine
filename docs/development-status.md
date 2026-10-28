# Development status and history

This is the status narrative that the README carried until 2026-10-19 (scratch
ticket 08), moved here unchanged except for link paths. The README now covers
only what Coremine is, deploying a coin and starting the worker. The statements
below are dated by the work they describe and are not re-verified here; the
guides they link and the [changelog](../CHANGELOG.md) are the current reference.

The [native claim gas branch](native-claim-gas.md) (2026-10-27, devnet only; exact deployed binary unverified) cuts a claim to
about 68 transactions and binds a non-recipient payer to the recipient with `register_helper`. Recipient
hijack is **partially mitigated**: payer == recipient needs no authorization, so a compromised page can
still mine to the attacker's own wallet; that remains an app-layer control (origin isolation and CSP).

The additive [native root/published-leaf slice](native-root-membership.md)
preserves full24-level ordered membership through staged program verification.
Its root/leaf program slice has bounded local results and affected reviews.
The additive [finite aggregate client](native-aggregate-client.md) composes
real C work, staged membership and restart-safe collection; its corrected local
client gate passes16 cases, with affected review pending for this new slice.

The [native airdrop v3 design](native-airdrop-source-proposal.md) has actual
cached Anchor v2 generation/compilation and owned-local SVM results. Both Token
programs pass staged depth-32 proofs, exact PDA/program recipients, atomic ATA
claims, duplicate prevention and conservation controls. The original affected
Source/generation reviews are scoped CLEAR; at the `f66ed93` runtime seal, independent review of that
local-runtime packet had not yet completed. See the [offline build](../evidence/solana/airdrop-v3-offline-build/outcome.md)
and [local validation](../evidence/solana/airdrop-v3-local-validation/outcome.md).

The [mint initialization v2](native-mint-pda-source-proposal.md) and independent
[token supply gate](native-token-gate.md) have scoped independent reviews and
owned-local lifecycle/client results, including legacy stored-mint continuation.
These bounded results establish neither live timing nor public deployability;
full native and shared-supply requirements remain open.

The [native reward tip/routing slice](native-tip-routing.md) supports actual
recipient co-signatures or verified Ed25519 consent, clipped reward splitting and
both Token programs in owned local tests. Legacy zero-tip claims retain their
wire/layout behavior. Published scoped results include real PDA post-proof
authorization and finite paid key-worker recovery. The additive [PDA pre-work
receipt and finite recovery](native-pda-prework.md) is implemented locally;
its affected Source/DATA reviews remain pending at this authoring phase. Full
native/shared/public acceptance remains open. Finite v3
airdrop recovery is a distinct bounded client slice described below.

Coremine extracts the core-time mining contracts, native miner, reference model
and test vectors from PRRP. Mining rewards require a verifiable delay computation;
a mined claim can be collected once its epoch is final.

Development is in progress. The current extraction builds independently of the
exchange and retains its original mining semantics. The kit is generic: PRRP is one
named configuration beside Copper, and both pass the local lifecycle on EVM
(`configurations/<name>.json`) and on the Solana program (`solana/configs/<name>.json`);
see [the native EVM guide](native-evm.md#the-kit-and-its-named-configurations). A bounded native Solana Anchor v2 mining
lifecycle is under development; full native support and shared-currency
interoperability remain required work. Independent per-chain deployment supplies are separate currencies. A shared
currency requires an authenticated conservation mechanism and is a later stage.

## Local build and verification

Install Python 3.11+, uv, a C compiler, make, GMP development headers, and Foundry
with Solidity 0.8.30. Resolve the Python environment with `uv sync --frozen`.

```
forge build --root contracts/perp --offline
uv run python -B -m unittest discover -s tests -p test_perp_mining_reference.py -v
uv run python -B -m perp_reference check --vectors all
uv run python -B -m coremine.configurations.prrp check --vectors all
```

The reference test checks the published encodings and proof equations using an
independent arithmetic oracle; the second check rebuilds PRRP's published vector files. The native C miner's 36 focused arithmetic, checkpoint/restart and file-access
tests pass, with the existing opt-in 2**30 workload skipped. Seven local-chain
tests exercise the real miner's mine/commit/prove/collect journey against Anvil:

```
PYTHONPATH=tests uv run python -B -m unittest -v test_perp_miner_local_chain.OneEpochTests
```

These results use the published test modulus and a short local workload; they do
not qualify production parameters or a public deployment.

## Security assumptions

A deployment needs an RSA2048 modulus whose factorization nobody knows. The
published fixture's factors are public and are suitable only for local tests.
The mining contract and token have no owner, pause or repair path. Invalid fixed
parameters cannot be repaired after deployment. Real-chain deployment requires
independent review and separate authorization; this repository's tests authorize
neither signing nor capital deployment.

Source extraction history and its exact mapping are described in
[docs/provenance/README.md](provenance/README.md).

The [native EVM guide](native-evm.md) documents generic configurations,
unsigned builds and complete short local lifecycle commands for PRRP and Copper.
The EVM mining worker is `perp_miner/keep_mining.py`: one command with preflight,
persisted jobs, JSON `status` and `stop`, and the local chain or a chain with a
checked configuration (`configurations/checked-chains.json`; PRRP lists chain 998)
only, unless the chain number is given as an explicit opt-in.
Their supplies are independent. The examples use a public-factor test modulus.

The [native Solana guide](native-solana.md) describes the bounded local
commitment, proof, delayed collection and account-rent lifecycle and its limits.
The native mint and collection interfaces select either the Classic Token Program
or Token Extensions Program. Collection checks the selected mint's program owner
and verifies the exact supply and recipient balance increases after the mint CPI.
The independent [token supply gate](native-token-gate.md) now
owns new native mint authority and snapshots the emission parameters separately
from the mine. Its genuine local lifecycle/client integration passes affected
controls with scoped independent Source/DATA reviews. Full native/release
qualification remains separate.
Native seed fixing is idempotent, including seeded older epochs. Unseeded epochs
can be replaced early when the canonical retained block history has expired their
starting hash; elapsed slots alone do not establish that condition.
The standalone native `advance_epoch` instruction chooses one start/seed step and
delegates to those same handlers. Every existing native proof, economic and rent
closure action now requires an adjacent authenticated step in the same atomic
transaction; read-only no-op checks avoid unnecessary global write locks. The
[acceptance map](native-advance-acceptance.md) records the accepted bounded transaction API
and required native families.

The [native Solana client guide](native-solana-client.md) documents the
checkpointed GMP/Kit client, actual process-crash recovery test and remaining
native/shared acceptance matrix. Live-window qualification remains outstanding.

Standalone advancement explicitly carries its executable program account for self-CPI, including the case where both latest and previous seeded epochs are present.

Finite v3 airdrop recovery is implemented in [the durable airdrop client](native-airdrop-client.md), with a separate journal format and atomic ATA+claim submission. Local evidence and both affected independent reviews are required before publication; no live or full-native acceptance follows.
