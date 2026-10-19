# 10: Upstream PRRP-only miner changes into Coremine

**What to build:** Changes that exist only in PRRP's copy of the miner (startup work in mine_epoch, allow_recipient_sender, and any other PRRP-only diffs) are brought into Coremine with tests, so Coremine's miner is a superset before PRRP switches to it.

**Blocked by:** None (can start immediately)

**Status:** done

**Size:** S

- [x] A diff of the two miner trees shows no PRRP-only behaviour left
- [x] Coremine's miner tests pass with the upstreamed changes

## Upstream record (2026-10-19)

Compared against PRRP main `74f16eb36`. The miner trees are `perp_miner/` and the `perp_services/` modules both
repositories carry; for each differing file the base is the newest PRRP blob that also appears in Coremine's
history, and PRRP-only behaviour is base..PRRP. A three-way `git merge-file` of Coremine onto base..PRRP now
changes nothing except where Coremine keeps its own form of the same behaviour:

- `mine_epoch.py`, `keep_mining.py`: admission by `sending_chains.admit`, plus Coremine's `--non-local-chain-id`
  opt-in (and its docstring wording).
- `mine_through_aggregator.py`: `endpoint_allowed` stands in for PRRP's `client_runtime.endpoint_url` (Coremine has
  no exchange client); roots settle by Coremine's `EndpointComparison.settled_through()` (af3a3cd) rather than
  `settled_height`, which is upstreamed for other callers. The zero-payee tip refusal is Coremine-only.
- `perp_miner/README.md`: line wrapping only.

Every other difference (`keep_mining.py` worker state, preflight and control; `src/miner.c`; `README.md`;
`endpoint_comparison.settled_through`) is Coremine-only; PRRP has not changed those files since the base. PRRP's
contracts and `perp_reference/` mining modules are unchanged since their bases. PRRP-only services that are not
part of these trees (`perp_services/epoch_starter.py`, `relayer.py`, `mining_client.py`) were left for ticket 11/12.

**Resolution (2026-10-19):** PRRP's miner-only changes (the `--non-local-chain-id` opt-in, `sending_chains.endpoint_allowed`, `chain_view.settled_height`, chain-settings endpoint caps and RPC transport bounds) landed on Coremine main in merge f715bb8 of ticket/am-10 (branch head b9fd495), with new seam, sending-chain and transport tests. The full `test_perp_*` discover gave 558 tests, OK (skipped=3), on b9fd495; on merged main (which differs only by a ticket note) the focused set gave 122 tests, OK, and the configuration tests 14, OK.

**Follow-ups:**
- Ticket 11: the 998 checked configuration (`CONFIGURED = {998: hyperevm-testnet.json}` in perp_services/sending_chains.py) and the 998 wording in the miner READMEs and docstrings are PRRP-specific and should move into the PRRP configuration.
- Ticket 11/12: PRRP has mining services outside the miner trees that were not copied: perp_services/epoch_starter.py (depends only on modules Coremine now has), relayer.py and mining_client.py. Decide whether they move to Coremine or stay in PRRP. For PRRP's relayer and mining_client to work on the pin, they need `chain_view.settled_height`, which is now upstreamed.
- Ticket 12: when PRRP switches to the pin, its own test_perp_sending_chains client test and its callers of client_runtime.endpoint_url can stay in PRRP. Coremine's `endpoint_allowed` applies the same address rule.
- `sending_chains.endpoint_allowed` is a copy of PRRP's `client_runtime.endpoint_url` validator. When PRRP switches to Coremine's miner (tickets 11/12), the two should become one validator so they cannot drift.
- To settle aggregator roots, mine_through_aggregator uses Coremine's `EndpointComparison.settled_through()` (from af3a3cd) where PRRP uses `chain_view.settled_height(rpcs, settings, block_number)`. Both handle either settlement rule, but they may disagree by a block or so during reorg or lag; no Coremine miner path calls `settled_height`, only tests do. Confirm the two rules agree on chain_tag chains, including the cap at block_number, and which form to keep, before PRRP switches over.
- Review note: the `code-review` skill ran as a background fork and had not returned when the implementer's verdict was written; that verdict rests on the implementer's own two-axis check of 26da382..b9fd495 (three-way `git merge-file` of each differing file against PRRP main 59bd86ae3; only the documented conflicts remain) plus the test runs above.
- Outside this ticket (existing Coremine behaviour): keep_mining's `--non-local-chain-id 998` skips the checked-configuration comparison, so a 998 settings file whose chain facts differ from the shipped file would be accepted under that opt-in. Consider requiring admission to pass for chain numbers that have a checked configuration.
- Outside this ticket: these PRRP tests were not ported: test_perp_relayed_view_isolation, test_perp_relayed_compute_metadata, test_perp_mining_chain998_fork, test_perp_sampler_endpoint_caps and test_perp_sampler_dispatch. They exercise PRRP-only services (epoch_starter, relayer, mining_client, the sampler), left for tickets 11/12. Coremine's new seam tests cover the upstreamed behaviour.
- The upstream record names PRRP main 74f16eb36, but PRRP main is now 59bd86ae3. Nothing in perp_miner/, perp_services/ or contracts changed between the two, so the record still holds.
