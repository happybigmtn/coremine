"""Recipient consent is checked before a mining proof can consume a claim."""
import json
from pathlib import Path
import unittest

from perp_reference import mining
from eth_account import Account
from perp_miner import mine_epoch

ROOT = Path(__file__).resolve().parents[1]


class MinerConsentTest(unittest.TestCase):
    def test_paid_terms_need_the_recipients_key_and_gifts_need_none(self):
        recipient = Account.from_key((258).to_bytes(32, 'big'))
        outsider = Account.from_key((259).to_bytes(32, 'big'))
        terms = dict(chain_id=31337, mine='0x' + 'ab' * 20, epoch=2, tip=1,
                     payee=outsider.address, recipient=recipient.address)
        for signer in (None, outsider):
            with self.subTest(signer=signer is None):
                with self.assertRaises(mine_epoch.Refused) as refusal:
                    mine_epoch.authorize_tip(**terms, signer=signer)
                self.assertEqual(refusal.exception.fields['code'], 'tip_not_authorized')
        self.assertEqual(mine_epoch.authorize_tip(**dict(terms, tip=0), signer=None), b'')
        authorization = mine_epoch.authorize_tip(**terms, signer=recipient)
        from perp_reference.mining_tip import authorized
        self.assertTrue(authorized(31337, bytes.fromhex(terms['mine'][2:]), 2, 1,
                                   bytes.fromhex(outsider.address[2:]), bytes.fromhex(recipient.address[2:]),
                                   signature=authorization))


class RecipientConsentTest(unittest.TestCase):
    def test_version_two_vectors_agree_with_the_reference_model(self):
        raw = lambda text: bytes.fromhex(text[2:])
        data = json.loads((ROOT / 'docs/specs/perp-mining-vectors/tip-consent-v2.json').read_text())
        self.assertEqual(data['interface_version'], 2)
        mine = mining.Mine(data['chain_id'], raw(data['mine']), int(data['modulus'], 16),
                           data['squarings'], data['rounds'], int(data['budget']))
        for case in data['cases']:
            with self.subTest(case['name']):
                records = mining.Records(mine, data['epoch'])
                records.record_direct(raw(case['commitment']))
                try:
                    mining.check_proof(mine, data['epoch'], raw(data['seed']), records, raw(data['recipient']),
                                       raw(data['result']), raw(data['proof']), data['hint'], int(case['tip']),
                                       raw(case['payee']), submitter=raw(case['submitter']),
                                       tip_authorization=raw(case['authorization']))
                except mining.Refused as refused:
                    self.assertEqual(refused.reason, case['refused'])
                    self.assertFalse(case['accepted'])
                else:
                    self.assertTrue(case['accepted'])

    def test_work_for_someone_else_does_not_authorize_taking_their_reward(self):
        vectors = json.loads((ROOT / 'docs/specs/perp-mining-vectors/tip-vectors.json').read_text())
        case = next(case for case in vectors['proofs'] if case['name'] == 'tip-of-B')
        raw = lambda text: bytes.fromhex(text[2:])
        modulus = json.loads((ROOT / 'contracts/perp/test/fixtures/test_modulus.json').read_text())
        mine = mining.Mine(vectors['chain_id'], raw(vectors['contract']), int(modulus['n'], 16),
                           int(vectors['mine']['T']), vectors['mine']['R'], int(vectors['mine']['B']))
        records = mining.Records(mine, vectors['epoch'])
        records.record_direct(raw(case['commitment']['c']))
        with self.assertRaises(mining.Refused) as refusal:
            mining.check_proof(mine, vectors['epoch'], raw(vectors['seed']), records, raw(case['recipient']),
                               raw(case['y']), raw(case['pi']), case['hint'], int(case['tip']), raw(case['payee']))
        self.assertEqual(refusal.exception.reason, 'tip_not_authorized')


if __name__ == '__main__':
    unittest.main()
