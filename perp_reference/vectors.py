"""Builds the published test vectors from the reference model. Deterministic: no clock, no randomness.

Every input is fixed here. The modulus is the research prototype's throwaway test modulus, whose factors are
public; a vector made on it says nothing about the real modulus or the setup assumption.
"""
import json
import pathlib

from . import mining, shortcut
from .mining import Mine, Records, Refused

FORMAT = 'perp-mining-vectors-v1'
DIRECTORY = pathlib.Path(__file__).resolve().parent.parent / 'docs' / 'specs' / 'perp-mining-vectors'
VECTOR_FILE = DIRECTORY / 'vectors.json'
MODULUS_FILE = DIRECTORY / 'test_modulus.json'

CHAIN_ID = 31337                                         # a local chain
CONTRACT = bytes.fromhex('a1a2a3a4a5a6a7a8a9aaabacadaeafb0b1b2b3b4')
ROUNDS = 64
SQUARINGS = 1000
BLOCK_HASHES = (mining.keccak(b'perp-mining-vectors starting block 1'),
                mining.keccak(b'perp-mining-vectors starting block 2'))
ARBITRARY = (bytes([0xaa]) * 32, bytes([0xbb]) * 32)     # stand-ins for records of epoch 1
EPOCH = 2                                                # the epoch every proof below is for


def recipient(index: int) -> bytes:
    return mining.keccak(b'perp-mining-vectors recipient ' + str(index).encode())[:20]


def hx(data: bytes) -> str:
    return '0x' + data.hex()


def num(number: int, width: int) -> str:
    return hx(number.to_bytes(width, 'big'))


def val(number: int) -> str:
    return num(number, mining.VALUE_BYTES)


def load_modulus(path=MODULUS_FILE):
    data = json.loads(pathlib.Path(path).read_text())
    n, p, q = (int(data[key], 16) for key in ('n', 'p', 'q'))
    if p * q != n:
        raise ValueError('test modulus file: p * q is not n')
    return n, p, q


def mine_json(mine: Mine) -> dict:
    return {'chain_id': mine.chain_id, 'contract': hx(mine.address), 'T': str(mine.squarings), 'R': mine.rounds}


def records_json(direct=(), roots=()) -> dict:
    return {'direct': [hx(c) for c in direct], 'roots': [hx(r) for r in roots]}


