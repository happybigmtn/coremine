# Native claim gas: fewer transactions, a bound helper

Branch `crypto/claim-gas-20261027`. Devnet only. Read-only queries proved the source's current
program IDs executable under the unchanged founder upgrade authority; they did not establish that
this branch's exact binary or account interface is deployed. The deployed binary/version is unverified.

## What changed

- **Verifier.** The proof check evaluates `π^ℓ · g^r mod N` with one shared
  squaring chain (Straus interleaving) instead of two separate powers: 56
  verifier steps instead of 89, so a claim is about 68 transactions instead of
  about 100 (fee 0.00034 SOL instead of 0.0005 SOL at 5,000 lamports per
  signature and no priority fee). The accepted relation is unchanged.
- **Batched step.** `advance_native_proof_batch(expected_sequence, work)` lets the
  client choose the work per transaction; the runtime's compute limit is the real
  bound. `advance_native_proof` keeps the default sizes.
- **Phase numbers.** In-flight state keeps the earlier numbers and the new chain
  uses a fresh one, so an in-place upgrade renumbers nothing that already exists:
  `VERIFIED` stays 6 (a finished proof is still admissible), the combined chain is
  phase 7, and phases 3, 4 and 5 are retired. A proof stopped in a retired phase
  cannot advance; its original payer closes it with `close_native_proof` and takes
  the rent back. `tests/legacy_phases.rs` covers both.
- **Helper records.** `register_helper` (the recipient signs) authorizes a helper
  key for a currency with an expiry (at most 30 days) and `max_claims`;
  `revoke_helper` closes it. `begin_native_proof` and the untipped admissions
  require the record when the payer is not the recipient. Tipped admissions need
  the recipient's own authorization instead. The check lives in `admit` itself
  (`Authority::Gift`), not only in the instruction wrappers.

## What the helper does and does not do

**Recipient hijack is partially mitigated.** A key that is not the recipient can
no longer credit a wallet that did not sign for it. When the payer is the
recipient, nothing needs authorizing, so a compromised page can still mine to the
attacker's own wallet with the attacker's own key, using the victim's CPU. No
on-chain rule can see whose CPU computed a proof. That stays an app-layer control:
origin isolation and a content security policy around the mining page, and a
recipient confirmation in the UI.

A stolen helper key can only mine to the bound recipient, and can burn the
record's `max_claims` (`used` counts begins). Only the recipient can register
again, which replaces the terms and resets the count. `register_helper` is opaque
to a wallet, so the signing UI should show its terms (helper, expiry, quota).

**Program-derived recipients.** A PDA cannot sign a top-level transaction, so no
one can register a helper for it from outside. Its controlling program calls
`register_helper` by CPI with the PDA as the `recipient` signer (`invoke_signed`
with the PDA's seeds). Until it does, a sponsor mining for it is refused with
`HelperNotAuthorized` (6022): the rule fails closed.
`tests/helper.rs::program_derived_recipients_fail_closed_without_a_cpi_registration`
shows the closed boundary. The PDA lifecycle and client scenarios use the advance-proxy controller's
real signed `register_helper` CPI with rent funded by the recipient; an unsigned-controller test
refuses and funding alone does not authorize the sponsor.

## Relayer

A relayer is a payer that is not the recipient, so each recipient registers the
relayer's key first (one recipient signature per `max_claims`). The transaction
count and per-claim fee do not change.

## Building the pinned artifact

`anchor build` in Anchor 2.0.0-rc.2 builds with SBPF v3 and platform tools v1.52
and refuses to take `--arch v2` or `--tools-version`, so it cannot produce the
repository's v2 release artifact. Use `solana/tools/build-sbf.sh`, which runs
`cargo build-sbf --arch v2 --tools-version v1.57` with rustup's `cargo` first on
`PATH`. Use `anchor idl build` only for the IDL.

## Client-side batched advance (claim-gas option (a))

Branch `crypto/claim-batch-advance-20261027`, client only; the program is unchanged.
The worker sends `advance_native_proof_batch` with the largest `work` whose modelled
compute stays within the 1,300,000 CU per-step envelope (`solana/client/advance-planner.ts`):
4 Miller-Rabin rounds per primality step (16 steps instead of 22) and, in the combined
power, as many exponent bits as fit, costed per transaction from the public bits of `ℓ`
and `r` (one Montgomery squaring per bit, plus one multiplication when either bit is set;
at most 16 operations, so 8-16 bits, about 9 on average). A random proof takes about 47
verifier transactions instead of 56. Binding and the residual keep `advance_native_proof`.

`CLAIM_ADVANCE_MODE=legacy` in the worker's environment restores the default steps;
`batched` (or unset) is the default. Any other value is refused. The batched plan is deterministic:
if its 1.3M CU model refuses a step, retries do not automatically fall back to legacy. Recovery
requires explicitly setting `CLAIM_ADVANCE_MODE=legacy`; automatic fallback remains unimplemented.
