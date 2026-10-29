//! Per-game wager domains: which law prices each ledger family, and its EDGE class
//! (ECONOMY §3.11).
use crate::economy::{
    hash::Digest,
    quote::{
        boosted::{boosted_law, BoostedLaw, Selector, GOLDEN_WEALTH_V3, LIGHTNING_V3},
        craps::{self, Prop, RollBet, WindowBet},
        law,
        legs::{
            exact_leg, joint_leg, row_leg, scaled, unpriced_leg, Context, Joint, LegClass,
            PricedLeg, Space,
        },
        registry::{LawRow, CRAPS_LAY_ODDS, CRAPS_TAKE_ODDS},
        roulette,
        shoe::{baccarat_law, dragon_tiger_law, BaccaratLaw, DragonTigerLaw, ShoeState},
        types::{
            Carry, DecisionPolicy, GameId, Horizon, Leg, NoEdgeReason, NotOfferedReason, RoundCap,
            TableState, UnpricedReason,
        },
        QuoteError,
    },
    ratio::Ratio,
    units::Cents,
};
use crate::mega_ball::rules as mega;

const SIDE_BET: LegClass = LegClass::NotOffered(NotOfferedReason::ShoeSideBet);

fn unknown(game: GameId, leg: &Leg) -> QuoteError {
    QuoteError::UnknownWager {
        game,
        family: leg.family.clone(),
        target: leg.target,
    }
}

fn wrong_state(game: GameId, expected: &'static str) -> QuoteError {
    QuoteError::WrongTableState { game, expected }
}

/// Pinned model identity per game. Captured games carry `captured:<game>`; the law hash in
/// every quote pins the exact rows behind it.
pub(crate) fn model_id(game: GameId) -> &'static str {
    match game {
        GameId::XxxtremeLightningRoulette => "xxxtreme-lightning-v1-authored-2026-10-14",
        GameId::LightningBaccarat => "lightning-baccarat/authored-v3",
        GameId::GoldenWealthBaccarat => "golden-wealth-baccarat/authored-v3",
        GameId::MegaBall => "mega-ball-authored-v1",
        GameId::LightningBlackjack => "lightning-blackjack-carry-v2-reshuffle",
        GameId::Craps => "captured:craps",
        GameId::Baccarat => "captured:baccarat",
        GameId::AmericanRoulette => "captured:american-roulette",
        GameId::Blackjack => "captured:blackjack",
        GameId::DragonTiger => "captured:dragon-tiger",
        GameId::DreamCatcher => "captured:dream-catcher",
    }
}

/// Prices every leg of a book for `game`.
pub(crate) fn price_legs(
    ctx: Context<'_>,
    game: GameId,
    legs: &[Leg],
) -> Result<Vec<PricedLeg>, QuoteError> {
    match game {
        GameId::Craps => each(legs, |leg| craps_leg(ctx, leg)),
        GameId::AmericanRoulette => {
            stateless(ctx, game).and_then(|()| each(legs, |leg| american_leg(ctx, leg)))
        }
        GameId::XxxtremeLightningRoulette => {
            stateless(ctx, game).and_then(|()| xxxtreme_legs(ctx, legs))
        }
        GameId::Baccarat => baccarat_legs(ctx, legs),
        GameId::DragonTiger => dragon_tiger_legs(ctx, legs),
        GameId::LightningBaccarat => boosted_legs(ctx, game, legs, &LIGHTNING_V3),
        GameId::GoldenWealthBaccarat => boosted_legs(ctx, game, legs, &GOLDEN_WEALTH_V3),
        GameId::Blackjack => each(legs, |leg| blackjack_leg(ctx, leg)),
        GameId::LightningBlackjack => each(legs, |leg| lightning_blackjack_leg(ctx, leg)),
        GameId::DreamCatcher => {
            stateless(ctx, game).and_then(|()| each(legs, |leg| dream_catcher_leg(ctx, leg)))
        }
        GameId::MegaBall => stateless(ctx, game).and_then(|()| mega_ball_legs(ctx, legs)),
    }
}

