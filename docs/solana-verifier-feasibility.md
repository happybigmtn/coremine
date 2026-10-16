# Solana verifier feasibility gate

The existing mining proof predicate is feasible in bounded software stages under
real SBF execution with the ModExp feature disabled. Its present cost is high:
95 transactions,85,672,690 compute units and89 ordered verifier advances per
proof. This is a feasibility harness, not a native currency or a deployable
mining worker. The next implementation must bind the predicate to configured
native deployment/epoch state before it can authorize rewards.

## Measured result

The sealed gate runs the published `sequential-direct` test vector with its real
2048-bit modulus, computed base, computed candidate/hint, all 64 derived
Miller–Rabin rounds and RSA quotient equation. The public-factor test modulus
qualifies arithmetic, not a production setup assumption. The program stages
immutable authenticated bytes in a PDA and advances only its own persisted
cursor; it accepts no client-computed arithmetic result or trusted signature
as a proof substitute. Its input hash includes the verifier program ID.

| Whole successful path | Actual measurement |
| --- | ---: |
| Initialize/upload/verify transactions | 1/5/89 =95 |
| Execution compute units, including setup | 85,672,690 |
| Verification compute units alone | 85,665,550 |
| Peak transaction compute units | 1,235,139 |
| Largest serialized legacy transaction | 512 bytes |
| Largest loaded-account data | 181,271 bytes, including program |
| Verifier state account data | 2,088 bytes |
| State rent balance actually charged | 11,257,280 lamports |
| Base transaction fees actually charged | 475,000 lamports |

Every transaction requests1.4mCU. Peak measured work leaves more than10% of
measured work as headroom below1.4m. Rent is measured from real initialized
account lamports and payer debit, separately from fees. The harness has no
close instruction yet, so it does not promise rent recovery. Actual fees,
priority pricing, rent rules and resource limits must be requalified for the
selected deployment runtime. Extra signatures and retrying failed transactions
add cost. The measured base fees plus retained rent total11,732,280 lamports;
these lamports are not a token reward valuation.

The runtime test suite reports 5 PASS/0 FAIL/2 explicitly ignored diagnostics.
The ignored cases are the conditional SDK4 syscall probe and the known
single-transaction64-round software diagnostic that exceeds the CU cap. The
full predicate still executes every one of64 rounds in the passing bounded
path. Original failures, earlier probes and successful reduced diagnostic slices
are retained; their resource figures describe their earlier source/predicate,
not this final full path.

## Actual acceptance/refusal controls

The default-feature SVM gate checks a valid complete proof, reconstructing the
original EVM 20-byte deployment/recipient transcript. Freshly authenticated
uploads that mutate chain, deployment, epoch, seed, recipient or hint fail the
recomputed predicate. Base1, result1 and proof0 fail operand boundaries. A
computed candidate divisible by3 passes input/domain binding but is refused by
program primality. A mutated quotient proof retains its true prime/candidate,
passes all 64 primality rounds, and is refused by the actual final RSA equation
with custom error6004; acceptance remains zero.

Appending after verification starts and advancing under another authority both
fail without changing verifier state bytes. A client resumes from the persisted
phase/round/exponent-bit cursor. Completing the same verification PDA a second
time fails with6001 and leaves state unchanged. The conditional arithmetic-only
ModExp diagnostic writes a separate measurement result and cannot set the
full-predicate acceptance flag.

The staged modulus/context are supplied inputs. Reconstructing a proof relative
to them is not admission to a configured live mine. A malicious party can choose
another modulus or domain and compute a proof for it; this harness creates no
token or reward. Its PDA includes the uploading payer, so another payer can
create another verification state for the same proof. That is verifier reuse,
not duplicate currency-claim protection. Native implementation still requires
immutable configured modulus/chain/deployment/work, a genuine epoch seed and
window source, native 32-byte recipient encoding, an epoch/recipient claim
registry, supply-safe units and atomic reward accounting.

## Runtime and feature matrix

