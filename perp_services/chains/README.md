# Chain settings files

One file per chain holds everything about that chain a PRRP client must know
(`docs/specs/prrp/deployment-and-gates.md`, section 4.1, item 3). A user may replace any file with
one of their own; a client is given the path of the file to use.

| File | What it is |
|---|---|
| `chain-settings.schema.json` | The published schema (JSON Schema, draft 2020-12). Every settings file names it in `schema` and is checked against it when loaded. |
| `hyperevm-testnet.json` | The HyperEVM test network. |
| `elysium-testnet.json` | The Elysium test network, chain number 99801. Written from the specification and the project's research report; the ticket that wrote it called no Elysium endpoint, and its `provenance` says which values are unmeasured. |
| `local.json` | A local development chain: one block is settled. |

There is no file for HyperEVM mainnet, and none for an Elysium mainnet, which does not exist.

In the Elysium file "settled" is the chain's own "safe" block. It is used for accounting only and
never for a price, a quote or a two-minute deadline: when measured that block trailed the latest
by 150 to 192 seconds, longer than a two-minute request lives. The miner's wait there is 0 to 10
seconds, because a starting block's hash can be read for only 256 blocks, about 41 seconds. No
PRRP contract is deployed on that chain.

- Loader: `perp_services/chain_settings.py`, `load_chain_settings(path)`. It refuses a file that
  does not meet the schema and says where.
- Comparison of the user's endpoints: `perp_services/endpoint_comparison.py`.
- No chain number, endpoint address or block size is written in those modules; tests and tools
  read the kinds of block and their gas limits from the file.

Each file carries a `provenance` entry for every value, saying whether it is measured, reported or
a trial. In the HyperEVM file nothing is measured yet: the number of blocks after which a block is
settled is a trial that ticket 12 replaces from the 24-hour chain measurement, and it establishes
no finality. "Settled" is used for accounting only, never for a price, a quote or a deadline.

An endpoint is marked `"trusted": true` only by the user, as for a node the user runs. The HyperEVM
file ships one endpoint, not trusted: with it alone every answer is labelled unverified and nothing
is signed or released until the user adds a second endpoint or marks one as trusted.

These are settings of clients and services. Nothing here authorizes a deployment, a signature or
any use of capital.