fn each(
    legs: &[Leg],
    price: impl Fn(&Leg) -> Result<PricedLeg, QuoteError>,
) -> Result<Vec<PricedLeg>, QuoteError> {
    legs.iter().map(price).collect()
}

fn stateless(ctx: Context<'_>, game: GameId) -> Result<(), QuoteError> {
    match ctx.table {
        TableState::Stateless => Ok(()),
        _ => Err(wrong_state(game, "stateless")),
    }
}

fn shoe_of(ctx: Context<'_>, game: GameId) -> Result<ShoeState, QuoteError> {
    match ctx.table {
        TableState::Shoe { shoe } => Ok(*shoe),
        _ => Err(wrong_state(game, "shoe")),
    }
}

fn is_fresh(ctx: Context<'_>, shoe: &ShoeState) -> bool {
    *shoe == ShoeState::fresh(ctx.policy.fresh_shoe_decks)
}

/// A shoe wager with only a fresh-shoe law: exact on a fresh shoe, otherwise unpriced.
fn fresh_only(
    ctx: Context<'_>,
    shoe: &ShoeState,
    id: &str,
    leg: &Leg,
    class: LegClass,
) -> Result<PricedLeg, QuoteError> {
    let row = ctx.row(id)?;
    if is_fresh(ctx, shoe) {
        row_leg(row, leg, class, Horizon::SingleDraw)
    } else {
        unpriced_leg(
            row,
            leg,
            class,
            Horizon::SingleDraw,
            UnpricedReason::RemainingShoeLawOpen,
        )
    }
}

fn american_row(family: &str) -> Option<&'static str> {
    Some(match family {
        "Straight" => "american-roulette.straight",
        "Split" => "american-roulette.split",
        "Street" => "american-roulette.street",
        "ZeroStreet" => "american-roulette.zerostreet",
        "Corner" => "american-roulette.corner",
        "Five" => "american-roulette.five",
        "Line" => "american-roulette.line",
        "Column" => "american-roulette.column",
        "Dozen" => "american-roulette.dozen",
        "Red" | "Black" | "Even" | "Odd" | "Low" | "High" => "american-roulette.red",
        _ => return None,
    })
}

fn american_leg(ctx: Context<'_>, leg: &Leg) -> Result<PricedLeg, QuoteError> {
    let game = GameId::AmericanRoulette;
    let id = american_row(&leg.family).ok_or_else(|| unknown(game, leg))?;
    let pockets =
        roulette::american_pockets(&leg.family, leg.target).ok_or_else(|| unknown(game, leg))?;
    let row = ctx.row(id)?;
    let win = law::max_profit(&law::row_outcomes(row, leg.stake)?).0;
    let probability = Ratio::new(1, i128::from(roulette::POCKETS))?;
    let joint = Joint {
        space: Space::AmericanPockets,
        probabilities: vec![probability; usize::from(roulette::POCKETS)],
        nets: (0..roulette::POCKETS)
            .map(|p| {
                if pockets.contains(&p) {
                    win
                } else {
                    -leg.stake.0
                }
            })
            .collect(),
    };
    let mut priced = row_leg(row, leg, LegClass::Earns, Horizon::SingleDraw)?;
    priced.joint = Some(joint);
    Ok(priced)
}

fn xxxtreme_row(family: &str) -> Option<&'static str> {
    Some(match family {
        "Straight" => XXXTREME_STRAIGHT,
        "Split" => "xxxtreme.split",
        "Street" => "xxxtreme.street",
        "ZeroTrio" => "xxxtreme.zerotrio",
        "Corner" => "xxxtreme.corner",
        "ZeroFour" => "xxxtreme.zerofour",
        "Line" => "xxxtreme.line",
        "Column" => "xxxtreme.column",
        "Dozen" => "xxxtreme.dozen",
        "Red" | "Black" | "Even" | "Odd" | "Low" | "High" => "xxxtreme.red",
        _ => return None,
    })
}

