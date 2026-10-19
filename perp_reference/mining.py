"""Every construction the PERP mining contract computes, written once in plain Python.

Source: docs/specs/prrp/token-and-mining.md, sections 2 and 3, and docs/specs/prrp/decentralized-operation.md,
sections 3.1 and 6.4. The byte-level description that goes with this file is docs/specs/perp-mining-vectors/README.md; where the two differ the description is the claim and
this file is the bug.

Values modulo N are Python integers. Hashes, addresses and anything a caller submits are bytes. A refusal raises
`Refused` with a short reason; the reasons are this model's own names, not refusal codes of any contract.
"""
from dataclasses import dataclass
from functools import cached_property

from Crypto.Hash import keccak as _keccak


VALUE_BYTES = 256          # a value modulo N in a hash or a submission
BASE_BLOCKS = 9            # 9 x 32 bytes = 2,304 bits
MAX_PATH = 24
MAX_HINT = 0xFFFF
DIRECT, ROOT = b'\x00', b'\x01'      # the kind byte of a record in the digest
LEAF, INNER = b'\x00', b'\x01'       # the prefix byte of a tree node


class Refused(ValueError):
    def __init__(self, reason):
        super().__init__(reason)
        self.reason = reason


def keccak(data: bytes) -> bytes:
    return _keccak.new(digest_bits=256, data=data).digest()


def word(number: int) -> bytes:
    """A whole number in a hash: 32 bytes, most significant byte first."""
    return number.to_bytes(32, 'big')


def value(number: int) -> bytes:
    """A value modulo N in a hash or a submission: exactly 256 bytes, most significant byte first."""
    return number.to_bytes(VALUE_BYTES, 'big')


def canonical(number: int, modulus: int) -> int:
    """x and N - x are one element; the smaller is its canonical form."""
    number %= modulus
    return min(number, modulus - number)


@dataclass(frozen=True)
class Mine:
    """The fixed values a hash or a check depends on. W, P and t0 enter no construction here; B enters no hash
    and bounds the tip of a proof."""
    chain_id: int
    address: bytes
    modulus: int
    squarings: int       # T
    rounds: int          # R
    # B, in the configured token's base units: the largest tip a proof may carry. A configuration supplies it;
    # without it a proof may carry no tip.
    first_budget: int | None = None

    def __post_init__(self):
        if self.first_budget is not None and not 0 < self.first_budget < 1 << 88:
            raise ValueError('B is positive and below 2^88')
        if len(self.address) != 20:
            raise ValueError('address is 20 bytes')
        if not 1 << 2047 <= self.modulus < 1 << 2048 or self.modulus % 2 == 0:
            raise ValueError('modulus is an odd 2,048-bit number')
        if not 0 < self.squarings < 1 << 256 or not 0 < self.rounds < 1 << 256:
            raise ValueError('T and R are positive 256-bit numbers')

    @cached_property
    def modulus_id(self) -> bytes:
        return keccak(value(self.modulus))

    @property
    def half(self) -> int:
        return (self.modulus - 1) // 2

    def tag(self, label: bytes) -> bytes:
        return label + word(self.chain_id) + self.address


# ---------------------------------------------------------------- epochs: digest and seed

def initial_digest(mine: Mine, epoch: int) -> bytes:
    return keccak(mine.tag(b'PERP-digest') + word(epoch))


def extend_digest(digest: bytes, kind: bytes, record: bytes) -> bytes:
    if kind not in (DIRECT, ROOT) or len(digest) != 32 or len(record) != 32:
        raise ValueError('digest and record are 32 bytes, kind is 0x00 or 0x01')
    return keccak(digest + kind + record)


def seed_input(mine: Mine, epoch: int, prev_seed: bytes, prev_digest: bytes, block_hash: bytes) -> bytes:
    if not len(prev_seed) == len(prev_digest) == len(block_hash) == 32:
        raise ValueError('seed, digest and block hash are 32 bytes')
    if block_hash == bytes(32):
        raise Refused('block_hash_zero')
    return mine.tag(b'PERP-seed') + word(epoch) + prev_seed + prev_digest + block_hash


