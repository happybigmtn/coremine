//! The §3.3 and §3.4 constants as integers at scale 10¹⁸.

use crate::fixed::Fixed;

/// `d_168 = 2^(−1/168)`, the hourly decay of a 7-day half-life, rounded up (ECONOMY §3.3).
pub const D_168: Fixed = Fixed::from_raw(995_882_623_658_297_424);
/// `d_720 = 2^(−1/720)`, the hourly decay of a 30-day half-life, rounded up.
pub const D_720: Fixed = Fixed::from_raw(999_037_758_833_783_389);
/// `d_2160 = 2^(−1/2160)`, the hourly decay of a 90-day half-life, rounded up.
pub const D_2160: Fixed = Fixed::from_raw(999_679_150_010_888_888);
/// `L = ln(365·0.3/ψ) = ln(109,500)`, rounded up.
pub const L: Fixed = Fixed::from_raw(11_603_679_828_238_692_564);
/// The A5 constant `c = ⌊2·10³⁶ / L⌋`, i.e. `2/L` rounded down (stricter) (ECONOMY §3.4).
pub const A5_C: Fixed = Fixed::from_raw(172_359_116_211_807_560);
/// `ln(365/ψ_c) = ln(365,000)` for `ψ_c = 10⁻³`, rounded up, the numerator of the
/// certificate rate.
pub const LN_365_OVER_PSI_C: Fixed = Fixed::from_raw(12_807_652_632_564_628_556);
