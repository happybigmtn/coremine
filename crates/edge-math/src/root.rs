//! The Lundberg root grid and the root interpolation of ECONOMY §3.3 (decision D02).

use crate::error::MathError;
use crate::fixed::{signed_mul_div, Fixed, Rounding, SCALE};
use crate::wide::mul_div_floor;

/// The number of grid points, `r_j` for `j = 0 … 80`.
pub const GRID_POINTS: usize = 81;

/// `⌊10^(i/10)·10³⁶⌋` for `i = 0 … 9`.
const TENTH_POWERS: [u128; 10] = [
    1_000_000_000_000_000_000_000_000_000_000_000_000,
    1_258_925_411_794_167_210_423_954_106_395_800_606,
    1_584_893_192_461_113_485_202_101_373_391_507_013,
    1_995_262_314_968_879_601_352_455_396_739_535_557,
    2_511_886_431_509_580_111_085_032_067_799_327_394,
    3_162_277_660_168_379_331_998_893_544_432_718_533,
    3_981_071_705_534_972_507_702_523_050_877_520_434,
    5_011_872_336_272_722_850_015_541_868_849_457_680,
    6_309_573_444_801_932_494_343_601_366_223_438_646,
    7_943_282_347_242_815_020_659_182_828_363_879_325,
];

/// The root grid `r_j = 10^(−9 + j/10)` per CHIP, expressed per atomic unit at a declared
/// atomic scale (100 per CHIP locally, 10⁶ on chain) and rounded down.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct RootGrid {
    atomic_per_chip: u128,
}

impl RootGrid {
    /// The grid for `atomic_per_chip` atomic units per CHIP.
    ///
    /// # Errors
    ///
    /// [`MathError::DivisionByZero`] if `atomic_per_chip` is zero.
    pub const fn new(atomic_per_chip: u128) -> Result<Self, MathError> {
        if atomic_per_chip == 0 {
            return Err(MathError::DivisionByZero);
        }
        Ok(Self { atomic_per_chip })
    }

    /// `r_j` per atomic unit at scale 10¹⁸, rounded down.
    ///
    /// # Errors
    ///
    /// [`MathError::GridIndexOutOfRange`] if `j > 80`.
    pub fn rate(&self, j: usize) -> Result<Fixed, MathError> {
        if j >= GRID_POINTS {
            return Err(MathError::GridIndexOutOfRange);
        }
        let decade = 10_u128.pow(9 + u32::try_from(j / 10).map_err(|_| MathError::Overflow)?);
        let per_chip = mul_div_floor(TENTH_POWERS[j % 10], decade, SCALE * SCALE)?;
        let raw = per_chip / self.atomic_per_chip;
        i128::try_from(raw)
            .map(Fixed::from_raw)
            .map_err(|_| MathError::Overflow)
    }

    /// Every `r_j`, `j = 0 … 80`.
    ///
    /// # Errors
    ///
    /// As [`RootGrid::rate`].
    pub fn rates(&self) -> Result<[Fixed; GRID_POINTS], MathError> {
        let mut rates = [Fixed::ZERO; GRID_POINTS];
        for (j, rate) in rates.iter_mut().enumerate() {
            *rate = self.rate(j)?;
        }
        Ok(rates)
    }

    /// `R_W` from a window's summed cumulant on this grid: the first crossing from `≤ 0` to
    /// `> 0`, linearly interpolated between the two grid points around it and rounded
    /// down; 0 when every sum is 0 (an empty window) or the sum is already positive at
    /// `r_0`; `r_80` when it never becomes positive.
    ///
    /// # Errors
    ///
    /// [`MathError::Overflow`] if the interpolation overflows.
    pub fn interpolate_root(&self, k_sum: &[Fixed; GRID_POINTS]) -> Result<Fixed, MathError> {
        if k_sum.iter().all(|value| *value == Fixed::ZERO) {
            return Ok(Fixed::ZERO);
        }
        let Some(j) = k_sum.iter().position(|value| *value > Fixed::ZERO) else {
            return self.rate(GRID_POINTS - 1);
        };
        let Some(below) = j.checked_sub(1) else {
            return Ok(Fixed::ZERO);
        };
        let (low, high) = (self.rate(below)?, self.rate(j)?);
        let (k_low, k_high) = (k_sum[below].raw(), k_sum[j].raw());
        let span = k_high.checked_sub(k_low).ok_or(MathError::Overflow)?;
        let step = signed_mul_div(
            high.checked_sub(low)?.raw(),
            k_low.checked_neg().ok_or(MathError::Overflow)?,
            span,
            Rounding::Down,
        )?;
        low.checked_add(Fixed::from_raw(step))
    }
}
