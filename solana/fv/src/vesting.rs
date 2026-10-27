//! PROTOTYPE of G's mainnet rule (2026-10-27 11:44 ET): the 50% team allocation
//! vests as mining happens and is NOT minted at token creation.
//!
//! Rule, from Bend's vesting interface (`vectors/bend-35d6a5c/INTERFACE.md`):
//!   vested_team   = floor(mined_public * team_alloc / public_alloc)   (u128, exact)
//!   claimable     = vested_team - claimed
//!   vested_shares = floor(vested_team * bp / 10000) per supporter; the kept share
//!                   is the remainder, so the parts sum to vested_team exactly.
//! The mainnet precondition is team_alloc == public_alloc, so vested_team ==
//! mined_public and `team minted <= 50% of everything minted` at every instant.
//!
//! Mapping to the program (see FV-STATUS.md plan): `mined_public` is the Gate's
//! `NativeSupply.mined_total`, `public_alloc` its `mined_lifetime`, `team_alloc`
//! the `airdrop_ceiling` (r3 sets the two equal), `claimed` the new
//! `team_vested_total`.
use crate::MiningError;

pub const BASIS_POINTS: u128 = 10_000;

/// Which team-allocation rule the build uses.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Rule {
    /// r3 and devnet CMR3: the whole team half is claimable (minted) at creation.
    MintAtCreation,
    /// mainnet: the team half vests as public mining happens.
    VestWithMining,
}

/// The rule this build ships. Devnet (default features): r3 behaviour, unchanged.
#[cfg(feature = "mainnet-vesting")]
pub const ACTIVE_RULE: Rule = Rule::VestWithMining;
#[cfg(not(feature = "mainnet-vesting"))]
pub const ACTIVE_RULE: Rule = Rule::MintAtCreation;

/// Refusals, in Bend's check order (INTERFACE.md).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Refusal {
    ZeroAlloc,
    MinedAboveAlloc,
    TeamNotPublic,
    KeptOutOfRange,
    OverClaim,
}

/// `vested_team`: the most team coins that may exist when `mined_public` public
/// coins have been mined. Never overflows (u64 x u64 fits u128) and is <= team_alloc.
pub fn vested_cap(mined_public: u64, public_alloc: u64, team_alloc: u64) -> Result<u64, Refusal> {
    if public_alloc == 0 {
        return Err(Refusal::ZeroAlloc);
    }
    if mined_public > public_alloc {
        return Err(Refusal::MinedAboveAlloc);
    }
    if team_alloc != public_alloc {
        return Err(Refusal::TeamNotPublic);
    }
    let v = u128::from(mined_public) * u128::from(team_alloc) / u128::from(public_alloc);
    u64::try_from(v).map_err(|_| Refusal::MinedAboveAlloc)
}

/// The team balance that exists once `mined_public` coins are mined, under `rule`.
pub fn team_balance(rule: Rule, mined_public: u64, public_alloc: u64, team_alloc: u64) -> Result<u64, Refusal> {
    let cap = vested_cap(mined_public, public_alloc, team_alloc)?;
    Ok(match rule {
        Rule::MintAtCreation => team_alloc,
        Rule::VestWithMining => cap,
    })
}

/// Supporter shares of `vested_team`: `shares` in basis points of the team half
/// (supporters only), kept share = remainder. The body is one macro so the
/// production-width `split` (u64 amounts, u128 intermediates) and the
/// solver-width `split_small` (u8 amounts, u32 intermediates, used by Kani)
/// are textually the same code.
macro_rules! define_split {
    ($name:ident, $amount:ty, $wide:ty) => {
        /// Returns (per-supporter shares, kept share).
        pub fn $name(vested_team: $amount, shares: &[u32]) -> Result<(Vec<$amount>, $amount), Refusal> {
            let mut total_bp = 0u64;
            let mut parts = Vec::with_capacity(shares.len());
            let mut sum: $wide = 0;
            for &bp in shares {
                if u128::from(bp) > BASIS_POINTS {
                    return Err(Refusal::KeptOutOfRange);
                }
                total_bp += u64::from(bp);
                let part: $wide = <$wide>::from(vested_team) * <$wide>::from(bp) / (BASIS_POINTS as $wide);
                sum += part;
                parts.push(part as $amount);
            }
            if u128::from(total_bp) > BASIS_POINTS {
                return Err(Refusal::KeptOutOfRange);
            }
            Ok((parts, (<$wide>::from(vested_team) - sum) as $amount))
        }
    };
}
define_split!(split, u64, u128);
define_split!(split_small, u8, u32);

/// The Gate's two counters under the vesting rule, as the prototype state machine
/// of the mainnet program. `mine` is every public reward mint; `claim_team_vest`
/// is the one new instruction (pull model: no per-claim cost on miners).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Supply {
    pub public_alloc: u64, // mined_lifetime
    pub team_alloc: u64,   // airdrop_ceiling (== public_alloc on mainnet)
    pub mined_total: u64,
    pub team_minted: u64, // the new team_vested_total
}

impl Supply {
    /// Creation under the vesting rule: nothing is minted for the team.
    pub fn create(public_alloc: u64, team_alloc: u64) -> Result<Self, Refusal> {
        if public_alloc == 0 {
            return Err(Refusal::ZeroAlloc);
        }
        if team_alloc != public_alloc {
            return Err(Refusal::TeamNotPublic);
        }
        Ok(Supply { public_alloc, team_alloc, mined_total: 0, team_minted: 0 })
    }

    /// A public reward mint (the existing Gate path, unchanged).
    pub fn mine(&mut self, reward: u64) -> Result<(), MiningError> {
        let after = self.mined_total.checked_add(reward).ok_or(MiningError::IntegerOverflow)?;
        if after > self.public_alloc {
            return Err(MiningError::IntegerOverflow);
        }
        self.mined_total = after;
        Ok(())
    }

    /// What the team may still mint now. `team_alloc == public_alloc` (enforced at
    /// creation), so the vested cap `floor(mined * team / public)` is exactly
    /// `mined_total`; the program needs no division. `cap_equals_formula` (tests and
    /// the bounded Kani harness `vested_cap_formula_is_identity_16bit`) check this.
    pub fn claimable(&self) -> u64 {
        self.mined_total.saturating_sub(self.team_minted)
    }

    /// The new instruction: mint `amount` to the team, never beyond the vested cap.
    pub fn claim_team_vest(&mut self, amount: u64) -> Result<(), Refusal> {
        if amount > self.claimable() {
            return Err(Refusal::OverClaim);
        }
        self.team_minted += amount; // amount <= cap - team_minted, so no overflow
        Ok(())
    }

    /// Total coins in existence.
    pub fn total_minted(&self) -> u128 {
        u128::from(self.mined_total) + u128::from(self.team_minted)
    }
}
