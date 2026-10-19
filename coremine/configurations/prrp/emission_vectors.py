"""Builds the second published vector file: eras, budgets, the mined ceiling, rewards and the airdrop tree.

Deterministic: no clock, no randomness, no modulus. Every address, holding and time is fixed here and is
artificial; a vector made from them says nothing about the real airdrop list or any deployment.

The first file (`vectors.py`, format `perp-mining-vectors-v1`) is separate and is not touched by this one.
"""
import json
import pathlib

from perp_reference import airdrop, mining, schedule
from perp_reference.mining import Refused

from coremine.configurations import prrp

FORMAT = 'prrp-emission-vectors-v1'
DIRECTORY = pathlib.Path(__file__).resolve().parents[3] / 'docs' / 'specs' / 'prrp-emission-vectors'
VECTOR_FILE = DIRECTORY / 'vectors.json'

B, W, H = prrp.FIRST_BUDGET, prrp.WINDOW, prrp.ERA_LENGTH
SHORT = prrp.REHEARSAL_ERA_LENGTH
LARGE = 1 << 200                                # a first budget that halving alone would not exhaust in 76 eras
T0 = 1_800_000_000                              # an artificial earliest start
HELD = (1, 250, 2, 1, 5, 2, 1)                  # artificial holdings in whole tokens, in the order listed


def hx(data: bytes) -> str:
    return '0x' + data.hex()


def holder(index: int) -> bytes:
    return mining.keccak(b'prrp-emission-vectors artificial holder ' + str(index).encode())[:20]


def sibling(index: int) -> bytes:
    return mining.keccak(b'prrp-emission-vectors arbitrary sibling ' + str(index).encode())


def budget_json(name, first_budget, era_length, place, note) -> dict:
    return {'name': name, 'note': note, 'B': str(first_budget), 'H': era_length, 'seeded_before': place - 1,
            'place': place, 'era': schedule.era_of_place(era_length, place),
            'budget': str(schedule.budget_at_start(first_budget, era_length, place - 1))}


def reported_json(era_length, seeded_count) -> dict:
    return {'H': era_length, 'seeded_count': seeded_count,
            'era_reported': schedule.reported_era(era_length, seeded_count),
            'next_epoch_place': seeded_count + 1,
            'next_epoch_era': schedule.era_of_place(era_length, seeded_count + 1),
            'next_epoch_budget': str(schedule.budget_at_start(B, era_length, seeded_count))}


def ceiling_json(name, t, note, era_length=H, first_budget=B) -> dict:
    return {'name': name, 'note': note, 'B': str(first_budget), 'W': W, 'H': era_length, 't0': T0, 't': t,
            'whole_windows': max(t - T0, 0) // W,
            'ceiling': str(schedule.mined_ceiling(first_budget, W, era_length, T0, t))}


def reward_json(name, era, count, note) -> dict:
    epoch_budget = schedule.budget(B, H, (era - 1) * H + 1)
    paid = schedule.reward(epoch_budget, count)
    return {'name': name, 'note': note, 'era': era, 'budget': str(epoch_budget), 'count': count,
            'reward': str(paid), 'uncreated': str(schedule.uncreated(epoch_budget, count)),
            'token_called': paid > 0}


def tree_json(tree) -> dict:
    leaves = []
    for index, (account, amount) in enumerate(tree.entries):
        position, path = tree.proof(index)
        airdrop.check_claim(tree.root, account, amount, position, path)
        leaves.append({'account': hx(account), 'amount': str(amount),
                       'hash_input': hx(airdrop.leaf_input(account, amount)), 'leaf': hx(tree.levels[0][index]),
                       'position': position, 'path': [hx(s) for s in path]})
    return {'leaves': leaves, 'levels': [[hx(node) for node in level] for level in tree.levels],
            'root': hx(tree.root)}


def claim_json(name, note, root, account, amount, position, path) -> dict:
    return {'name': name, 'note': note, 'root': hx(root), 'account': hx(account), 'amount': str(amount),
            'position': position, 'path': [hx(s) for s in path]}


def accepted_json(*claim) -> dict:
    airdrop.check_claim(*claim[2:])
    return {**claim_json(*claim), 'leaf': hx(airdrop.leaf(claim[3], claim[4])), 'accepted': True}


def refused_json(*claim, expect, **more) -> dict:
    try:
        airdrop.check_claim(*claim[2:])
    except Refused as refused:
        reason = refused.reason
    else:
        raise AssertionError(f'{claim[0]}: the model accepted a claim it must refuse')
    if reason != expect:
        raise AssertionError(f'{claim[0]}: refused with {reason}, expected {expect}')
    return {**claim_json(*claim), **more, 'accepted': False, 'refused': reason}


