# Native advancement acceptance

Original obligations are in [token and mining §3.2](specs/prrp/token-and-mining.md).
The standalone instruction and its explicit executable-account repair are reviewed
separately from the mandatory action composition described here. Both latest and
last-seeded epoch accounts may be present and distinct; self-CPI never relies on
an omitted optional account to supply the executable.

Each existing native action requires an immediately preceding `advance_epoch` or
`check_epoch_advance` instruction in the same atomic transaction. The canonical
Instructions sysvar authenticates its program, exact discriminator, adjacency and
currency at the declared account position. The prefix itself validates the latest
epoch against that currency. A prefix for another currency, intervening instruction,
raw action, forged sysvar or external CPI is refused. External CPI composition is
currently unsupported, including a CPI preceded by an otherwise valid prefix;
affected Spec review accepts this restriction for the implemented native paths;
original native requirements do not explicitly promise external CPI composition.

Both prefixes use one planner and the same bank Clock. A read-only check succeeds
only for a no-op or a skipped unavailable/malformed starting hash; a due mutation
must run `advance_epoch`. Start and seed mutation delegate to the existing handlers
through typed self-CPI. A refused action rolls back the prefix as well, including
new account rent. No-op checks avoid a global writable currency account on each
arithmetic chunk. Actual epoch mutation and final token collection retain their
necessary shared write locks.

The Kit client probes the read-only composition unsigned. Only a
`check_epoch_advance` refusal with `EpochAdvanceRequired`, named from the compiled
instruction list (`client/refusals.ts`), permits a second unsigned probe with a mutable
advance. Only the final measured transaction is
signed; the journal stores its complete wire before broadcast. Finalized receipt
and expiry fences, exact-wire retries and restart locking remain enforced. The
pinned Kit decoder may return numeric errors as bigints; the exact comparison
accepts numbers/bigints and refuses strings or other instruction errors. The
pinned Anchor builder requires explicit program-address sentinels for omitted
optional accounts. No signed trial transaction is disclosed.

| Original entry / native path | Current result / remaining acceptance |
| --- | --- |
| `advance` / `advance_epoch` | Reviewed standalone one-step start/seed/no-op/skip/early-void plus executable repair; composition axes clear at d145f1c/eac76d9 (evidence74159f7) |
| `recordCommitment` / `record_commitment` | Mandatory prefix; genuine successful recording and refused-action start/seed rollback controls |
| `recordRoot`, `recordLeaves` | Native families missing; retain automatic advancement obligation |
| `prove` / begin, write, advance, admit native proof | Every split state-changing path requires the prefix, including uploads and arithmetic progress; original proof/window/domain controls remain |
| `proveMany`, `collectMany`, `mine` | Native batch families missing; future advance must persist while refused items are isolated |
| `collect` / `collect_native_claim` | Mandatory prefix; older claims remain collectable during latest hash unavailability; integer dust and conservation unchanged |
| Four native close paths | Mandatory prefix on proof/claim/commitment/epoch closures; immutable currency on commitment allows rent recovery after its epoch closes |
| `create_currency` | Constructor work, no prior epoch exists |
| `start_epoch`, `fix_seed` | Explicit primitives invoked by advancement; no recursive advancement |
| Published-vector diagnostics | No native currency/claim authority; separate arithmetic path, not native admission |

The commitment layout adds its immutable currency address. Earlier local account
images use the previous layout and are not supported migration inputs. No public
upgrade is claimed. Full native version/code admission remains required.

Independent Standards and Spec reviewed the composed API for all ten existing
paths at d145f1c/eac76d9, evidence74159f7. This is bounded acceptance only.
Original missing roots, batches,
tips, airdrop and multi-epoch worker requirements remain open. Local interleaving
and resource counts do not qualify scheduler throughput, finality latency or the
immutable 14-second example proof window. Shared currency and public operations
remain separate requirements and authorization boundaries.

## Additive reward tip actions

`admit_native_tip`, `collect_native_tip` and `close_native_tip` require the same
adjacent canonical same-currency epoch prefix. Actual local controls retain raw
bypass refusal and atomic rollback. Standard ATA preparation occurs before the
prefix; detached Ed25519 verification is immediately before the prefix. Existing
zero-tip admission/collection and claim layouts are unchanged. See the
[tip/routing scope](native-tip-routing.md) for the new admitted-state marker,
sidecar lifecycle, authentication limits and required independent review.
