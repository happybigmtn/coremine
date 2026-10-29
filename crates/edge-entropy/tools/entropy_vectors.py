#!/usr/bin/env python3
"""Seed and sampler vectors for `edge-entropy`, computed independently with `hashlib`.

ONCHAIN §3.2 (Seed; D51) fixes the bytes:

    seed_d  = SHA-256("EDGE/v1/seed" || program_id || u16_be(game) || player || u64_be(seq)
                      || u32_be(d) || sigma)
    block_j = SHA-256(seed_d || u32_be(j)),  j = 0, 1, ...

A draw over n outcomes reads the big-endian u64 words of block 0, then block 1, ..., accepts
the first word w with w < floor(2^64 / n) * n and outputs w mod n.

Line formats (whitespace separated, hex lower-case):

    seed <program_id> <game> <player> <seq> <draw_index> <sigma> <seed>
    sample <seed> <n> <value> <words>

`words` is how many words the draw read (1 when the first word is accepted); readers may
ignore it. The program cases use `edge-core`'s program id, American Roulette (game 2, 38
pockets), the deterministic players whose ed25519 secret seeds are 32 copies of one byte,
and genuine quicknet signatures from `onchain/tests/vectors/`, so the LiteSVM suite can
compare the program's stored seeds and pockets with these lines.

Usage: python3 crates/edge-entropy/tools/entropy_vectors.py [--check]
"""

from __future__ import annotations

import hashlib
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[3]
OUT = ROOT / "crates/edge-entropy/tests/fixtures/entropy_vectors.txt"
QUICKNET = [
    ROOT / "onchain/tests/vectors/quicknet-rounds.txt",
    ROOT / "onchain/tests/vectors/quicknet-admission-rounds.txt",
]

DOMAIN = b"EDGE/v1/seed"
# edge-core's program id 2b9AmUZGyuU7BULj5k45XRPXTGm7kC6W8okQXD1qBb1N, base58-decoded.
EDGE_CORE = bytes.fromhex(
    "179aaba3b424a10873fc15116dd0feefe287b1f852f9edcef6f16d420d5f726d"
)
# ed25519 public keys of the secret seeds [k; 32] (Keypair::new_from_array in the tests).
PLAYERS = {
    1: bytes.fromhex(
        "8a88e3dd7409f195fd52db2d3cba5d72ca6709bf1d94121bf3748801b40f6f5c"
    ),
    2: bytes.fromhex(
        "8139770ea87d175f56a35466c34c7ecccb8d8a91b4ee37a25df60f5b8fc9b394"
    ),
    3: bytes.fromhex(
        "ed4928c628d1c2c6eae90338905995612959273a5c63f93636c14614ac8737d1"
    ),
    9: bytes.fromhex(
        "fd1724385aa0c75b64fb78cd602fa1d991fdebf76b13c58ed702eac835e9f618"
    ),
}
AMERICAN_ROULETTE = 2
POCKETS = 38
# (player, seq, round) admitted by onchain/tests/tests/entropy_vectors.rs and admission.rs.
PROGRAM_CASES = [
    (1, 0, 33_129_712),
    (2, 0, 33_129_713),
    (3, 0, 33_129_714),
    (1, 1, 33_129_715),
    (2, 1, 33_129_716),
    (3, 1, 33_129_717),
    (9, 0, 1_000_012),
]
RANGES = [
    1,
    2,
    6,
    37,
    38,
    54,
    416,
    2**32 + 15,
    2**62 + 1,
    3 * 2**62,
    2**63,
    2**63 + 1,
    2**64 - 1,
]


def quicknet() -> dict[int, bytes]:
    rounds: dict[int, bytes] = {}
    for path in QUICKNET:
        for line in path.read_text().splitlines():
            if line.startswith("#") or not line.strip():
                continue
            round_text, signature = line.split()
            rounds[int(round_text)] = bytes.fromhex(signature)
    return rounds


