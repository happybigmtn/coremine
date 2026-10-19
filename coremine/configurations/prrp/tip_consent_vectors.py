"""Deterministic mining interface version 2 vectors, using a public throwaway test key."""
import json
from eth_account import Account
from eth_keys.constants import SECPK1_N
from perp_reference import mining, mining_tip, vectors

FILE = vectors.DIRECTORY / 'tip-consent-v2.json'


def build():
    first = json.loads((vectors.DIRECTORY / 'tip-vectors.json').read_text())
    raw = lambda text: bytes.fromhex(text[2:])
    hx = lambda value: '0x' + bytes(value).hex()
    # Published test key; never used on a public chain or for real value.
    signer = Account.from_key((258).to_bytes(32, 'big'))
    recipient = raw(signer.address)
    mine = mining.Mine(first['chain_id'], raw(first['contract']), vectors.load_modulus()[0],
                       1000, 64, int(first['mine']['B']))
    epoch, seed = first['epoch'], raw(first['seed'])
    proof = mining.prove(mine, epoch, seed, recipient)
    tip, payee, outsider = 20 * 10 ** 18, raw(first['proofs'][1]['payee']), bytes.fromhex('bb' * 20)
    terms = dict(chain_id=mine.chain_id, mine=mine.address, epoch=epoch, tip=tip, payee=payee)

    def signature(**changed):
        return bytes(signer.sign_message(mining_tip.message(**dict(terms, **changed))).signature)

    def case(name, offered=tip, paid_to=payee, sender=outsider, authorization=b'', accepted=False):
        return dict(name=name, tip=str(offered), payee=hx(paid_to), submitter=hx(sender),
                    authorization=hx(authorization), accepted=accepted,
                    refused=None if accepted else 'tip_not_authorized',
                    commitment=hx(mining.commitment(mining.work_fingerprint(mine, epoch, recipient,
                                                                           proof.result), offered, paid_to)))

    valid = signature()
    high_s = valid[:32] + (SECPK1_N - int.from_bytes(valid[32:64], 'big')).to_bytes(32, 'big') \
        + bytes([55 - valid[64]])
    cases = [case('signed', authorization=valid, accepted=True),
             case('recipient-sends', sender=recipient, accepted=True),
             case('zero-tip-gift', offered=0, paid_to=bytes(20), accepted=True),
             case('unsigned-tip'), case('wrong-epoch', authorization=signature(epoch=epoch + 1)),
             case('wrong-tip', authorization=signature(tip=tip + 1)),
             case('wrong-payee', authorization=signature(payee=outsider)),
             case('wrong-mine', authorization=signature(mine=outsider)),
             case('wrong-chain', authorization=signature(chain_id=99801)),
             case('high-s', authorization=high_s), case('short-signature', authorization=valid[:64]),
             case('invalid-v', authorization=valid[:64] + b'\x00'),
             case('zero-signer', authorization=bytes(65)),
             case('open-payee', paid_to=bytes(20), authorization=signature(payee=bytes(20)), accepted=True)]
    return dict(format='prrp-tip-consent-v2', interface_version=2,
                warning='TEST MODULUS and public test key 258. No public-network use.',
                chain_id=mine.chain_id, mine=hx(mine.address), epoch=epoch, seed=hx(seed),
                modulus=hx(mining.value(mine.modulus)), squarings=mine.squarings, rounds=mine.rounds,
                budget=str(mine.first_budget), recipient=hx(recipient), result=hx(mining.value(proof.result)),
                proof=hx(mining.value(proof.proof)), hint=proof.hint,
                authorization_digest=hx(mining_tip.digest(**terms)), case_count=len(cases), cases=cases)


def render():
    return json.dumps(build(), indent=1) + '\n'


if __name__ == '__main__':
    FILE.write_text(render())
