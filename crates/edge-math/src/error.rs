use core::fmt;

/// Why a fixed-point computation could not produce a value.
///
/// Every variant is a caller-visible refusal; nothing in the crate panics.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MathError {
    /// A result or an intermediate does not fit its integer type.
    Overflow,
    /// A divisor (a denominator, an anchor, a capacity) is zero.
    DivisionByZero,
    /// `ln` was asked for the logarithm of a value ≤ 0.
    NonPositiveLogArgument,
    /// A law has no outcomes.
    EmptyLaw,
    /// A law's outcome weights do not sum to its denominator.
    WeightsDoNotSumToDenominator,
    /// A two-point bound's mean lies outside `[−max profit, max gain]`, or a range bound is
    /// negative.
    MeanOutsideRange,
    /// A value that must be ≥ 0 (a variance, a capacity) is negative.
    NegativeValue,
    /// A root-grid index is above 80.
    GridIndexOutOfRange,
}

impl fmt::Display for MathError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let message = match self {
            Self::Overflow => "fixed-point overflow: the value does not fit its integer type",
            Self::DivisionByZero => "division by zero",
            Self::NonPositiveLogArgument => "logarithm of a value that is not positive",
            Self::EmptyLaw => "a law needs at least one outcome",
            Self::WeightsDoNotSumToDenominator => "outcome weights must sum to the denominator",
            Self::MeanOutsideRange => {
                "the two-point bound needs max profit ≥ 0, max gain ≥ 0 and −M ≤ C ≤ g⁺"
            }
            Self::NegativeValue => "a variance or capacity must not be negative",
            Self::GridIndexOutOfRange => "root-grid index must be in 0..=80",
        };
        f.write_str(message)
    }
}

impl core::error::Error for MathError {}
