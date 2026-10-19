# Independent native EVM currencies

`CoreMine` and `CoreToken` contain one mining/token implementation. Token name,
symbol and airdrop ceiling are constructor parameters, alongside the original
modulus, work length, windows, budget, era length, primality rounds, start and
airdrop root. The core contracts have no owner or mutable configuration.

The PRRP configuration adapters in `contracts/perp/configurations/prrp/` retain
its historical constructor ABI, approval fingerprints, token name and airdrop
ceiling. The six `PERP-*` proof labels and `PRRP-tip`, `PRRP-mine-tip` and
`PRRP-airdrop` labels are cryptographic protocol bytes. Changing them would change
published vectors and is outside this extraction's authority.

The independent reference model's historical defaults are imported from the named
`coremine/configurations/prrp.py` configuration. Generic vectors and deployments
supply their own parameters explicitly. EVM amounts have 18 minor-unit decimals;
Solana amounts will require a separate explicit deployment unit and checked u64
conversion. Independently deployed currencies have independent supplies.

## Build unsigned artifacts

```
uv sync --frozen
uv run python -B -m coremine.build configurations/prrp-local.json --out build/prrp-local
uv run python -B -m coremine.build configurations/copper-local.json --out build/copper-local
```

The output contains the ABI, compiler artifacts, generated chain layer, exact
constructor approval fingerprints and `unsigned-deployment.json`. It verifies
standard EVM runtime and initialization size limits. These commands create no
account, read no signer and broadcast no transaction.

The supplied examples use the throwaway modulus with public factors, short work
and private Anvil chain numbers31337/31338. Their unsigned artifacts are local
demonstrations. They are not approved public releases. A real release requires a
modulus satisfying the setup assumption, reviewed configuration, chain-specific
reference/hash behavior and gas qualification, then separate public-operation
authorization. The build checks the compiler's source hash against the exact
selected generated layer; a default layer cannot masquerade as a named build.

## Run the local native lifecycle

```
uv run python -B -m coremine.local_demo configurations/prrp-local.json --out build/prrp-local/journey.json
uv run python -B -m coremine.local_demo configurations/copper-local.json --out build/copper-local/journey.json
```

Each command starts its own loopback Anvil, deploys both actual contracts, starts
and seeds an epoch, interrupts the C miner after a durable checkpoint, restarts
its computation, records its commitment, obtains its proof after the boundary,
submits the proof and collects its reward. It then completes a second viable
epoch, checking token supply against recipient balances. The output retains
actual deployment/commit/proof/collection receipts and resume progress.

These isolated tests advance the local chain's time and use the published test
modulus. They qualify the short local implementation behavior, not production
work length, real network timing or capacity. The original direct/aggregator
Python sending clients retain their local-only checks; this build does not turn
them into general public-network workers.

## Mine with the EVM worker

`perp_miner/keep_mining.py` is the EVM mining entrypoint: one command that mines
epoch after epoch (start or seed when due, compute, commit, prove, collect) with
the user's own sending key and endpoints, and no coordinator or hosted service.

```
python -B perp_miner/keep_mining.py --settings <chain settings file> --mine 0x<mine> \
    --recipient 0x<address> --sending-key-file <file> --dir <private directory>
python -B perp_miner/keep_mining.py status --dir <private directory>
python -B perp_miner/keep_mining.py stop --dir <private directory>
```

Before signing anything it refuses, as one JSON line, a mine or token without
code and a sending key that cannot pay for one epoch at its highest gas price.
It saves its jobs in the directory, so a worker stopped or killed and started
again proves and collects every epoch it had committed. `status` and `stop`
answer in JSON. The worker speaks the PRRP mine's interface (version 2).

It mines only on a local chain on this machine unless the command repeats the
settings file's chain number with `--non-local-chain-id`, the explicit opt-in.
That opt-in authorizes no deployment, signing or use of capital; a public run
also needs a modulus with unknown factors and the chain's own measured margins.
The full description is in [the miner's guide](../perp_miner/README.md), section
"Left running".

## Vectors and tests

```
uv run python -B -m coremine.vectors configurations/prrp-local.json --out build/prrp-vectors.json
uv run python -B -m coremine.vectors configurations/copper-local.json --out build/copper-vectors.json
forge test --root contracts/perp --offline
uv run python -B -m unittest discover -s tests -v
```

The configured vector test compares the independent Python model's two fixed
vectors against native C proofs and refuses reused chain, deployment, recipient
and epoch bindings. Original failing extraction/build/test results are retained
under `evidence/extraction/`. Original optional workload skips remain explicit.

Native Solana verification, shared supply/bridging and the final PRRP pinned
integration remain required subsequent work. This EVM extraction supplies no
shared-currency mint authority or bridge substitute.

## Supported configuration domain

JSON numeric inputs are exact integers or canonical unsigned decimal strings.
Booleans, floats, signs, whitespace, leading zeroes and overflowing values are
refused. The same normalized values feed approval hashes and constructor ABI.
The generic deployment domain is positive B<2^88; chain/T/W/P in1..2^63-1;
t0 in0..2^63-1; H positive; R exactly64. The original B<=uint256.max/2/H
arithmetic guard remains, and the exact76-era mined ceiling plus airdrop must
fit uint256. Loading checks t0+W+P; constructors also check the later of t0 and
the actual deployment timestamp. Every actual epoch start checks its complete
native signed64 deadline before persisting the epoch.

Only the fixed named PRRP adapters on local chain31337 retain inherited toy
parameters for the original mathematical/compatibility fixtures, including
R0 and very large budgets. Generic CoreMine/CoreToken deployments have no such
exception, including deployments named PRRP; public PRRP is strict. Original
maxTip/proof/storage88-bit limits and token arithmetic guards are unchanged.
The historical huge-budget proof fixture still proves that an88-bit-overflowing
tip is refused even when below that fixture budget. Public chain-layer test
mocks use64 primality rounds and their matching exact test approval fingerprint;
their chain-constant assertions remain intact.
