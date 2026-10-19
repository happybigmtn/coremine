"""Builds the vector file for the commitment with tip terms: the commitment, the proof check that takes a tip and a
payee, the padded tree of `recordLeaves`, the split of a reward at collection, the client's default tip and the
break-even count. Deterministic: no clock, no randomness.

The first file (`vectors.py`, format `perp-mining-vectors-v1`) is not touched by this one and keeps its bytes. What
it calls a commitment is the work fingerprint; this file starts from that file's chain number, contract address,
seed and first proof, and wraps the same fingerprint with each kind of terms.

The modulus is the research prototype's throwaway test modulus, whose factors are public; a vector made on it says
nothing about the real modulus or the setup assumption. Every address is artificial.
"""
import hashlib
import json

from perp_reference import mining, schedule, vectors
from perp_reference.mining import Mine, Records, Refused
from perp_reference.vectors import hx, val

from coremine.configurations import prrp

FORMAT = 'prrp-tip-vectors-v1'
VECTOR_FILE = vectors.DIRECTORY / 'tip-vectors.json'

B, H = prrp.FIRST_BUDGET, prrp.ERA_LENGTH
PRRP = prrp.BASE_UNITS
NOBODY = bytes(20)
PAYEE = mining.keccak(b'prrp-tip-vectors payee')[:20]            # a relayer the miner names
OTHER = mining.keccak(b'prrp-tip-vectors another payee')[:20]    # an address the miner did not name
TIP = 20 * PRRP                                                  # the tip of the annex's worked example
LEAF_COUNTS = (1, 2, 3, 5, 8)
EXTRA_MINERS = 7                                                 # with the first file's miner: eight leaves


def raw(text: str) -> bytes:
    return bytes.fromhex(text[2:])


def proof_json(name, note, mine, epoch, seed, miner, tip, payee, direct=(), roots=(), membership=None,
               expect=None) -> dict:
    """One submission, checked by the model before it is written: accepted, or refused for the reason expected."""
    who, y, pi, hint = miner
    records = Records(mine, epoch)
    for c in direct:
        records.record_direct(c)
    for root in roots:
        records.record_root(root)
    w = mining.work_fingerprint(mine, epoch, who, y)
    out = {
        'name': name, 'note': note, 'recipient': hx(who), 'y': val(y), 'pi': val(pi), 'hint': hint,
        'tip': str(tip), 'payee': hx(payee),
        'fingerprint': {'hash_input': hx(mining.work_fingerprint_input(mine, epoch, who, y)), 'w': hx(w)},
        'commitment': {'hash_input': hx(mining.commitment_input(w, tip, payee)),
                       'c': hx(mining.commitment(w, tip, payee))},
        'recorded': {'direct': [hx(c) for c in direct], 'roots': [hx(root) for root in roots]},
        'membership': ({'kind': 'direct'} if membership is None else
                       {'kind': 'root', 'root': hx(membership['root']), 'position': membership['position'],
                        'path': [hx(node) for node in membership['path']]}),
    }
    try:
        mining.check_proof(mine, epoch, seed, records, who, mining.value(y), mining.value(pi), hint, tip, payee,
                           submitter=who, **(membership or {}))
    except Refused as refused:
        if refused.reason != expect:
            raise AssertionError(f'{name}: refused with {refused.reason}, expected {expect}')
        out.update(accepted=False, refused=refused.reason)
    else:
        if expect is not None:
            raise AssertionError(f'{name}: the model accepted an input it must refuse')
        out['accepted'] = True
    return out


