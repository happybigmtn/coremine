#!/usr/bin/env python3
"""Reference values of the unit value Û₅ (ECONOMY §3.7), computed with mpmath at 60 digits.

    Û₅ = ½ ∫₀^∞ e^(−ρt) μ / (S + μt + S_v·1[t < T]) dt,   ρ = ln(1.05)/365 per day

in the closed form with g(x) = eˣ·E1(x):

    Û₅ = ½ [ g(α₁) − e^(−ρT)·g(α₁ + ρT) + e^(−ρT)·g(α₂ + ρT) ],
    α₁ = ρ(S + S_v)/μ,  α₂ = ρS/μ   (the first two terms only when T > 0).

The integral is also evaluated by mpmath quadrature on the T1 cases, as a check of the
closed form itself.

Line format (whitespace separated), every value an integer:

    uv S S_v mu T floor ceil

S and S_v in atomic units, mu (μ per day) at scale 10¹⁸ per atomic unit, T in days, and
floor/ceil of 10¹⁸·Û₅. `t1` lines carry the fixture T1 cases (S, S_v and μ in CHIP, so
×100 atomic units) in the same format.

Usage: python3 crates/edge-math/tools/unit_value_vectors.py [--check]
"""

from __future__ import annotations

import random
import sys
from pathlib import Path

from mpmath import ceil, e1, exp, floor, inf, log, mp, mpf, quad

mp.dps = 60

OUT = (
    Path(__file__).resolve().parents[1]
    / "tests"
    / "fixtures"
    / "unit_value_vectors.txt"
)
SCALE = 10**18
RHO = log(mpf("1.05")) / 365
GENESIS_STAKE = 30_625_000  # S_v, 306,250.00 EDGE in atomic units
POINTS = 1_200


def g(x):
    return exp(x) * e1(x)


def unit_value(supply: int, stake: int, mu_raw: int, days: int):
    """Û₅ at 60 digits; μ = mu_raw / 10¹⁸ atomic units per day."""
    if mu_raw == 0:
        return mpf(0)
    if supply == 0 and (days == 0 or stake == 0):
        return inf
    mu = mpf(mu_raw) / SCALE
    decay = exp(-RHO * days)
    if days > 0:
        a1 = RHO * (supply + stake) / mu
        first = g(a1) - decay * g(a1 + RHO * days)
    else:
        first = mpf(0)
    a2 = RHO * supply / mu
    return (first + decay * g(a2 + RHO * days)) / 2


def by_quadrature(supply: int, stake: int, mu_raw: int, days: int):
    mu = mpf(mu_raw) / SCALE

    def integrand(t):
        held = supply + mu * t + (stake if t < days else 0)
        return exp(-RHO * t) * mu / held

    points = [0, days, inf] if days > 0 else [0, inf]
    return quad(integrand, points) / 2


def line(kind: str, supply: int, stake: int, mu_raw: int, days: int) -> str:
    value = unit_value(supply, stake, mu_raw, days) * SCALE
    return f"{kind} {supply} {stake} {mu_raw} {days} {int(floor(value))} {int(ceil(value))}"


# Fixture T1's four cases (player-trust/fixtures.py) at the EDGE-1 rate: (S, S_v, μ, T) in
# CHIP and days.
T1_CASES = [
    (78_000, 78_000, 215, 730),
    (300_000, 0, 215, 0),
    (5_000, 0, 215, 0),
    (1_000_000, 78_000, 4_000, 100),
]


def t1_lines() -> list[str]:
    out = []
    for supply, stake, mu, days in T1_CASES:
        args = (supply * 100, stake * 100, mu * 100 * SCALE, days)
        closed, quadrature = unit_value(*args), by_quadrature(*args)
        if abs(closed - quadrature) > mpf(10) ** -40:
            raise SystemExit(
                f"T1 {args}: closed form {closed} != quadrature {quadrature}"
            )
        out.append(line("t1", *args))
    return out


def log_uniform(rng: random.Random, low: int, high: int) -> int:
    return int(mpf(10) ** (rng.uniform(float(log(low, 10)), float(log(high, 10)))))


def random_point(rng: random.Random) -> tuple[int, int, int, int]:
    supply = 0 if rng.random() < 0.05 else log_uniform(rng, 1, 10**15)
    stake = rng.choice([0, GENESIS_STAKE, GENESIS_STAKE, log_uniform(rng, 1, 10**12)])
    mu_raw = log_uniform(rng, 10**12, 10**31)
    days = rng.choice([0, 1, 1_824, rng.randint(0, 1_824), rng.randint(0, 1_824)])
    if supply == 0 and (days == 0 or stake == 0):
        stake, days = GENESIS_STAKE, max(days, 1)
    return supply, stake, mu_raw, days


def edge_points() -> list[tuple[int, int, int, int]]:
    """Each branch boundary: the series/fraction switch near x = 4, huge x, tiny x."""
    rho = RHO
    out = []
    for x in ("0.000001", "0.5", "3.999", "4", "4.001", "40", "1e6", "1e17", "1e19"):
        supply = 10**12
        mu_raw = int(rho * supply / mpf(x) * SCALE)
        out.append((supply, 0, mu_raw, 0))
        out.append((supply, GENESIS_STAKE, mu_raw, 1_824))
    out.append((1, 0, 10**31, 1))
    out.append((11_096_000, GENESIS_STAKE, 304 * 100 * SCALE, 1_459))  # §6 Close A
    return out


def render() -> str:
    rng = random.Random(0x5EED_0016)
    lines = [
        "# Û₅ reference values: python3 crates/edge-math/tools/unit_value_vectors.py",
        "# kind S S_v mu T floor(1e18·Û₅) ceil(1e18·Û₅)",
        *t1_lines(),
    ]
    points = edge_points() + [random_point(rng) for _ in range(POINTS)]
    lines += [line("uv", *point) for point in points]
    return "\n".join(lines) + "\n"


def main() -> None:
    text = render()
    if "--check" in sys.argv[1:]:
        if OUT.read_text() != text:
            raise SystemExit(f"{OUT} is stale: rerun {Path(__file__).name}")
        print(f"{OUT.name} is current")
        return
    OUT.write_text(text)
    print(f"wrote {OUT}")


if __name__ == "__main__":
    main()
