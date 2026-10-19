# EVM modular-exponentiation input scratch — source-only candidate

Baseline: private Coremine `5faedae0d944ab17ffaed4be66dfbb88d493dc46`.
The original Coremine owner holds the isolated checkout. This phase authored
Source only: no compiler, formatter, test, proof, benchmark, native process,
network/RPC, signing, deployment or remote operation ran. All new tests below are
**UNRUN**. No budget transfers from the completed Solana cleanup phase.

## Change and boundaries

`CoreMine._modexp` allocates its independent256-byte result first. It writes the
three length words and exact base/exponent/modulus bytes into temporary memory
starting at the resulting free-memory pointer, using `mcopy`. The helper makes
no intervening Solidity allocation, calls the same precompile and leaves the
allocator pointer unchanged after the result allocation. No pointer is moved
backward and no input, zero slot or retained output is borrowed for scratch.
The staticcall must still succeed and return exactly256 bytes; truncating a
long return does not make it acceptable.

The prior managed `abi.encodePacked` input object is gone. Three payload copies
are still necessary for the contiguous precompile encoding; this candidate does
not claim to eliminate the modulus copy or the mathematical workload. Temporary
memory still contributes to EVM memory expansion even without a managed object.
Whether the complete gas/bytecode tradeoff improves is unmeasured.

There are four large calls in a full proof: base derivation, `pi^l`, `g^q` and
512-byte product reduction. Their largest current input is865 bytes, not a new
public argument limit. The64 Miller–Rabin calls retain `_modexpWord` unchanged.
The named PRRP wrapper, generic configuration/approval rules, proof transcript,
RSA2048 modulus/ranges, squarings, primality rounds, root/direct records, consent,
recipient/epoch/chain bindings, emissions, claims and conservation are untouched.
Each `g`, `a`, `b` and final result remains an independent allocated byte array.

The helper becomes `internal`, nonvirtual, solely to expose the actual operation
through a derived test harness. Neither CoreMine nor the named deployment
wrappers gain a public/external ABI entry point. The harness's oracle retains
the old encoder only under `test/`; no second production verifier is added.

The existing pinned workspace is Solidity0.8.30, Cancun, optimizer200, no IR.
`mcopy` therefore follows that existing target, not a silent target downgrade or
new chain claim. Runtime/compiler compatibility, memory-safe optimizer behavior
and actual configured-chain support still require eligible compilation/testing.
Generated deployment artifacts/runtime hashes become stale and must be genuinely
rebuilt later; this phase changes no generated artifact, approval or gas constant.

## Unrun focused checks

`PrrpMineModexpScratchTest` calls the real helper for256/288/512-byte bases, one-
and32-byte exponents (including the high-bit/full-width case), and the published
test modulus. It compares the full256-byte answers to the old encoder plus real
precompile, checks that the result alone advances allocation by288 bytes, checks
input hashes/zero slot, then overwrites subsequent allocated memory to expose
aliasing. A second sequence keeps two results live across a later large call.
Three separately initialized cases mock successful empty/255/257-byte returns
and require `BuiltInOperationFailed`; the failure-status guard itself is unchanged.
Actual Foundry precompile-mock behavior is unverified, not a passing assertion.

These are helper/allocator tests, not full proof or64-round qualification. The
existing published-vector valid/refused proof, adversarial composite, consent,
duplicates, many-item failure isolation, collection/supply and native restart
tests remain required without removing any assertion. No RED/GREEN is claimed.

Deferred focused command, only under a separately eligible local phase:

```
forge test --root contracts/perp --offline --match-contract PrrpMineModexpScratchTest -vvv
```

Then run the required affected proof/composition suites and named PRRP31337 plus
Copper31338 native journeys under the same pinned tools. Source review is not
permission to execute a deferred command; no execution allocation is claimed here.

## Equivalent-workload cost comparison