def seed(mine: Mine, epoch: int, prev_seed: bytes, prev_digest: bytes, block_hash: bytes) -> bytes:
    return keccak(seed_input(mine, epoch, prev_seed, prev_digest, block_hash))


def first_seed(mine: Mine, block_hash: bytes, epoch: int = 1) -> bytes:
    """The seed of an epoch when no earlier epoch has one: previous seed zero, previous digest that of epoch 0."""
    return seed(mine, epoch, bytes(32), initial_digest(mine, 0), block_hash)


# ---------------------------------------------------------------- the base and the result

@dataclass(frozen=True)
class BaseSteps:
    input: bytes         # what is hashed to give `hash`
    hash: bytes          # h
    blocks: tuple        # nine 32-byte blocks, block 0 first
    wide: int            # the 288 bytes read as one number
    reduced: int         # wide mod N
    squared: int         # reduced squared mod N
    base: int            # g, canonical


def base_steps(mine: Mine, epoch: int, epoch_seed: bytes, recipient: bytes) -> BaseSteps:
    if len(epoch_seed) != 32 or len(recipient) != 20:
        raise ValueError('seed is 32 bytes, recipient is 20 bytes')
    data = (mine.tag(b'PERP-base') + mine.modulus_id + word(epoch) + epoch_seed + word(mine.squarings)
            + recipient)
    h = keccak(data)
    blocks = tuple(keccak(h + word(i)) for i in range(BASE_BLOCKS))
    wide = int.from_bytes(b''.join(blocks), 'big')
    reduced = wide % mine.modulus
    squared = reduced * reduced % mine.modulus
    g = canonical(squared, mine.modulus)
    if g in (0, 1):
        raise Refused('base_zero_or_one')
    return BaseSteps(data, h, blocks, wide, reduced, squared, g)


def base(mine: Mine, epoch: int, epoch_seed: bytes, recipient: bytes) -> int:
    return base_steps(mine, epoch, epoch_seed, recipient).base


def evaluate(mine: Mine, g: int) -> int:
    """The delay computation: g squared T times modulo N, in canonical form. Sequential; no shortcut."""
    y = g
    for _ in range(mine.squarings):
        y = y * y % mine.modulus
    return canonical(y, mine.modulus)


# ---------------------------------------------------------------- commitment, tree and records

def work_fingerprint_input(mine: Mine, epoch: int, recipient: bytes, y: int) -> bytes:
    if len(recipient) != 20:
        raise ValueError('recipient is 20 bytes')
    if not 1 < y <= mine.half:
        raise Refused('result_out_of_range')
    return mine.tag(b'PERP-commit') + word(epoch) + recipient + value(y)


def work_fingerprint(mine: Mine, epoch: int, recipient: bytes, y: int) -> bytes:
    """w: what binds a result to its epoch and recipient. Until the tip terms were added this hash was itself the
    commitment, and its bytes are unchanged. A miner gives it to nobody before the commitment deadline."""
    return keccak(work_fingerprint_input(mine, epoch, recipient, y))


def commitment_input(w: bytes, tip: int, payee: bytes) -> bytes:
    """92 bytes: the label, w, the tip in the token's base units and the payee. No tip is a tip of zero with the zero
    address; the zero address with a tip above zero means whoever submits the proof."""
    if len(w) != 32 or len(payee) != 20:
        raise ValueError('the work fingerprint is 32 bytes, the payee is 20 bytes')
    if not 0 <= tip < 1 << 256:
        raise ValueError('a tip is a whole number that fits 32 bytes')
    return b'PRRP-tip' + w + word(tip) + payee


def commitment(w: bytes, tip: int, payee: bytes) -> bytes:
    """c: the value a miner records, directly or as a leaf. Any tip that fits 32 bytes gives a commitment; one
    above B can be recorded and never proven, because `check_proof` refuses it."""
    return keccak(commitment_input(w, tip, payee))


def leaf_node(c: bytes) -> bytes:
    return keccak(LEAF + c)


def inner_node(left: bytes, right: bytes) -> bytes:
    return keccak(INNER + left + right)


