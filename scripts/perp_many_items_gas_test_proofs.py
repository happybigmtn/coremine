#!/usr/bin/env python3
"""Sixty-four proofs of full size for the gas record of the mining contract's calls with several items.

The gas of a proof check is mostly the chain's built-in modular exponentiation, which is priced by the size of
its exponent. The thousand proofs of the collection tests (scripts/perp_collection_test_proofs.py) are of 16
squarings: their second exponent, q = 2^T mod l, is 2^16, and such a proof costs about 81,000 gas less to check
than a real one. A gas record taken on them would understate every figure.

This script writes 64 proofs for the epoch the published vectors use (same chain number, contract address, epoch
and seed), each for a computation of 1,000 squarings with 64 primality rounds, to
contracts/perp/test/fixtures/prrp_many_items_gas_test_proofs.json. For each recipient the hint is the first one
that gives a prime l for which q has all 256 bits. The candidate prime always has 256 bits, so both exponents of
every proof here are as long as an exponent can be, and no proof on a modulus of this size costs more to check
for the size of its numbers.

The file holds each recipient's result, proof value, hint and work fingerprint; a test forms a commitment from the
fingerprint with the tip and the payee it wants.

TEST MODULUS. Its factors are public. Nothing here says anything about the real modulus, the real workload or
the setup assumption, and a computation of 1,000 squarings is no work at all.

    python -B scripts/perp_many_items_gas_test_proofs.py check     # rebuild in memory, compare byte for byte; exit 1 if different
    python -B scripts/perp_many_items_gas_test_proofs.py write
"""
import json
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
sys.path.insert(0, str(ROOT))

from perp_reference import mining, vectors  # noqa: E402

FIXTURE = ROOT / 'contracts' / 'perp' / 'test' / 'fixtures' / 'prrp_many_items_gas_test_proofs.json'
TIP_VECTORS = vectors.DIRECTORY / 'tip-vectors.json'
FORMAT = 'prrp-many-items-gas-test-proofs-v1'
WARNING = ('TEST ONLY. TEST MODULUS, whose factors are public. Computations of 1,000 squarings with 64 primality '
           'rounds: no work at all. These proofs exist so that a gas record is taken on proofs whose numbers '
           'have the sizes a real proof has.')
SQUARINGS = 1000
ROUNDS = 64
COUNT = 64
EXPONENT_BITS = 256


def recipient(index: int) -> bytes:
    return (0x6A5EC0DE00000000000000000000000000000000 + index + 1).to_bytes(20, 'big')


def prove_with_a_full_exponent(mine, epoch: int, seed: bytes, who: bytes):
    """The honest proof under the first hint whose prime leaves q = 2^T mod l with all 256 bits."""
    hint_from = 0
    while True:
        proof = mining.prove(mine, epoch, seed, who, hint_from)
        if pow(2, mine.squarings, proof.prime).bit_length() == EXPONENT_BITS:
            return proof
        hint_from = proof.hint + 1


def build() -> dict:
    published = json.loads(TIP_VECTORS.read_text())
    modulus, _, _ = vectors.load_modulus()
    mine = mining.Mine(published['chain_id'], bytes.fromhex(published['contract'][2:]), modulus, SQUARINGS, ROUNDS)
    epoch, seed = published['epoch'], bytes.fromhex(published['seed'][2:])
    recipients, results, proof_values, hints, fingerprints = [], [], [], [], []
    for index in range(COUNT):
        who = recipient(index)
        proof = prove_with_a_full_exponent(mine, epoch, seed, who)
        w = mining.work_fingerprint(mine, epoch, who, proof.result)
        # The model's own check, against a direct commitment with no tip.
        records = mining.Records(mine, epoch)
        records.record_direct(mining.commitment(w, 0, bytes(20)))
        mining.check_proof(mine, epoch, seed, records, who, mining.value(proof.result), mining.value(proof.proof),
                           proof.hint, 0, bytes(20))
        recipients.append('0x' + who.hex())
        results.append('0x' + mining.value(proof.result).hex())
        proof_values.append('0x' + mining.value(proof.proof).hex())
        hints.append(proof.hint)
        fingerprints.append('0x' + w.hex())
    return {
        'format': FORMAT,
        'warning': WARNING,
        'mine': {'chain_id': mine.chain_id, 'contract': '0x' + mine.address.hex(), 'T': SQUARINGS, 'R': ROUNDS},
        'epoch': epoch,
        'seed': '0x' + seed.hex(),
        'count': COUNT,
        'exponent_bits': EXPONENT_BITS,
        'recipients': recipients,
        'y': results,
        'pi': proof_values,
        'hints': hints,
        'fingerprints': fingerprints,
    }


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