const XXXTREME_STRAIGHT: &str = "xxxtreme.straight.authored_v1";

/// Every `XXXtreme` leg lives on one space: the pocket × the authored multiplier class of the
/// straight on that pocket. Only straights carry multipliers and the selection is
/// exchangeable across pockets, so each class has the straight row's joint win probability.
fn xxxtreme_legs(ctx: Context<'_>, legs: &[Leg]) -> Result<Vec<PricedLeg>, QuoteError> {
    let straight = ctx.row(XXXTREME_STRAIGHT)?;
    each(legs, |leg| xxxtreme_leg(ctx, leg, straight))
}

fn xxxtreme_leg(ctx: Context<'_>, leg: &Leg, straight: &LawRow) -> Result<PricedLeg, QuoteError> {
    let game = GameId::XxxtremeLightningRoulette;
    let id = xxxtreme_row(&leg.family).ok_or_else(|| unknown(game, leg))?;
    let pockets =
        roulette::european_pockets(&leg.family, leg.target).ok_or_else(|| unknown(game, leg))?;
    let row = ctx.row(id)?;
    let classes: Vec<(Ratio, i64)> = straight
        .outcomes
        .iter()
        .zip(law::row_outcomes(straight, leg.stake)?)
        .filter(|((_, gross), _)| gross.is_positive())
        .map(|(&(probability, _), outcome)| (probability, outcome.net))
        .collect();
    let win = law::max_profit(&law::row_outcomes(row, leg.stake)?).0;
    let mut probabilities = Vec::new();
    let mut nets = Vec::new();
    for pocket in 0..roulette::EUROPEAN_POCKETS {
        for &(probability, straight_net) in &classes {
            probabilities.push(probability);
            nets.push(match (pockets.contains(&pocket), id == XXXTREME_STRAIGHT) {
                (false, _) => -leg.stake.0,
                (true, true) => straight_net,
                (true, false) => win,
            });
        }
    }
    let joint = Joint {
        space: Space::XxxtremeSpin,
        probabilities,
        nets,
    };
    let source = Some(straight.digest);
    joint_leg(
        row,
        leg,
        LegClass::Earns,
        Horizon::SingleDraw,
        joint,
        source,
    )
}

fn point_number(leg: &Leg) -> Option<u8> {
    leg.target
        .single_number()
        .and_then(|n| u8::try_from(n).ok())
}

/// A leg one roll settles or leaves waiting, on the shared 36-dice space.
fn craps_roll_leg(
    row: &LawRow,
    leg: &Leg,
    bet: RollBet,
    horizon: Horizon,
) -> Result<PricedLeg, QuoteError> {
    let joint = Joint {
        space: Space::CrapsRoll,
        probabilities: vec![Ratio::new(1, 36)?; 36],
        nets: craps::roll_nets(bet, leg.stake)?,
    };
    joint_leg(row, leg, LegClass::Earns, horizon, joint, None)
}

/// A removable bet over the policy's window of N eligible rolls; with N = 1 it is a
/// one-roll leg that shares the roll's exact joint law.
fn craps_window(
    ctx: Context<'_>,
    leg: &Leg,
    bet: WindowBet,
    id: &str,
) -> Result<PricedLeg, QuoteError> {
    if !bet.valid() {
        return Err(unknown(GameId::Craps, leg));
    }
    let rolls = ctx.policy.craps_window_rolls;
    let row = ctx.row(id)?;
    let horizon = Horizon::RollWindow { rolls };
    if rolls == 1 {
        return craps_roll_leg(row, leg, RollBet::Window(bet), horizon);
    }
    let outcomes = craps::window_outcomes(bet, leg.stake, rolls)?;
    exact_leg(row, leg, outcomes, LegClass::Earns, horizon)
}

