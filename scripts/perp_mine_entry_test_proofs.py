#!/usr/bin/env python3
"""Proofs for a second epoch, for the tests of the mining contract's `mine` entry point (ticket 202).

One `mine` call carries a collection for an epoch that is final, a proof for the epoch after it and a commitment
for the epoch after that. The other proof fixtures (scripts/perp_collection_test_proofs.py and
scripts/perp_many_items_gas_test_proofs.py) hold proofs for one epoch only, epoch 2 of the mine the published
vectors use. A test of `mine` needs claims in epoch 2 to collect and proofs for epoch 3 to submit.

The seed of epoch 3 depends on everything recorded in epoch 2, so this file fixes that history and a test replays
it: epoch 1 as the published vectors record it, epoch 2 with the published seed, then the commitments listed here
recorded directly in epoch 2, in order, and nothing else, and epoch 3 started in a block with the hash given here.
Commitment `i` of epoch 2 is the one a miner forms from work fingerprint `i` of the earlier fixture, a relay tip
of 20 PRRP and the payee `0x9A7EE00000 + i`.

Two histories are written, one for each mine the tests build:

- `short`: computations of 16 squarings with 8 primality rounds. Epoch 2 holds the first four claims of the
  collection fixture; four proofs for epoch 3.
- `full`: computations of 1,000 squarings with 64 primality rounds, both exponents of every proof with all 256
  bits, for the gas record. Epoch 2 holds the first fifty claims of the gas fixture; two proofs for epoch 3.

The file holds each recipient's result, proof value, hint and work fingerprint; a test forms a commitment from the
fingerprint with the tip and the payee it wants.

TEST MODULUS. Its factors are public. Nothing here says anything about the real modulus, the real workload or
the setup assumption, and a computation of 16 or of 1,000 squarings is no work at all.

    python -B scripts/perp_mine_entry_test_proofs.py check     # rebuild in memory, compare byte for byte; exit 1 if different
    python -B scripts/perp_mine_entry_test_proofs.py write
"""
import json
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
sys.path.insert(0, str(ROOT))

from perp_reference import mining, vectors  # noqa: E402

FIXTURES = ROOT / 'contracts' / 'perp' / 'test' / 'fixtures'
FIXTURE = FIXTURES / 'prrp_mine_entry_test_proofs.json'
TIP_VECTORS = vectors.DIRECTORY / 'tip-vectors.json'
FORMAT = 'prrp-mine-entry-test-proofs-v1'
WARNING = ('TEST ONLY. TEST MODULUS, whose factors are public. Computations of 16 and of 1,000 squarings: no work '
           'at all. These proofs exist so that a test can submit a proof for the epoch after one whose rewards it '
           'collects.')
EPOCH = 3
TIP = 20 * 10 ** 18
PAYEE_BASE = 0x9A7EE00000
BLOCK_HASH = mining.keccak(b'prrp mine entry test proofs: the starting block of epoch 3')
EXPONENT_BITS = 256
HISTORIES = (
    # name, squarings, rounds, fixture of the epoch 2 claims, claims of epoch 2, proofs for epoch 3, full exponents
    ('short', 16, 8, 'prrp_collection_test_proofs.json', 4, 4, False),
    ('full', 1000, 64, 'prrp_many_items_gas_test_proofs.json', 50, 2, True),
)


def recipient(index: int) -> bytes:
    return (0x202E9C0300000000000000000000000000000000 + index + 1).to_bytes(20, 'big')


def payee(index: int) -> bytes:
    return (PAYEE_BASE + index).to_bytes(20, 'big')


def prove(mine, seed: bytes, who: bytes, full_exponents: bool):
    """The honest proof; for the gas record, under the first hint whose prime leaves 2^T mod l with all 256 bits."""
    hint_from = 0
    while True:
        proof = mining.prove(mine, EPOCH, seed, who, hint_from)
        if not full_exponents or pow(2, mine.squarings, proof.prime).bit_length() == EXPONENT_BITS:
            return proof
        hint_from = proof.hint + 1


def history(published: dict, modulus: int, squarings: int, rounds: int, source: str, claims: int, count: int,
            full_exponents: bool, *, earlier=None, recipient_for=recipient) -> dict:
    mine = mining.Mine(published['chain_id'], bytes.fromhex(published['contract'][2:]), modulus, squarings, rounds)
    earlier = json.loads((FIXTURES / source).read_text()) if earlier is None else earlier
    if earlier['mine'] != {'chain_id': mine.chain_id, 'contract': published['contract'], 'T': squarings, 'R': rounds}:
        raise ValueError(source + ' is for another mine')
    if earlier['epoch'] != EPOCH - 1 or earlier['seed'] != published['seed']:
        raise ValueError(source + ' is for another epoch or seed')
    records = mining.Records(mine, EPOCH - 1)
    commitments = []
    for index in range(claims):
        c = mining.commitment(bytes.fromhex(earlier['fingerprints'][index][2:]), TIP, payee(index))
        if not records.record_direct(c):
            raise ValueError('every commitment of epoch 2 is new')
        commitments.append('0x' + c.hex())
    seed = mining.seed(mine, EPOCH, bytes.fromhex(published['seed'][2:]), records.digest, BLOCK_HASH)
    recipients, results, proof_values, hints, fingerprints = [], [], [], [], []
    for index in range(count):
        who = recipient_for(index)
        proof = prove(mine, seed, who, full_exponents)
        w = mining.work_fingerprint(mine, EPOCH, who, proof.result)
        # The model's own check, against a direct commitment with no tip.
        own = mining.Records(mine, EPOCH)
        own.record_direct(mining.commitment(w, 0, bytes(20)))
        mining.check_proof(mine, EPOCH, seed, own, who, mining.value(proof.result), mining.value(proof.proof),
                           proof.hint, 0, bytes(20))
        recipients.append('0x' + who.hex())
        results.append('0x' + mining.value(proof.result).hex())
        proof_values.append('0x' + mining.value(proof.proof).hex())
        hints.append(proof.hint)
        fingerprints.append('0x' + w.hex())
    return {
        'T': squarings,
        'R': rounds,
        'epoch_two_claims_from': source,
        'epoch_two_commitments': commitments,
        'epoch_two_digest': '0x' + records.digest.hex(),
        'seed': '0x' + seed.hex(),
        'exponent_bits': EXPONENT_BITS if full_exponents else None,
        'recipients': recipients,
        'y': results,
        'pi': proof_values,
        'hints': hints,
        'fingerprints': fingerprints,
    }


def build() -> dict:
    published = json.loads(TIP_VECTORS.read_text())
    modulus, _, _ = vectors.load_modulus()
    if published['epoch'] != EPOCH - 1:
        raise ValueError('the published vectors are for epoch 2')
    document = {
        'format': FORMAT,
        'warning': WARNING,
        'chain_id': published['chain_id'],
        'contract': published['contract'],
        'epoch': EPOCH,
        'previous_seed': published['seed'],
        'starting_block_hash': '0x' + BLOCK_HASH.hex(),
        'epoch_two_tip': str(TIP),
        'epoch_two_payee_base': '0x' + PAYEE_BASE.to_bytes(20, 'big').hex(),
    }
    for name, squarings, rounds, source, claims, count, full_exponents in HISTORIES:
        document[name] = history(published, modulus, squarings, rounds, source, claims, count, full_exponents)
    return document


def render() -> str:
    return json.dumps(build(), indent=0) + '\n'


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
