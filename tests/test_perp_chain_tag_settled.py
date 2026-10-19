"""The settled height under both settled rules, for the services that compute it from a latest block
(upstreamed from PRRP by Coremine ticket 10).

Under `block_count` the latest block h settles h - blocks + 1. Under `chain_tag` there is no count: the
settled height is the block every endpoint names by the tag, and never above the latest block. PRRP's relayer
and mining client computed `h - blocks + 1` with `blocks` None under `chain_tag` and crashed.
"""
from pathlib import Path
import unittest

from perp_services.chain_settings import CHAINS, load_chain_settings
from perp_services.chain_view import settled_height

ELYSIUM = load_chain_settings(CHAINS / 'elysium-testnet.json')
LOCAL = load_chain_settings(CHAINS / 'local.json')
HYPEREVM = load_chain_settings(CHAINS / 'hyperevm-testnet.json')


def endpoint(latest, tagged):
    """An endpoint whose latest block is `latest` and whose settled tag names `tagged` (None: no such block)."""
    def rpc(method, params):
        assert method == 'eth_getBlockByNumber', method
        tag = params[0]
        if tag == 'latest':
            number = latest
        elif tag in ('safe', 'finalized'):
            number = tagged
        else:
            number = int(tag, 16)
        if number is None:
            return None
        return dict(number=hex(number), timestamp=hex(1_000 + number), hash='0x' + f'{number:064x}',
                    parentHash='0x' + f'{max(number - 1, 0):064x}')
    return rpc


class SettledHeightTests(unittest.TestCase):
    def test_a_block_count_rule_settles_the_count_below_the_latest(self):
        self.assertEqual(settled_height([endpoint(100, None)], HYPEREVM, 100), 100 - HYPEREVM.settled.blocks + 1)
        self.assertEqual(settled_height([endpoint(100, None)], LOCAL, 100), 100 - LOCAL.settled.blocks + 1)

    def test_a_chain_tag_rule_settles_the_lowest_block_any_endpoint_names_by_the_tag(self):
        self.assertEqual(settled_height([endpoint(1_000, 400), endpoint(1_001, 380)], ELYSIUM, 1_000), 380)

    def test_a_chain_tag_never_settles_above_the_latest_block_read(self):
        self.assertEqual(settled_height([endpoint(1_000, 1_200)], ELYSIUM, 1_000), 1_000)

    def test_an_endpoint_that_names_no_block_by_the_tag_settles_nothing(self):
        self.assertEqual(settled_height([endpoint(1_000, 400), endpoint(1_000, None)], ELYSIUM, 1_000), -1)


if __name__ == '__main__':
    unittest.main()
