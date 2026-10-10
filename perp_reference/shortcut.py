"""Proofs made with the factors of the modulus instead of the sequential work.

This works only for a modulus whose factors are known, which is true of the throwaway test modulus and is exactly
what the setup assumption says of the real one: that nobody can do this. It exists so that vectors and contract
tests can carry valid proofs for long computations. A proof made here validates nothing about that assumption.
"""
from . import mining


def prove(mine: mining.Mine, epoch: int, epoch_seed: bytes, recipient: bytes, p: int, q: int,
          hint_from: int = 0) -> mining.Proof:
    if p * q != mine.modulus:
        raise ValueError('p and q are not the factors of this modulus')
    order = (p - 1) * (q - 1)
    g = mining.base(mine, epoch, epoch_seed, recipient)
    y = mining.canonical(pow(g, pow(2, mine.squarings, order), mine.modulus), mine.modulus)
    hint = mining.find_hint(mine, epoch, epoch_seed, recipient, g, y, hint_from)
    ell = mining.candidate_prime(mine, epoch, epoch_seed, recipient, g, y, hint)
    # floor(2^T / l) modulo the order: (2^T - (2^T mod l)) / l, with the division done by an inverse.
    exponent = (pow(2, mine.squarings, order) - pow(2, mine.squarings, ell)) * pow(ell, -1, order) % order
    return mining.finish_proof(mine, g, y, hint, ell, pow(g, exponent, mine.modulus))
