"""PRRP's named reference configuration; amounts are EVM minor units (one PRRP is 10^18).

The package also holds PRRP's published vector files' builders (`tip_vectors`, `emission_vectors`,
`tip_consent_vectors`, `chain_vectors`), run by `python -B -m coremine.configurations.prrp`.
"""
from perp_reference.schedule import lifetime_mined

BASE_UNITS = 10 ** 18
FIRST_BUDGET = 1_000_000 * BASE_UNITS // 24
WINDOW = 3600
ERA_LENGTH = 3500
REHEARSAL_ERA_LENGTH = 72
AIRDROP_CEILING = 15_350_877_192982456140344000

MINED_CEILING = lifetime_mined(FIRST_BUDGET, ERA_LENGTH)
LARGEST_SUPPLY = MINED_CEILING + AIRDROP_CEILING
