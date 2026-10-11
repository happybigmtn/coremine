"""The airdrop tree and the rounding of entitlements, in plain Python.

Source: docs/specs/prrp/token-and-mining.md, section 1.4. The description that goes with this file is
docs/specs/prrp-emission-vectors/README.md; where the two differ the description is the claim and this file is
the bug.

The specification fixes the leaf, the inner node and how a position and a path are read. It does not fix how a tree
is built over a list. `build_tree` is this model's own builder (leaves in ascending order of address, an unpaired
node carried up unchanged) and the description says so.

This file models the tree only. Who has claimed, the time, the era and the running total are the token's state.
"""
from dataclasses import dataclass

from .mining import Refused, inner_node, keccak, word

LABEL = b'PRRP-airdrop'
LEAF = b'\x00'
MAX_PATH = 32


def leaf_input(account: bytes, amount: int) -> bytes:
    """0x00, the label, the account as 20 bytes and the amount as 32 bytes: 65 bytes."""
    if len(account) != 20:
        raise Refused('account_length')
    if not 0 <= amount < 1 << 256:
        raise Refused('amount_out_of_range')
    return LEAF + LABEL + account + word(amount)


def leaf(account: bytes, amount: int) -> bytes:
    return keccak(leaf_input(account, amount))


def root_from_path(account: bytes, amount: int, position: int, path) -> bytes:
    """The root an entitlement reaches by its position and its path of sibling hashes, leaf upward."""
    node = leaf(account, amount)
    if len(path) > MAX_PATH:
        raise Refused('path_too_long')
    if not 0 <= position < 1 << len(path):
        raise Refused('position_out_of_range')
    for level, sibling in enumerate(path):
        if len(sibling) != 32:
            raise Refused('sibling_length')
        node = inner_node(sibling, node) if position >> level & 1 else inner_node(node, sibling)
    return node


def check_claim(root: bytes, account: bytes, amount: int, position: int, path) -> None:
    """The tree check of a claim: the leaf of this account and amount is under the root by this position and path."""
    if root_from_path(account, amount, position, path) != root:
        raise Refused('path_does_not_reach_root')


@dataclass(frozen=True)
class Tree:
    entries: tuple       # (account, amount) in ascending order of account
    levels: tuple        # levels[0] are the leaf hashes in that order; levels[-1] is (root,)

    @property
    def root(self) -> bytes:
        return self.levels[-1][0]

    def proof(self, index: int):
        """The position and path of the leaf at `index`. A level at which the node is carried up adds no sibling,
        so paths in one tree differ in length and the position has one bit per sibling."""
        position, path = 0, []
        for nodes in self.levels[:-1]:
            if index ^ 1 < len(nodes):
                position |= (index & 1) << len(path)
                path.append(nodes[index ^ 1])
            index >>= 1
        return position, path


def build_tree(entries) -> Tree:
    """This model's builder: one leaf for each address, in ascending order of address; each level pairs its nodes
    from the left, and a last node without a partner goes up to the next level unchanged."""
    ordered = tuple(sorted((bytes(account), amount) for account, amount in entries))
    if not ordered:
        raise ValueError('a tree has at least one leaf')
    if len({account for account, _ in ordered}) != len(ordered):
        raise ValueError('an address has one leaf')
    if any(amount < 1 for _, amount in ordered):
        raise ValueError('an entitlement of nothing has no leaf')
    nodes = tuple(leaf(account, amount) for account, amount in ordered)
    levels = [nodes]
    while len(nodes) > 1:
        paired = tuple(inner_node(left, right) for left, right in zip(nodes[::2], nodes[1::2]))
        nodes = paired + nodes[len(nodes) - 1:] if len(nodes) & 1 else paired
        levels.append(nodes)
    return Tree(ordered, tuple(levels))


def entitlements(holdings, ceiling: int):
    """Shares of `ceiling` in proportion to what each address held, summing to it exactly: each share is rounded
    down to a base unit, and the units left over go one each to the largest fractional remainders, ties broken by
    ascending address. Returns (account, amount) in ascending order of account."""
    total = sum(holdings.values())
    if not holdings or any(len(account) != 20 or held < 1 for account, held in holdings.items()):
        raise ValueError('every holder is a 20-byte address with a holding above zero')
    shares = {account: divmod(ceiling * held, total) for account, held in holdings.items()}
    leftover = ceiling - sum(whole for whole, _ in shares.values())
    favoured = set(sorted(shares, key=lambda account: (-shares[account][1], account))[:leftover])
    return [(account, shares[account][0] + (account in favoured)) for account in sorted(shares)]
