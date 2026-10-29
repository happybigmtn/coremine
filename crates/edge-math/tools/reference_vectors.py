#!/usr/bin/env python3
"""Reference vectors for the `edge-math` crate, computed with `decimal` at 60 digits.

Every value is a fixed-point integer at scale 10^18 unless a line says otherwise. Each
directed result is written as the floor and the ceiling of the exact value, so the Rust
tests check `down <= floor(truth)` and `up >= ceil(truth)` with integer comparisons only.

Line formats (whitespace separated):

    muldiv a b d floor ceil              (floor = "overflow" when the quotient exceeds u128)
    exp x floor ceil
    ln x floor ceil
    cumulant r D allowed floor ceil n g1 w1 ... gn wn
    twopoint r C M gplus allowed floor ceil var_floor var_ceil
    grid atomic j floor
    rate f_anc ceil
    power name n floor              (floor of the published constant's exact n-th power)
    const name floor ceil
    window id atomic sim_root exact      (sim_root: the simulator's aggregate_root, repr;
                                          exact: floor of the 60-digit interpolation on the
                                          fixed-point grid)
    wlaw id mult D n g1 w1 ... gn wn

`allowed` is the documented error bound of the cumulant, 2 + ceil((n + 2) * 10^18 / S) with
S = 10^18 * sum_i p_i * exp(a_i - max a), a_i = -r * g_i.

Usage: python3 crates/edge-math/tools/reference_vectors.py [--check]
"""

from __future__ import annotations

import random
import sys
from decimal import ROUND_CEILING, ROUND_FLOOR, Decimal, getcontext
from pathlib import Path

getcontext().prec = 60

ROOT = Path(__file__).resolve().parents[3]
OUT = (
    Path(__file__).resolve().parents[1] / "tests" / "fixtures" / "reference_vectors.txt"
)
SCALE = 10**18
U128_MAX = 2**128 - 1
I128_MAX = 2**127 - 1
GRID_POINTS = 81
EXP_MIN = -45 * SCALE
EXP_MAX = 46 * SCALE

sys.path.insert(0, str(ROOT / "research" / "economics" / "model" / "sim"))


def floor(x: Decimal) -> int:
    return int(x.to_integral_value(rounding=ROUND_FLOOR))


def ceil(x: Decimal) -> int:
    return int(x.to_integral_value(rounding=ROUND_CEILING))


def fixed(raw: int) -> Decimal:
    return Decimal(raw) / SCALE


def muldiv_lines(rng: random.Random) -> list[str]:
    cases = [
        (0, 0, 1),
        (1, 1, 1),
        (U128_MAX, U128_MAX, U128_MAX),
        (U128_MAX, 1, 1),
        (U128_MAX, 2, 1),
        (2**127, 2**127, 2**127),
        (2**127, 2**127, 2**126),
        (2**64, 2**64, 2**64 - 1),
        (2**64, 2**64, 2**64 + 1),
        (SCALE * SCALE, SCALE * SCALE, SCALE),
        (U128_MAX, U128_MAX, 2**127 + 1),
    ]
    for _ in range(1200):
        bits = [rng.randint(0, 128) for _ in range(3)]
        a, b, d = (rng.getrandbits(max(n, 1)) for n in bits)
        cases.append((a, b, max(d, 1)))
    lines = []
    for a, b, d in cases:
        q, r = divmod(a * b, d)
        if q > U128_MAX or q + (r != 0) > U128_MAX:
            lines.append(f"muldiv {a} {b} {d} overflow overflow")
        else:
            lines.append(f"muldiv {a} {b} {d} {q} {q + (r != 0)}")
    return lines


def exp_arguments(rng: random.Random) -> list[int]:
    ln2 = Decimal(2).ln() * SCALE
    xs = [0, 1, -1, 2, -2, SCALE, -SCALE, EXP_MIN, EXP_MIN + 1, EXP_MAX, EXP_MAX - 1]
    for k in range(-64, 67):
        edge = floor(ln2 * k)
        xs += [edge - 1, edge, edge + 1]
    while len(xs) < 4000:
        choice = rng.random()
        if choice < 0.4:
            xs.append(rng.randint(EXP_MIN, EXP_MAX))
        elif choice < 0.8:
            magnitude = int(10 ** rng.uniform(0, 19.6))
            xs.append(rng.choice((-1, 1)) * magnitude)
        else:
            xs.append(-int(10 ** rng.uniform(0, 19.6)))
    return [x for x in xs if EXP_MIN <= x <= EXP_MAX]


