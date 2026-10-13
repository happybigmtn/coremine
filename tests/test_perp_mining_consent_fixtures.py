"""Version 2 fixtures exercise the same mining rules with actual recipient consent."""
import hashlib
import json
from pathlib import Path
import subprocess
import sys
import unittest

from eth_account import Account
from perp_reference import mining, mining_tip, vectors

ROOT = Path(__file__).resolve().parents[1]
FIXTURES = ROOT / 'contracts/perp/test/fixtures'


class ConsentFixtureTest(unittest.TestCase):
    def test_the_previous_inputs_remain_byte_for_byte_intact(self):
        # Recorded on c538765, before version 2 inputs were added.
        recorded = {
            'prrp_collection_test_proofs.json': 'd3b578a185a094e156d2150062b502e86659eb9e4315e6f4599e48880a46bfaa',
            'prrp_many_items_gas_test_proofs.json': '6475dfd20e454acc4de1883ab75f12a9390fcd4629972a5bd696173e8b8d0711',
            'prrp_mine_entry_test_proofs.json': '4b50f4dadb3e725eb6118faba3ba9c43e863061d110f587aa6924b78dda81990',
            'prrp_claims_history_test_proofs.json': '2687cf00411f682d5dd6600dcb9d5ee4560effd84b0512a1a0fca6e120bae1cc',
            'prrp_public_modulus_test_proof.json': '7df19ad85709eb97582576be8f2ec5680ceeb69f13429fa7b313d5504d074e16',
        }
        for name, expected in recorded.items():
            with self.subTest(name=name):
                self.assertEqual(hashlib.sha256((FIXTURES / name).read_bytes()).hexdigest(), expected)

    def test_every_renewed_input_is_reproduced_by_its_builder(self):
        result = subprocess.run([sys.executable, '-B', str(ROOT / 'scripts/perp_consent_test_proofs.py'), 'check'],
                                cwd=ROOT, capture_output=True, text=True)
        self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
        records = [json.loads(line) for line in result.stdout.splitlines()]
        self.assertEqual(len(records), 6)
        self.assertTrue(all(record['reproduced'] for record in records))

    def test_the_tip_vectors_use_real_recipient_signatures_and_keep_their_refusal_reasons(self):
        data = json.loads((FIXTURES / 'prrp_tip_test_proofs_consent_v2.json').read_text())
        self.assertEqual(data['interface_version'], 2)
        raw = lambda value: bytes.fromhex(value[2:])
        accounts = {who: Account.from_key(key.to_bytes(32, 'big'))
                    for who, key in zip(data['test_key_recipients'], data['test_key_numbers'])}
        mine = mining.Mine(data['chain_id'], raw(data['contract']), vectors.load_modulus()[0],
                           int(data['mine']['T']), data['mine']['R'], int(data['mine']['B']))
        for case in data['proofs']:
            with self.subTest(case=case['name']):
                records = mining.Records(mine, data['epoch'])
                for commitment in case['recorded']['direct']:
                    records.record_direct(raw(commitment))
                for root in case['recorded']['roots']:
                    records.record_root(raw(root))
                tip, payee = int(case['tip']), raw(case['payee'])
                signature = b'' if tip == 0 else bytes(accounts[case['recipient']].sign_message(
                    mining_tip.message(mine.chain_id, mine.address, data['epoch'], tip, payee)).signature)
                membership = {}
                if case['membership']['kind'] == 'root':
                    membership = dict(root=raw(case['membership']['root']), position=case['membership']['position'],
                                      path=[raw(node) for node in case['membership']['path']])
                try:
                    mining.check_proof(mine, data['epoch'], raw(data['seed']), records, raw(case['recipient']),
                                       raw(case['y']), raw(case['pi']), case['hint'], tip, payee,
                                       tip_authorization=signature, **membership)
                except mining.Refused as refused:
                    self.assertFalse(case['accepted'])
                    self.assertEqual(refused.reason, case['refused'])
                else:
                    self.assertTrue(case['accepted'])


if __name__ == '__main__':
    unittest.main()
