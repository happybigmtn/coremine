#!/usr/bin/env python3
"""Version 2 mining test inputs with public throwaway recipient keys.

The version 1 inputs stay byte-for-byte intact. Each renewed computation uses the
same modulus, epoch, workload and reward terms, for an address whose test key is
public. These inputs let unrelated accounting and gas tests use real signatures.
No key generated here is a secret or suitable for a public network.
"""
import copy
import json
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
sys.path.insert(0, str(ROOT))
from eth_account import Account
from perp_reference import mining, mining_tip, vectors
from coremine.configurations.prrp import tip_vectors
from scripts.perp_many_items_gas_test_proofs import prove_with_a_full_exponent
from scripts import perp_mine_entry_test_proofs as entry

FIXTURES = ROOT / 'contracts/perp/test/fixtures'


def raw(value):
    return bytes.fromhex(value[2:])


def hx(value):
    return '0x' + bytes(value).hex()


def signer(number):
    return Account.from_key(number.to_bytes(32, 'big'))


def renew_list(name, key_start, full=False):
    data = json.loads((FIXTURES / f'{name}.json').read_text())
    data['format'] = data['format'].removesuffix('-v1') + '-consent-v2'
    data['interface_version'] = 2
    keys = [key_start + i for i in range(data['count'])]
    recipients = [raw(signer(number).address) for number in keys]
    mine = mining.Mine(data['mine']['chain_id'], raw(data['mine']['contract']), vectors.load_modulus()[0],
                       data['mine']['T'], data['mine']['R'])
    seed = raw(data['seed'])
    proofs = [(prove_with_a_full_exponent if full else mining.prove)(mine, data['epoch'], seed, who)
              for who in recipients]
    data['recipients'] = [hx(who) for who in recipients]
    data['y'] = [hx(mining.value(proof.result)) for proof in proofs]
    if full:
        data['pi'] = [hx(mining.value(proof.proof)) for proof in proofs]
    data['hints'] = [proof.hint for proof in proofs]
    data['fingerprints'] = [hx(mining.work_fingerprint(mine, data['epoch'], who, proof.result))
                            for who, proof in zip(recipients, proofs)]
    data['test_key_numbers'] = keys
    data['test_key_recipients'] = data['recipients']
    return data


def build():
    documents = {
        'prrp_collection_test_proofs_consent_v2.json': renew_list('prrp_collection_test_proofs', 10000),
        'prrp_many_items_gas_test_proofs_consent_v2.json': renew_list('prrp_many_items_gas_test_proofs', 20000, True),
    }
    documents['prrp_mine_entry_test_proofs_consent_v2.json'] = renew_entry(documents)
    documents['prrp_claims_history_test_proofs_consent_v2.json'] = renew_history()
    documents['prrp_public_modulus_test_proof_consent_v2.json'] = renew_public_modulus()
    documents['prrp_tip_test_proofs_consent_v2.json'] = renew_tip_vectors()
    return documents


def renew_tip_vectors():
    old = json.loads((vectors.DIRECTORY / 'tip-vectors.json').read_text())
    data = copy.deepcopy(old)
    data['format'], data['interface_version'] = 'prrp-tip-test-proofs-consent-v2', 2
    mine = mining.Mine(old['chain_id'], raw(old['contract']), vectors.load_modulus()[0],
                       int(old['mine']['T']), old['mine']['R'], int(old['mine']['B']))
    seed, epoch = raw(old['seed']), old['epoch']
    old_recipients = [raw(old['proofs'][0]['recipient'])] + [
        mining.keccak(b'prrp-tip-vectors recipient ' + str(i).encode())[:20] for i in range(7)]
    keys = list(range(60000, 60008))
    accounts = [signer(key) for key in keys]
    recipients = [raw(account.address) for account in accounts]
    proofs = [mining.prove(mine, epoch, seed, who) for who in recipients]
    by_old_recipient = {who: i for i, who in enumerate(old_recipients)}
    hashes = {}
    for previous, case in zip(old['proofs'], data['proofs']):
        if previous['recipient'] == old['proofs'][0]['recipient'] and int(previous['tip']) == 0:
            # Keep gift computations used by the original domain-separation and prime vectors.
            case.update(copy.deepcopy(previous))
            hashes[previous['fingerprint']['w']] = previous['fingerprint']['w']
            hashes[previous['commitment']['c']] = previous['commitment']['c']
            continue
        index = by_old_recipient[raw(previous['recipient'])]
        who, proof = recipients[index], proofs[index]
        w = mining.work_fingerprint(mine, epoch, who, proof.result)
        tip, payee = int(case['tip']), raw(case['payee'])
        c = mining.commitment(w, tip, payee)
        hashes[previous['fingerprint']['w']] = hx(w)
        hashes[previous['commitment']['c']] = hx(c)
        case.update(recipient=hx(who), y=hx(mining.value(proof.result)), pi=hx(mining.value(proof.proof)),
                    hint=proof.hint, fingerprint=dict(w=hx(w), hash_input=hx(
                        mining.work_fingerprint_input(mine, epoch, who, proof.result))),
                    commitment=dict(c=hx(c), hash_input=hx(mining.commitment_input(w, tip, payee))))
    for i, old_c in enumerate(old['leaves'][-1]['commitments']):
        tip, payee = [(0, bytes(20)), (tip_vectors.TIP, tip_vectors.PAYEE),
                      (tip_vectors.TIP, bytes(20)), (mine.first_budget, tip_vectors.PAYEE)][i % 4]
        hashes[old_c] = old_c if i == 0 else hx(mining.commitment(
            mining.work_fingerprint(mine, epoch, recipients[i], proofs[i].result), tip, payee))
    trees = {}
    for previous, count in zip(old['leaves'], tip_vectors.LEAF_COUNTS):
        commitments = [raw(hashes[c]) for c in previous['commitments']]
        tree = mining.leaves_tree(commitments)
        trees[previous['root']] = tree
        hashes[previous['root']] = hx(tree.root)
    data['leaves'] = [tip_vectors.leaves_json([raw(hashes[c]) for c in row['commitments']])
                      for row in old['leaves']]
    for previous, case in zip(old['proofs'], data['proofs']):
        case['recorded'] = {kind: [hashes.get(item, item) for item in items]
                            for kind, items in previous['recorded'].items()}
        if previous['membership']['kind'] == 'root':
            tree = trees[previous['membership']['root']]
            position, path = tree.proof(previous['membership']['position'])
            case['membership'] = dict(kind='root', root=hx(tree.root), position=position,
                                      path=[hx(node) for node in path])
    data['test_key_numbers'], data['test_key_recipients'] = keys, [hx(who) for who in recipients]
    data['first_file']['note'] = 'The version 1 vectors remain unchanged; these computations use public test keys.'
    return data


