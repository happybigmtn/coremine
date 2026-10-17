# Native advancement acceptance

Original obligations are in [token and mining §3.2](specs/prrp/token-and-mining.md).
The standalone `advance_epoch` instruction implements one start or seed step,
using the cleared explicit handlers through direct self-CPI. A no-op creates no
future account. Missing/zero or unreadable retained history emits
`NativeAdvanceSkipped` and succeeds. A last-seeded account equal to the latest
account is omitted from its outer arguments; the existing typed handle supplies
both readonly inner snapshot slots. An explicit typed executable mining-program
account supports self-CPI even when both optional epochs are distinct and present.

This standalone result does not qualify automatic advancement on mining actions.
The native composition must enforce the same Clock and one step before the
action; a failed single-item action must undo a start or seed fix atomically.
The planned mandatory transaction prefix remains unaccepted pending actual
implementation, bypass controls and independent Spec review.

| Original entry / native path | Current coverage / required next control |
| --- | --- |
| `advance` / `advance_epoch` | One-step start/seed/no-op/skip/early-void executes in local SVM; affected review required |
| `recordCommitment` / `record_commitment` | Automatic integration missing; start/seed rollback and successful recording must be distinguished |
| `recordRoot`, `recordLeaves` | Native families missing; retain automatic advancement obligation |
| `prove` / `begin_native_proof`, `write_native_proof`, `advance_native_proof`, `admit_native_proof` | Split paths require explicit mapping and bypass/sequence controls; no silent proof-progress exemption |
| `proveMany`, `collectMany`, `mine` | Native batch families missing; advance persists while refused items are isolated |
| `collect` / `collect_native_claim` | Automatic integration missing; old-epoch collection must remain possible during latest-epoch hash unavailability |
| `close_native_proof`, `close_native_claim`, `close_native_commitment`, `close_native_epoch` | Native-only state changes require explicit advancement/closure mapping; rent recovery cannot depend on an already closed account |
| `create_currency` | Deployment initialization corresponds to constructor work; no prior epoch exists |
| `start_epoch`, `fix_seed` | Explicit implementation primitives used by `advance_epoch`; do not recursively advance |
| Retained published-vector diagnostic instructions | Arithmetic-only context has no native currency or claim authority; do not count these as native admission |

All action integration must retain canonical sysvar authentication, exact
currency/epoch/account binding and sequencing. A raw call, a CPI or a prefix for
another currency must not bypass required advancement. Resume checks must bind
the full signed transaction, and costs must include new account/write locks and
all instructions. Local sequential SVM tests cannot qualify network throughput
or the immutable 14-second example proof window.
