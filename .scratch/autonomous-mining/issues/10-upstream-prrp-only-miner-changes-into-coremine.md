# 10: Upstream PRRP-only miner changes into Coremine

**What to build:** Changes that exist only in PRRP's copy of the miner (startup work in mine_epoch, allow_recipient_sender, and any other PRRP-only diffs) are brought into Coremine with tests, so Coremine's miner is a superset before PRRP switches to it.

**Blocked by:** None (can start immediately)

**Status:** ready-for-agent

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
