# Independent native token supply gate

This slice restores the token-side issuance boundary separately from
the mining program. Local programs use pinned Anchor `2.0.0-rc.2`; no public
deployment, upgrade admission or live timing qualification is established.

The mine initializes a currency and invokes the gate to create its mint. The gate
owns a per-currency supply PDA (`native-supply`, currency) and makes that PDA the
actual mint authority. Its immutable snapshot holds B, W, H, t0, decimals, reserved
airdrop ceiling and the exact 76-era mining lifetime. The gate requires the canonical `native-currency` PDA derived from founder and
identity under the fixed mining program, as well as ownership and its signature.
A System-created Mine-owned external keypair is refused: ownership alone does not
prove Mine execution. Minting remains pinned to that immutable canonical currency.
A caller name or supplied total is never enough. New local currency accounts additionally pin this supply PDA.
Existing local account images have no automatic migration.

Every positive mining collection calls the gate. Its independent cumulative
`mined_total` must remain below both the elapsed-work-window ceiling and lifetime.
Real token burns reduce outstanding supply without lowering this counter. The
mint and destination are revalidated after the checked CPI; exact deltas and the
mine/gate counters must agree atomically. Zero-reward division dust remains
unminted. Neither program exposes a schedule setter or supply reset/close path.
The reserved airdrop remains unimplemented, rather than being silently folded into
mining issuance.

The gate accepts explicit u64 minor units, checked combined lifetime/airdrop sums,
and decimals whose power of ten fits u64. It snapshots its own Clock-based ceiling
rather than trusting the mine's reported epoch count or an offchain signer.
Its address and executable identity are fixed in this local build. Public release
still requires independently admitted program identities, actual loader policy,
and an explicit upgrade/immutability decision; arbitrary test installation is not
that admission. A malicious upgrade of the gate could defeat its own limits.

The separate faulty-mine fixture deliberately uses the mining program ID in a
separate SVM bank. It has no verifier and is not a release artifact. It demonstrates
that even an owning program signing for its currency cannot mint above the gate's
clock/lifetime limits, replace its snapshot, reclaim allowance by burning tokens,
or bypass the gate's actual mint authority. These controls do not establish proof
admission. Genuine production-mine lifecycle and durable Kit client controls also pass
locally with the gate; independent affected review remains pending.

Build each production leaf separately; workspace feature unification must not
remove a sibling program's entrypoint:

```
cargo build-sbf --arch v2 --manifest-path solana/programs/token-gate/Cargo.toml --sbf-out-dir solana/target/deploy
cargo build-sbf --arch v2 --manifest-path solana/programs/solana/Cargo.toml --sbf-out-dir solana/target/deploy
cargo build-sbf --arch v2 --manifest-path solana/test-programs/faulty-mine/Cargo.toml --sbf-out-dir solana/target/deploy
cargo +1.97.1 test --manifest-path solana/Cargo.toml -p solana --test token_gate -- --nocapture
```

Full native families, genuine shared-currency interoperability and live/public
qualification remain open. The current client still requires 96 proof inclusions
with 95 intervening finalized dependencies. Independent supply enforcement does
not qualify the synthetic 10-second work or 14-second proof windows. See the
[client window requirements](native-solana-client.md).

## Affected local result

The real Mine/gate path passes the original 15 native controls, both 104-transaction
Kit recovery journeys, 5 verifier regressions and strict loader admission for both
production ELFs. The two original optional diagnostics remain ignored. Node14 and
strict TypeScript checks pass. This is a bounded local result, not live readiness.

The original a588 source initialization measures 898 serialized bytes, 18,553 CU, and a
136-byte supply state funded with 1,341,120 lamports. The actual full Kit journeys
measure 88,045,147 and 86,208,696 total CU, with peaks 1,242,638 and 1,242,184,
900-byte maximum packets and 525,000 base-fee lamports each. Collection measures
62,980/69,938 CU and 711 bytes; it now adds the gate supply state to the existing
currency/epoch/mint write set. Proof progress does not write that supply account.
These transcript-specific a588 samples are not upper bounds or achieved chain latency.
The canonical-PDA caller repair has separate affected initialization/loader results.
The 104 submissions and 95 finalized proof dependencies remain unchanged.

Source/evidence pins will be sealed in `evidence/solana/token-gate/manifest.json`.
The original earlier results and failed development controls remain distinct.


## Caller-binding correction

The original Gate admission checked ownership and signature but did not derive the
currency PDA. A genuine System-created on-curve account with Mine ownership could
therefore initialize a look-alike mint/gate without executing Mine. This does not
impersonate an existing canonical currency or inflate its fixed mint. The retained
RED shows the original Gate actually created both accounts from external signatures.

Initialization now receives founder/identity and validates the exact canonical
`native-currency` derivation under the fixed Mine program. Later minting accepts
only the initialized supply state's immutable currency. The corresponding GREEN
refuses the same external-signature attempt with runtime `InvalidSeeds` and rolls
back all mint/gate initialization. The intentionally faulty Mine fixture now uses
the same canonical seeds in its own separate bank; it still cannot bypass clock,
lifetime, burn-resistant counters or mint authority. No existing local image
migration or public upgrade is claimed.

Affected real Mine creation passes for both token programs with unchanged 898-byte
outer packets; observed initialization costs are 19,005/21,442 CU. Gate state/rent
remain 136 bytes/1,341,120 lamports. The original a588 proof/client controls remain
bound to their earlier source; the correction changes only gate initialization
arguments/admission and the adversarial currency seed, not proof inputs, reward
collection, recovery or existing account layouts. A separate affected evidence
packet retains the original RED, mistaken error-code expectation and exact GREEN.