def ln_arguments(rng: random.Random) -> list[int]:
    xs = [1, 2, 3, SCALE - 1, SCALE, SCALE + 1, I128_MAX, I128_MAX - 1, 10**38]
    for k in range(-59, 67):
        edge = SCALE * 2**k if k >= 0 else SCALE // 2**-k
        xs += [edge - 1, edge, edge + 1]
    while len(xs) < 4000:
        choice = rng.random()
        if choice < 0.6:
            xs.append(max(1, int(10 ** rng.uniform(0, 38.2))))
        else:
            xs.append(SCALE + rng.choice((-1, 1)) * int(10 ** rng.uniform(0, 17.9)))
    return [x for x in xs if 1 <= x <= I128_MAX]


def exp_lines(rng: random.Random) -> list[str]:
    lines = []
    for x in exp_arguments(rng):
        truth = fixed(x).exp() * SCALE
        lines.append(f"exp {x} {floor(truth)} {ceil(truth)}")
    return lines


def ln_lines(rng: random.Random) -> list[str]:
    lines = []
    for x in ln_arguments(rng):
        truth = fixed(x).ln() * SCALE
        lines.append(f"ln {x} {floor(truth)} {ceil(truth)}")
    return lines


def cumulant_truth(r_raw: int, outcomes: list[tuple[int, int]], denominator: int):
    """K = ln(sum p_i exp(-r g_i)) and S = sum p_i exp(a_i - max a), both exact."""
    exponents = [(-fixed(r_raw) * g, w) for g, w in outcomes if w > 0]
    top = max(a for a, _ in exponents)
    s = sum((Decimal(w) / denominator) * (a - top).exp() for a, w in exponents)
    return top + s.ln(), s


def allowed_gap(n: int, s: Decimal) -> int:
    return 2 + ceil(Decimal((n + 2) * SCALE) / (s * SCALE))


def random_law(rng: random.Random) -> tuple[list[tuple[int, int]], int]:
    n = rng.randint(1, 12)
    span = int(10 ** rng.uniform(0, 8))
    gains = rng.sample(range(-span, span + 1), min(n, 2 * span + 1))
    weights = [rng.randint(1, 10 ** rng.randint(1, 9)) for _ in gains]
    return list(zip(gains, weights)), sum(weights)


def cumulant_lines(rng: random.Random) -> list[str]:
    lines = []
    for index in range(800):
        outcomes, denominator = random_law(rng)
        span = max(abs(g) for g, _ in outcomes) or 1
        r_raw = 0 if index < 20 else int(10 ** rng.uniform(0, 19.5) / span)
        k, s = cumulant_truth(r_raw, outcomes, denominator)
        flat = " ".join(f"{g} {w}" for g, w in outcomes)
        lines.append(
            f"cumulant {r_raw} {denominator} {allowed_gap(len(outcomes), s)} "
            f"{floor(k * SCALE)} {ceil(k * SCALE)} {len(outcomes)} {flat}"
        )
    return lines


def twopoint_lines(rng: random.Random) -> list[str]:
    lines = []
    for index in range(400):
        loss = int(10 ** rng.uniform(0, 8))
        gain = int(10 ** rng.uniform(0, 8))
        if index % 10 == 0:
            mean = -loss * SCALE if index % 20 == 0 else gain * SCALE
        else:
            mean = rng.randint(-loss * SCALE, gain * SCALE)
        r_raw = int(10 ** rng.uniform(0, 19.5) / max(loss, gain))
        denominator = (gain + loss) * SCALE
        outcomes = [(-loss, gain * SCALE - mean), (gain, mean + loss * SCALE)]
        k, s = cumulant_truth(r_raw, outcomes, denominator)
        variance = fixed(gain * SCALE - mean) * fixed(mean + loss * SCALE) * SCALE
        lines.append(
            f"twopoint {r_raw} {mean} {loss} {gain} {allowed_gap(2, s)} "
            f"{floor(k * SCALE)} {ceil(k * SCALE)} {floor(variance)} {ceil(variance)}"
        )
    return lines


def grid_rate(atomic: int, j: int) -> Decimal:
    return Decimal(10) ** (Decimal(-9) + Decimal(j) / 10) / atomic


def grid_lines() -> list[str]:
    lines = []
    for atomic in (100, 10**6, 1):
        for j in range(GRID_POINTS):
            lines.append(f"grid {atomic} {j} {floor(grid_rate(atomic, j) * SCALE)}")
    return lines


def rate_lines(rng: random.Random) -> list[str]:
    ln_365_over_psi = Decimal(365_000).ln()
    anchors = [1, 2, 50_000_000, 500_000_000_000, 10**30, I128_MAX]
    anchors += [int(10 ** rng.uniform(0, 20)) for _ in range(30)]
    return [f"rate {f} {ceil(ln_365_over_psi * SCALE / f)}" for f in anchors]


def power_lines() -> list[str]:
    lines = []
    for name, half_life in (("d168", 168), ("d720", 720), ("d2160", 2160)):
        published = ceil(Decimal(2) ** (Decimal(-1) / half_life) * SCALE)
        base = Decimal(published) / SCALE
        for n in (0, 1, 2, 3, 10, 167, 168, 1000, 2160, 8760, 50_000):
            lines.append(f"power {name} {n} {floor(base**n * SCALE)}")
    return lines


