# Chain settings files

One file per chain holds everything about that chain a client must know
(`docs/specs/prrp/deployment-and-gates.md`, section 4.1, item 3). A user may replace any file with
one of their own; a client is given the path of the file to use.

| File | What it is |
|---|---|
| `chain-settings.schema.json` | The published schema (JSON Schema, draft 2020-12). Every settings file names it in `schema` and is checked against it when loaded. |
| `hyperevm-testnet.json` | The HyperEVM test network. The PRRP configuration lists it as the checked configuration of chain 998 (`configurations/checked-chains.json`). |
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

## Read-only measurements (ticket 208)

`perp_measure_chain.py`, `perp_measure_prices.py` and `perp_summarize_chain.py` accept
`--settings <file>`. The measurement commands use the first configured endpoint unless
`--rpc` or `--endpoint` supplies an override. For compatibility, omitting `--settings`
loads `hyperevm-testnet.json`; the chain facts still come from that file. The default
measurement allowlist retains the original test-network and local-chain scope.

The optional `measurement` object describes these observer inputs:

| Field | Meaning |
|---|---|
| `allowed_chain_ids` | Chain numbers permitted by the observer; without it, only the settings file's `chain_id` is permitted. |
| `readers` | Addresses of `asset_information`, `best_bid_and_offer`, `mark_price` and `oracle_price`, using the existing four-reader ABI. |
| `markets` | Each candidate's `name` and `asset_index`; the returned name is still checked in the price summary. |
| `reader_gas` | Gas passed to each reader by the one-call probe. |
| `observation_method` | `one_call`, `bracketed`, or `auto` to try one call and fall back to bracketing. |
| `base_fee_floor_wei` | Floor of the existing HyperEVM base-fee hypothesis. Without it the summary reports no configured hypothesis. |

Block kinds come from `block_kinds`. A chain with one kind is classified as that kind,
including chains whose header gas-limit field is not their execution limit. With several
kinds, the header gas limit selects the kind; unrecognized limits are reported as `other`.
The existing small/large base-fee comparisons retain their historical fields.

Price archives started by the current observer record the effective reader addresses,
call budget, configured chain and requested observation method. Resuming requires those
inputs to match. An earlier archive without this binding needs its original frozen
observer to continue; a new observer refuses to mix configurations in that archive.
The background launchers copy and hash the settings JSON and schema along with all
Python inputs. No existing archived measurement is rewritten by these changes.

`ChainView(..., settings=settings)` and `EndpointComparison` both support `block_count`
and `chain_tag`. A tag must name a canonical block at or below the current tip. Quotes
and signing inputs still use the latest common block. Accounting uses a block certified
by every endpoint. Mining deadline answers carry the configured rule/tag and each
endpoint's actual certified bound, and check the boundary again before returning it.
This is endpoint comparison, not a proof of finality.
