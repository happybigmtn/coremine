# Affected airdrop source correction

Source4fad1fa5add91c26c5f6bc8082dd40dc32188521 from638c540,12 paths.
STD-AIRDROP-001 candidate repair: all legitimate payer/recipient alias slots opt
in with unsafe(dup) in both Mine and Gate one-shot/staged contexts; wallet views
hold no aliased account-data borrows. STD-AIRDROP-002 candidate repair: recipient
uses the actual mutable typed CPI handle. Tests author valid self-paid claims for
both Token programs and require AboveCeiling6003 for over-cap/overflow refusals.
STD-AIRDROP-003: existing airdrop layouts move intact to Gate state.rs; original
NativeSupply declaration is an unchanged prefix. No v2 record reinterpretation.

SPEC-NATIVE-AIRDROP-001 candidate repair: rolling proof account with immutable full
context, authority-bound PDA, idempotent begin,1..8 sibling checked-offset append,
full32-sibling domain and constant-size finalization. Root/recipient/amount/position/
depth binding, time/seeded-era, permanent receipt, caps and exact token deltas are
rechecked at issuance. Original small-path entry remains. No trusted offchain signer
or reduced-depth policy. Partial/invalid/completed proof buffers can close only to
their authority; the separate permanent receipt cannot close or reopen.

Client finite builders and strict observed-prefix cursor validation are authored.
Handler test SOURCE covers both tokens, full-depth packet assertions, interruption,
reordered/missing/altered chunks, binding/authority refusals, closed buffer recreation,
duplicate mint prevention and final time/era. These are UNRUN, not performance,
packet-admission or runtime results. Independent same-role affected reviews must
assess source closure; no author self-clearance or execution acceptance is claimed.

No formatter/build/IDL/lock generation/compilation/tests/SVM/signing/network/RPC/
external keys/funds/deployment/remotes/new agents ran. Generated artifacts remain
stale for new APIs. Original refusal/holds and full native/shared/live/public gates
remain open. Original reviewed token-issuance era mapping is reused; no epoch
progression change or waiver is introduced. Root alone owns Main/remotes.
