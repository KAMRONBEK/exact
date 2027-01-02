#[cfg(exact_core_no_std)]
#[allow(unused_imports)]
use crate::no_std_prelude::*;
use crate::{LayoutSum, LayoutUnit};
use core::str::FromStr;

/// An authored CSS percentage, expressed in decimal. The default is zero.
/// Stored as three 32-bit words (align 4) so `LengthValue` stays 16 bytes instead of 24.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Hash)]
pub struct AuthoredPercentage {
    coeff_lo: u32,
    coeff_hi: u32,
    exponent: i32,
}

impl AuthoredPercentage {
    #[inline]
    const fn from_parts(coefficient: i64, exponent: i32) -> Self {
        let bits = coefficient as u64;
        Self {
            coeff_lo: bits as u32,
            coeff_hi: (bits >> 32) as u32,
            exponent,
        }
    }

    #[inline]
    const fn coefficient(self) -> i64 {
        ((self.coeff_hi as u64) << 32 | (self.coeff_lo as u64)) as i64
    }
}

impl FromStr for AuthoredPercentage {
    type Err = &'static str;

    fn from_str(value: &str) -> Result<Self, Self::Err> {
        let (decimal, exponent) = match value.split_once(['e', 'E']) {
            Some((decimal, exponent)) => (
                decimal,
                exponent.parse::<i32>().map_err(|_| "percentage exponent")?,
            ),
            None => (value, 0),
        };
        let negative = decimal.starts_with('-');
        let digits = decimal.strip_prefix(['+', '-']).unwrap_or(decimal);
        let (whole, fraction) = digits.split_once('.').unwrap_or((digits, ""));
        if (whole.is_empty() && fraction.is_empty())
            || !whole
                .bytes()
                .chain(fraction.bytes())
                .all(|b| b.is_ascii_digit())
        {
            return Err("percentage number");
        }
        let joined = format!("{whole}{fraction}");
        let trimmed = joined.trim_end_matches('0');
        if trimmed.is_empty() {
            return Ok(Self::from_basis_points(0));
        }
        let coefficient = trimmed.parse::<i64>().map_err(|_| "percentage precision")?;
        let exponent = exponent
            .saturating_sub(i32::try_from(fraction.len()).map_err(|_| "percentage precision")?)
            .saturating_sub(2)
            .saturating_add(
                i32::try_from(joined.len() - trimmed.len()).map_err(|_| "percentage precision")?,
            );
        Ok(Self::from_parts(
            if negative { -coefficient } else { coefficient },
            exponent,
        ))
    }
}

impl AuthoredPercentage {
    /// Construct from basis points where `10_000` equals `100%`.
    pub const fn from_basis_points(basis_points: i32) -> Self {
        Self::from_parts(basis_points as i64, -4)
    }

    /// An approximate binary fraction for bounds that need no exact units.
    pub fn fraction(self) -> f64 {
        #[cfg(not(exact_core_no_std))]
        let scale = 10f64.powi(self.exponent);
        #[cfg(exact_core_no_std)]
        let scale = libm::pow(10.0, f64::from(self.exponent));
        self.coefficient() as f64 * scale
    }

    // Chromium parses the percentage as a double before narrowing it. Going
    // through a fraction can move it across a single-precision midpoint.
    fn anchor_percent(self) -> Option<f32> {
        let coefficient = self.coefficient();
        let exponent = self.exponent.saturating_add(2);
        // Both operands are exact in binary64 through 2^53 and 10^22.
        let value = if coefficient.unsigned_abs() <= 1 << 53 && exponent.unsigned_abs() <= 22 {
            let power = 10_u128.pow(exponent.unsigned_abs()) as f64;
            if exponent < 0 {
                coefficient as f64 / power
            } else {
                coefficient as f64 * power
            }
        } else {
            format!("{coefficient}e{exponent}").parse::<f64>().ok()?
        };
        Some(value as f32)
    }

    pub fn is_zero(self) -> bool {
        self.coeff_lo == 0 && self.coeff_hi == 0
    }

