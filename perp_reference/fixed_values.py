"""A primality check with fixed test values. Used only to show what such a check lets through (ticket 32).

This is NOT the check of the mining contract. The contract derives each round's test value by hashing the
candidate (docs/specs/prrp/token-and-mining.md, section 3.6, step 6; `mining.passes_primality`). The check here is
the one the research prototype used (docs/research/perp-expansion/core-time-mining/raw/prototype, `Wesolowski.sol`
`_isProbablePrime` and `prover/vdf.py` `is_probable_prime`): division by the odd primes up to 53, then the strong
(Miller-Rabin) test for the first sixteen primes as test values. Because the values are known beforehand, a
composite can be built to pass all of them; `scripts/perp_adversarial_composite.py` builds one.

Nothing outside the tests and that script may import this module.
"""

FIXED_TEST_VALUES = (2, 3, 5, 7, 11, 13, 17, 19, 23, 29, 31, 37, 41, 43, 47, 53)
SMALL_ODD_PRIMES = FIXED_TEST_VALUES[1:]


def passes_strong_test(n: int, values) -> bool:
    """The strong test of an odd n above 3 for each of `values`: with n - 1 = 2^s x d and d odd, the value raised
    to d is 1, or one of its first s squarings from there (the power itself included) is n - 1."""
    if n < 5 or n % 2 == 0:
        raise ValueError('the strong test is for an odd number above 3')
    d, s = n - 1, 0
    while d % 2 == 0:
        d, s = d // 2, s + 1
    for value in values:
        power = pow(value, d, n)
        if power in (1, n - 1):
            continue
        for _ in range(s - 1):
            power = power * power % n
            if power == n - 1:
                break
        else:
            return False
    return True


def accepts(n: int) -> bool:
    """The whole fixed-value check for a number above 53: no small odd prime divides it and it passes the strong
    test for every fixed value."""
    if n <= SMALL_ODD_PRIMES[-1]:
        raise ValueError('this check is for numbers above 53')
    if n % 2 == 0 or any(n % p == 0 for p in SMALL_ODD_PRIMES):
        return False
    return passes_strong_test(n, FIXED_TEST_VALUES)
