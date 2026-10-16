**Runtime/Spec audit: matrix supported; resource-bound wording requires correction (P2). Prototype source clearance remains pending its immutable seal.** Nine supplied primary-file hashes match; seven supplementary runtime sources are pinned in the adjacent manifest. No Coremine source or public transaction was changed.

**CRYPTO-SOLANA-RUNTIME-001/P2:** The provisional “six blocks from 88×1.4m requested CUs,” and corresponding five-block PDA bound, are unsupported. Agave 4.3.0/4.3.2 replaces reserved execution/loading costs after commitment and subtracts unused units from both writable-account and block totals. Therefore 123.2m is an aggregate request, not permanently charged block capacity. [QoS reconciliation](https://raw.githubusercontent.com/anza-xyz/agave/v4.3.2/core/src/banking_stage/qos_service.rs), [cost tracker](https://raw.githubusercontent.com/anza-xyz/agave/v4.3.2/cost-model/src/cost_tracker.rs). Replace those bounds before publication. Historical measured 85,214,708 execution CUs imply **at least four** 24m-account blocks if one payer is writable throughout; admission headroom, loading/signature overhead, retries and scheduling remain additional constraints. This establishes no achievable latency or throughput.

The identically named syscall differs materially:

| Runtime | Feature ID | SDK semantics | Default execution charge |
|---|---|---|---|
|3.1.8|`EBq48m8irRKuE7ZnMTLvLg2UuGSqhe8s8oMqnmja1fJw`|SDK3.0, big-endian, Vec|`290+floor(max(all lengths)^2/2)`|
|4.3.2|`expH2ppKPW2ANEdEmAjfhSEcnBQJfmoX4FjuNpe9ttg`|SDK4.0, little-endian, Option; odd modulus>1|`422+ceil(M(max(base,modulus))*exponent_factor/189)`|

Both cap each operand at 512 bytes. New exponent factor is at least 75, except exponent 1 uses 15. [Legacy implementation](https://raw.githubusercontent.com/anza-xyz/agave/v3.1.8/syscalls/src/lib.rs), [new implementation](https://raw.githubusercontent.com/anza-xyz/agave/v4.3.2/syscalls/src/lib.rs). SIMD0529's pinned status is Idea; a conditional local probe does not establish cluster activation.

Root's retained finalized observations show both modexp accounts absent on the sampled mainnet4.3.0/devnet4.4.0-beta.0 endpoints and the 100m feature activated. These are endpoint/time observations. Pinned 3.1.8 permits 12m per writable account; 4.3.0/4.3.2 permit 24m, with 60m/100m block limits feature-dependent. The [generic documentation](https://solana.com/docs/core/fees/compute-budget) still lists 12m/60m and cannot override those versioned sources.

Historical software measurements total 88 transactions, 85,214,708 CUs; the worst 1,299,476 CU chunk leaves 100,524 CU below 1.4m. Reported 512-byte packets fit the [legacy/v0 packet bound](https://solana.com/docs/core/transactions); 188,991 loaded bytes fit 64MiB. These retained figures are unsealed inputs here, not independent execution. Separate claim PDAs sharing a payer still contend. Distinct payer/state tests cannot establish completed-currency throughput. Secure predicates, invalid/resume/replay controls, native 32-byte domains, issuance, windows and authenticated shared supply remain outside this runtime-only clearance.
