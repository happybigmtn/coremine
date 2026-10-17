# Arbitrary recipient correction — SOURCE ONLY

Source `25400f6`, baseline `ae5fb0b`. The ten changed paths author a candidate correction for SPEC-NATIVE-AIRDROP-002; no independent vote or executable acceptance is supplied.

Claims carry recipient as a full32-byte leaf/proof value, without a separate account slot. Gate checks the canonical selected-token ATA address and its actual owner. The finite client bundle contains standard ATA CreateIdempotent then claim in ONE atomic transaction; raw claims require an existing ATA. ATA owner is readonly and need not sign or be on curve. Typed mutable protections remain enabled. Persistent receipts, staged depth32 transport, roots, immutable deployment/mint identity, separate caps, checked counters and original era rules are retained. The valid all-zero32 System program identity is explicitly accepted for airdrop membership; existing mining-recipient policy is unchanged.

Authored handler controls cover both Token programs, both claim paths, state/currency/supply/mint PDAs, invoked Mine/Gate/Token/ATA/System programs, self-paid and sponsored wallets, exact token balances/receipt/counters, permanent duplicates and wrong-destination atomic rollback. Existing cap/depth/closure/conservation assertions remain. Client metadata controls inspect the real cached standard ATA builder. ALL these v3 tests are UNRUN.

Existing generated IDL/ELFs/locks are unchanged; v3 interfaces remain stale. No stored account layout or published v2 entrypoint is reinterpreted; unpublished v3 account schema requires future genuine generation. No migration is supplied.

Performed only local source/API/review inspection, authorship, Git and static whitespace/identity checks. No formatter, build, compilation, IDL/lock generation, tests, SVM, target/miner execution, signing, keys, network/RPC, external systems, funds, deployment, remote writes or new agents. Original refusal and 123/238/SERVER/211, continuous/live/window/external holds remain. No rejection of this specific reduced Source request occurred.

Next acceptance: same-role affected Source reviews; separately eligible real pinned Anchor 2rc2 generation, Rust/strict TS compilation, then owned loader/handler/client execution, both-token arbitrary-recipient/maximum-depth packets, actual compute/rent and all original regressions. No original 95-TX/full-verifier/live-14s/native/shared/public acceptance is promoted.
