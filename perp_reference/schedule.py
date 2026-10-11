"""Eras, stored budgets, the mined ceiling at a given time and the reward of a verified claim, in plain Python.

Source: docs/specs/prrp/token-and-mining.md, sections 1.2, 1.3, 3.3, 3.7 and 6. The description that goes with this
file is docs/specs/prrp-emission-vectors/README.md; where the two differ the description is the claim and this file
is the bug.

Every amount is a whole number of base units (one PRRP is 10^18). Times are seconds. Nothing here reads a chain.
"""

BASE_UNITS = 10 ** 18
FIRST_BUDGET = 1_000_000 * BASE_UNITS // 24      # B: the epoch budget of the first era
WINDOW = 3600                                    # W, seconds
ERA_LENGTH = 3500                                # H, seeded epochs, on every deployment meant for use
REHEARSAL_ERA_LENGTH = 72                        # H in the throwaway rehearsal only
LAST_ERA = 76                                    # the last era whose epochs have a budget


def era_of_place(era_length: int, place: int) -> int:
    """The era of the epoch that takes `place` among seeded epochs, both counted from 1."""
    if era_length < 1 or place < 1:
        raise ValueError('an era has at least one epoch and places count from 1')
    return (place - 1) // era_length + 1


def budget(first_budget: int, era_length: int, place: int) -> int:
    """B halved once for every completed era before this place, the remainder dropped each time; zero from the
    seventy-seventh era on, whatever halving would leave."""
    era = era_of_place(era_length, place)
    return first_budget >> (era - 1) if era <= LAST_ERA else 0


def budget_at_start(first_budget: int, era_length: int, seeded_count: int) -> int:
    """What the mine stores when an epoch starts: the budget of the place it will take if its seed is fixed."""
    return budget(first_budget, era_length, seeded_count + 1)


def reported_era(era_length: int, seeded_count: int) -> int:
    """The mine's one read of the current era: 1 before any seed, then the era of the most recently seeded epoch."""
    return 1 if seeded_count == 0 else era_of_place(era_length, seeded_count)


def lifetime_mined(first_budget: int, era_length: int) -> int:
    """Everything the schedule can ever create: every slot of all seventy-six eras."""
    return era_length * sum(first_budget >> era for era in range(LAST_ERA))


def mined_ceiling(first_budget: int, window: int, era_length: int, t0: int, t: int) -> int:
    """The token's own bound on mined PRRP at time t: the budgets of the slots of the whole windows elapsed since
    t0, as whole eras plus a remainder. The loop runs over eras, at most seventy-six times, never over slots."""
    if window < 1 or era_length < 1:
        raise ValueError('the window and the era each have a length of at least one')
    if t < t0:
        return 0
    whole_eras, remainder = divmod((t - t0) // window, era_length)
    if whole_eras >= LAST_ERA:
        return lifetime_mined(first_budget, era_length)
    return (era_length * sum(first_budget >> era for era in range(whole_eras))
            + remainder * (first_budget >> whole_eras))


def reward(epoch_budget: int, count: int) -> int:
    """What one verified claim collects from a final epoch with `count` verified claims."""
    if count < 1:
        raise ValueError('an epoch with no verified claim has nothing to collect')
    return epoch_budget // count


def uncreated(epoch_budget: int, count: int) -> int:
    """The remainder of the division, which is never created."""
    return epoch_budget - count * reward(epoch_budget, count)


def split(epoch_budget: int, count: int, tip: int) -> tuple:
    """What a collection creates for a claim that carries `tip`: (for the recipient, for the address to pay).
    The address to pay receives the tip or the whole reward, whichever is smaller; the two sum to the reward."""
    if tip < 0:
        raise ValueError('a tip is not negative')
    whole = reward(epoch_budget, count)
    paid = min(tip, whole)
    return whole - paid, paid


# ---------------------------------------------------------------- the two figures a client shows with a tip

DEFAULT_TIP_FLOOR_COUNT = 1000      # the default assumes at least this many verified claims
HISTORY_EPOCHS = 24                 # m is the largest count among this many most recent final epochs


def default_tip(epoch_budget: int, largest_recent_count: int) -> int:
    """The most a client offers unless the user overrides: half the reward at max(1,000, m) verified claims, in one
    division on base units, rounded down. m is zero when no epoch is final yet."""
    if epoch_budget < 0 or largest_recent_count < 0:
        raise ValueError('a budget and a count are not negative')
    return epoch_budget // (2 * max(DEFAULT_TIP_FLOOR_COUNT, largest_recent_count))


def break_even_count(epoch_budget: int, tip: int):
    """The smallest count of verified claims at which the recipient receives nothing. A tip of zero has none."""
    if epoch_budget < 0 or tip < 0:
        raise ValueError('a budget and a tip are not negative')
    if tip == 0:
        return None
    return epoch_budget // (tip + 1) + 1


MINED_CEILING = lifetime_mined(FIRST_BUDGET, ERA_LENGTH)
AIRDROP_CEILING = 15_350_877_192982456140344000      # one nineteenth of the mined ceiling, 5% of the largest supply
LARGEST_SUPPLY = MINED_CEILING + AIRDROP_CEILING
