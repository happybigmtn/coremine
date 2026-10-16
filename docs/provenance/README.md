# Mining source extraction

The source baseline is PRRP commit `da870b9b952f7573600166716874001759243d0c`.
`extracted-paths.txt` is the path allowlist passed to git-filter-repo 2.47.0.
`commit-map.txt` records original commit identities and their filtered descendants;
zero descendants identify commits without retained mining paths. The filtered
baseline is recorded in `extracted-baseline.txt`. This repository has its own
objects: it does not depend on a git alternate or the exchange checkout.

The extraction retains the native C miner, independent Python mining model,
mining/token contracts, imported OpenZeppelin files, mining vectors and fixtures,
selected mining tests, and their chain/RPC dependencies. The shared chain-layer
abstraction retains historical unused exchange constants. Exchange contracts,
venue, clans, fleet tools, trading services, wallet files and strategy research
are outside the path allowlist. Mixed exchange/deployment annexes were excluded;
mining-specific documentation is developed here with references to its source.

`evidence/extraction/original-*` retains the initial incomplete extraction's
build and reference-test failures. These failures identified import-closure and
old prototype-test coupling. They do not indicate accepted standalone behavior.

The owner requires independent native currencies and a conserved shared currency
across chains, with native deployments first. Per-deployment supplies are
independent. Shared-currency interoperability remains a separate required stage.
Public deployment, production keys and capital are outside this build authority.
