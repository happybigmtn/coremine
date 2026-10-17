# Finite native aggregate recovery

`NativeMiningClient.open` accepts `aggregate` alongside the existing native client
configuration. A root plan supplies an ordered position and up to24 siblings.
A leaves plan supplies1–16 commitments with exactly one `null` at the local
commitment position. The worker computes one genuine local C work item, inserts
its commitment, records the root or ordered leaves, verifies the full native
proof, stages membership, admits the recipient and collects through the existing
supply gate. Native independent deployments retain their own emission ceilings.

```ts
const client = await NativeMiningClient.open({
  ...options,
  aggregate: { kind: "root", position: 1n, siblings: [otherCommitmentHash] },
});
await client.tick();
```

For published leaves, use `{ kind: "leaves", position: 1n,
commitments: [firstCommitment, null, thirdCommitment] }`. The caller supplies
other participants' committed hashes or the ordered path. This worker does not
discover an external aggregator, receive its signed delivery or implement an
external delivery fallback. The example assumes the existing configured RPC,
synthetic/local or separately authorized signer, seeded epoch and miner setup.

The separate `aggregate-v1.json` checkpoint binds the exact plan, deployment,
epoch, recipient, payer and authorization. A private byte snapshot drives both
that binding and every operational root/path calculation. Mutating arrays exposed
in `client.options.aggregate` cannot change the active journey. A different plan
on reopening refuses the existing journal rather than relabeling it. The worker
retains finalized read fences and the exact pending signed wire across crashes.
No direct commitment is recorded for an aggregate journey.

Positive key tips still require actual recipient exact-terms consent before work;
PDA recipients require the existing finalized runtime prework receipt and actual
controller root admission. Collection creates the required ATAs atomically and
checks recipient/payee balances against the mined and gate counters. Eligible
closures return rent to the original payer. Aggregate PDA cleanup journals its
one `close-prework` action; the older direct-PDA fixture retires that receipt
outside the worker, so its journal legitimately has one fewer cleanup action.

## Local validation and remaining acceptance

The retained corrected gate passes16 actual local SVM client journeys: the eight
existing direct cases and eight aggregate cases across Classic and Token
Extensions. Aggregate cases cover depth24 zero-tip roots, paid self leaves,
detached-consent roots and controller-PDA leaves. They retain four genuinely
committed submissions whose replies are lost, actual SIGKILL/restart, staged
membership recovery, collection recovery, closed restart and expired new worker.
Public exposed-plan byte mutation is tested against an independent expected root.
All29 TypeScript tests and strict type checking pass. The original missing-option,
6PASS/2FAIL PDA count and public-mutation failures remain in the evidence packet.
These are bounded local outcomes awaiting affected independent review.

The local fixture's immediate finalization and controlled clock do not qualify
the14-second proof window. Shared supply, external aggregator delivery/fallback,
isolated batch failure semantics, multi-epoch automatic work, genuine v1 transport
execution and public deployment remain separate required criteria. See
[native client qualification](native-solana-client.md) and
[the retained packet](../evidence/solana/native-aggregate-client/outcome.md).