fn craps_line(
    ctx: Context<'_>,
    leg: &Leg,
    id: &str,
    needs_point: bool,
) -> Result<PricedLeg, QuoteError> {
    let TableState::Craps { point } = ctx.table else {
        return Err(wrong_state(GameId::Craps, "craps"));
    };
    let row = ctx.row(id)?;
    if point.is_some() == needs_point {
        row_leg(row, leg, LegClass::Earns, Horizon::ResolvedLife)
    } else {
        let reason = UnpricedReason::ContractStateNotPriced;
        unpriced_leg(row, leg, LegClass::Earns, Horizon::ResolvedLife, reason)
    }
}

fn craps_odds(ctx: Context<'_>, leg: &Leg, take: bool) -> Result<PricedLeg, QuoteError> {
    let point = leg.target.single_number().unwrap_or(0);
    let id = craps::odds_row(take, point).ok_or_else(|| unknown(GameId::Craps, leg))?;
    row_leg(
        ctx.row(id)?,
        leg,
        LegClass::EarnsWhenPositive,
        Horizon::ResolvedLife,
    )
}

fn window_row(prefix: &str, n: u8) -> String {
    let base = match n {
        4 | 10 => 4,
        5 | 9 => 5,
        _ => 6,
    };
    format!("{prefix}.{base}")
}

fn craps_leg(ctx: Context<'_>, leg: &Leg) -> Result<PricedLeg, QuoteError> {
    if !matches!(ctx.table, TableState::Craps { .. }) {
        return Err(wrong_state(GameId::Craps, "craps"));
    }
    let point = point_number(leg).unwrap_or(0);
    let one_roll = |id: &str, prop: Prop| {
        craps_roll_leg(ctx.row(id)?, leg, RollBet::Prop(prop), Horizon::SingleDraw)
    };
    match leg.family.as_str() {
        "Pass" => craps_line(ctx, leg, "craps.pass_come", false),
        "Come" => craps_line(ctx, leg, "craps.pass_come", true),
        "DontPass" => craps_line(ctx, leg, "craps.dont_pass_come", false),
        "DontCome" => craps_line(ctx, leg, "craps.dont_pass_come", true),
        "Win" => craps_window(
            ctx,
            leg,
            WindowBet::Place(point),
            &window_row("craps.place_win", point),
        ),
        "Lose" => craps_window(
            ctx,
            leg,
            WindowBet::Lay(point),
            &window_row("craps.place_lose", point),
        ),
        "Hard" => craps_window(
            ctx,
            leg,
            WindowBet::Hard(point),
            &window_row("craps.hard", point),
        ),
        "Field" => one_roll("craps.field", Prop::Field),
        "Seven" => one_roll("craps.seven", Prop::Seven),
        "Craps" => one_roll("craps.any_craps", Prop::AnyCraps),
        "Two" => one_roll("craps.two_twelve", Prop::Total(2)),
        "Twelve" => one_roll("craps.two_twelve", Prop::Total(12)),
        "Three" => one_roll("craps.three_eleven", Prop::Total(3)),
        "Eleven" => one_roll("craps.three_eleven", Prop::Total(11)),
        "Ce" => one_roll("craps.ce", Prop::Ce),
        CRAPS_TAKE_ODDS => craps_odds(ctx, leg, true),
        CRAPS_LAY_ODDS => craps_odds(ctx, leg, false),
        _ => Err(unknown(GameId::Craps, leg)),
    }
}

/// Class nets `[player, banker other, banker six, tie]` for a Baccarat class-law family.
fn baccarat_nets(
    family: &str,
    stake: Cents,
    no_commission: bool,
) -> Result<Option<([i64; 4], &'static str)>, QuoteError> {
    let s = stake.0;
    Ok(Some(match (family, no_commission) {
        ("Player", _) => ([s, -s, -s, 0], "baccarat.player"),
        ("Banker", false) => {
            let win = scaled(stake, 95, 100)?;
            ([-s, win, win, 0], "baccarat.banker_commission")
        }
        ("Banker", true) => (
            [-s, s, scaled(stake, 1, 2)?, 0],
            "baccarat.banker_no_commission",
        ),
        ("Tie", _) => ([-s, -s, -s, scaled(stake, 8, 1)?], "baccarat.tie"),
        ("SuperSix", true) => ([-s, -s, scaled(stake, 15, 1)?, -s], "baccarat.super_six"),
        _ => return Ok(None),
    }))
}

