# Coremine Solana r2 worker source

This is a separately versioned source package for the pinned `solana-devnet-r2`
Coremine revision `637394830ae17973780ff1adb0c8cf91fd06e717`. It does **not**
replace `../solana`, its worker, EDGE's pin or ELF, or select an executable for
EDGE's Mine view. In particular, a compatible IDL is not an attestation of the
program on chain or the executable used to mine. No automatic launch is wired.

`UPSTREAM-MANIFEST.json` records the original paths, Git blob IDs, Git modes,
and SHA-256s of the unchanged r2 worker's static local import closure and
`tsconfig.json`. The mining IDL is byte-identical to
`../../../onchain/coremine/idl/coremine.json` (SHA-256
`1028e7b3782c0f2d2b2e0dc76733179d4026a6395dd13915a3378dbd41ed1406`).
The snapshot is selective: it is not the original repository, its history,
complete test suite, deployment manifest, miner executable, or ELF. Original
ownership and rights remain with their holders; this import grants no new rights.

The original generated `idl/coremine.ts`, `package-lock.json` and
`tests/worker.test.ts` blobs were not present in the recovered partial Git object
store; their exact original object IDs are recorded in the manifest. The type
helper here was regenerated from the pinned JSON using
`@anchor-lang/core` 2.0.0-rc.2 `convertIdlToCamelCase` and is not the missing
upstream blob. `package.json` preserves the r2 dependency versions but has a
version-specific name and only scripts supported by this selective package.
The new lock was derived from the existing current-worker lock with the root
package metadata changed to match this package; it is **not** the missing r2
lock. A clean offline `npm ci --ignore-scripts` succeeded from that lock in the
qualification environment. Verify dependencies independently before deployment.

## Cross-version integration harness

The five comparison tests live at `../solana/integration/r2-convergence.test.ts`,
outside the current worker's default test and typecheck globs. They exercise both
workers' real Anchor instruction builders and a synthetic proof tick without
submitting transactions. Each worker resolves its own dependencies, so install
both packages before running or typechecking this harness. From the repository root:

```sh
(cd components/coremine/solana && npm ci)
(cd components/coremine/solana-r2 && npm ci)
(cd components/coremine/solana && node --import tsx --test integration/r2-convergence.test.ts)
(cd components/coremine/solana && ./node_modules/.bin/tsc --noEmit -p integration/tsconfig.json)
(cd components/coremine/solana && npm run check)
(cd components/coremine/solana-r2 && npm run check)
```

`npm ci --offline` can be used instead when the npm cache contains every locked
package. Setting `COREMINE_TEST_CURRENT=1` on the harness command intentionally
runs the same assertions against the incompatible current worker as a red control.
The current worker's own `npm test` and `npm run check` do not require the r2
install; the cross-version harness does. The external native miner, `flock`,
runtime configuration, deployment identity, and any end-to-end proof or signing
path require separate qualification. Do not infer safe launch from these tests.
