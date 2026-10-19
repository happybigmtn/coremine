# 01: Fix the open low-severity review findings

**What to build:** Coremine's open review findings are fixed test-first: the Solana miner wrapper reports the real crash cause (exit code before parsing output); proof chunk uploads carry an expected offset so a retried chunk cannot be appended twice (program change, rebuild, vectors); CoreMine refuses a zero-address recipient; the Elysium chain layer fails instead of silently returning block 0; the aggregator driver handles the chain_tag settled rule and refuses a positive tip with no resolved payee.

**Blocked by:** None (can start immediately)

**Status:** done

**Size:** S–M

- [x] Each finding has a failing test before its fix
- [x] The native_client simulator suite, TypeScript tests and forge default profile pass
- [x] Program and vector changes are rebuilt reproducibly and recorded in the changelog

**Resolution (2026-10-19):** The miner-wrapper exit-code fix, expected-offset proof chunk uploads (program rebuilt, solana.so sha256 22e52458…), the CoreMine zero-recipient refusal, the Elysium BlockReferenceUnavailable failure and the aggregator chain_tag/payee handling landed via merge c05dce45 (ticket/am-01). On main: build-sbf reproduced the hash; native_client 41/41, the seven listed cargo test targets, npm check and 68/68 TS tests, forge default (361 passed) and elysium profiles, and the focused Python aggregator modules (86 OK) plus unittest discover passed.

**Follow-ups:**

- `perp_miner/mine_epoch.py`'s REFUSALS table does not map the new `ZeroRecipient()` revert; consider adding a code, e.g. 'invalid_field' or 'zero_recipient'.
- The Solana `begin_native_proof` already refused the default-address recipient; EVM now matches. The PRRP spec annex (token-and-mining.md, section 3.6) could state the zero-recipient refusal explicitly.
- Default and elysium forge profiles share `out/` and `cache/`, so switching profiles without `--force` reuses stale artifacts. Consider giving each profile its own `out`/`cache_path` in `contracts/perp/foundry.toml`.
- `test/chains/elysium-test-values/` and `test/standins/ElysiumBuiltIn.sol`, which foundry.toml and the layer comments refer to, are absent in Coremine; the elysium-test-values profile cannot run.
- Evidence manifests citing solana.so b95dc42a… stay as historical records; any future deployment-admission manifest must pin 22e52458….
- Test-order problem (worth fixing or noting for the merger): contracts/perp/foundry.toml gives the elysium profile the same out/ directory as the default profile. scripts/perp_miner_local_chain.py build_contracts() runs `forge build` without --force, so a run of `FOUNDRY_PROFILE=elysium forge test ... --force` leaves an Elysium-layer PrrpMine.json in out/. The anvil scenes then deploy that build. Under this ticket the Elysium layer reverts with BlockReferenceUnavailable when nothing answers at 0x64; before, it quietly returned block 0. Running the prescribed commands in order gave 4 errors in the focused Python run and 54 failures plus 6 errors across test_perp_aggregator, test_perp_miner_local_chain and test_perp_miner_keeps_mining in discover. After `forge build --root contracts/perp --offline --force` (default profile), those three modules plus the two new ones passed: 172 tests OK. The other 455 discover tests had already passed, with 4 skipped. The contract code is correct. Suggested follow-up: give each profile its own out/cache, or have build_contracts force or verify the profile.
- Standards, possible Duplicated Code: solana/client/miner.ts now parses the miner's JSON lines in two loops. The failure path tolerates bad lines and the success path rejects them. One helper with a strict/lenient flag would cover both.
- Standards/testing, a judgement call: tests/test_perp_miner_through_aggregator.py builds Relayed with object.__new__ and stubs read, comparison, waiting and clock. The spec's Testing Decisions prefer external behaviour (JSON output, chain state). The module docstring gives a reason: the local chain's settings cannot reach chain_tag. The chain_tag rule itself is tested end to end through EndpointComparison.settled_through in test_perp_endpoint_comparison.py, against scripted endpoints.
- ElysiumBlockReference.t.sol reaches the internal _blockReference through a test subclass and does not drive a public entry such as advance(). That is acceptable, but no test shows that a public call fails with BlockReferenceUnavailable.
- Relayed.checked() now calls comparison.settled_through(), which makes more RPC reads (each endpoint's settled block, then eth_getBlockByNumber). EndpointsDisagree or ChainViewError can now be raised at this point, where the old block-number arithmetic raised nothing. Callers already handle the same errors from self.read, so this is low risk, but a mid-poll disagreement now raises instead of waiting.
- Payee edge case: if the first aggregator to answer publishes the zero address as payee and a later one publishes a real payee, begin() refuses the run and does not fall through to the later payee. This matches the documented 'first aggregator that answers' rule, but the refusal message could say so.
- Verified: build-sbf reproduces solana.so sha256 22e52458bc3fe386d9068ed61ccc1904f2a94c7a876663728fb2638e4e285231. Passing: native_client (41/41), the seven listed cargo tests, npm check plus test (68/68, including the 4 new miner-exit tests), forge default, forge elysium (including the 5 new ElysiumBlockReference tests). Red check: the new aggregator Python tests fail against the pre-fix mine_through_aggregator.py (2 failures, 3 errors). The other new tests cannot pass without their fixes. The IDL change is limited to the new expected_offset argument. The Kit client sends the offset it reads from chain state. No signing, broadcast or secrets were added, and the worktree stayed clean.