fn baccarat_side_row(family: &str) -> Option<&'static str> {
    Some(match family {
        "PlayerPair" | "BankerPair" => "baccarat.pair",
        "EitherPair" => "baccarat.either_pair",
        "PerfectPair" => "baccarat.perfect_pair",
        "PlayerBonus" => "baccarat.player_bonus",
        "BankerBonus" => "baccarat.banker_bonus",
        _ => return None,
    })
}

const BACCARAT_CONDITIONAL: &[u8] = b"baccarat:remaining-shoe-class-law:v1";
const DRAGON_TIGER_CONDITIONAL: &[u8] = b"dragon-tiger:remaining-shoe-class-law:v1";

fn baccarat_leg(
    ctx: Context<'_>,
    leg: &Leg,
    shoe: &ShoeState,
    law: Option<BaccaratLaw>,
    no_commission: bool,
) -> Result<PricedLeg, QuoteError> {
    let game = GameId::Baccarat;
    if let Some(id) = baccarat_side_row(&leg.family) {
        return fresh_only(ctx, shoe, id, leg, SIDE_BET);
    }
    let (nets, id) = baccarat_nets(&leg.family, leg.stake, no_commission)?.ok_or_else(|| {
        QuoteError::UnavailableInState {
            game,
            family: leg.family.clone(),
        }
    })?;
    let class = if matches!(leg.family.as_str(), "Player" | "Banker") {
        LegClass::Earns
    } else {
        SIDE_BET
    };
    let row = ctx.row(id)?;
    let Some(law) = law else {
        return unpriced_leg(
            row,
            leg,
            class,
            Horizon::SingleDraw,
            UnpricedReason::ShoeTooSmall,
        );
    };
    let joint = Joint {
        space: Space::BaccaratClasses,
        probabilities: vec![law.player, law.banker_other, law.banker_six, law.tie],
        nets: nets.to_vec(),
    };
    let source = Some(Digest::of_bytes(BACCARAT_CONDITIONAL));
    joint_leg(row, leg, class, Horizon::SingleDraw, joint, source)
}

fn baccarat_legs(ctx: Context<'_>, legs: &[Leg]) -> Result<Vec<PricedLeg>, QuoteError> {
    let TableState::Baccarat {
        shoe,
        no_commission,
    } = ctx.table
    else {
        return Err(wrong_state(GameId::Baccarat, "baccarat"));
    };
    let needs_law = legs
        .iter()
        .any(|leg| baccarat_side_row(&leg.family).is_none());
    let law = if needs_law { baccarat_law(shoe)? } else { None };
    each(legs, |leg| {
        baccarat_leg(ctx, leg, shoe, law, *no_commission)
    })
}

fn dragon_tiger_leg(
    ctx: Context<'_>,
    leg: &Leg,
    shoe: &ShoeState,
    law: Option<DragonTigerLaw>,
) -> Result<PricedLeg, QuoteError> {
    let s = leg.stake.0;
    let half_loss = scaled(leg.stake, 1, 2)? - s;
    let (nets, id, class) = match leg.family.as_str() {
        "Dragon" => ([s, -s, half_loss], "dragon-tiger.main", LegClass::Earns),
        "Tiger" => ([-s, s, half_loss], "dragon-tiger.main", LegClass::Earns),
        "Tie" => (
            [-s, -s, scaled(leg.stake, 11, 1)?],
            "dragon-tiger.tie",
            SIDE_BET,
        ),
        "SuitedTie" => return fresh_only(ctx, shoe, "dragon-tiger.suited_tie", leg, SIDE_BET),
        _ => return Err(unknown(GameId::DragonTiger, leg)),
    };
    let row = ctx.row(id)?;
    let Some(law) = law else {
        return unpriced_leg(
            row,
            leg,
            class,
            Horizon::SingleDraw,
            UnpricedReason::ShoeTooSmall,
        );
    };
    let joint = Joint {
        space: Space::DragonTigerClasses,
        probabilities: vec![law.dragon, law.tiger, law.tie],
        nets: nets.to_vec(),
    };
    let source = Some(Digest::of_bytes(DRAGON_TIGER_CONDITIONAL));
    joint_leg(row, leg, class, Horizon::SingleDraw, joint, source)
}

