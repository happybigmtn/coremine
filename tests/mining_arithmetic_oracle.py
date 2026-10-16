"""Independent test arithmetic, using Python integers and PyCryptodome primality."""
import json
from pathlib import Path
from Crypto.Util.number import isPrime


def load_modulus():
    values = json.loads((Path(__file__).resolve().parents[1] /
                         'contracts/perp/test/fixtures/test_modulus.json').read_text())
    return tuple(int(values[key], 16) for key in ('n', 'p', 'q'))


def canon(value, modulus):
    remainder = value % modulus
    return min(remainder, modulus - remainder)


def eval_real(base, steps, modulus):
    value = base
    for _ in range(steps):
        value = pow(value, 2, modulus)
    return value, None


def eval_trapdoor(base, steps, modulus, order):
    return pow(base, pow(2, steps, order), modulus)


def is_probable_prime(candidate):
    return isPrime(candidate, false_positive_prob=2 ** -128)


def weso_prove_simple(base, steps, prime, modulus):
    return pow(base, (1 << steps) // prime, modulus)


def weso_prove_trapdoor(base, steps, prime, modulus, order):
    # Evaluate floor(2**steps/prime) modulo order without materializing 2**steps.
    residue = pow(2, steps, prime * order)
    return pow(base, residue // prime, modulus)


def weso_verify(base, result, steps, proof, prime, modulus):
    evaluated = pow(proof, prime, modulus) * pow(base, pow(2, steps, prime), modulus)
    return canon(evaluated, modulus) == canon(result, modulus)