def build() -> dict:
    if prrp.AIRDROP_CEILING * 19 != prrp.MINED_CEILING:
        raise AssertionError('the airdrop ceiling is not one nineteenth of the mined ceiling')

    eras, running = [], 0
    for era in range(1, schedule.LAST_ERA + 1):
        era_budget = schedule.budget(B, H, (era - 1) * H + 1)
        running += H * era_budget
        eras.append({'era': era, 'budget': str(era_budget), 'created_in_era_at_most': str(H * era_budget),
                     'created_by_its_end': str(running)})
    if running != prrp.MINED_CEILING:
        raise AssertionError('the eras do not sum to the mined ceiling')

    budgets = [
        budget_json('era-1-first', B, H, 1, 'the first seeded epoch'),
        budget_json('era-1-last', B, H, H, 'the last epoch of the first era'),
        budget_json('era-2-first', B, H, H + 1, 'the first epoch of the second era: B halved once'),
        budget_json('era-2-last', B, H, 2 * H, ''),
        budget_json('era-3-first', B, H, 2 * H + 1, ''),
        budget_json('era-4-first', B, H, 3 * H + 1, ''),
        budget_json('era-5-first', B, H, 4 * H + 1, ''),
        budget_json('era-5-last', B, H, 5 * H, ''),
        budget_json('era-75-last', B, H, 75 * H, 'two base units'),
        budget_json('era-76-first', B, H, 75 * H + 1, 'one base unit'),
        budget_json('era-76-last', B, H, 76 * H, 'the last epoch that has a budget'),
        budget_json('era-77-first', B, H, 76 * H + 1, 'zero from the seventy-seventh era on'),
        budget_json('era-200', B, H, 199 * H + 7, 'a halving count far above the width of B'),
        budget_json('rehearsal-era-1-last', B, SHORT, SHORT, 'an era of 72 epochs, the throwaway rehearsal'),
        budget_json('rehearsal-era-2-first', B, SHORT, SHORT + 1, ''),
        budget_json('rehearsal-era-5-first', B, SHORT, 4 * SHORT + 1, ''),
        budget_json('rehearsal-era-76-last', B, SHORT, 76 * SHORT, ''),
        budget_json('rehearsal-era-77-first', B, SHORT, 76 * SHORT + 1, ''),
        budget_json('large-budget-era-76-last', LARGE, SHORT, 76 * SHORT, 'B = 2^200, not a deployment value'),
        budget_json('large-budget-era-77-first', LARGE, SHORT, 76 * SHORT + 1,
                    'B = 2^200: halving 76 times would leave 2^124, and the budget is zero all the same'),
    ]

    reported = [reported_json(H, seeded) for seeded in (0, 1, H - 1, H, H + 1, 2 * H, 2 * H + 1, 76 * H - 1,
                                                        76 * H, 76 * H + 1)]
    reported += [reported_json(SHORT, seeded) for seeded in (0, SHORT, SHORT + 1, 76 * SHORT, 76 * SHORT + 1)]

    ceilings = [
        ceiling_json('long-before-start', 0, 'time zero'),
        ceiling_json('one-second-before-start', T0 - 1, 'before t0 the ceiling is zero'),
        ceiling_json('at-start', T0, 'no whole window has elapsed'),
        ceiling_json('one-second-short-of-a-window', T0 + W - 1, ''),
        ceiling_json('one-window', T0 + W, 'the first slot'),
        ceiling_json('one-day', T0 + 86_400, '24 slots'),
        ceiling_json('one-second-short-of-the-first-halving', T0 + H * W - 1, '3,499 slots'),
        ceiling_json('slots-3499', T0 + (H - 1) * W, ''),
        ceiling_json('slots-3500', T0 + H * W, 'the whole first era'),
        ceiling_json('slots-3501', T0 + (H + 1) * W, 'one slot of the second era'),
        ceiling_json('slots-6999', T0 + (2 * H - 1) * W, ''),
        ceiling_json('slots-7000', T0 + 2 * H * W, 'two whole eras'),
        ceiling_json('slots-7001', T0 + (2 * H + 1) * W, 'one slot of the third era'),
        ceiling_json('slots-7001-and-a-half', T0 + (2 * H + 1) * W + W // 2, 'part of a window adds nothing'),
        ceiling_json('slots-265999', T0 + (76 * H - 1) * W, 'one base unit short of the mined ceiling'),
        ceiling_json('slots-266000', T0 + 76 * H * W, 'the end of the seventy-sixth era: the mined ceiling'),
        ceiling_json('slots-266001', T0 + (76 * H + 1) * W, 'later slots add nothing'),
        ceiling_json('a-thousand-years-on', T0 + 1000 * 365 * 86_400, ''),
        ceiling_json('rehearsal-slots-72', T0 + SHORT * W, 'an era of 72 slots', SHORT),
        ceiling_json('rehearsal-slots-73', T0 + (SHORT + 1) * W, '', SHORT),
        ceiling_json('rehearsal-slots-217', T0 + (3 * SHORT + 1) * W, 'one slot after the third halving', SHORT),
        ceiling_json('rehearsal-slots-5472', T0 + 76 * SHORT * W, 'everything the rehearsal can mine', SHORT),
        ceiling_json('rehearsal-slots-6000', T0 + 6000 * W, '', SHORT),
        ceiling_json('large-budget-slots-5473', T0 + (76 * SHORT + 1) * W,
                     'B = 2^200, not a deployment value: slots of the seventy-seventh era add nothing', SHORT, LARGE),
    ]

    rewards = [
        reward_json('first-era-1-claim', 1, 1, 'one verified claim takes the whole budget'),
        reward_json('first-era-10-claims', 1, 10, ''),
        reward_json('first-era-1000-claims', 1, 1000, '666 base units are never created'),
        reward_json('first-era-3-claims', 1, 3, 'two base units are never created'),
        reward_json('second-era-1000-claims', 2, 1000, ''),
        reward_json('era-67-1000-claims', 67, 1000, 'the budget is 564 base units, smaller than the count: every '
                    'claim is marked collected, the token is not called and nothing is created'),
        reward_json('era-76-2-claims', 76, 2, 'a budget of one base unit and two verified claims'),
        reward_json('era-76-1-claim', 76, 1, 'the last base unit'),
        reward_json('era-77-1-claim', 77, 1, 'a budget of zero'),
    ]

    # The entitlement list: seven artificial holders, listed out of address order.
    holders = [holder(index) for index in range(len(HELD))]
    holdings = {account: held * prrp.BASE_UNITS for account, held in zip(holders, HELD)}
    total = sum(holdings.values())
    ceiling = prrp.AIRDROP_CEILING
    amounts = dict(airdrop.entitlements(holdings, ceiling))
    rows = []
    for account in holders:
        rounded_down, remainder = divmod(ceiling * holdings[account], total)
        rows.append({'account': hx(account), 'held': str(holdings[account]), 'rounded_down': str(rounded_down),
                     'remainder': str(remainder), 'left_over_unit': amounts[account] - rounded_down,
                     'amount': str(amounts[account])})
    if sum(amounts.values()) != ceiling:
        raise AssertionError('the entitlements do not sum to the airdrop ceiling')

    seven = airdrop.build_tree(amounts.items())
    one = airdrop.build_tree([(holders[0], ceiling)])
    first, last = seven.entries[0], seven.entries[-1]
    first_proof, last_proof = seven.proof(0), seven.proof(len(seven.entries) - 1)

    # A path of 32 siblings. The siblings are arbitrary hashes: the contract fixes how a path is read, not what
    # stands beside it, and no list of 2^32 leaves is needed to exercise the longest path.
    deep_path = [sibling(index) for index in range(airdrop.MAX_PATH)]
    deep_position = 0xA500_0001
    deep_amount = 3 * prrp.BASE_UNITS
    deep_root = airdrop.root_from_path(holders[1], deep_amount, deep_position, deep_path)

    # A leaf presented as an inner node. After their prefix byte a leaf and an inner node are both 64 bytes, so a
    # tree whose builder placed these two children side by side has an inner node made of the same 64 bytes as
    # this account's leaf. Only the prefix byte keeps the account from claiming the amount.
    forged_account, forged_amount = holders[2], ceiling
    children = (airdrop.LABEL + forged_account, mining.word(forged_amount))
    forged_node = mining.inner_node(*children)
    forged_path = [airdrop.leaf(*first)]
    forged_root = mining.inner_node(forged_node, forged_path[0])
    if mining.keccak(airdrop.LEAF + children[0] + children[1]) != airdrop.leaf(forged_account, forged_amount):
        raise AssertionError('the two children are not the bytes of the leaf')

    accepted = [
        accepted_json('one-leaf', 'a root that is itself one leaf: empty path, position zero', one.root,
                      holders[0], ceiling, 0, []),
        accepted_json('seven-leaves-first', 'the lowest address of the tree of seven', seven.root, *first,
                      *first_proof),
        accepted_json('seven-leaves-last', 'the highest address of the tree of seven, carried up one level: two '
                      'siblings where the other leaves have three', seven.root, *last, *last_proof),
        accepted_json('path-of-32-siblings', 'the longest path, with arbitrary siblings; bits 0, 24, 26, 29 and 31 '
                      'of the position are set', deep_root, holders[1], deep_amount, deep_position, deep_path),
    ]
    refused = [
        refused_json('leaf-presented-as-inner-node', 'the root has an inner node whose two children are, byte for '
                     'byte, the label, this account and this amount; the claim would pass if leaves and inner nodes '
                     'were hashed with one prefix', forged_root, forged_account, forged_amount, 0, forged_path,
                     expect='path_does_not_reach_root', inner_node_children=[hx(c) for c in children],
                     inner_node=hx(forged_node)),
        refused_json('wrong-amount', 'a listed account asking for one base unit more', seven.root, first[0],
                     first[1] + 1, *first_proof, expect='path_does_not_reach_root'),
        refused_json('wrong-position', 'the right path read with the wrong position', seven.root, *first,
                     first_proof[0] ^ 1, first_proof[1], expect='path_does_not_reach_root'),
        refused_json('path-of-33-siblings', 'one sibling more than the longest path', deep_root, holders[1],
                     deep_amount, deep_position, deep_path + [sibling(32)], expect='path_too_long'),
        refused_json('position-not-below-two-to-the-path-length', 'a position of 8 with a path of three siblings',
                     seven.root, *first, 1 << len(first_proof[1]), first_proof[1], expect='position_out_of_range'),
    ]

    return {
        'format': FORMAT,
        'warning': 'ARTIFICIAL INPUTS. Every address, holding, sibling and time in this file was made up for it. '
                   'These vectors check that two implementations compute the same numbers and bytes. They say '
                   'nothing about the real airdrop list, the snapshot or any deployment, and nothing about the '
                   'real modulus, which this file does not use.',
        'specification': 'docs/specs/prrp/token-and-mining.md, sections 1.2, 1.3, 1.4, 3.3, 3.7 and 6',
        'description': 'docs/specs/prrp-emission-vectors/README.md',
        'first_part': 'docs/specs/perp-mining-vectors/vectors.json (format perp-mining-vectors-v1), unchanged',
        'encodings': 'every 0x string is bytes, most significant byte first; every amount of base units (B, budget, '
                     'ceiling, reward, uncreated, held, amount and the like) is a decimal string; times, counts, '
                     'places, eras, W, H and positions are JSON numbers, all below 2^53',
        'refusal_reasons': 'the names under "refused" are the reference model\'s own, not a contract\'s codes',
        'constants': {'base_units_per_prrp': str(prrp.BASE_UNITS), 'B': str(B), 'W': W, 'H': H,
                      'H_rehearsal': SHORT, 'last_era': schedule.LAST_ERA,
                      'mined_ceiling': str(prrp.MINED_CEILING),
                      'airdrop_ceiling': str(prrp.AIRDROP_CEILING),
                      'largest_supply': str(prrp.LARGEST_SUPPLY)},
        'eras': eras,
        'budgets': budgets,
        'reported_era': reported,
        'ceilings': ceilings,
        'rewards': rewards,
        'airdrop': {
            'label': airdrop.LABEL.decode('ascii'), 'label_bytes': hx(airdrop.LABEL), 'leaf_prefix': '0x00',
            'inner_prefix': '0x01', 'longest_path': airdrop.MAX_PATH,
            'entitlements': {
                'note': 'artificial holders in the order a snapshot might list them, not in address order; the '
                        'remainder is (ceiling x held) mod total_held, so the fractional remainder is remainder / '
                        'total_held',
                'ceiling': str(ceiling), 'total_held': str(total), 'holders': rows,
                'left_over': ceiling - sum(int(row['rounded_down']) for row in rows),
                'sum': str(sum(amounts.values()))},
            'trees': {
                'builder_note': 'leaves in ascending order of address; a last node without a partner goes up one '
                                'level unchanged. This is the reference model\'s builder, not a rule of the token',
                'one_leaf': tree_json(one),
                'seven_leaves': tree_json(seven)},
            'accepted': accepted,
            'refused': refused,
        },
    }


def render() -> bytes:
    return (json.dumps(build(), indent=1) + '\n').encode('ascii')
