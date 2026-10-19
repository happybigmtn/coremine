"""The mining vectors for a mine on another chain number than the first files': the Elysium test network, 99801.

The chain number is hashed into every seed, digest, base, work fingerprint and candidate prime
(docs/specs/prrp/token-and-mining.md, section 2), so a miner or a contract for chain 99801 cannot be checked
against the first files, which are for chain number 31337. These are the same two files built for 99801: the
mining constructions (`vectors.py`, format perp-mining-vectors-v1) and the commitment with tip terms, the padded
tree and the reward split (`tip_vectors.py`, format prrp-tip-vectors-v1). The inputs are the first files': the
artificial contract address, the test modulus, the starting-block hashes, the tips and the rule that chooses the
recipients. That rule looks at the proof values, which follow the chain number, so it may settle on other
recipients than it does for chain number 31337. The formats are unchanged, and
`docs/specs/perp-mining-vectors/README.md` describes them.

Nothing here was read from Elysium or sent to it: 99801 is a number put into a hash. The modulus is the research
prototype's throwaway test modulus, whose factors are public; a vector made on it says nothing about the real
modulus or the setup assumption.
"""
from perp_reference import vectors

from . import tip_vectors

ELYSIUM_TESTNET = 99801
DIRECTORY = vectors.DIRECTORY / f'chain-{ELYSIUM_TESTNET}'


class _File:
    """One published file, as the command line takes it: its format, its place and how it is built."""

    def __init__(self, builder, name):
        self.FORMAT = builder.FORMAT
        self.VECTOR_FILE = DIRECTORY / name
        self._builder = builder

    def render(self) -> bytes:
        return self._builder.render(chain_id=ELYSIUM_TESTNET)


MINING = _File(vectors, 'vectors.json')
TIP = _File(tip_vectors, 'tip-vectors.json')