def renew_entry(documents):
    data = json.loads((FIXTURES / 'prrp_mine_entry_test_proofs.json').read_text())
    data['format'] = 'prrp-mine-entry-test-proofs-consent-v2'
    data['interface_version'] = 2
    published = json.loads((vectors.DIRECTORY / 'tip-vectors.json').read_text())
    keys = list(range(30000, 30004))
    recipients = [raw(signer(key).address) for key in keys]
    for name, squarings, rounds, source, claims, count, full in entry.HISTORIES:
        signed_source = source.removesuffix('.json') + '_consent_v2.json'
        data[name] = entry.history(published, vectors.load_modulus()[0], squarings, rounds, signed_source,
                                   claims, count, full, earlier=documents[signed_source],
                                   recipient_for=lambda i: recipients[i])
    data['test_key_numbers'], data['test_key_recipients'] = keys, [hx(who) for who in recipients]
    return data


def renew_public_modulus():
    data = json.loads((FIXTURES / 'prrp_public_modulus_test_proof.json').read_text())
    data['format'], data['interface_version'] = 'prrp-public-modulus-test-proof-consent-v2', 2
    account = signer(40000)
    who = raw(account.address)
    mine = mining.Mine(data['mine']['chain_id'], raw(data['mine']['contract']), int(data['n'], 16),
                       data['mine']['T'], data['mine']['R'], int(data['mine']['B']))
    proof = mining.prove(mine, data['epoch'], raw(data['seed']), who)
    data.update(recipient=hx(who), y=hx(mining.value(proof.result)), pi=hx(mining.value(proof.proof)),
                hint=proof.hint, commitment=hx(mining.commitment(
                    mining.work_fingerprint(mine, data['epoch'], who, proof.result), int(data['tip']),
                    raw(data['payee']))), tip_authorization=hx(account.sign_message(mining_tip.message(
                        mine.chain_id, mine.address, data['epoch'], int(data['tip']), raw(data['payee']))).signature))
    return data


def renew_history():
    old = json.loads((FIXTURES / 'prrp_claims_history_test_proofs.json').read_text())
    recipients = sorted(set(old['claims']['recipient']))
    keys = list(range(50000, 50000 + len(recipients)))
    accounts = {who: signer(key) for who, key in zip(recipients, keys)}
    renamed = {who: account.address.lower() for who, account in accounts.items()}

    def translate(value):
        if isinstance(value, dict):
            return {k: translate(v) for k, v in value.items()}
        if isinstance(value, list):
            return [translate(v) for v in value]
        return renamed.get(value, value) if isinstance(value, str) else value

    data = translate(copy.deepcopy(old))
    data['format'], data['interface_version'] = 'prrp-claims-history-test-proofs-consent-v2', 2
    mine = mining.Mine(data['mine']['chain_id'], raw(data['mine']['contract']), vectors.load_modulus()[0],
                       data['mine']['T'], data['mine']['R'], int(data['mine']['B']))
    previous_seed, previous_digest = bytes(32), mining.initial_digest(mine, 0)
    for epoch in range(1, data['epochs'] + 1):
        seed = mining.seed(mine, epoch, previous_seed, previous_digest, raw(data['block_hashes'][epoch - 1]))
        data['seeds'][epoch - 1] = hx(seed)
        records = mining.Records(mine, epoch)
        for index in range(data['first_claim'][epoch - 1], data['first_claim'][epoch]):
            who = raw(data['claims']['recipient'][index])
            proof = mining.prove(mine, epoch, seed, who)
            tip, payee = int(data['claims']['tip'][index]), raw(data['claims']['payee'][index])
            commitment = mining.commitment(mining.work_fingerprint(mine, epoch, who, proof.result), tip, payee)
            records.record_direct(commitment)
            data['claims']['y'][index] = hx(mining.value(proof.result))
            data['claims']['hint'][index] = proof.hint
            data['claims']['commitment'][index] = hx(commitment)
        previous_seed, previous_digest = seed, records.digest
    data['test_key_numbers'] = keys
    data['test_key_recipients'] = [accounts[who].address.lower() for who in recipients]
    return data


def main():
    command = sys.argv[1:]
    if command not in (['write'], ['check']):
        raise SystemExit('Use write or check; all recipient keys in these fixtures are public test material.')
    results = []
    for name, data in build().items():
        path = FIXTURES / name
        content = json.dumps(data, indent=0) + '\n'
        if command == ['write']:
            path.write_text(content)
        else:
            results.append(path.exists() and path.read_text() == content)
        print(json.dumps(dict(file=name, reproduced=results[-1] if results else None)))
    return 0 if all(results) else 1


if __name__ == '__main__':
    sys.exit(main())
