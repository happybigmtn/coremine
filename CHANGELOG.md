# Changelog

## Unreleased

- Add a local worker build test that compares generated IDLs and program pins before a
  LiteSVM worker journey. See [the worker build test](docs/worker-cli.md#test-the-current-worker-build).
- Add an offline check for matching local Mine and Gate builds to worker code pins.
  The check can also compare both worker IDLs with caller-provided reference JSON files, alone
  or alongside the build pins. ABI and live deployment compatibility remain unverified.
  See [the worker CLI reference](docs/worker-cli.md#check-builds-against-worker-pins).
- Keep the Gate IDL's Mine PDA program bytes synchronized when program IDs change, and
  handle program-ID swaps without overwriting either replacement.

- 2026-10-28: source and deployment descriptors consistently name devnet Mine
  `268W6TkyreGKyVjEzk4K5DuTCkHa6LuFwP5i1UFgxDNm` and Gate
  `B1kRq3cphfz2eBeBkDQoyUy6m2EBjzuTjnGeEk2tHZqU`. Independent read-only genesis/account/ProgramData
  queries proved both accounts executable and both upgrade authorities equal the unchanged founder
  `F3nmZ6pBEpBagM8cydQJDhMV4SvtmYp4qJrvwbvUiDwJ`. They did not prove that the current source binary is
  deployed; the deployed binary and version remain unverified. No deployment was performed here.
- 2026-10-27 (branch `crypto/claim-gas-20261027`, devnet only): a native claim
  takes about 68 transactions instead of about 100 (Straus combined proof chain, 56
  verifier steps, batched `advance_native_proof_batch`); `register_helper` and
  `revoke_helper` bind a non-recipient payer to the recipient, which only partially
  mitigates recipient hijack (payer == recipient needs no authorization, so a
  compromised page can still mine to the attacker's own wallet; origin isolation and
  CSP stay the app-layer control). Fresh phase numbers keep in-flight state
  recoverable. See [native claim gas](docs/native-claim-gas.md).
- 2026-10-27: `NativeTipCollected.recipient_paid` is documented as the principal; on a
  self-tip the recipient is credited `recipient_paid + tip_paid`. A test asserts it, and
  the IDL gains the docs (layout and discriminator unchanged).
- 2026-10-22: the token is now called CORE; Coremine names the engine. The docs,
  the README and the documentation site say CORE for the games' coin and its amounts.
  No code identifier, on-chain name, symbol (`CMR3`) or address changes. Entries below
  keep their original wording.
- EVM and Python miner architecture deepening (2026-10-20 review, candidates
  13, 10 and 11). `perp_services/sending_chains.py` is the one locality rule:
  `allowed(address, role, admission)` for endpoints, aggregators and listening
  addresses, with "on this machine" meaning `localhost` or a loopback literal,
  and `admit(..., opt_in=)` owning `--non-local-chain-id`, which now admits only
  a chain number with no local or checked configuration.
  `perp_services/transaction_sender.py` is the one sender (gas limit: the
  estimate plus a quarter, at least 200,000, never above the largest block;
  price bid; nonce; refusal codes; "sent, outcome unknown"; `max_cost`), used
  by every miner driver and the aggregator, and asked by the preflights.
  `EndpointComparison.deadline_passed` returns a `BoundaryReport` per endpoint
  (its own latest block, or its tag's block) that the drivers pass to
  `perp-miner` unchanged (`mine_epoch.release_rule_arguments`).
  **Removed:** `chain_view.settled_height` (and `test_perp_chain_tag_settled`),
  which no Coremine path called; PRRP's `relayer.py` and `mining_client.py`
  import it, and use `EndpointComparison.settled_through()` instead when they
  move onto Coremine's `perp_services`. `sending_chains.endpoint_allowed` is
  `allowed(url, RPC, CONFIGURED)`.
- Consolidate the EVM mine interface: `perp_services/mine_interface.py` declares
  the mine's version, states, events, refusals, typed reads and `recordLeaves`
  tree once for the miners and aggregator. Tests check the declarations against
  the contract source and exercise the tree.
- Rewrite the README as what Coremine is, deploying a coin and starting the
  worker on EVM and Solana (scratch ticket 08). The modulus trust warning comes
  before any command; the status narrative it carried moved unchanged to
  `docs/development-status.md`. `tests/test_readme.py` maps every README command
  to the test or smoke script that exercises it and runs the quick ones as
  printed.
- Make the kit generic with PRRP as one configuration (scratch ticket 11). Kit
  sources name no project (`tests/test_coremine_generic_kit.py`), except the
  protocol hash labels `PRRP-tip`, `PRRP-mine-tip`, `PRRP-airdrop`, the chain
  settings schema identifier and citations of the inherited specification.
  EVM: core contracts inherit `ChainLayer` through `chain-layer/`; the kit's
  `ChainRules` asks only what the mine and token use; named configurations
  build over the generic layer `contracts/perp/chains/evm/` with a generated
  `ChainConfiguration` library; PRRP's HyperEVM and Elysium layers, release
  approvals and exchange constants moved to `contracts/perp/configurations/prrp/`
  and the `src/mining`/`src/token` shims are gone. Executable code of PRRP's
  three Foundry profiles and of both named configurations is byte-identical
  (`scripts/coremine_configured_artifacts.py`); only metadata trailers differ.
  Python: PRRP's constants and published-vector builders are in
  `coremine/configurations/prrp/` (`python -B -m coremine.configurations.prrp
  check --vectors all`); `Mine.first_budget` comes from a configuration;
  checked public chains come from `configurations/checked-chains.json`, where
  PRRP lists 998. The miner's release identifiers are Coremine's
  (`coremine/miner`, `coremine-miner-artifacts-1`, `~/.cache/coremine-miner-build`).
  Solana: named profiles `solana/configs/prrp-local.json` and
  `copper-local.json` prepare deployments and run the worker lifecycle
  (`native_worker_named_*`).

- Upstream PRRP-only miner changes (scratch ticket 10), from PRRP main
  `74f16eb36`: the miner drivers admit chain 998 through its checked
  configuration (`perp_services/sending_chains.py`; Coremine's
  `--non-local-chain-id` opt-in is kept), and the relayed driver may reach an
  HTTPS aggregator there; `Run(allow_recipient_sender=True)` for a checked
  package runtime; `Run.compute(observe=, check=)` with a live chain check and
  a `compute_path_timing` step; `Mining(**runtime)`;
  `EndpointComparison.independent()`; bounded, JSON-only `http_rpc` answers;
  `chain_view.settled_height`; endpoint `requests_per_minute` caps with
  provenance in chain settings. Tests: `test_perp_sending_chains`,
  `test_perp_miner_runtime_seams`, `test_perp_rpc_transport_bounds`,
  `test_perp_chain_tag_settled`, `test_perp_chain_settings_endpoint_caps`.

- Start a Solana mining worker from one command (scratch ticket 02):
  `npm --silent --prefix solana run worker -- start --config <file>` reads two RPC URLs, a
  private keypair file, currency, recipient, deployment manifest, budget, miner
  binary and state root; refuses before any signing with a distinct JSON reason
  when a preflight check fails (local inputs, genesis, mandatory deployment
  admission, signer possession, fee cap, balance against budget); then mines one
  epoch from a cold state root to collection and rent cleanup and prints one JSON
  status document. `openNativeMiningV1` returns the selected epoch's opened client
  so a long-running caller need not reselect and re-admit on every step;
  `stepNativeMiningV1` is unchanged. Simulator tests:
  `cargo +1.97.1 test --manifest-path solana/Cargo.toml --test native_client native_worker_`.

- Fix the open low-severity review findings (scratch ticket 01):
  - `write_native_proof` takes an `expected_offset` that must equal the bytes
    already written, so a chunk retried after a lost reply is refused
    (`InvalidLength`) instead of being appended twice. The Kit client sends the
    offset it read. Interface change: the regenerated `solana/idl/coremine.{json,ts}`
    add the argument. `solana.so` rebuilt with
    `cargo build-sbf --arch v2 --manifest-path solana/programs/solana/Cargo.toml
    --sbf-out-dir solana/target/deploy` (cargo-build-sbf 4.3.0, Rust 1.97.1):
    sha256 `22e52458bc3fe386d9068ed61ccc1904f2a94c7a876663728fb2638e4e285231`
    (previous `b95dc42a…d897`, which the unchanged source rebuilt bit for bit;
    `anchor idl build -p solana` likewise reproduced the previous IDL exactly).
    The native_client admission pin follows the new hash; the Gate is unchanged.
  - The Solana miner wrapper reports the native miner's exit code or signal and
    stderr when it fails, instead of a JSON parse error from a torn last line.
  - `CoreMine` refuses a proof for the zero-address recipient (`ZeroRecipient`):
    such a claim could never be collected yet diluted every other claim.
  - The Elysium chain layer reverts with `BlockReferenceUnavailable` when the
    built-in contract at `0x64` gives no 32-byte block number, instead of
    returning block 0. Tests: `FOUNDRY_PROFILE=elysium forge test --root contracts/perp --offline --force`.
  - The aggregator driver (`perp_miner/mine_through_aggregator.py`) decides
    whether a root is settled by either rule of the settings file (it crashed on
    `chain_tag`), through the new `EndpointComparison.settled_through()`, and
    refuses a positive tip with no resolved payee before computing.

- Retry, rather than retain, a finalized mining transaction whose own
  check/advance epoch prefix refused with `WrongDomain` or `EpochAdvanceRequired`
  after the latest epoch moved in flight. Other finalized failures stay terminal.

- Add a finite native root/ordered-leaves worker with a separate plan-bound journal,
  private aggregate bytes, staged membership recovery and atomic collection.
  The corrected local16-client/29-TypeScript gate passes; affected review remains
  required before private publication. Original failed controls are retained.

- Add separate native root/published-leaf records and full-depth staged ordered
  membership for zero/key/Ed25519/PDA claims sharing the existing claim registry.
  The staged legacy transport/compiled16-leaf decision and bounded affected
  Source/DATA reviews are recorded in the root/leaf packet.


- Add immutable runtime PDA pre-work authorization, expiry-only fixed refunds and
  a distinct finalized/fenced finite PDA-worker checkpoint. Retain key signatures,
  the full proof and post-proof handoff, shared claims and conserved collection.
  Bounded local results require independent affected Source/DATA review.


- Add recipient-authorized native reward tip admission, immutable term sidecars,
  exact payee routing and clipped two-payment collection. Genuine Ed25519
  precompile and transaction co-sign controls, real both-token lifecycle tests,
  second-mint rollback and finite client packet tests pass locally. PDA recipient
  self-authorization and durable paid-tip worker support remain open; independent
  affected review is required before publication.

- Propose immutable native airdrop-v3 claims with durable recipient receipts, role-free native recipients, atomic ATA/claim bundles and depth-preserving staged proof transport; source only, with independent affected reviews, generation, compilation and runtime acceptance pending.

- Compile initialization-only v2 Gate-derived mint PDAs and generate actual Anchor v2 interfaces; retain owned local loader, both-token initialization, wrong-domain rollback and genuine old-state lifecycle results. Independent affected reviews and full release qualification remain open.

- Add an independent native supply-gate program owning mint authority, immutable schedule snapshots and burn-resistant cumulative ceilings; verify genuine mining collection and durable-client recovery through the gate.

- Fix standalone advancement self-CPI with distinct latest/last-seeded epochs using an explicit executable account.

- Require authenticated atomic advancement on all existing native proof/economic/rent actions; retain unsigned simulation, exact-wire recovery and readonly no-op scheduling.

- Preserve mining-only source history from PRRP and the original extraction failures.
- Build the token/mine and their original contract tests independently of exchange contracts.
- Keep the reference command focused on mining, tip and emission vectors.
- Check all 55 original mining-reference assertions using a standalone arithmetic oracle.
- Parameterize EVM token metadata and airdrop ceilings in one core implementation.
- Preserve PRRP's named constructor/configuration compatibility adapters.
- Build exact chain-bound unsigned artifacts for two independent currencies.
- Retain real local interrupted-resume/commit/prove/collect/continue receipts on chains31337/31338.
- Publish per-configuration reference vectors checked against native C proofs.
- Add an Anchor v2 native32-byte deployment/epoch/recipient mining lifecycle with real token minting.
- Keep all 64 primality witnesses and RSA2048 verification in resumable proof progress.
- Check duplicate admission, delayed collection, integer dust and account-rent recovery in local SVM.
- Extend the checkpointed GMP miner with explicit native Solana transcript commands, retaining release checks.
- Add an IDL-driven Kit native client with durable signed-transaction reconciliation and actual SVM crash/restart coverage.
- Keep simulation unsigned and append-upload recovery pending until finalized, preserving one journaled signature across rollback.
- Persist finalized read fences across restart and expiry so lagging RPC state cannot select a duplicate proof upload.
- Use native token interfaces for both token programs with checked mint/balance conservation and wrong-program rollback controls.
- Keep native seed fixing idempotent and allow early void only after genuine starting-hash retention expiry.
- Add a standalone one-step native epoch advancement instruction with typed self-CPI and nonblocking hash-unavailability events.

- Add a finite durable v3 airdrop client, exact entitlement journal, checked staged-proof resume, atomic ATA+claim and permanent-receipt-aware rent recovery. Preserve original mining persistence/recovery through a mandatory-format shared checkpoint module.
