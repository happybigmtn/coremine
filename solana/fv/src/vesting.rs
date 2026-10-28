//! PROTOTYPE of G's mainnet rule. 11:44 ET: the 50% team allocation vests as mining
//! happens and is NOT minted at creation. FINAL (12:42 ET): 15% team / 35% investors /
//! 50% public; when X% of the public share is mined, X% of the team share and X% of the
//! investor share are vested; neither is minted at creation. The 50/50 profile (Bend's
//! current receipt) is the special case investor_alloc = 0, team_alloc = public_alloc.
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
    /// team_alloc + investor_alloc != public_alloc (the 15/35/50 profile needs 15% + 35% = 50%).
    AllocationNotPublic,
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

/// Which non-public class a vest claim is for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Class {
    Team,
    Investor,
}

/// The Gate's counters under the vesting rule, as the prototype state machine of
/// the mainnet program. `mine` is every public reward mint; `claim_vested` is the
/// one new instruction (pull model: no per-claim cost on miners). Generated twice
/// from one body: `supply64` (u64 amounts, u128 products; the production width,
/// aliased as [`Supply`]) and `supply8` (u8 amounts, u16 products; the width Kani
/// can prove exhaustively).
macro_rules! define_supply {
    ($module:ident, $amount:ty, $wide:ty) => {
        pub mod $module {
            use super::{Class, Refusal};
            use crate::MiningError;

            #[derive(Clone, Copy, Debug, PartialEq, Eq)]
            pub struct Supply {
                pub public_alloc: $amount,   // mined_lifetime (50% of max supply)
                pub team_alloc: $amount,     // 15% of max supply
                pub investor_alloc: $amount, // 35% of max supply
                pub mined_total: $amount,
                pub team_minted: $amount,
                pub investor_minted: $amount,
            }

            impl Supply {
                /// Creation: nothing is minted for the team or the investors, and the
                /// two allocations must add up to the public one (15% + 35% = 50%).
                pub fn create(public_alloc: $amount, team_alloc: $amount, investor_alloc: $amount) -> Result<Self, Refusal> {
                    if public_alloc == 0 {
                        return Err(Refusal::ZeroAlloc);
                    }
                    if <$wide>::from(team_alloc) + <$wide>::from(investor_alloc) != <$wide>::from(public_alloc) {
                        return Err(Refusal::AllocationNotPublic);
                    }
                    Ok(Supply { public_alloc, team_alloc, investor_alloc, mined_total: 0, team_minted: 0, investor_minted: 0 })
                }

                /// A public reward mint (the existing Gate path, unchanged).
                pub fn mine(&mut self, reward: $amount) -> Result<(), MiningError> {
                    let after = self.mined_total.checked_add(reward).ok_or(MiningError::IntegerOverflow)?;
                    if after > self.public_alloc {
                        return Err(MiningError::IntegerOverflow);
                    }
                    self.mined_total = after;
                    Ok(())
                }

                fn alloc(&self, class: Class) -> $amount {
                    match class { Class::Team => self.team_alloc, Class::Investor => self.investor_alloc }
                }
                fn minted(&self, class: Class) -> $amount {
                    match class { Class::Team => self.team_minted, Class::Investor => self.investor_minted }
                }

                /// The most a class may have minted now: `floor(mined * alloc / public)`,
                /// rounded DOWN (u128 / wide products: the product of two u64 fits).
                pub fn vested_cap(&self, class: Class) -> $amount {
                    let v = <$wide>::from(self.mined_total) * <$wide>::from(self.alloc(class)) / <$wide>::from(self.public_alloc);
                    v as $amount // <= alloc because mined <= public
                }

                /// What the class may still mint now.
                pub fn claimable(&self, class: Class) -> $amount {
                    self.vested_cap(class).saturating_sub(self.minted(class))
                }

                /// The new instruction: mint `amount` to a class, never beyond its vested cap.
                /// The check is the division-free form `after * public <= mined * alloc`,
                /// equivalent to `after <= floor(mined * alloc / public)`.
                pub fn claim_vested(&mut self, class: Class, amount: $amount) -> Result<(), Refusal> {
                    let after = <$wide>::from(self.minted(class)) + <$wide>::from(amount);
                    if after * <$wide>::from(self.public_alloc) > <$wide>::from(self.mined_total) * <$wide>::from(self.alloc(class)) {
                        return Err(Refusal::OverClaim);
                    }
                    match class {
                        Class::Team => self.team_minted += amount,
                        Class::Investor => self.investor_minted += amount,
                    }
                    Ok(())
                }

                /// Total coins in existence.
                pub fn total_minted(&self) -> $wide {
                    <$wide>::from(self.mined_total) + <$wide>::from(self.team_minted) + <$wide>::from(self.investor_minted)
                }

                /// The inductive invariant: pro-rata vesting for each class, public inside its cap.
                pub fn invariant(&self) -> bool {
                    <$wide>::from(self.team_alloc) + <$wide>::from(self.investor_alloc) == <$wide>::from(self.public_alloc)
                        && self.public_alloc > 0
                        && self.mined_total <= self.public_alloc
                        && <$wide>::from(self.team_minted) * <$wide>::from(self.public_alloc)
                            <= <$wide>::from(self.mined_total) * <$wide>::from(self.team_alloc)
                        && <$wide>::from(self.investor_minted) * <$wide>::from(self.public_alloc)
                            <= <$wide>::from(self.mined_total) * <$wide>::from(self.investor_alloc)
                }
            }
        }
    };
}
define_supply!(supply64, u64, u128);
define_supply!(supply8, u8, u16);
pub use supply64::Supply;
