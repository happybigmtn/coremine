"""The mine's interface as the EVM programs speak it, declared once (docs/specs/prrp/interfaces.md).

The miners (`perp_miner/mine_epoch.py`, `keep_mining.py`, `mine_through_aggregator.py`) and the aggregator
(`perp_services/aggregator.py`) all speak to one contract. What they must agree on is here: the interface version
they were built for, the states and steps `latest()` reports, the events they read from receipts and logs, the
refusals by the codes of section 4, and the reads they make, each as `(signature, argument types, arguments,
return types)`, the form every program's comparison of endpoints answers.

It reads nothing and sends nothing.
"""
from eth_utils import keccak

INTERFACE_VERSION = 2      # the mine's interface version these programs were built for

# The mine's states and the steps of advance, as `latest()` reports them.
NOT_STARTED, SEED_PENDING, WORK_WINDOW, PROOF_WINDOW, FINAL, VOID = range(6)
STATES = ('not_started', 'seed_pending', 'work_window', 'proof_window', 'final', 'void')
NOTHING, FIX_SEED, START_EPOCH = range(3)
DUE = ('nothing', 'fix_seed', 'start_epoch')

# The claim states of `claim(uint256,address)`.
NO_CLAIM, VERIFIED, COLLECTED_CLAIM = range(3)

LATEST = ['uint256', 'bytes32', 'uint256', 'uint256', 'uint256', 'uint8', 'uint8']
EPOCH = ['uint64', 'uint64', 'uint256', 'uint256', 'bytes32', 'bytes32', 'bytes32', 'bytes32', 'uint256', 'uint256']
CLAIM = ['uint8', 'uint256', 'address']
PROOF = '(uint256,address,bytes,bytes,uint16,uint256,address,bool,bytes32,uint256,bytes32[],bytes)'
NOT_UNDER_A_ROOT = (False, bytes(32), 0, [])     # how a proof names a commitment recorded directly


def selector(signature):
    return keccak(text=signature)[:4]


# The events the programs read, by their first topic.
EVENT_SIGNATURES = (
    'EpochStarted(uint256,uint256,uint256,uint256,uint256)',
    'Collected(uint256,address,uint256,uint256,address,address)',
    'LeavesRecorded(uint256,bytes32,bytes32[])',
    'RootRecorded(uint256,bytes32,bytes32)',
    'ProofSkipped(uint256,address,uint256,bytes4)',
    'CollectionSkipped(uint256,address,uint256,bytes4)',
)
EPOCH_STARTED, COLLECTED, LEAVES_RECORDED, ROOT_RECORDED, PROOF_SKIPPED, COLLECTION_SKIPPED = (
    keccak(text=signature) for signature in EVENT_SIGNATURES)

# The mine's refusals by the code of interfaces.md, section 4.
REFUSAL_SIGNATURES = {
    'WorkWindowClosed(uint256,uint256)': 'work_window_closed',
    'SeedNotAvailable(uint256)': 'seed_not_available',
    'EpochNotStarted(uint256)': 'seed_not_available',
    'EpochVoid(uint256)': 'epoch_void',
    'ClaimAlreadyVerified(uint256,address)': 'already_verified',
    'NotInProofWindow(uint256,uint8)': 'outside_proof_window',
    'TipAboveMaximum(uint256,uint256)': 'tip_above_maximum',
    'TipNotAuthorized()': 'tip_not_authorized',
    'CommitmentMissing(uint256,bytes32)': 'commitment_missing',
    'ResultNot256Bytes(uint256)': 'proof_invalid',
    'ProofValueNot256Bytes(uint256)': 'proof_invalid',
    'ResultOutOfRange()': 'proof_invalid',
    'ProofValueOutOfRange()': 'proof_invalid',
    'BaseZeroOrOne()': 'proof_invalid',
    'CandidateNotPrime(uint256)': 'proof_invalid',
    'ProofEquationNotSatisfied()': 'proof_invalid',
}
# The reasons an item of a `mine` call is skipped: a refusal, or one of these.
SKIP_SIGNATURES = {
    'EpochNotFinal(uint256,uint8)': 'epoch_not_final',
    'NoVerifiedClaim(uint256,address)': 'no_verified_claim',
    'AlreadyCollected(uint256,address)': 'already_collected',
    'ItemGasBelowMinimum()': 'item_gas_below_minimum',
}
REFUSALS = {selector(signature): code for signature, code in REFUSAL_SIGNATURES.items()}
SKIPS = REFUSALS | {selector(signature): code for signature, code in SKIP_SIGNATURES.items()}


# ---------------------------------------------------------------------- the tree of recordLeaves

def leaf_path(commitments, position):
    """The path of the commitment at `position` in the tree `recordLeaves` computes (token-and-mining.md,
    section 3.5): leaf i is hash(0x00 ‖ commitment i), the row is extended with 32 zero bytes up to the next
    power of two, and neighbours are paired left to right with hash(0x01 ‖ left ‖ right)."""
    row = [keccak(b'\x00' + commitment) for commitment in commitments]
    width = 1
    while width < len(row):
        width *= 2
    row += [bytes(32)] * (width - len(row))
    path = []
    while len(row) > 1:
        path.append(row[position ^ 1])
        row = [keccak(b'\x01' + left + right) for left, right in zip(row[::2], row[1::2])]
        position >>= 1
    return path


def root_of(commitment, position, path):
    """The root a commitment reaches by its position and path, as the mine reads them."""
    node = keccak(b'\x00' + commitment)
    for level, sibling in enumerate(path):
        node = keccak(b'\x01' + (sibling + node if position >> level & 1 else node + sibling))
    return node


# ---------------------------------------------------------------------- reads

def latest():
    return ('latest()', [], [], LATEST)


def latest_fields(answer):
    """The decoded answer of `latest()` by name; the seed as its 32 bytes."""
    number, seed, start, commit_deadline, proof_deadline, state, due = answer
    return dict(number=number, seed=seed, start=start, commit_deadline=commit_deadline,
                proof_deadline=proof_deadline, state=state, due=due)


def epoch(number):
    """`epoch(number)`: the starting block is its first value and the seed its seventh."""
    return ('epoch(uint256)', ['uint256'], [number], EPOCH)


def claim(number, recipient):
    """`claim(number, recipient)`: (NO_CLAIM, VERIFIED or COLLECTED_CLAIM, the tip, whom it was paid to)."""
    return ('claim(uint256,address)', ['uint256', 'address'], [number, recipient], CLAIM)


def commitment_recorded(number, commitment):
    return ('commitmentRecorded(uint256,bytes32)', ['uint256', 'bytes32'], [number, commitment], ['bool'])


def reward_of(number):
    """`rewardOf(number)`: (whether the epoch is final, its reward)."""
    return ('rewardOf(uint256)', ['uint256'], [number], ['bool', 'uint256'])


def balance_of(token, holder):
    """The token's `balanceOf(holder)`, a read of the token contract rather than the mine."""
    return ('balanceOf(address)', ['address'], [holder], ['uint256'], token)