def leaves_json(commitments) -> dict:
    tree = mining.leaves_tree(commitments)
    proofs = []
    for index, c in enumerate(commitments):
        position, path = tree.proof(index)
        if position != index or mining.root_from_path(c, position, path) != tree.root:
            raise AssertionError('the position of commitment i is i and its path reaches the root')
        proofs.append({'index': index, 'commitment': hx(c), 'position': position, 'path': [hx(s) for s in path]})
    padding = []
    for position in range(len(commitments), len(tree.levels[0])):
        _, path = tree.proof(position)
        reached = mining.root_from_path(mining.PADDING, position, path)
        if tree.levels[0][position] != mining.PADDING or reached == tree.root:
            raise AssertionError('a padded place holds the zero node, which is not a leaf')
        padding.append({'position': position, 'node': hx(mining.PADDING), 'path': [hx(s) for s in path],
                        'root_reached_by_a_commitment_of_32_zero_bytes': hx(reached), 'reaches_the_root': False})
    return {'count': len(commitments), 'width': len(tree.levels[0]), 'commitments': [hx(c) for c in commitments],
            'levels': [[hx(node) for node in level] for level in tree.levels], 'root': hx(tree.root),
            'proofs': proofs, 'padding': padding}


def reward_json(name, note, epoch_budget, count, tip) -> dict:
    whole = schedule.reward(epoch_budget, count)
    to_recipient, to_payee = schedule.split(epoch_budget, count, tip)
    if to_recipient + to_payee != whole:
        raise AssertionError('the two amounts sum to the reward')
    return {'name': name, 'note': note, 'budget': str(epoch_budget), 'count': count, 'tip': str(tip),
            'reward': str(whole), 'to_recipient': str(to_recipient), 'to_payee': str(to_payee)}


def default_tip_json(name, era, largest_count, note) -> dict:
    epoch_budget = schedule.budget(B, H, (era - 1) * H + 1)
    return {'name': name, 'note': note, 'era': era, 'budget': str(epoch_budget), 'largest_count': largest_count,
            'tip': str(schedule.default_tip(epoch_budget, largest_count))}


def break_even_json(name, epoch_budget, tip, note='') -> dict:
    count = schedule.break_even_count(epoch_budget, tip)
    out = {'name': name, 'budget': str(epoch_budget), 'tip': str(tip)}
    if count is None:
        out.update(count=None, note='a tip of zero has no break-even count: the recipient receives the whole '
                                    'reward at every count')
        return out
    out.update(count=str(count), reward_at_count=str(schedule.reward(epoch_budget, count)),
               recipient_at_count=str(schedule.split(epoch_budget, count, tip)[0]))
    if count == 1:
        out.update(recipient_at_one_claim_fewer=None,
                   note='there is no smaller count of verified claims: the recipient receives nothing at any count')
    else:
        out.update(recipient_at_one_claim_fewer=str(schedule.split(epoch_budget, count - 1, tip)[0]), note=note)
    return out


