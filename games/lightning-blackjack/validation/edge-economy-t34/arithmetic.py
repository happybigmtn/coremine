#!/usr/bin/env python3
"""Independent exact ticket-34 witnesses; imports no Rust engine or model implementation."""
import json
import math
from fractions import Fraction as F
from pathlib import Path

ROOT = Path(__file__).resolve().parents[4]
model = json.loads((ROOT / "research/economics/models/lightning_blackjack_v2.json").read_text())
aware = model["multiplier_aware"]
h = {int(k): F(v["exact"]) for k, v in aware["continuation_value"].items()}

def ceil(value):
    return -(-value.numerator // value.denominator)

main = 1000  # cents: 10 CHIP
payables = {str(k): ceil(value * main) for k, value in h.items()}
assert payables["25"] == 16055
rows = []
for net, wins, base, next_carry, probability in aware["potential_adjusted_gain"]["by_carry"]["1"]:
    gain = math.floor(-((F(net, 2) - 1) * main + h[next_carry] * main))
    rows.append((F(probability), gain))
mean = sum(p * gain for p, gain in rows)
low, high = min(gain for _, gain in rows), max(gain for _, gain in rows)
assert (low, high) == (-16555, 3000)
# For two correlated books the conservative bounded-support variance is (mu-low)*(high-mu).
variance = (2 * mean - 2 * low) * (2 * high - 2 * mean)
a5_allowance = 2 / math.log(365 * .3 / .001) * 50_000_000 * float(2 * mean)
assert float(variance) > a5_allowance
result = {
    "model_id": model["model_id"],
    "payables_cents_at_main_1000": payables,
    "stop_hold": {"capacity_cents": 50_000_000, "a3_limit_cents": 5_000_000,
                  "exposure_per_max_carry_at_main_100_cents": 5_000, "admitted_identities_at_main_100": 1000},
    "historical_hypothetical_shared_10_chip_mains_not_supported": {
        "low_cents": 2 * low, "high_cents": 2 * high,
        "mean_cents": float(2 * mean), "variance_bound_cents_squared": float(variance),
        "a5_allowance_cents_squared": a5_allowance, "verdict": "A5 refusal"},
    "life": {"fee_epoch": 0, "sixth_close_opens_epoch": 6, "forfeit_close_epoch": 6,
             "seventh_close_opens_epoch": 7},
}
result["payables_cents_at_main_100"] = {str(k): ceil(value * 100) for k, value in h.items()}
assert result["payables_cents_at_main_100"]["25"] == 1606
rate = math.log(365 / .001) / 50_000_000
chain = {}
for stake in [100, 1000]:
    by_state = {}
    for m, law in aware["potential_adjusted_gain"]["by_carry"].items():
        m = int(m)
        limit = stake if m > 1 else 0
        gains = []
        for net, wins, base, next_carry, probability in law:
            boost = (m * wins - F(base, 2)) * stake if m > 1 else 0
            gain = -((F(net, 2) - 1) * stake + boost + h[next_carry] * stake - h[m] * limit)
            gains.append((F(probability), gain))
        mean = sum(p * g for p, g in gains)
        variance = sum(p * (g - mean)**2 for p, g in gains)
        cumulant = math.log(sum(float(p) * math.exp(-rate * float(g)) for p, g in gains))
        by_state[str(m)] = {"mean_cents": float(mean), "variance_cents_squared": float(variance),
                             "cumulant": cumulant}
    chain[str(stake)] = by_state
assert max(row["cumulant"] for row in chain["100"].values()) < 0
assert chain["1000"]["1"]["cumulant"] < 0 < chain["1000"]["25"]["cumulant"]
result["successor_chain"] = {"rate_per_cent": rate, "at_stake_cents": chain,
    "reservation_cents_at_limit_100": 5000,
    "current_exposure_m2_cents": 400, "successor_exposure_m25_cents": 5000,
    "many_identity_chain_growth": {"identities": 32, "initial_current_exposure_cents": 12800,
    "reserved_cents_before_and_after_growth": 160000, "shrunken_capacity_cents": 2750000}}
buffer = {}
for m in [2, 25]:
    gains = []
    for net, wins, base, next_carry, probability in aware["potential_adjusted_gain"]["by_carry"][str(m)]:
        gain = -((F(net, 2) - 1) * 100 + (m * wins - F(base, 2)) * 100 + h[next_carry] * 100 - h[m] * 100)
        gains.append((F(probability), gain))
    buffer[str(m)] = {"variance_cents_squared": chain["100"][str(m)]["variance_cents_squared"],
        "selected_cumulants": {str(j): math.log(sum(float(p) * math.exp(-r * float(g)) for p, g in gains))
                                for j, r in [(0, 1e-11), (40, 1e-7), (80, .001)]}}
result["actual_drawn_buffer_law_at_main_100"] = buffer
# Independent exact Fraction audit of interval/residual second-moment bounds.
SCALE = 10**18
bounds = {}
for m, rows in aware["potential_adjusted_gain"]["by_carry"].items():
    m = int(m)
    for main, limit in [(100, 100), (200, 100), (100, 10000)]:
        limit = limit if m > 1 else 0
        exact_rows, interval_rows = [], []
        delta = main + limit + 1
        for net, wins, base, next_carry, probability in rows:
            cash = (F(net, 2) - 1) * main + ((m*wins-F(base, 2))*min(main, limit) if m > 1 else 0)
            actual = -(cash + h[next_carry]*main - h[m]*limit)
            adverse = -(cash + F(ceil(h[next_carry]*SCALE), SCALE)*main - F((h[m]*SCALE).__floor__(), SCALE)*limit)
            lo = (adverse*SCALE).__floor__()
            hi = lo + delta
            assert F(lo, SCALE) <= actual <= F(hi, SCALE)
            weight = (F(probability)*SCALE).__floor__()
            exact_rows.append((F(probability), actual))
            interval_rows.append((weight, lo, hi))
        residual = SCALE - sum(w for w, _, _ in interval_rows)
        worst = min(lo for _, lo, _ in interval_rows)
        mean_lo = sum((w*lo)//SCALE for w, lo, _ in interval_rows) + (residual*worst)//SCALE
        squared = [(w, ceil(F(max(lo*lo, hi*hi), SCALE))) for w, lo, hi in interval_rows]
        second_up = sum(ceil(F(w*square, SCALE)) for w, square in squared) + ceil(F(residual*max(square for _, square in squared), SCALE))
        variance_up = F(second_up - max(mean_lo, 0)**2//SCALE, SCALE)
        mean = sum(p*g for p, g in exact_rows)
        exact_variance = sum(p*(g-mean)**2 for p, g in exact_rows)
        assert variance_up >= exact_variance
        bounds[f"m{m}:Main{main}:L{limit}"] = {"exact_variance_cents_squared": float(exact_variance),
            "variance_upper_raw_subcent_squared": str(variance_up*SCALE),
            "upper_minus_exact_cents_squared": float(variance_up-exact_variance),
            "probability_residual_raw": residual, "gain_interval_width_raw": delta}
result["directed_variance_interval_audit"] = bounds
result["synthetic_variance_oracles"] = {"half_100_half_500_over_3": str(F(10000, 9)),
    "two_thirds_100_one_third_10100": str(F(200000000, 9))}
print(json.dumps(result, indent=2))