    /// The exact sum of two authored percentages, as `calc()` adds terms.
    pub fn checked_add(self, other: Self) -> Option<Self> {
        let exponent = self.exponent.min(other.exponent);
        let scale = |p: Self| {
            10_i64
                .checked_pow((p.exponent - exponent).unsigned_abs())
                .and_then(|m| p.coefficient().checked_mul(m))
        };
        Some(Self::from_parts(
            scale(self)?.checked_add(scale(other)?)?,
            exponent,
        ))
    }

    pub fn negated(self) -> Self {
        Self::from_parts(-self.coefficient(), self.exponent)
    }

    /// The percentage of `basis` in raw layout units, exact up to the
    /// remainder of one division, so a `calc()` sum rounds once.
    pub(crate) fn raw_units(self, basis: LayoutUnit) -> f64 {
        let raw = i128::from(basis.raw()) * i128::from(self.coefficient());
        if raw == 0 {
            0.
        } else if self.exponent < 0 {
            10_i128
                .checked_pow(self.exponent.unsigned_abs())
                .map_or(0., |d| (raw / d) as f64 + (raw % d) as f64 / d as f64)
        } else {
            10_i128
                .checked_pow(self.exponent as u32)
                .map_or(f64::INFINITY * raw.signum() as f64, |m| {
                    raw.saturating_mul(m) as f64
                })
        }
    }

    /// `count` times the percentage of `basis` in raw layout units: the whole units,
    /// toward negative infinity, and the fraction of a unit left. The numerator is
    /// multiplied by the count before the one division, so the sum of several equal
    /// percentages is exact where the product of a resolved one is not (LLP 1186 §1.2).
    pub fn sum_against(self, basis: LayoutUnit, count: i64) -> (i128, f64) {
        let raw = (i128::from(basis.raw()) * i128::from(self.coefficient()))
            .saturating_mul(i128::from(count));
        if self.exponent >= 0 {
            let multiplier = 10_i128.checked_pow(self.exponent as u32);
            return (raw.saturating_mul(multiplier.unwrap_or(i128::MAX)), 0.);
        }
        match 10_i128.checked_pow(self.exponent.unsigned_abs()) {
            Some(d) => (raw.div_euclid(d), raw.rem_euclid(d) as f64 / d as f64),
            None => (0, 0.),
        }
    }

    pub(crate) fn against(self, basis: LayoutUnit) -> LayoutUnit {
        const WHOLE: AuthoredPercentage = AuthoredPercentage::from_parts(1, 0);
        if self == WHOLE {
            return basis;
        }
        let raw = i128::from(basis.raw()) * i128::from(self.coefficient());
        let raw = if raw == 0 {
            0
        } else if self.exponent < 0 {
            10_i128
                .checked_pow(self.exponent.unsigned_abs())
                .map_or(0, |denominator| raw / denominator)
        } else {
            let multiplier = 10_i128
                .checked_pow(self.exponent as u32)
                .unwrap_or(i128::MAX);
            raw.saturating_mul(multiplier)
        };
        LayoutUnit::from_raw(raw.clamp(i128::from(i32::MIN), i128::from(i32::MAX)) as i32)
    }
}

/// Distance from the physical low edge for an `anchor()` percentage or
/// the `center` keyword (no percentage). Chromium 156 computes the point
/// in single precision, then rounds to the nearest unit, ties away from zero.
pub fn anchor_offset(
    basis: LayoutUnit,
    percentage: Option<AuthoredPercentage>,
    reversed: bool,
) -> Option<LayoutSum> {
    let span = basis.raw() as f32;
    let raw = if let Some(percent) = percentage {
        let value = percent.anchor_percent()?;
        let physical = if reversed { 100. - value } else { value };
        span * physical / 100.
    } else {
        span * 0.5
    };
    #[cfg(not(exact_core_no_std))]
    let rounded = raw.round();
    #[cfg(exact_core_no_std)]
    let rounded = libm::roundf(raw);
    if !rounded.is_finite() {
        return None;
    }
    i64::try_from(rounded as i128).ok().map(LayoutSum::from_raw)
}