fn dragon_tiger_legs(ctx: Context<'_>, legs: &[Leg]) -> Result<Vec<PricedLeg>, QuoteError> {
    let shoe = shoe_of(ctx, GameId::DragonTiger)?;
    let law = dragon_tiger_law(&shoe)?;
    each(legs, |leg| dragon_tiger_leg(ctx, leg, &shoe, law))
}

const BOOSTED_CONDITIONAL: &str = "boosted-baccarat:remaining-shoe-identity-law:v1";

/// Player or Banker net on every outcome of the boosted coup: a tie, then each Player boost,
/// then each Banker boost (the order of [`boosted_space`]).
fn boosted_nets(
    row: &LawRow,
    leg: &Leg,
    law: &BoostedLaw,
    banker: bool,
) -> Result<Vec<i64>, QuoteError> {
    let stake = leg.stake.0;
    let fee = law::fee(row, leg.stake)?.0;
    let lose = stake.checked_add(fee).ok_or(QuoteError::Overflow)?;
    let returned = if banker {
        scaled(leg.stake, 95, 100)?
    } else {
        stake
    };
    let win = |boost: i64| -> Result<i64, QuoteError> {
        stake
            .checked_mul(boost)
            .and_then(|profit| profit.checked_add(returned))
            .and_then(|gross| gross.checked_sub(lose))
            .ok_or(QuoteError::Overflow)
    };
    let mut nets = vec![-fee];
    for &(boost, _) in &law.player {
        nets.push(if banker { -lose } else { win(boost)? });
    }
    for &(boost, _) in &law.banker {
        nets.push(if banker { win(boost)? } else { -lose });
    }
    Ok(nets)
}

fn boosted_space(law: &BoostedLaw) -> Vec<Ratio> {
    let sides = law.player.iter().chain(&law.banker).map(|&(_, p)| p);
    std::iter::once(law.tie).chain(sides).collect()
}

/// A Lightning / Golden Wealth main on the remaining-shoe identity law.
fn boosted_main(
    row: &LawRow,
    leg: &Leg,
    law: Option<&BoostedLaw>,
    selector: &Selector,
) -> Result<PricedLeg, QuoteError> {
    let Some(law) = law else {
        let reason = UnpricedReason::ShoeTooSmall;
        return unpriced_leg(row, leg, LegClass::Earns, Horizon::SingleDraw, reason);
    };
    let joint = Joint {
        space: Space::BoostedCoup,
        probabilities: boosted_space(law),
        nets: boosted_nets(row, leg, law, leg.family == "Banker")?,
    };
    let source = Digest::of_json(&(
        BOOSTED_CONDITIONAL,
        selector.count_weights,
        selector.multiplier_weights,
    ))?;
    joint_leg(
        row,
        leg,
        LegClass::Earns,
        Horizon::SingleDraw,
        joint,
        Some(source),
    )
}

