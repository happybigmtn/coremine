# Security and audit status

Coremine handles coins that people may value, so this page says plainly what has and has not
been checked.

## What has been checked

**Internal reviews and tests.** Changes since the independent review were made test-first and
reviewed by a separate agent before merging; earlier history is recorded in the
[changelog](../CHANGELOG.md). The suites cover:
- the program's whole lifecycle in LiteSVM;
- the verifier's soundness and compute cost;
- the client and worker, including crash and resume;
- the EVM contracts and the native miner.

**One independent review, on 2026-10-21.** It was done by an AI agent that had not written the
code ([report](reviews/2026-10-21-independent-review.md)). It found no critical issue, and all
of these held up:
- the verifier;
- the binding of work to recipient;
- the mint authority;
- the two supply ceilings.

Its medium findings are fixed:
- S-1, G-1 and the worker issues, in v1.0.0-devnet and v1.1.0-devnet;
- S-1 and G-1 are live on devnet once the r3 upgrade runs.

**Reproducible builds.** The release toolchain rebuilds the deployed programs byte for byte:

| Release | `solana.so` | `coremine_token_gate.so` |
| --- | --- | --- |
| r2 | `f869c1dd…` | `474cdff0…` |
| v1.1.0-devnet | `4d52ac1b…` | `a2a1e24a…` |

The details are in
[`solana/deployments/devnet-r3-release.json`](../solana/deployments/devnet-r3-release.json).

## What has not been checked

- **Recipient hijack is partially mitigated** (branch `crypto/claim-gas-20261027`, devnet only). A
  non-recipient payer needs the recipient's signed `register_helper` record. A payer that is the
  recipient needs none, so a compromised page can still mine to the attacker's own wallet; origin
  isolation and a content security policy remain the app-layer control. See
  [native claim gas](native-claim-gas.md).

- **No external audit.** No security firm has reviewed the programs, the verifier or the client.
  An audit is a precondition for mainnet.
- **The modulus.** Mining is sound only if nobody knows the factors of the RSA-2048 challenge
  number. That rests on RSA Security's statement in 2001 that the factors were destroyed, and
  it cannot be audited. A quantum computer large enough to factor it would also break it.
- **Upgradeable programs.** On devnet the upgrade authority can change the programs at any time,
  including how they mint.
- **The team allocation.** The team wallet holds half of the supply. On devnet it is a single key.

## The full list

[Production gaps](solana-production-gaps.md) lists everything that stands between devnet and a
mainnet deployment, with the next action for each item.

## Reporting a problem

For anything exploitable, report it privately through GitHub's private vulnerability reporting:
https://github.com/happybigmtn/coremine/security/advisories/new. For everything else, open an
issue. Do not test against devnet programs with other people's funds.