The retained `evidence/extraction/{prrp,copper}-local-journey.json` receipts at the
baseline record deployment plus two viable epochs1/3; epoch2 is void. They use
65,536 squarings, RSA2048 and64 rounds. Three recorded transactions total840,365
and789,187 gas for PRRP,838,910 and787,638 for Copper. Shared deployment costs
5,403,644 and5,403,668 gas respectively. Those are original local receipts,
not candidate measurements, live fees or full-epoch totals: `local_demo.py`
also advances epochs without retaining those receipts.

For each configured chain, compare immutable baseline/candidate checkouts with
the same compiler/settings, fixed domain/address/recipient/seed/proof, action set,
timestamps and full workload. Retain all advances, deployment/init/runtime byte
sizes, calldata, gas/fee prices, state/emission/reward/dust and failure/recovery
receipts separately. Include standalone proofs and the already-existing composite
`mine`; no supposed new EVM batching benefit is claimed. Use separate identical
test state for gas comparisons, so memory expansion/cold state and earlier calls
do not bias the result. A helper oracle or gas report alone does not establish
complete user-paid lifecycle improvement or deployment-cost break-even.

Reject a hot-path-only saving that increases complete user-paid costs. No
operator subsidy, relaxed proof, new signer/trust, modified gas limits or shared-
supply shortcut is proposed. Both original affected Standards and funds reviews
are required; later compile/runtime/DATA qualification remains open. Preserve all
original failures and the specific123/238/SERVER/211, continuous/live-RPC/window,
native experiment and public-operation holds. Root alone owns Main/remotes.

## Additive local-demo capture proposal (unrun)

The source-only successor to `f271ecaf757358441fcf40a2ffafd547880a8789`
changes only `coremine/local_demo.py` and this note. The original proposal and
failed focused/affected results remain historical evidence; this capture change
does not resolve the failed ManyItems observation criterion or establish savings.

Existing result fields and their receipt objects remain intact. The new
`transaction_records` list records successful deployment (including constructor
token setup), every returned `advance()` receipt, commitment, proof and collection
in submission order. `cycle` is zero-based; deployment has no cycle or epoch.
An advance records `latest_epoch_before`, the existing observation before that
call, rather than guessing which epoch it started or seeded. Other cycle actions
record the known proof epoch. No additional epoch reads, sends, time warps or
proof/miner actions are inserted. After both cycles and the existing final supply
read, the existing transaction reader fetches each raw transaction by its receipt
hash. This exposes actual calldata and available fee fields alongside the actual
receipt's gas/price fields, without fabricated prices or fee defaults. A missing
raw transaction is retained as JSON null and is incomplete capture, not zero cost.

The existing native-journey consumer reads named result fields, not an exact key
set; the change is additive. Neither it nor the demo has been executed in this
source-only phase. Future equivalent-workload validation must check chronological
advance/setup/commit/prove/collect coverage, exact raw hashes/calldata and available
receipt fee fields, unchanged original rewards/receipts/assertions, and both named
configurations. The existing entry points are:

```
python -m coremine.local_demo configurations/prrp-local.json --out <capture>/prrp.json
python -m coremine.local_demo configurations/copper-local.json --out <capture>/copper.json
```

These commands are deferred, not authorized or run by this note. Run the same
reviewed capture delta on isolated baseline and candidate histories with the exact
same inputs/settings/action timing when an eligible comparison is scheduled.
The retained old journey JSON remains partial; new fields cannot reconstruct its
discarded advance receipts. `LocalChain.send` still raises on a failed receipt
without returning it, and the demo aborts without writing a result on failure.
Persisting genuine failed-attempt/recovery cost records therefore remains a
separate explicit dependency outside this two-path lease. Complete comparison
also still needs actual deployment/runtime bytes, fixed equivalent seed/proof
inputs and full failure/recovery coverage; this successful-action capture alone
does not supply them. No baseline/candidate run, compiler, test, proof, RPC or
network operation occurred in this phase. Both affected independent source
reviews and separately eligible validation remain required.