def seed(
    program: bytes, game: int, player: bytes, seq: int, draw: int, sigma: bytes
) -> bytes:
    preimage = (
        DOMAIN
        + program
        + game.to_bytes(2, "big")
        + player
        + seq.to_bytes(8, "big")
        + draw.to_bytes(4, "big")
        + sigma
    )
    assert len(preimage) == 138
    return hashlib.sha256(preimage).digest()


def sample(seed_bytes: bytes, n: int) -> tuple[int, int]:
    limit = (2**64 // n) * n
    words = 0
    j = 0
    while True:
        block = hashlib.sha256(seed_bytes + j.to_bytes(4, "big")).digest()
        for k in range(4):
            words += 1
            w = int.from_bytes(block[8 * k : 8 * k + 8], "big")
            if w < limit:
                return w % n, words
        j += 1


def generic_seeds(rounds: dict[int, bytes]) -> list[tuple]:
    sigmas = [rounds[r] for r in sorted(rounds)[:4]]
    player = hashlib.sha256(b"edge-entropy player").digest()
    program = hashlib.sha256(b"edge-entropy program").digest()
    cases = [
        (EDGE_CORE, 0, player, 0, 0, sigmas[0]),
        (EDGE_CORE, 2, player, 0, 0, sigmas[0]),
        (EDGE_CORE, 2, player, 1, 0, sigmas[0]),
        (EDGE_CORE, 2, player, 0, 1, sigmas[0]),
        (EDGE_CORE, 2, player, 0, 0, sigmas[1]),
        (program, 2, player, 0, 0, sigmas[0]),
        (EDGE_CORE, 0xFFFF, player, 2**64 - 1, 2**32 - 1, sigmas[2]),
        (EDGE_CORE, 0x0102, bytes(32), 0x0102030405060708, 0x0A0B0C0D, sigmas[3]),
    ]
    cases += [(EDGE_CORE, 6, player, 7, d, sigmas[1]) for d in range(20)]
    return cases


def rejection_seeds(minimum_words: int, count: int) -> list[bytes]:
    """Seeds whose draw over 2^63 + 1 outcomes rejects at least `minimum_words - 1` words."""
    found = []
    index = 0
    while len(found) < count:
        candidate = hashlib.sha256(
            b"edge-entropy rejection " + index.to_bytes(4, "big")
        ).digest()
        if sample(candidate, 2**63 + 1)[1] >= minimum_words:
            found.append(candidate)
        index += 1
    return found


def render() -> str:
    rounds = quicknet()
    lines = [
        "# edge-entropy seed and sampler vectors (ONCHAIN §3.2 Seed; D51).",
        "# Generated by crates/edge-entropy/tools/entropy_vectors.py with hashlib; do not edit.",
        "# seed <program_id> <game> <player> <seq> <draw_index> <sigma> <seed>",
        "# sample <seed> <n> <value> <words>",
    ]
    seeds: list[bytes] = []
    cases = generic_seeds(rounds)
    for player_key, seq, round_number in PROGRAM_CASES:
        cases.append(
            (
                EDGE_CORE,
                AMERICAN_ROULETTE,
                PLAYERS[player_key],
                seq,
                0,
                rounds[round_number],
            )
        )
    for program, game, player, seq, draw, sigma in cases:
        digest = seed(program, game, player, seq, draw, sigma)
        seeds.append(digest)
        lines.append(
            f"seed {program.hex()} {game} {player.hex()} {seq} {draw} {sigma.hex()} "
            f"{digest.hex()}"
        )
    for digest in seeds:
        for n in RANGES:
            value, words = sample(digest, n)
            lines.append(f"sample {digest.hex()} {n} {value} {words}")
    for digest in rejection_seeds(5, 3) + rejection_seeds(9, 1):
        value, words = sample(digest, 2**63 + 1)
        lines.append(f"sample {digest.hex()} {2**63 + 1} {value} {words}")
    return "\n".join(lines) + "\n"


def main() -> int:
    text = render()
    if "--check" in sys.argv[1:]:
        if OUT.read_text() != text:
            print(f"{OUT} is stale; rerun without --check", file=sys.stderr)
            return 1
        print(f"{OUT} matches")
        return 0
    OUT.write_text(text)
    print(f"wrote {OUT}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
