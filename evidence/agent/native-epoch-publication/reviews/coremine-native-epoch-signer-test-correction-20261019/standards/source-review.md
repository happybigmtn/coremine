# Standards: refusing signer stub correction

**Affected SOURCE CLEAR; ALL DATA NOT_RUN.** Reviewed `e65b119729ece8edb464fd8a7f13f99684e7e760` → `6d46658f632264ff22289935d3c67457b75d68d3`, evidence-only `acf0710635d348467008eb0bdb9868ccd3b623ce`. Exactly two test lines are replaced.

**STD-COREMINE-EPOCH-002 closed in Source.** Both typed `TransactionModifyingSigner` callbacks retain their invocation counter and then throw, yielding `Promise<never>` rather than returning transactions lacking the required lifetime/size guarantees. An unused parameter may be omitted; the declared SDK callable interface remains intact. No cast or type weakening is introduced.

These are faithful never-called controls: unexpected invocation still increments the existing counter and throws, while every refusal-pattern, zero signer/RPC/save count, absent pending state and absent directory assertion remains byte-identical. No assertion is relaxed, and no runtime RED/GREEN or compile result is claimed.

Manifest/two Git images, six unchanged product/document/Cargo/Rust/lock pins, handoff and both original Standards adverse-report pins were verified. Text replacement independently confirms every other byte in the two test files is unchanged. Reuse the original826 assessment and fcb production001 closure by identity; both original adverse packets remain intact. No additional finding or material heuristic advisory.

Tests, imports, TypeScript checking, signing and SVM remain UNRUN. The separate bank continuation was not inspected and receives no clearance. Actual owned-bank fee/balance/rent support, predeadline expired-hash caller handling, full durable worker/native/shared/live/public qualification remain unfinished. No execution or provider exception follows; all original holds and Root-only Main/remote authority persist.