def root_from_path(c: bytes, position: int, path) -> bytes:
    """The root a commitment reaches by its position and its path of sibling hashes, leaf upward."""
    if len(c) != 32:
        raise Refused('commitment_length')
    if len(path) > MAX_PATH:
        raise Refused('path_too_long')
    if not 0 <= position < 1 << len(path):
        raise Refused('position_out_of_range')
    node = leaf_node(c)
    for level, sibling in enumerate(path):
        if len(sibling) != 32:
            raise Refused('sibling_length')
        node = inner_node(sibling, node) if position >> level & 1 else inner_node(node, sibling)
    return node


@dataclass(frozen=True)
class Tree:
    """A tree an aggregator might build over 2^k commitments. How a tree is built is the aggregator's business;
    this builder exists to give `root_from_path` something to read."""
    levels: tuple        # levels[0] are the leaf hashes in the order given; levels[-1] is (root,)
    order: str

    @property
    def root(self) -> bytes:
        return self.levels[-1][0]

    def proof(self, index: int):
        position, path = 0, []
        for level, nodes in enumerate(self.levels[:-1]):
            held, sibling = nodes[index], nodes[index ^ 1]
            on_right = held > sibling if self.order == 'size' else bool(index & 1)
            position |= on_right << level
            path.append(sibling)
            index >>= 1
        return position, path


def build_tree(commitments, order: str = 'position') -> Tree:
    if order not in ('position', 'size'):
        raise ValueError('order is position or size')
    count = len(commitments)
    if count == 0 or count & (count - 1) or count > 1 << MAX_PATH:
        raise ValueError('this builder takes 2^k commitments, k from 0 to 24')
    nodes = tuple(leaf_node(c) for c in commitments)
    if order == 'size' and len(set(nodes)) != count:
        raise ValueError('a tree ordered by size cannot place two equal nodes')
    levels = [nodes]
    while len(nodes) > 1:
        pairs = zip(nodes[::2], nodes[1::2])
        if order == 'size':
            pairs = (sorted(pair) for pair in pairs)
        nodes = tuple(inner_node(left, right) for left, right in pairs)
        levels.append(nodes)
    return Tree(tuple(levels), order)


PADDING = bytes(32)        # used as a node as it is; a leaf is always a hash, so no commitment can stand in its place


def leaves_tree(commitments) -> Tree:
    """The tree `recordLeaves` computes, which is fixed by the contract: leaf i is the leaf hash of commitment i,
    the row is extended with 32 zero bytes up to the next power of two, and neighbours are paired left to right.
    The position of commitment i is i."""
    count = len(commitments)
    if not 1 <= count <= 1 << MAX_PATH:
        raise ValueError('a list of leaves holds from 1 to 2^24 commitments')
    if any(len(c) != 32 for c in commitments):
        raise ValueError('a commitment is 32 bytes')
    width = 1
    while width < count:
        width *= 2
    nodes = tuple(leaf_node(c) for c in commitments) + (PADDING,) * (width - count)
    levels = [nodes]
    while len(nodes) > 1:
        nodes = tuple(inner_node(left, right) for left, right in zip(nodes[::2], nodes[1::2]))
        levels.append(nodes)
    return Tree(tuple(levels), 'position')


def leaves_root(commitments) -> bytes:
    return leaves_tree(commitments).root


class Records:
    """What one epoch has recorded: direct commitments, roots and the running digest."""

    def __init__(self, mine: Mine, epoch: int):
        self.digest = initial_digest(mine, epoch)
        self._seen = set()

    def _record(self, kind: bytes, record: bytes) -> bool:
        if len(record) != 32:
            raise ValueError('a commitment or a root is 32 bytes')
        if (kind, record) in self._seen:
            return False
        self._seen.add((kind, record))
        self.digest = extend_digest(self.digest, kind, record)
        return True

    def record_direct(self, c: bytes) -> bool:
        return self._record(DIRECT, c)

    def record_root(self, root: bytes) -> bool:
        return self._record(ROOT, root)

    def has_direct(self, c: bytes) -> bool:
        return (DIRECT, c) in self._seen

    def has_root(self, root: bytes) -> bool:
        return (ROOT, root) in self._seen