def const_lines() -> list[str]:
    big_l = Decimal(109_500).ln()
    lines = [
        f"const two_over_l {floor(2 / big_l * SCALE)} {ceil(2 / big_l * SCALE)}",
        f"const l {floor(big_l * SCALE)} {ceil(big_l * SCALE)}",
    ]
    ln_365_over_psi = Decimal(365_000).ln() * SCALE
    lines.append(
        f"const ln_365_over_psi {floor(ln_365_over_psi)} {ceil(ln_365_over_psi)}"
    )
    for name, half_life in (("d168", 168), ("d720", 720), ("d2160", 2160)):
        value = Decimal(2) ** (Decimal(-1) / half_life) * SCALE
        lines.append(f"const {name} {floor(value)} {ceil(value)}")
    return lines


def law_template(rng: random.Random, atomic: int) -> tuple[list[tuple[int, int]], int]:
    stake = max(1, int(10 ** rng.uniform(0, 3.3) * atomic))
    templates = [
        ([(stake, 37), (-35 * stake, 1)], 38),
        ([(stake, 20), (-stake, 18)], 38),
        ([(stake, 4462), (-(95 * stake) // 100, 4586), (0, 952)], 10_000),
        ([(stake, 999), (-499 * stake, 1)], 1000),
        ([(stake, 20), (-stake, 14), (-2 * stake, 2)], 36),
        ([(-stake, 21), (stake, 17)], 38),
    ]
    weights = [6, 6, 6, 4, 4, 1]
    return rng.choices(templates, weights=weights)[0]


def exact_root(atomic: int, laws, mults) -> Decimal:
    """The D02 interpolation with exact cumulants on the fixed-point grid (each r_j rounded
    down to scale 10^18, as ECONOMY §3.3 defines it), at 60 digits."""
    rates = [
        Decimal(floor(grid_rate(atomic, j) * SCALE)) / SCALE for j in range(GRID_POINTS)
    ]
    sums = [
        sum(
            mult * law_cumulant(r, outcomes, denominator)
            for (outcomes, denominator), mult in zip(laws, mults)
        )
        for r in rates
    ]
    if all(k == 0 for k in sums):
        return Decimal(0)
    above = [j for j, k in enumerate(sums) if k > 0]
    if not above:
        return rates[-1]
    j = above[0]
    if j == 0:
        return Decimal(0)
    k0, k1 = sums[j - 1], sums[j]
    return rates[j - 1] + (rates[j] - rates[j - 1]) * (-k0) / (k1 - k0)


def law_cumulant(
    r: Decimal, outcomes: list[tuple[int, int]], denominator: int
) -> Decimal:
    return sum(Decimal(w) / denominator * (-r * g).exp() for g, w in outcomes).ln()


def window_lines(rng: random.Random) -> list[str]:
    # Imported here: the simulator (and its numpy grid) is only needed for the windows.
    import numpy as np
    from sim.pt import aggregate_root

    lines = []
    for window in range(100):
        atomic = 100
        sim_grid = np.geomspace(1e-9, 1e-1, GRID_POINTS) / atomic
        laws = [law_template(rng, atomic) for _ in range(rng.randint(1, 4))]
        mults = [rng.randint(1, 50_000) for _ in laws]
        sums = [
            float(
                sum(
                    mult * law_cumulant(Decimal(float(r)), outcomes, denominator)
                    for (outcomes, denominator), mult in zip(laws, mults)
                )
            )
            for r in sim_grid
        ]
        root = aggregate_root(sim_grid, np.array(sums))
        exact = floor(exact_root(atomic, laws, mults) * SCALE)
        lines.append(f"window {window} {atomic} {root!r} {exact}")
        for (outcomes, denominator), mult in zip(laws, mults):
            flat = " ".join(f"{g} {w}" for g, w in outcomes)
            lines.append(f"wlaw {window} {mult} {denominator} {len(outcomes)} {flat}")
    return lines


def build() -> str:
    rng = random.Random(20261016)
    sections = [
        muldiv_lines(rng),
        exp_lines(rng),
        ln_lines(rng),
        cumulant_lines(rng),
        twopoint_lines(rng),
        grid_lines(),
        rate_lines(rng),
        power_lines(),
        const_lines(),
        window_lines(rng),
    ]
    header = "# generated by crates/edge-math/tools/reference_vectors.py; do not edit\n"
    return header + "\n".join(line for section in sections for line in section) + "\n"


def main() -> int:
    text = build()
    if "--check" in sys.argv[1:]:
        if OUT.read_text() != text:
            print(f"{OUT} is stale; rerun {Path(__file__).name}", file=sys.stderr)
            return 1
        return 0
    OUT.parent.mkdir(parents=True, exist_ok=True)
    OUT.write_text(text)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
