# Native reward tips and routing

This additive slice implements the paid-term rules from token-and-mining.md
sections 3.5–3.7 with explicit native32 addresses and u64 minor units. It does not
change the RSA2048 equation,64 Miller–Rabin rounds, work statement or proof windows.
The existing direct zero-tip commitment/admission/collection remain available.

## Commitment and actual recipient consent

Positive `tip <= currency.epoch_budget` uses
`Keccak("Coremine-solana-tip-v1" || workFingerprint32 || tipBE32 || present1 || payee32)`.
`None` means the authenticated admission submitter; `Some(address)` selects that
exact native identity, including the actual all-zero32 System program address.
The presence byte distinguishes these cases. Zero-tip gifts use their original
commitment encoding and require no recipient signature.

`admit_native_tip` authenticates the actual recipient through its transaction
signature (the named payer itself or a distinct optional recipient signer), or
through genuine native Ed25519 verification. A sponsor may pay transaction fees;
Solana's submitter here is the instruction's authenticated `payer` signer, not an
inferred outer fee payer, uploader or later collector. An open payee is resolved
and stored at admission, and never follows the collector.

The Ed25519 message is a32-byte Keccak hash of
`"Coremine-Solana-tip-consent-v1" || genesis32 || Mine32 || currency32 || epochPDA32
|| epochNumberBE32 || recipient32 || tipBE32 || present1 || payee32`.
Currency/epoch bind immutable configured work/mint/Gate state transitively. Native
addresses are not truncated/mapped to EVM addresses. The signature authorizes exact
epoch/terms, not one work value or one named submitter, matching the original
open-relay consent. Commitment membership separately binds the genuine work.

The supported canonical precompile entry is exactly one signature: public key at
16, signature at48,32-byte message at112, all three instruction-index fields65535,
complete data144bytes, with no trailing payload. The actual precompile must execute
immediately before the authenticated Advance/Check prefix and admission follows
that prefix. Onchain checks bind its exact public key/message and canonical
Instructions sysvar. A runtime-valid empty zero-signature instruction, relocated
or cross-instruction offsets, later verification and wrong-domain signatures do
not authorize a paid claim. Local tests enable the real pinned LiteSVM precompile
feature; no trusted verification boolean/offchain signer replaces it.

## Claim compatibility and exact payments

The original `NativeClaim` layout is unchanged. Its admitted marker1 continues to
mean a legacy zero-tip claim; the additive marker2 means a paid claim whose
`NativeTip` PDA is derived from that same claim. Both admissions share one claim
identity and epoch count. Existing legacy collection accepts only marker1, so a
paid sidecar cannot be ignored to bypass its terms. This explicit version marker
adds behavior without reinterpreting an existing marker1 account or migrating
pending zero-tip wires/checkpoints.

After finality, reward remains `floor(epoch.budget / epoch.count)`, paid tip is
`min(offeredTip,reward)`, and the recipient receives the remainder. Both amounts
sum to exactly reward; division dust stays unminted. The original independent
Gate controls both real checked token mint CPIs and cumulative ceilings. Identical
recipient/payee uses one destination wrapper/one mint, with no typed alias bypass.
Distinct routes validate the exact selected-token ATA and actual Token owner.
Zero reward performs no mint. ATA setup, the epoch prefix and collection belong
in one atomic transaction. Any refusal rolls back payments/counters/collection;
real tests exhaust compute during the second Gate mint after the first returned
success, and verify complete rollback under both Token programs.

Sidecar terms are immutable. Closure is allowed only after successful collection
and the original proof expiry; refunds go to the fixed admission rent payer.
Closing/recreating sidecar/claim cannot reopen the expired proof window or reset
the epoch's admission count. Collection itself retains no expiry.

## Finite client and bounded evidence

`solana/client/tip-v1.ts` supplies domain hashes, exact commitment encoding,
canonical consent instructions, optional signer/ATA handling and finite ordered
admission/collection builders. Actual Anchor2rc2 generated interfaces are used;
omitted accounts use its program-address sentinel. Callers preserve the existing
finalized durable journal/read fences and nondisclosure rule; these builders do
not start a worker or weaken release guards.

Local evidence is under `evidence/solana/native-tip-route/`. It retains the original
fully verified positive-tip refusal, compiler/dependency/SDK failures, actual
precompile signature and payload/domain/index controls, both-token payout cases,
zero/clipped/self/open/System routes, closure/duplicate/conservation and original
regressions. Native lifecycle18, loader1, airdrop10, mining Kit2, Gate4, verifier5
(with two original diagnostic ignores), strictTS and all21 Node tests pass. This
is authored local evidence, not an independent review vote or public qualification.

## Collection event

`NativeTipCollected.recipient_paid` is the principal (reward less the paid tip),
not always the recipient's credit. `recipient_paid + tip_paid` is the whole reward.
When `paid_to == recipient` (a self-tip) the recipient is credited the whole
reward in one mint, so an indexer computes the recipient's credit as
`recipient_paid + (paid_to == recipient ? tip_paid : 0)`. The event layout and
discriminator are unchanged; the IDL only gains these docs.
`tests/native_lifecycle.rs::native_pda_tip_handoff_authorizes_exact_recipient_and_preserves_atomic_routes`
asserts it against the token balance for both routes.

## Required residuals

- A PDA recipient cannot sign a top-level transaction. Its controlling program must call
  `register_helper` by CPI with the PDA as recipient signer and real rent funding before a sponsor
  can begin for it; funding alone grants no authorization. The native PDA tip and pre-work scenarios
  exercise this genuine controller path, plus unsigned-controller refusal. Direct recipient consent
  and helper authorization remain separate requirements.
- Durable paid-tip/multi-epoch worker integration is OPEN. The existing mining Kit
  recovery exercises zero-tip mining; finite tip packet tests do not establish a
  durable paid-tip worker or live consent delivery.
- At the tip source seal, durable v3 airdrop recovery was OPEN. Its subsequent
  [finite durable client](native-airdrop-client.md) has a separate source/result
  packet and requires its own affected reviews; mining Kit tests do not qualify it.
- Roots/leaves, batch/combined families, genuine live workload/windows, deployment
  immutability, shared global supply and public acceptance remain required.
- Original provider refusal and123/238/SERVER/211, live/continuous/external worker
  boundaries remain. This phase used only offline cached tools, owned SVM,
  synthetic local signatures and the public fixture modulus. Root owns remotes;
  affected independent Standards/funds Source and DATA review precede publication.
