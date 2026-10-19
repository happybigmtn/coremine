"""PRRP's published vector files: the kit's mining constructions and PRRP's own. One JSON object per run.

    python -B -m coremine.configurations.prrp check --vectors all     compare every published file with a fresh build
    python -B -m coremine.configurations.prrp write --vectors tip     rebuild one published file

`tip` is the commitment with tip terms, the padded tree, the reward split, the default tip and the break-even
count (format prrp-tip-vectors-v1); `emission` the eras, budgets, the mined ceiling, rewards and the airdrop tree
(format prrp-emission-vectors-v1). `mining-99801` and `tip-99801` are the first two built for a mine on chain
number 99801, the Elysium test network, and published under `docs/specs/perp-mining-vectors/chain-99801/`
(`chain_vectors.py`). The options are those of `python -B -m perp_reference`.
"""
import sys

from perp_reference import vectors
from perp_reference.__main__ import main

from . import chain_vectors, emission_vectors, tip_vectors

FILES = {'mining': vectors, 'tip': tip_vectors, 'emission': emission_vectors,
         'mining-99801': chain_vectors.MINING, 'tip-99801': chain_vectors.TIP}

if __name__ == '__main__':
    sys.exit(main(files=FILES, prog='python -m coremine.configurations.prrp', description=__doc__))
