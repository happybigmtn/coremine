"""Real independent EVM currencies, exercised through native work and transactions."""
from pathlib import Path
import unittest
from coremine.local_demo import run

ROOT = Path(__file__).resolve().parents[1]


class IndependentNativeJourneys(unittest.TestCase):
    def test_named_prrp_and_copper_currencies_mine_resume_prove_collect_and_continue(self):
        outcomes = []
        for name in ('prrp-local', 'copper-local'):
            with self.subTest(configuration=name):
                outcome = run(ROOT / 'configurations' / f'{name}.json')
                self.assertEqual(outcome['mode'], 'independent-native')
                self.assertEqual(len(outcome['cycles']), 2)
                self.assertTrue(outcome['cycles'][0]['resume']['resumed'])
                self.assertGreater(outcome['cycles'][0]['resume']['squarings_done'], 0)
                for cycle in outcome['cycles']:
                    for stage in ('commit_receipt', 'proof_receipt', 'collect_receipt'):
                        self.assertEqual(cycle[stage]['status'], '0x1')
                self.assertEqual(int(outcome['total_supply']), sum(int(cycle['reward']) for cycle in outcome['cycles']))
                outcomes.append(outcome)
        self.assertEqual([row['chain_id'] for row in outcomes], [31337, 31338])
        self.assertEqual([row['symbol'] for row in outcomes], ['PRRP', 'COPR'])
        self.assertNotEqual(outcomes[0]['total_supply'], outcomes[1]['total_supply'])
