**SOURCE CLEAR for the one-line feature correction; DATA ALL_NOT_RUN.** Reviewed `0ff8147…` → `1220e81d93fe472319c2c7a5171c3e2b559fd114`, evidence `87a2648…`.

**STD-COREMINE-BANK-001 closes in affected Source.** The existing LiteSVM0.18 dev-dependency now enables `persistence-internal` alongside `precompiles`. Cached Cargo declares that feature empty; cached `lib.rs` gates both required bank getters under that exact name. The declared dependency now supplies the intended getter feature without changing versions or adding a dependency through the feature. Actual Cargo resolution and compilation are not established.

The diff is exactly one Cargo literal. The fixture, fee algorithm, assertions, Cargo.lock and clients match the parent. Original11a fee/signature/priority, bank balance/rent, selected snapshot/context and refusal assessment carries unchanged. All manifest members and original adverse-review pins verify; manifest SHA256 `04beafd4873d5ffde8871dbd72af7ec4e8177fd2a745b9c9a94f9b6a3a8d9a09`.

Still required: actual offline resolver updating package dependency metadata, composition of the separately reviewed6d test correction, compilation and the named bank controls, followed by genuine both-token finite start/seed/finality/recovery/conservation validation. The branch does not include6d. Current-hash-only/null behavior, unsupported nonce/history and unexecuted v0/ALT limits remain; bank quotes do not establish transaction admission or public-RPC parity.

No new finding, target execution or Source change. Original11a adverse reports remain intact. Full worker/native/shared/live/public qualification and every specific provider/runtime/public hold remain unchanged; this review grants no runtime authority. Exact images and reused review pins are in JSON.