def round_json(ell: int, round_number: int) -> dict:
    steps = mining.test_value_steps(ell, round_number)
    return {'round': round_number, 'hash_last_byte_00': hx(steps.hashes[0]),
            'hash_last_byte_01': hx(steps.hashes[1]), 'U': num(steps.wide, 64),
            'U_exceeds_2_to_256': steps.wide >= 1 << 256, 'test_value': num(steps.value, 32),
            'test_value_to_d_mod_prime': num(pow(steps.value, (ell - 1) // 2, ell), 32)}


def case_json(name, note, mine, seed, who, proof, method, rounds_listed, membership=None) -> dict:
    """One complete valid proof with every intermediate value, checked by the model before it is written."""
    records = Records(mine, EPOCH)
    c = mining.work_fingerprint(mine, EPOCH, who, proof.result)
    if membership is None:
        records.record_direct(c)
        membership_json = {'kind': 'direct'}
        membership = {}
    else:
        records.record_root(membership['root'])
        membership_json = {'kind': 'root', 'root': hx(membership['root']), 'position': membership['position'],
                           'path': [hx(s) for s in membership['path']]}
    checked = mining.check_proof_before_tip_terms(mine, EPOCH, seed, records, who, mining.value(proof.result),
                                 mining.value(proof.proof), proof.hint, **membership)
    steps = mining.base_steps(mine, EPOCH, seed, who)
    prime_input = mining.prime_input(mine, EPOCH, seed, who, proof.base, proof.result, proof.hint)
    return {
        'name': name, 'note': note, 'mine': mine_json(mine), 'epoch': EPOCH, 'seed': hx(seed),
        'recipient': hx(who),
        'base': {'hash_input': hx(steps.input), 'h': hx(steps.hash), 'blocks': [hx(b) for b in steps.blocks],
                 'wide': num(steps.wide, 288), 'reduced': val(steps.reduced), 'squared': val(steps.squared),
                 'g': val(steps.base)},
        'result': {'y': val(proof.result), 'produced_by': method},
        'commitment': {'hash_input': hx(mining.work_fingerprint_input(mine, EPOCH, who, proof.result)), 'c': hx(c)},
        'membership': membership_json,
        'prime': {'hint': proof.hint, 'hash_input': hx(prime_input), 'hash': hx(mining.keccak(prime_input)),
                  'candidate': num(proof.prime, 32)},
        'primality': {'rounds_checked': mine.rounds, 'd': num((proof.prime - 1) // 2, 32),
                      'rounds': [round_json(proof.prime, i) for i in rounds_listed]},
        'proof': {'two_to_T_below_prime': 1 << min(mine.squarings, 256) < proof.prime,
                  'raw': val(proof.raw_proof), 'raw_above_half': proof.raw_proof > mine.half,
                  'pi': val(proof.proof), 'produced_by': method},
        'check': {'q': num(checked.q, 32), 'a': val(checked.a), 'b': val(checked.b), 'z': val(checked.z),
                  'z_equals': 'y' if checked.z == proof.result else 'N - y'},
        'accepted': True,
    }


def refused_json(name, note, mine, seed, who, records, y, pi, hint, expect, membership=None) -> dict:
    """One input the checker must refuse, with the reason this model gives, confirmed before it is written."""
    book = Records(mine, EPOCH)
    for c in records.get('direct', ()):
        book.record_direct(c)
    for r in records.get('roots', ()):
        book.record_root(r)
    membership = membership or {}
    try:
        mining.check_proof_before_tip_terms(mine, EPOCH, seed, book, who, y, pi, hint, **membership)
    except Refused as refused:
        reason = refused.reason
    else:
        raise AssertionError(f'{name}: the model accepted an input it must refuse')
    if reason != expect:
        raise AssertionError(f'{name}: refused with {reason}, expected {expect}')
    out = {'name': name, 'note': note, 'mine': mine_json(mine), 'epoch': EPOCH, 'seed': hx(seed),
           'recipient': hx(who), 'recorded': records_json(**records), 'y': hx(y), 'pi': hx(pi), 'hint': hint}
    if membership:
        out['membership'] = {'root': hx(membership['root']), 'position': membership['position'],
                             'path': [hx(s) for s in membership['path']]}
    out.update(accepted=False, refused=reason)
    return out


def tree_json(tree, commitments) -> dict:
    proofs = []
    for index, c in enumerate(commitments):
        position, path = tree.proof(index)
        assert mining.root_from_path(c, position, path) == tree.root
        proofs.append({'commitment': hx(c), 'position': position, 'path': [hx(s) for s in path]})
    return {'levels': [[hx(node) for node in level] for level in tree.levels], 'root': hx(tree.root),
            'proofs': proofs}


def build(modulus_file=MODULUS_FILE, chain_id=CHAIN_ID) -> dict:
    """The vectors for a mine on chain number `chain_id`. The published first file is the set for `CHAIN_ID`;
    the set for another chain number (`chain_vectors.py`) differs wherever the chain number is hashed."""
    n, p, q = load_modulus(modulus_file)

    def mine_of(squarings):
        return Mine(chain_id, CONTRACT, n, squarings, ROUNDS)

    mine = mine_of(SQUARINGS)

    # Epoch 1: the first seed, and a digest that shows every rule for records.
    seed_1_input = mining.seed_input(mine, 1, bytes(32), mining.initial_digest(mine, 0), BLOCK_HASHES[0])
    seed_1 = mining.first_seed(mine, BLOCK_HASHES[0])
    epoch_1 = Records(mine, 1)
    steps_1 = []
    for kind, record, note in (
            ('direct', ARBITRARY[0], 'first record'),
            ('root', ARBITRARY[1], 'a root'),
            ('direct', ARBITRARY[0], 'a repeat under the same kind: succeeds, changes nothing'),
            ('root', ARBITRARY[0], 'the same value under the other kind: a new record')):
        changed = epoch_1.record_direct(record) if kind == 'direct' else epoch_1.record_root(record)
        steps_1.append({'kind': kind, 'kind_byte': '0x00' if kind == 'direct' else '0x01', 'value': hx(record),
                        'note': note, 'digest_changed': changed, 'digest_after': hx(epoch_1.digest)})

    # Epoch 2: chained to epoch 1's seed and frozen digest.
    seed_2_input = mining.seed_input(mine, EPOCH, seed_1, epoch_1.digest, BLOCK_HASHES[1])
    seed_2 = mining.seed(mine, EPOCH, seed_1, epoch_1.digest, BLOCK_HASHES[1])

    # Four recipients do the sequential work. Their commitments are the leaves of the trees.
    # The fourth is the first recipient whose honest proof value falls on the other side of half the modulus
    # from the first three, when those three agree, so that both sides are always present.
    miners, proofs = [], []
    for index in range(64):
        proof = mining.prove(mine, EPOCH, seed_2, recipient(index))
        sides = {p.raw_proof > mine.half for p in proofs}
        if len(miners) < 3 or len(sides) == 2 or (proof.raw_proof > mine.half) not in sides:
            miners.append(recipient(index))
            proofs.append(proof)
        if len(miners) == 4:
            break
    commitments = [mining.work_fingerprint(mine, EPOCH, who, proof.result) for who, proof in zip(miners, proofs)]
    if mining.leaf_node(commitments[0]) < mining.leaf_node(commitments[1]):
        # Put the larger leaf of the first pair on the left, so that ordering by size must move it.
        for row in (miners, proofs, commitments):
            row[0], row[1] = row[1], row[0]
    above = next(i for i, proof in enumerate(proofs) if proof.raw_proof > mine.half)
    below = next(i for i, proof in enumerate(proofs) if proof.raw_proof <= mine.half)
    by_position = mining.build_tree(commitments, 'position')
    by_size = mining.build_tree(commitments, 'size')
    if by_position.root == by_size.root:
        raise AssertionError('the two orders agree on these leaves; choose other recipients')
    single = mining.build_tree(commitments[:1])

    all_rounds = range(ROUNDS)
    ends = (0, ROUNDS - 1)
    cases = [case_json('sequential-direct', 'T squarings done one by one; direct commitment; all 64 rounds listed',
                       mine, seed_2, miners[below], proofs[below], 'sequential', all_rounds)]
    cases.append(case_json(
        'proof-above-half', 'the honest proof value is above (N - 1) / 2 and is replaced by N minus itself',
        mine, seed_2, miners[above], proofs[above], 'sequential', ends))
    for order, tree in (('position', by_position), ('size', by_size)):
        for index in (below, above):
            position, path = tree.proof(index)
            cases.append(case_json(
                f'under-root-by-{order}-leaf-{index}', f'the same proof under the root of the tree built by {order}',
                mine, seed_2, miners[index], proofs[index], 'sequential', ends,
                {'root': tree.root, 'position': position, 'path': path}))
    cases.append(case_json(
        'under-single-leaf-root', 'a root that is itself one leaf: empty path, position zero',
        mine, seed_2, miners[0], proofs[0], 'sequential', ends, {'root': single.root, 'position': 0, 'path': []}))

    tiny = mine_of(100)
    tiny_proof = mining.prove(tiny, EPOCH, seed_2, miners[0])
    if tiny_proof.proof != 1:
        raise AssertionError('2^100 is below any candidate, so the proof value must be one')
    cases.append(case_json('proof-value-one', '2^T is below the prime, so floor(2^T / prime) is 0 and pi is 1',
                           tiny, seed_2, miners[0], tiny_proof, 'sequential', ends))

    late = mining.prove(mine, EPOCH, seed_2, miners[0], hint_from=256)
    cases.append(case_json('hint-above-255', 'a hint that needs both of its bytes; any passing hint is accepted',
                           mine, seed_2, miners[0], late, 'sequential', ends))

    long = mine_of(1 << 30)
    long_proof = shortcut.prove(long, EPOCH, seed_2, miners[0], p, q)
    cases.append(case_json(
        'long-by-factors', 'T = 2^30, made with the factors of the test modulus and not by squaring; '
        'it shows the checker on a long T and nothing about the setup assumption',
        long, seed_2, miners[0], long_proof, 'factors of the test modulus', ends))

    # Epoch 2's digest: the commitments and roots the cases above rely on.
    epoch_2 = Records(mine, EPOCH)
    steps_2 = []
    for kind, record in ([('direct', c) for c in commitments]
                         + [('root', by_position.root), ('root', by_size.root), ('root', single.root)]):
        changed = epoch_2.record_direct(record) if kind == 'direct' else epoch_2.record_root(record)
        steps_2.append({'kind': kind, 'kind_byte': '0x00' if kind == 'direct' else '0x01', 'value': hx(record),
                        'digest_changed': changed, 'digest_after': hx(epoch_2.digest)})

    # Inputs the checker refuses.
    honest, who = proofs[below], miners[below]
    c = commitments[below]
    y, pi = mining.value(honest.result), mining.value(honest.proof)
    zero = mining.value(0)
    zero_commitment = mining.keccak(mine.tag(b'PERP-commit') + mining.word(EPOCH) + who + zero)
    direct = {'direct': [c]}
    refused = [
        refused_json('zero-result-and-proof', 'the prototype\'s first break: 0 = 0^l * g^q with no work; the forger '
                     'has recorded the commitment to zero', mine, seed_2, who, {'direct': [c, zero_commitment]},
                     zero, zero, honest.hint, 'result_out_of_range'),
        refused_json('zero-proof', 'an honest result with a proof value of zero', mine, seed_2, who, direct,
                     y, zero, honest.hint, 'proof_out_of_range'),
        refused_json('result-one', 'a result of one', mine, seed_2, who, direct, mining.value(1), mining.value(1),
                     honest.hint, 'result_out_of_range'),
        refused_json('result-not-canonical', 'N - y in place of y', mine, seed_2, who, direct,
                     mining.value(n - honest.result), pi, honest.hint, 'result_out_of_range'),
        refused_json('proof-not-canonical', 'the proof value above half the modulus, not replaced', mine, seed_2,
                     miners[above], {'direct': [commitments[above]]}, mining.value(proofs[above].result),
                     mining.value(proofs[above].raw_proof), proofs[above].hint, 'proof_out_of_range'),
        refused_json('result-255-bytes', 'the result with its first byte dropped', mine, seed_2, who, direct,
                     y[1:], pi, honest.hint, 'result_length'),
        refused_json('proof-257-bytes', 'the proof value with a zero byte in front', mine, seed_2, who, direct,
                     y, b'\x00' + pi, honest.hint, 'proof_length'),
        refused_json('commitment-not-recorded', 'an honest proof whose commitment nobody recorded', mine, seed_2,
                     who, {}, y, pi, honest.hint, 'commitment_not_recorded'),
        refused_json('root-recorded-as-direct', 'the root was recorded as a direct commitment only', mine, seed_2,
                     who, {'direct': [by_position.root]}, y, pi, honest.hint, 'root_not_recorded',
                     dict(zip(('root', 'position', 'path'), (by_position.root, *by_position.proof(below))))),
        refused_json('wrong-position', 'the right path read with the wrong position', mine, seed_2, who,
                     {'roots': [by_position.root]}, y, pi, honest.hint, 'path_does_not_reach_root',
                     {'root': by_position.root, 'position': by_position.proof(below)[0] ^ 1,
                      'path': by_position.proof(below)[1]}),
        refused_json('composite-hint', 'an honest proof with a hint whose candidate is not prime', mine, seed_2, who,
                     direct, y, pi, next(h for h in range(mining.MAX_HINT) if not mining.passes_primality(
                         mining.candidate_prime(mine, EPOCH, seed_2, who, honest.base, honest.result, h), ROUNDS)),
                     'candidate_not_prime'),
        refused_json('another-prime', 'an honest proof with a different hint whose candidate is prime', mine,
                     seed_2, who, direct, y, pi,
                     mining.find_hint(mine, EPOCH, seed_2, who, honest.base, honest.result, honest.hint + 1),
                     'equation_not_satisfied'),
    ]
    other = miners[above]
    refused.append(refused_json(
        'another-recipient', 'a valid result and proof presented for a recipient that did not compute them, with '
        'the commitment recorded and the best hint for that recipient', mine, seed_2, other,
        {'direct': [mining.work_fingerprint(mine, EPOCH, other, honest.result)]}, y, pi,
        mining.find_hint(mine, EPOCH, seed_2, other, mining.base(mine, EPOCH, seed_2, other), honest.result),
        'equation_not_satisfied'))

    # The prototype's second break: a proof for a shorter computation presented for a longer one.
    short = mine_of(300)
    short_proof = mining.prove(short, EPOCH, seed_2, who)
    cases.append(case_json('short-300', 'a valid proof for T = 300, the one the refused inputs below reuse',
                           short, seed_2, who, short_proof, 'sequential', ends))
    short_y, short_pi = mining.value(short_proof.result), mining.value(short_proof.proof)
    for label, squarings in (('301', 301), ('600', 600), ('300-plus-prime-minus-1', 300 + short_proof.prime - 1)):
        longer = mine_of(squarings)
        forged = {'direct': [mining.work_fingerprint(longer, EPOCH, who, short_proof.result)]}
        note = (f'the valid proof for T = 300 presented where T = {label.replace("-", " ")}; the forger has '
                'recorded the commitment')
        if squarings > 600:
            note += '; this T gives the same power of two modulo the short proof\'s prime'
        best = mining.find_hint(longer, EPOCH, seed_2, who, mining.base(longer, EPOCH, seed_2, who),
                                short_proof.result)
        if best == short_proof.hint:
            raise AssertionError('the short hint also passes for the longer statement; choose another recipient')
        refused.append(refused_json(f'shorter-for-longer-{label}-same-hint', note + ', with the short proof\'s hint',
                                    longer, seed_2, who, forged, short_y, short_pi, short_proof.hint,
                                    'candidate_not_prime'))
        refused.append(refused_json(f'shorter-for-longer-{label}-best-hint', note + ', with a hint that passes',
                                    longer, seed_2, who, forged, short_y, short_pi, best,
                                    'equation_not_satisfied'))

    return {
        'format': FORMAT,
        'warning': 'TEST MODULUS. Its factors are public (test_modulus.json). These vectors check that two '
                   'implementations compute the same bytes. They validate nothing about the real modulus, the '
                   'setup assumption or the primality bound.',
        'specification': 'docs/specs/perp-exchange.md (version 2), Implementation Decisions 2',
        'description': 'docs/specs/perp-mining-vectors/README.md',
        'encodings': 'every 0x string is bytes, most significant byte first, at the width the description gives; '
                     'T is a decimal string; chain_id, R, epoch, hint, position and round are JSON numbers',
        'refusal_reasons': 'the names under "refused" are the reference model\'s own, not a contract\'s codes',
        'modulus': {'N': val(n), 'modulus_identifier': hx(mine.modulus_id), 'half': val(mine.half)},
        'epochs': [
            {'epoch': 1, 'starting_block_hash': hx(BLOCK_HASHES[0]), 'previous_seed': hx(bytes(32)),
             'previous_digest': hx(mining.initial_digest(mine, 0)),
             'previous_digest_note': 'no earlier epoch has a seed: the initial digest of epoch number 0',
             'seed_hash_input': hx(seed_1_input), 'seed': hx(seed_1),
             'initial_digest': hx(mining.initial_digest(mine, 1)),
             'records_note': 'arbitrary 32-byte values, to show the rules for records', 'records': steps_1,
             'final_digest': hx(epoch_1.digest)},
            {'epoch': EPOCH, 'starting_block_hash': hx(BLOCK_HASHES[1]), 'previous_seed': hx(seed_1),
             'previous_digest': hx(epoch_1.digest), 'seed_hash_input': hx(seed_2_input), 'seed': hx(seed_2),
             'initial_digest': hx(mining.initial_digest(mine, EPOCH)), 'records': steps_2,
             'final_digest': hx(epoch_2.digest)},
        ],
        'trees': {
            'leaf_prefix': '0x00', 'inner_prefix': '0x01',
            'commitments': [hx(c) for c in commitments],
            'built_by_position': tree_json(by_position, commitments),
            'built_by_size': tree_json(by_size, commitments),
            'roots_differ': by_position.root != by_size.root,
            'single_leaf': tree_json(single, commitments[:1]),
        },
        'accepted': cases,
        'refused': refused,
    }


def render(modulus_file=MODULUS_FILE, chain_id=CHAIN_ID) -> bytes:
    return (json.dumps(build(modulus_file, chain_id), indent=1) + '\n').encode('ascii')