def build(chain_id=vectors.CHAIN_ID) -> dict:
    """The tip vectors that start from the first file's set for chain number `chain_id`."""
    first_bytes = vectors.render(chain_id=chain_id)
    first = json.loads(first_bytes)
    case = next(entry for entry in first['accepted'] if entry['name'] == 'sequential-direct')
    chain_id, contract = case['mine']['chain_id'], raw(case['mine']['contract'])
    n, _, _ = vectors.load_modulus()
    mine = Mine(chain_id, contract, n, int(case['mine']['T']), case['mine']['R'], B)
    epoch, seed = case['epoch'], raw(case['seed'])

    # The first miner is the first file's: the fingerprint below is the value that file publishes as `c`.
    miners = [(raw(case['recipient']), int(case['result']['y'], 16), int(case['proof']['pi'], 16),
               case['prime']['hint'])]
    for index in range(EXTRA_MINERS):
        who = mining.keccak(b'prrp-tip-vectors recipient ' + str(index).encode())[:20]
        proof = mining.prove(mine, epoch, seed, who)
        miners.append((who, proof.result, proof.proof, proof.hint))
    terms = [(0, NOBODY), (TIP, PAYEE), (TIP, NOBODY), (B, PAYEE)]
    terms = [terms[index % len(terms)] for index in range(len(miners))]
    fingerprints = [mining.work_fingerprint(mine, epoch, who, y) for who, y, _, _ in miners]
    commitments = [mining.commitment(w, tip, payee) for w, (tip, payee) in zip(fingerprints, terms)]
    if hx(fingerprints[0]) != case['commitment']['c']:
        raise AssertionError('the first fingerprint is not the value the first file publishes')

    def c_of(tip, payee):
        return mining.commitment(fingerprints[0], tip, payee)

    def direct(name, note, tip, payee, expect=None):
        return proof_json(name, note, mine, epoch, seed, miners[0], tip, payee, direct=[c_of(tip, payee)],
                          expect=expect)

    proofs = [
        direct('no-tip', 'a miner that offers nothing: a tip of zero and the zero address', 0, NOBODY),
        direct('tip-with-payee', 'a tip of 20 PRRP for a named payee', TIP, PAYEE),
        direct('tip-for-whoever-submits', 'a tip of 20 PRRP with the zero address, which means whoever submits the '
               'proof', TIP, NOBODY),
        direct('tip-of-B', 'the largest tip a proof may carry: the first era\'s budget', B, PAYEE),
        direct('tip-of-B-plus-1', 'one base unit more; the commitment is recorded, and the proof is refused before '
               'anything else is looked at', B + 1, PAYEE, expect='tip_above_maximum'),
    ]
    trees = {count: mining.leaves_tree(commitments[:count]) for count in LEAF_COUNTS}
    for count, index in ((3, 2), (5, 4), (8, 7)):
        tree = trees[count]
        position, path = tree.proof(index)
        proofs.append(proof_json(
            f'under-leaves-root-of-{count}-position-{index}',
            f'commitment {index} of a list of {count} recorded by recordLeaves', mine, epoch, seed, miners[index],
            *terms[index], roots=[tree.root], membership={'root': tree.root, 'position': position, 'path': path}))
    recorded = [c_of(TIP, PAYEE)]
    proofs += [
        proof_json('another-payee', 'the proof of tip-with-payee resubmitted with another payee: no commitment '
                   'with those terms was recorded', mine, epoch, seed, miners[0], TIP, OTHER, direct=recorded,
                   expect='commitment_not_recorded'),
        proof_json('another-tip', 'the same proof resubmitted with the tip set to the whole first-era budget',
                   mine, epoch, seed, miners[0], B, PAYEE, direct=recorded, expect='commitment_not_recorded'),
        proof_json('fingerprint-recorded-without-terms', 'the work fingerprint recorded as if it were the '
                   'commitment, as a miner built before the tip terms would; a tip of zero does not find it',
                   mine, epoch, seed, miners[0], 0, NOBODY, direct=[fingerprints[0]],
                   expect='commitment_not_recorded'),
        proof_json('at-the-padded-position', 'commitment 2 of a list of 3 presented at position 3, where the tree '
                   'holds the zero node', mine, epoch, seed, miners[2], *terms[2], roots=[trees[3].root],
                   membership={'root': trees[3].root, 'position': 3, 'path': trees[3].proof(3)[1]},
                   expect='path_does_not_reach_root'),
    ]

    whole = schedule.reward(B, 1000)
    last = schedule.budget(B, H, (schedule.LAST_ERA - 1) * H + 1)
    rewards = [
        reward_json('tip-below-reward', 'the annex\'s example: 20 PRRP at 1,000 verified claims', B, 1000, TIP),
        reward_json('tip-equal-to-reward', 'the recipient receives nothing', B, 1000, whole),
        reward_json('tip-one-below-reward', 'the recipient receives one base unit', B, 1000, whole - 1),
        reward_json('tip-above-reward', 'the annex\'s example: at 2,500 claims the whole reward goes to the payee',
                    B, 2500, TIP),
        reward_json('no-tip', 'nothing is created for the zero address', B, 1000, 0),
        reward_json('one-claim', 'one verified claim takes the whole budget, less the tip', B, 1, TIP),
        reward_json('three-claims', 'two base units are never created', B, 3, TIP),
        reward_json('seven-claims', '', B, 7, TIP),
        reward_json('tip-of-B-one-claim', 'the largest tip against the largest reward: all to the payee', B, 1, B),
        reward_json('tip-of-B-three-claims', 'the tip is above the reward: all to the payee', B, 3, B),
        reward_json('second-era', 'the budget halved once', schedule.budget(B, H, H + 1), 1000, TIP),
        reward_json('reward-of-zero', 'the division gives zero: the claim is marked collected and the token is not '
                    'called', last, 3, TIP),
        reward_json('last-era-one-claim', 'a reward of one base unit, all of it the tip', last, 1, 1),
    ]

    default_tips = [
        default_tip_json('first-era-no-history', 1, 0, 'no final epoch yet: m is zero'),
        default_tip_json('first-era-largest-count-999', 1, 999, 'below one thousand: the same as no history'),
        default_tip_json('first-era-largest-count-1000', 1, 1000, ''),
        default_tip_json('first-era-largest-count-1001', 1, 1001, 'the first count that lowers the default'),
        default_tip_json('first-era-largest-count-5000', 1, 5000, ''),
        default_tip_json('second-era-no-history', 2, 0, ''),
        default_tip_json('seventy-sixth-era-no-history', schedule.LAST_ERA, 0,
                         'a budget of one base unit: the default tip is zero'),
    ]
    break_even = [break_even_json(row['name'], int(row['budget']), int(row['tip'])) for row in default_tips]
    break_even += [
        break_even_json('tip-of-one-base-unit', B, 1),
        break_even_json('tip-of-the-whole-reward-at-1000-claims', B, whole),
        break_even_json('tip-of-B', B, B),
        break_even_json('tip-of-zero', B, 0),
    ]

    return {
        'format': FORMAT,
        'warning': 'TEST MODULUS. Its factors are public (test_modulus.json). These vectors check that two '
                   'implementations compute the same bytes and the same amounts. They validate nothing about the '
                   'real modulus, the setup assumption or the primality bound. Every address is artificial.',
        'specification': 'docs/specs/prrp/token-and-mining.md, sections 2, 3.5, 3.6 and 3.7; '
                         'docs/specs/prrp/decentralized-operation.md, sections 3.1 and 6.4',
        'description': 'docs/specs/perp-mining-vectors/README.md',
        'encodings': 'every 0x string is bytes, most significant byte first, at the width the description gives; '
                     'T, B and every amount of PRRP (budget, tip, reward, to_recipient, to_payee) are decimal '
                     'strings of base units; a break-even count is a decimal string or null; chain_id, R, epoch, '
                     'hint, position, index, width, era, count and largest_count are JSON numbers',
        'refusal_reasons': 'the names under "refused" are the reference model\'s own, not a contract\'s codes',
        'chain_id': chain_id,
        'contract': hx(contract),
        'mine': {'chain_id': chain_id, 'contract': hx(contract), 'T': str(mine.squarings), 'R': mine.rounds,
                 'B': str(mine.first_budget)},
        'modulus_identifier': hx(mine.modulus_id),
        'epoch': epoch,
        'seed': hx(seed),
        'first_file': {'file': 'vectors.json', 'format': vectors.FORMAT,
                       'sha256': hashlib.sha256(first_bytes).hexdigest(),
                       'note': 'what that file calls a commitment is the work fingerprint w; the proof named '
                               'no-tip below is its proof sequential-direct, with the same w'},
        'proofs': proofs,
        'leaves': [leaves_json(commitments[:count]) for count in LEAF_COUNTS],
        'rewards': rewards,
        'default_tips': default_tips,
        'break_even': break_even,
    }


def render(chain_id=vectors.CHAIN_ID) -> bytes:
    return (json.dumps(build(chain_id), indent=1) + '\n').encode('ascii')