[Anchor's officialrc2 release](https://www.anchor-lang.com/docs/updates/release-notes/2-0-0-rc-2)
and [v2 documentation](https://v2.anchor-lang.com/docs) define the selected
Anchor version. Exact installed tool observations and lockfiles are retained:

- Anchor CLI and `anchor-lang`2.0.0-rc.2; `anchor-v2-testing` exact git tag and
  resolved revision in Cargo.lock, reexporting LiteSVM 0.18.0/Agave 4.3.2.
- Host Rust/Cargo1.97.1 explicitly selected by `cargo +1.97.1` for sealed tests.
  Earlier probes invoked from the parent directory used host1.99; their logs
  remain historical. SBF compiler separately uses platform-tools1.57/Rust1.95.0,
  cargo-build-sbf4.4.0 and explicit architecturev2.
- Installed CLI/local validator4.3.0, source96abb0cc. No local validator/network
  scheduler result is claimed by the LiteSVM test.
- npm lockfile pins `@anchor-lang/core`2.0.0-rc.2 and Solana Kit8.3.0.
  No TypeScript currency client is claimed by this Rust feasibility gate.

| Source/SDK | Feature ID and interface | Evidence implication |
| --- | --- | --- |
| Agave3.1.8, SDK 3.0.0 | `EBq48m8irRKuE7ZnMTLvLg2UuGSqhe8s8oMqnmja1fJw`; big-endian Vec interface; old quadratic cost | Different feature/ABI from SDK4 |
| Agave 4.3.0/4.3.2, SDK 4.0.0 | `expH2ppKPW2ANEdEmAjfhSEcnBQJfmoX4FjuNpe9ttg`; little-endian Option interface; different metering | Conditional diagnostic only; feature not activated in passing software gate |
| Observed mainnet4.3.0/devnet4.4-beta | Both exact feature account reads returnedNULL at finalized slots457815169/511872283 | Activation not established at those observations; no universal/future unavailability claim |

The [official syscall reference](https://solana.com/docs/core/programs/syscall-reference)
links the [actual3.1.8 implementation](https://github.com/anza-xyz/agave/blob/v3.1.8/syscalls/src/lib.rs).
The checked SIMD0529 document is explicitly an Idea. A proposed interface or its
metering must not be treated as a deployed old syscall. The conditional newer
feature probe demonstrates what that explicitly activated local feature can do,
not live cluster support. This gate takes the software path instead.

## Concurrency, cost bounds and practicality

Real sequential SVM interleaving demonstrates independent verifier states with
distinct fee payers, independent states sharing a writable fee payer, and the
same verifier state progressed by different fee payers. Persisted cursors advance
without lost updates and another state's cursor is unchanged. Writable account
sets are captured. Different verification PDAs avoid that state conflict, but a
shared fee payer still serializes their transactions. This is not a simultaneous
validator scheduler benchmark, a native currency claim throughput result, or a
proof that unlimited independent mining scales linearly.

The actual 4.3.0/4.3.2 cost-model sources cap a writable account at24mCU; the
observed100m block feature is active on the two observed clusters. Based only
on85,672,690 measured execution CU, the common verification PDA/fee-payer path
needs at least four24m-account block budgets before additional cost. This is
an inference and not achievable four-block latency. The global execution-only
100m bound is weaker. Requested95 × 1.4mCU does not imply a stronger block bound:
Agave reconciles committed execution/load costs and refunds unused reservations.
Primary source and independent runtime review are retained with the evidence.

The [official CU documentation](https://solana.com/docs/core/fees/compute-budget)
distinguishes legacy/v0 limits from v1 message transaction configuration. This
harness actually uses legacy messages with ComputeBudget instructions and a
1.4m limit. Documentation from another runtime's60m/12m limits cannot override
the checked4.3.x source/activation observations.

95 submissions and89 ordered state advances impose substantial confirmation,
retry and client bookkeeping overhead. They are not necessarily95 sequential
network round trips: safe pipelining may be possible but has not been measured.
Identical signed messages under the same blockhash are duplicates; the local
harness expires its blockhash between steps. A real worker needs distinct
transaction identities and retry-safe progress handling. No wall-clock estimate
is inferred from the approximately2-second local SVM suite.

Native epoch registration, finalized claim counters, token mint and balances
introduce shared writes absent here. An explicit next hypothesis is read-only
epoch data during progress, with recipient-claim registration/global counts only
at final admission, then atomic duplicate protection and token conservation.
That design and its contention/cost are unqualified. Windows/expiry must account
for actual observed completion latency, not this arithmetic lower bound.

The bounded decision is **go for correctness feasibility, high cost/UX risk for
the current software path**. Native Solana implementation remains required, but
must carry this cost and bind real configured state. Investigating optimization
or another verified implementation must preserve all 64 rounds, RSA2048 and the
mining proof/security rules. A trusted signer, reduced workload or token facade
would not resolve the requirement. Shared EVM/Solana currency interoperability
remains a later real implementation and must not prevent independent native use.

## Reproduce locally

```
cargo build-sbf --arch v2 --manifest-path solana/programs/solana/Cargo.toml --sbf-out-dir solana/target/deploy
cargo +1.97.1 test --manifest-path solana/Cargo.toml --test verifier_cost -- --nocapture
```

Use the repository's allocated heavy-test slot wrapper when running in this
shared workspace. No public endpoint, private wallet file, signing key or funds
are needed. Test signers are synthetic in-memory keys and local SVM airdrops.
Anchor provider points to an ignored local generated key path, not a production
wallet. No `anchor deploy` is part of the gate.

Exact source/binary/lock hashes, transaction records, features and source-version
observations are in `evidence/solana/feasibility-summary.json`, `toolchain.json`,
`pinned-runtime-packages.json`, `default-deployable-verifier-tests.*` and `primary/`.
No independent source clearance is claimed by this implementation report.

A formatting-only descendant of the original e7e8bb2 seal rebuilt a different
SBF hash because source-span metadata changed. The bounded suite was rerun on
that exact formatted binary; its final transaction measurements and source
hashes supersede the earlier seal in the summary. The earlier raw record remains.

The affected diagnostic modulus guard returns InvalidOperand/custom6002 for
even/zero moduli before constructing Montgomery parameters. A real handler test
retains the original panic as RED and verifies both refusals leave state intact.
The rebuilt5-test gate supplies the final measurements and hashes; earlier
seals and their actual binary hashes remain recorded separately.


## Actual ELF admission and conditional syscall isolation

The original93688dd binary passed execution through `LiteSVM.add_program`, but
failed the real upgradeable loader with an unresolved `sol_big_mod_exp` symbol.
A never-invoked conditional measurement instruction still introduced that ELF
reference. The original failure is retained in `loader-admission-green.*` despite
that provisional filename; it is failed evidence.

The default software build excludes the optional `modexp-probe` Cargo feature and
its optional SDK dependency. Its conditional measurement handler returns the
named `ModexpProbeDisabled` error instead of referencing an unavailable syscall.
The independent software predicate and all 64 primality rounds remain unchanged.
The earlier syscall diagnostic remains explicit source under that feature; its
feature-enabled ELF is not an artifact qualified for the observed target banks.
No feature-enabled diagnostic replay was needed to close the default loader bug.

The actual pinned upgradeable loader now accepts the default 178,760-byte archv2
ELF via genuine create-program and DeployWithMaxDataLen instructions:2,820CU,
543-byte packet,10,000 lamport fee. A valid loader-owned buffer is preloaded as a
local test fixture, so this measures final ELF admission rather than buffer
upload networking. Synthetic in-memory program/payer keys are used; admission
at a random program address does not qualify the declared-ID currency deployment
or its application instructions. Execution of the declared-ID predicate is
qualified separately by the five SBF tests. No public deployment occurred.

Pinned 4.3.x source has separate deployment policy. Feature
`F6UVKh1ujTEFK3en2SyAL3cdVnqko1FVEXWhmdLRu6WP` enables v2,
`5cC3foj77CWun58pC51ebHFUWavHWKarWyR5UUik7dnC` enables v3, and
`B8JJXCy5amZyWG9r7EnUYLwzXSXTxG7GZ1qZ1qggo83g` would restrict new
old-version deployments. Finalized observations at mainnet slot 457821419 and
devnet slot 511877963 show v2/v3 active and the restriction feature absent. An
initial multi-method read returned 429 and is retained; the corrected single
account batch succeeded. This is a dated observation, not a future guarantee.

The loader test also explicitly activates the presently unobserved restriction
in its separate negative local case. The same v2 ELF is refused for an unsupported
SBPF version, proving that the real loader policy is exercised. This is distinct
from merely injecting an executable program account. No archv3 workaround was
introduced for a feature not observed active. Future activation requires a new
compatible artifact and qualification. `default-loader-admission.*` retains both
cases; exact primary responses are in `primary/cluster-sbpf-single-read.json`.