# ---------------------------------------------------------------- the candidate prime and its test

def prime_input(mine: Mine, epoch: int, epoch_seed: bytes, recipient: bytes, g: int, y: int, hint: int) -> bytes:
    if len(epoch_seed) != 32 or len(recipient) != 20:
        raise ValueError('seed is 32 bytes, recipient is 20 bytes')
    if not 0 <= hint <= MAX_HINT:
        raise Refused('hint_out_of_range')
    return (mine.tag(b'PERP-prime') + mine.modulus_id + word(epoch) + epoch_seed + word(mine.squarings)
            + recipient + value(g) + value(y) + hint.to_bytes(2, 'big'))


def force_bits(number: int) -> int:
    """Top bit and the two lowest bits set: between 2^255 and 2^256, and 3 modulo 4."""
    return number | 1 << 255 | 3


def candidate_prime(mine: Mine, epoch: int, epoch_seed: bytes, recipient: bytes, g: int, y: int,
                    hint: int) -> int:
    data = prime_input(mine, epoch, epoch_seed, recipient, g, y, hint)
    return force_bits(int.from_bytes(keccak(data), 'big'))


@dataclass(frozen=True)
class TestValueSteps:
    hashes: tuple        # the two hashes, last field 0x00 first
    wide: int            # U: the 64 bytes read as one 512-bit number
    value: int           # 2 + (U mod (l - 3))


def test_value_steps(ell: int, round_number: int) -> TestValueSteps:
    if ell >> 255 != 1 or ell & 3 != 3:
        raise ValueError('a candidate has its top bit and its two lowest bits set')
    prefix = b'PERP-mr' + word(ell) + word(round_number)
    hashes = (keccak(prefix + b'\x00'), keccak(prefix + b'\x01'))
    wide = int.from_bytes(hashes[0] + hashes[1], 'big')
    return TestValueSteps(hashes, wide, 2 + wide % (ell - 3))


def passes_primality(ell: int, rounds: int) -> bool:
    """R rounds, each one check: the test value raised to d = (l - 1) / 2 modulo l is 1 or l - 1."""
    d = (ell - 1) // 2
    for round_number in range(rounds):
        if pow(test_value_steps(ell, round_number).value, d, ell) not in (1, ell - 1):
            return False
    return True


def find_hint(mine: Mine, epoch: int, epoch_seed: bytes, recipient: bytes, g: int, y: int, start: int = 0) -> int:
    """The first hint at or after `start` whose candidate passes. Any passing hint is as good as another."""
    for hint in range(start, MAX_HINT + 1):
        if passes_primality(candidate_prime(mine, epoch, epoch_seed, recipient, g, y, hint), mine.rounds):
            return hint
    raise Refused('no_hint_passes')


# ---------------------------------------------------------------- the proof and its check

@dataclass(frozen=True)
class Proof:
    base: int            # g
    result: int          # y, canonical
    hint: int            # j
    prime: int           # l
    raw_proof: int       # g^floor(2^T / l) mod N, before the canonical form is taken
    proof: int           # pi, canonical: what is submitted


def quotient_power(mine: Mine, g: int, ell: int) -> int:
    """g^floor(2^T / l) mod N by long division as the squarings go: T squarings, about T/2 multiplications."""
    power, remainder = 1, 1
    for _ in range(mine.squarings):
        power = power * power % mine.modulus
        remainder <<= 1
        if remainder >= ell:
            remainder -= ell
            power = power * g % mine.modulus
    return power


def finish_proof(mine: Mine, g: int, y: int, hint: int, ell: int, raw: int) -> Proof:
    return Proof(g, y, hint, ell, raw, canonical(raw, mine.modulus))


def prove(mine: Mine, epoch: int, epoch_seed: bytes, recipient: bytes, hint_from: int = 0) -> Proof:
    """What an honest miner does, by the sequential work alone."""
    g = base(mine, epoch, epoch_seed, recipient)
    y = evaluate(mine, g)
    hint = find_hint(mine, epoch, epoch_seed, recipient, g, y, hint_from)
    ell = candidate_prime(mine, epoch, epoch_seed, recipient, g, y, hint)
    return finish_proof(mine, g, y, hint, ell, quotient_power(mine, g, ell))


