"""Independent native32-byte mining transcript and sequential local proof maker.

This uses the existing RSA2048/64-round mining rules. The versioned Solana domain
has full genesis/program/currency/recipient addresses, not EVM address conversion.
"""

import argparse
from dataclasses import dataclass
import json
from pathlib import Path
from coremine.configuration import exact_uint
from perp_reference.mining import (
    keccak,
    word,
    canonical,
    passes_primality,
    quotient_power,
)


@dataclass(frozen=True)
class NativeDomain:
    genesis: bytes
    program: bytes
    currency: bytes
    modulus: int
    squarings: int
    epoch: int
    seed: bytes
    recipient: bytes

    def __post_init__(self):
        if any(
            len(value) != 32
            for value in (
                self.genesis,
                self.program,
                self.currency,
                self.seed,
                self.recipient,
            )
        ):
            raise ValueError(
                "Native chain/program/currency/seed/recipient fields are exactly32 bytes"
            )
        if not (1 << 2047) <= self.modulus < 1 << 2048 or self.modulus % 2 == 0:
            raise ValueError("The modulus is an odd2048-bit integer")
        if type(self.squarings) is not int or type(self.epoch) is not int:
            raise ValueError("Work and epoch are exact integers")
        if (
            not 0 < self.squarings <= (1 << 63) - 1
            or not 0 < self.epoch <= (1 << 63) - 1
        ):
            raise ValueError("Work and epoch must be positive native signed64 integers")

    def tag(self, label):
        return label + self.genesis + self.program + self.currency

    def common(self):
        return (
            keccak(self.modulus.to_bytes(256, "big"))
            + word(self.epoch)
            + self.seed
            + word(self.squarings)
            + self.recipient
        )


def base(domain):
    digest = keccak(domain.tag(b"Coremine-solana-base-v1") + domain.common())
    wide = int.from_bytes(b"".join(keccak(digest + word(i)) for i in range(9)), "big")
    result = canonical(pow(wide % domain.modulus, 2, domain.modulus), domain.modulus)
    if result in (0, 1):
        raise ValueError("Base is zero or one")
    return result


def candidate(domain, g, y, hint):
    encoded = (
        domain.tag(b"Coremine-solana-prime-v1")
        + domain.common()
        + g.to_bytes(256, "big")
        + y.to_bytes(256, "big")
        + hint.to_bytes(2, "big")
    )
    return int.from_bytes(keccak(encoded), "big") | (1 << 255) | 3


def prove(domain):
    g = base(domain)
    y = g
    for _ in range(domain.squarings):
        y = y * y % domain.modulus
    y = canonical(y, domain.modulus)
    for hint in range(1 << 16):
        ell = candidate(domain, g, y, hint)
        if passes_primality(ell, 64):
            break
    else:
        raise ValueError("No passing candidate hint")
    pi = canonical(quotient_power(domain, g, ell), domain.modulus)
    residual = pow(2, domain.squarings, ell)
    assert (
        canonical(
            pow(pi, ell, domain.modulus)
            * pow(g, residual, domain.modulus)
            % domain.modulus,
            domain.modulus,
        )
        == y
    )
    data = b"".join(
        value.to_bytes(256, "little") for value in (domain.modulus, g, y, pi)
    )
    data += (
        ell.to_bytes(32, "little")
        + domain.squarings.to_bytes(8, "little")
        + (64).to_bytes(8, "little")
    )
    data += domain.genesis + domain.currency + domain.recipient
    fingerprint = keccak(
        domain.tag(b"Coremine-solana-work-v1")
        + word(domain.epoch)
        + domain.recipient
        + y.to_bytes(256, "big")
    )
    commitment = keccak(fingerprint + word(0) + bytes(32))
    return {
        "format": "coremine-native-solana-proof-v1",
        "proof_data": "0x" + data.hex(),
        "hint": hint,
        "commitment": "0x" + commitment.hex(),
        "candidate": "0x" + ell.to_bytes(32, "big").hex(),
        "rounds": 64,
        "squarings": domain.squarings,
    }


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("statement", type=Path)
    args = parser.parse_args()
    statement = json.loads(args.statement.read_text())
    raw = lambda key: bytes.fromhex(statement[key].removeprefix("0x"))
    domain = NativeDomain(
        raw("genesis"),
        raw("program"),
        raw("currency"),
        int(statement["modulus"], 16),
        exact_uint(statement["squarings"], "squarings"),
        exact_uint(statement["epoch"], "epoch"),
        raw("seed"),
        raw("recipient"),
    )
    print(json.dumps(prove(domain)))


if __name__ == "__main__":
    main()