fn boosted_leg(
    ctx: Context<'_>,
    game: GameId,
    leg: &Leg,
    shoe: &ShoeState,
    law: Option<&BoostedLaw>,
    selector: &Selector,
) -> Result<PricedLeg, QuoteError> {
    let row_id = |suffix: &str| format!("{}.{suffix}.authored_v3", game.ledger_name());
    let (suffix, class) = match leg.family.as_str() {
        "Player" => return boosted_main(ctx.row(&row_id("player"))?, leg, law, selector),
        "Banker" => return boosted_main(ctx.row(&row_id("banker"))?, leg, law, selector),
        "Tie" => ("tie", LegClass::Earns),
        "PlayerPair" => ("player_pair", SIDE_BET),
        "BankerPair" => ("banker_pair", SIDE_BET),
        _ => return Err(unknown(game, leg)),
    };
    fresh_only(ctx, shoe, &row_id(suffix), leg, class)
}

/// Lightning / Golden Wealth legs: the mains share one exact law over card identities on the
/// public unseen composition; the Tie and the Pairs keep their fresh-shoe benchmark.
fn boosted_legs(
    ctx: Context<'_>,
    game: GameId,
    legs: &[Leg],
    selector: &Selector,
) -> Result<Vec<PricedLeg>, QuoteError> {
    let shoe = shoe_of(ctx, game)?;
    let needs_law = legs
        .iter()
        .any(|leg| matches!(leg.family.as_str(), "Player" | "Banker"));
    let law = if needs_law {
        boosted_law(&shoe, selector)?
    } else {
        None
    };
    each(legs, |leg| {
        boosted_leg(ctx, game, leg, &shoe, law.as_ref(), selector)
    })
}

fn blackjack_leg(ctx: Context<'_>, leg: &Leg) -> Result<PricedLeg, QuoteError> {
    let shoe = shoe_of(ctx, GameId::Blackjack)?;
    match leg.family.as_str() {
        "Main" => {
            let row = ctx.row("blackjack.main.basic_strategy_estimate")?;
            let class = LegClass::NotOffered(NotOfferedReason::DecisionPolicyUnqualified);
            let reason = UnpricedReason::PolicyEstimate;
            let mut priced = unpriced_leg(row, leg, class, Horizon::SingleDraw, reason)?;
            priced.policy = DecisionPolicy::BlackjackBasicStrategyEstimate;
            Ok(priced)
        }
        "PerfectPairs" => fresh_only(ctx, &shoe, "blackjack.perfect_pairs", leg, SIDE_BET),
        "TwentyOneThree" => fresh_only(ctx, &shoe, "blackjack.21_3", leg, SIDE_BET),
        _ => Err(unknown(GameId::Blackjack, leg)),
    }
}

/// The Lightning Main: every round is dealt from a fresh 8-deck shoe, so its state is the
/// carry it redeems, which must be one the v2 model values. The round's law is the carry's
/// potential-adjusted gain, which admission builds from the model (ECONOMY §14).
fn lightning_blackjack_leg(ctx: Context<'_>, leg: &Leg) -> Result<PricedLeg, QuoteError> {
    let TableState::LightningCarry { carry } = ctx.table else {
        return Err(wrong_state(GameId::LightningBlackjack, "lightning carry"));
    };
    let model = ctx.registry.lightning_carry();
    if *carry != Carry::NONE && !(carry.is_held() && model.offers(carry.multiplier)) {
        return Err(wrong_state(GameId::LightningBlackjack, "an offered carry"));
    }
    if leg.family != "Main" {
        return Err(unknown(GameId::LightningBlackjack, leg));
    }
    let row = ctx.row("lightning-blackjack.main.reshuffle_v2")?;
    let class = LegClass::NotOffered(NotOfferedReason::LightningBlackjackCarry);
    let reason = UnpricedReason::PolicyEstimate;
    let mut priced = unpriced_leg(row, leg, class, Horizon::CarryAcrossRounds, reason)?;
    priced.policy = DecisionPolicy::LightningBlackjackHint;
    priced.sources.push(model.digest());
    Ok(priced)
}

/// Stakes up to 25 CHIP are below every provisional cap (ECONOMY §14 "Dream Catcher cap basis").
const DREAM_CATCHER_UNCAPPED_STAKE: Cents = Cents(2_500);

