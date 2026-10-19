#!/usr/bin/env python3
"""Artificial airdrop lists for the token's contract tests, built by the reference model.

The published vectors (docs/specs/prrp-emission-vectors/vectors.json) hold lists whose entitlements sum to the
airdrop ceiling exactly, as every real list must. The token's contract tests also need lists no honest tool would
publish: ones whose entitlements sum to more than the ceiling, to show that the token refuses the claim that would
cross it, and a claim whose path of 33 siblings does reach its root, to show that the token refuses it for its
length alone. This script writes them, with each leaf's position and path, to
contracts/perp/test/fixtures/prrp_airdrop_test_lists.json.

Every account and amount here is made up. The file says nothing about the real airdrop list or any deployment.

    python -B scripts/perp_airdrop_test_lists.py check     # rebuild in memory, compare byte for byte; exit 1 if different
    python -B scripts/perp_airdrop_test_lists.py write
"""
import json
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
sys.path.insert(0, str(ROOT))

from perp_reference import airdrop, mining, schedule  # noqa: E402
from coremine.configurations import prrp  # noqa: E402

FIXTURE = ROOT / 'contracts' / 'perp' / 'test' / 'fixtures' / 'prrp_airdrop_test_lists.json'
FORMAT = 'prrp-airdrop-test-lists-v1'
WARNING = ('TEST ONLY. Every account and amount is artificial. These lists are deliberately invalid: their '
           'entitlements sum to more than the airdrop ceiling, and the claim has a path longer than the rule allows.')


def _account(number: int) -> bytes:
    return (0xA1D0000000000000000000000000000000000000 + number).to_bytes(20, 'big')


def _list(note: str, amounts) -> dict:
    tree = airdrop.build_tree((_account(index + 1), amount) for index, amount in enumerate(amounts))
    leaves = []
    for index, (account, amount) in enumerate(tree.entries):
        position, path = tree.proof(index)
        airdrop.check_claim(tree.root, account, amount, position, path)
        leaves.append({'account': '0x' + account.hex(), 'amount': str(amount), 'position': position,
                       'path': ['0x' + sibling.hex() for sibling in path]})
    return {'note': note, 'root': '0x' + tree.root.hex(), 'sum': str(sum(amounts)), 'leaves': leaves}


def _path_of_33() -> dict:
    """A leaf whose 33 siblings do reach the stated root, hashed here without the model's limit of 32, which
    `root_from_path` would refuse. A token built with this root can refuse the claim only by its path length."""
    account, amount, position = _account(33), 3 * 10**18, 0x1A5000001
    path = [mining.keccak(b'prrp-airdrop-test-sibling' + bytes([level])) for level in range(33)]
    node = airdrop.leaf(account, amount)
    for level, sibling in enumerate(path):
        node = mining.inner_node(sibling, node) if position >> level & 1 else mining.inner_node(node, sibling)
    return {'note': 'a path of 33 siblings that reaches its root; refused only because it is too long',
            'root': '0x' + node.hex(), 'account': '0x' + account.hex(), 'amount': str(amount),
            'position': position, 'path': ['0x' + sibling.hex() for sibling in path]}


def build() -> dict:
    ceiling = prrp.AIRDROP_CEILING
    return {
        'claims': {'path_of_33_reaching_its_root': _path_of_33()},
        'format': FORMAT,
        'warning': WARNING,
        'ceiling': str(ceiling),
        'lists': {
            'one_unit_over': _list(
                'three leaves of ceiling - 3, 3 and 1 base units: the first two reach the ceiling exactly, and '
                'whichever leaf is claimed last would cross it', [ceiling - 3, 3, 1]),
            'one_leaf_over': _list('one leaf of one base unit more than the ceiling', [ceiling + 1]),
            'largest_amount': _list(
                'a leaf of one base unit and a leaf of the largest amount a leaf can state, 2^256 - 1: added to '
                'a counter above zero it does not fit in 256 bits', [1, (1 << 256) - 1]),
        },
    }


def render() -> str:
    return json.dumps(build(), indent=2) + '\n'


def main(argv=None) -> int:
    argv = sys.argv[1:] if argv is None else argv
    if argv == ['write']:
        FIXTURE.write_text(render())
        print(json.dumps({'written': str(FIXTURE.relative_to(ROOT))}))
        return 0
    if argv == ['check']:
        same = FIXTURE.exists() and FIXTURE.read_text() == render()
        print(json.dumps({'file': str(FIXTURE.relative_to(ROOT)), 'reproduced': same}))
        return 0 if same else 1
    print(__doc__, file=sys.stderr)
    return 2


if __name__ == '__main__':
    sys.exit(main())