@dataclass(frozen=True)
class Checked:
    fingerprint: bytes   # w
    commitment: bytes    # c: the value whose record was looked for
    base: int            # g
    prime: int           # l
    q: int               # 2^T mod l
    a: int               # pi^l mod N
    b: int               # g^q mod N
    z: int               # a * b mod N: equal to y or to N - y


def _check(mine, epoch, epoch_seed, records, recipient, y, proof, hint, terms, root, position, path) -> Checked:
    """Steps 2 to 9 after the tip. `terms` turns the work fingerprint into the value that must be on record."""
    if len(y) != VALUE_BYTES:
        raise Refused('result_length')
    if len(proof) != VALUE_BYTES:
        raise Refused('proof_length')
    y_number, pi = int.from_bytes(y, 'big'), int.from_bytes(proof, 'big')
    if not 1 < y_number <= mine.half:
        raise Refused('result_out_of_range')
    if not 1 <= pi <= mine.half:
        raise Refused('proof_out_of_range')

    w = work_fingerprint(mine, epoch, recipient, y_number)
    c = terms(w)
    if root is None:
        if not records.has_direct(c):
            raise Refused('commitment_not_recorded')
    else:
        if not records.has_root(root):
            raise Refused('root_not_recorded')
        if root_from_path(c, position, path) != root:
            raise Refused('path_does_not_reach_root')

    g = base(mine, epoch, epoch_seed, recipient)
    ell = candidate_prime(mine, epoch, epoch_seed, recipient, g, y_number, hint)
    if not passes_primality(ell, mine.rounds):
        raise Refused('candidate_not_prime')
    q = pow(2, mine.squarings, ell)
    a = pow(pi, ell, mine.modulus)
    b = pow(g, q, mine.modulus)
    z = a * b % mine.modulus
    if z not in (y_number, mine.modulus - y_number):
        raise Refused('equation_not_satisfied')
    return Checked(w, c, g, ell, q, a, b, z)


def check_proof(mine: Mine, epoch: int, epoch_seed: bytes, records: Records, recipient: bytes, y: bytes,
                proof: bytes, hint: int, tip: int, payee: bytes, root: bytes = None, position: int = None,
                path=None, *, submitter: bytes = None, tip_authorization: bytes = b'') -> Checked:
    """Proof steps 2 to 9. Steps 1 and 10 (the window, one claim per recipient, the stored claim, the count) are
    contract state.

    Refuses on the first failure, in the specification's order: the tip first. `y` and `proof` are the submitted
    bytes; `tip` and `payee` are the terms the commitment was made with.
    """
    if len(payee) != 20:
        raise ValueError('payee is 20 bytes')
    if not 0 <= tip < 1 << 256:
        raise ValueError('a tip is a whole number that fits 32 bytes')
    if tip and mine.first_budget is None:
        raise ValueError("a tip is checked against the mine's first budget, which this model was not given")
    if tip and tip > mine.first_budget:
        raise Refused('tip_above_maximum')
    from .mining_tip import authorized
    if not authorized(mine.chain_id, mine.address, epoch, tip, payee, recipient, submitter, tip_authorization):
        raise Refused('tip_not_authorized')
    return _check(mine, epoch, epoch_seed, records, recipient, y, proof, hint,
                  lambda w: commitment(w, tip, payee), root, position, path)


def check_proof_before_tip_terms(mine: Mine, epoch: int, epoch_seed: bytes, records: Records, recipient: bytes,
                                 y: bytes, proof: bytes, hint: int, root: bytes = None, position: int = None,
                                 path=None) -> Checked:
    """The check as it stood when the work fingerprint was itself the recorded value: step 3 looks for w.

    No mine performs this check. It is kept so that the first vector file, whose records and trees are of work
    fingerprints, is still built and replayed byte for byte; `check_proof` is the rule.
    """
    return _check(mine, epoch, epoch_seed, records, recipient, y, proof, hint, lambda w: w, root, position, path)