fn dream_catcher_leg(ctx: Context<'_>, leg: &Leg) -> Result<PricedLeg, QuoteError> {
    let number = match leg.family.as_str() {
        "One" => 1,
        "Two" => 2,
        "Five" => 5,
        "Ten" => 10,
        "Twenty" => 20,
        "Forty" => 40,
        _ => return Err(unknown(GameId::DreamCatcher, leg)),
    };
    let row = ctx.row(&format!("dream-catcher.{number}"))?;
    let class = LegClass::NoEdge(NoEdgeReason::CapBasisOpen);
    if leg.stake <= DREAM_CATCHER_UNCAPPED_STAKE {
        row_leg(row, leg, class, Horizon::SingleDraw)
    } else {
        unpriced_leg(
            row,
            leg,
            class,
            Horizon::SingleDraw,
            UnpricedReason::CapLawNotTabulated,
        )
    }
}

/// Mega Ball cards share one draw and one return cap. A single card is priced by its own law,
/// or at a tabulated price by the exact capped edge of `mega_ball.json`. A book of several
/// cards where the cap cannot bind (`cap_cannot_bind`) is priced card by card at the exact
/// capped edge (at a price `mega_ball.json` does not tabulate, the card's own law, which the
/// cap never acts on) and has no exact joint law (ticket 24); one where it can bind is
/// unpriced.
fn mega_ball_legs(ctx: Context<'_>, legs: &[Leg]) -> Result<Vec<PricedLeg>, QuoteError> {
    let row = ctx.row("mega-ball.card.authored_v1")?;
    if let Some(leg) = legs.iter().find(|leg| leg.family != "CardPurchase") {
        return Err(unknown(GameId::MegaBall, leg));
    }
    if let [leg] = legs {
        return mega_ball_card(ctx, row, leg).map(|priced| vec![priced]);
    }
    let stakes: Vec<i64> = legs.iter().map(|leg| leg.stake.0).collect();
    if !mega::cap_cannot_bind(&stakes) {
        let reason = UnpricedReason::CapLawNotTabulated;
        return each(legs, |leg| {
            unpriced_leg(row, leg, LegClass::Earns, Horizon::SingleDraw, reason)
        });
    }
    each(legs, |leg| {
        let mut priced = row_leg(row, leg, LegClass::Earns, Horizon::SingleDraw)?;
        if let Some(edge) = ctx.registry.mega_capped_edge(leg.stake) {
            priced.terms.cost = Some(leg.stake.ratio().checked_mul(edge)?);
            priced.sources.push(ctx.registry.mega_digest());
        }
        Ok(priced)
    })
}

/// One Mega Ball card: its own law below the cap, else the tabulated capped edge.
fn mega_ball_card(ctx: Context<'_>, row: &LawRow, leg: &Leg) -> Result<PricedLeg, QuoteError> {
    let Some(RoundCap::Return { cents: cap }) = row.round_cap else {
        return Err(QuoteError::MissingLaw("mega-ball round cap".into()));
    };
    let card_return = law::max_profit(&law::row_outcomes(row, leg.stake)?)
        .checked_add(leg.stake)
        .ok_or(QuoteError::Overflow)?;
    if card_return <= cap {
        return row_leg(row, leg, LegClass::Earns, Horizon::SingleDraw);
    }
    let mut priced = unpriced_leg(
        row,
        leg,
        LegClass::Earns,
        Horizon::SingleDraw,
        UnpricedReason::CapLawNotTabulated,
    )?;
    let Some(edge) = ctx.registry.mega_capped_edge(leg.stake) else {
        return Ok(priced);
    };
    priced.unpriced = None;
    priced.terms.cost = Some(leg.stake.ratio().checked_mul(edge)?);
    priced.terms.max_profit = cap.checked_sub(leg.stake).ok_or(QuoteError::Overflow)?;
    priced.sources.push(ctx.registry.mega_digest());
    priced.terms.law = format!("mega_ball.json:per_stake_single_card.{}", leg.stake.0);
    Ok(priced)
}
