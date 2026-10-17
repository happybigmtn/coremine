# Native airdrop v3 source-only handoff

Source da002932aade60cce6950d3081cdfaf171819cde, from5dcc806;13 changed paths.
Explicit new-currency v3 initialization composes unchanged v2 creation with new
immutable Gate root/configuration. V2 layouts/entrypoints, mining semantics, existing
mint derivation, checkpoint/journal/miner code and generated artifacts are retained.
No attach-root, migration, root setter, supply reset or receipt close is provided.

Native ordered Merkle leaves bind full32-byte genesis/program/currency/mint/recipient
identities, u64 minor amount and decimals. Claims are permissionless to relay, pay
only the bound recipient, use both Token interfaces and maintain a separate monotonic
airdrop counter under the reserve/combined ceiling. The readonly Mine-era forwarder
checks earliest start and the actual seeded era; it does not advance Mine epochs.
This mapping remains subject to independent Spec review.

Permanent recipient receipts retain rent; a zero-claim replay after ATA closure is a
distinguishing test-source control, independent of cap exhaustion. Handler-based
both-token valid/invalid/domain/root/duplicate/time/overflow/burn/conservation cases
and genuine full-mining-plus-airdrop source assertions are authored, NOT executed.

No formatter/compiler/IDL generation/tests/SVM/target execution/network/signing/real
keys/funds/deployment occurred. Cargo.lock/IDL/ELFs remain stale for new v3 APIs.
CPI code generation, alignment/borrow/depth and actual runtime acceptance require
future eligible validation. Logical32-sibling proofs may exceed1232-byte packets;
full-depth transport and any preserving staged-proof design remain explicit open
acceptance, not a smaller tree policy or fake completion. Original refusal/holds
and full native/shared/live/public requirements remain unchanged. Root alone owns
Main/remotes. No independent clearance is claimed by this source author.
