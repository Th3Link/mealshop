//! Exact non-negative decimals with six fractional digits; no floating point anywhere.
use std::fmt;

const SCALE: u128 = 1_000_000;

/// A quantity in millionths.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct Micro(u128);

impl Micro {
    /// Parses the decimal strings intake accepts (`crate::model::decimal`).
    pub(crate) fn parse(value: &str) -> Option<Self> {
        if !crate::model::decimal(value) {
            return None;
        }
        let (whole, fraction) = value.split_once('.').unwrap_or((value, ""));
        let mut micro = whole.parse::<u128>().ok()?.checked_mul(SCALE)?;
        let mut place = SCALE / 10;
        for digit in fraction.bytes() {
            micro += u128::from(digit - b'0') * place;
            place /= 10;
        }
        Some(Self(micro))
    }

    pub(crate) fn whole(value: u32) -> Self {
        Self(u128::from(value) * SCALE)
    }

    /// The value in millionths.
    pub(crate) fn micros(self) -> u128 {
        self.0
    }

    pub(crate) fn is_zero(self) -> bool {
        self.0 == 0
    }

    /// The exact product in units of 10⁻¹², or `None` on overflow.
    pub(crate) fn product(self, other: Self) -> Option<u128> {
        self.0.checked_mul(other.0)
    }

    /// `numerator / denominator` rounded half up to two decimal places. This is the only place
    /// a value is rounded; callers divide exact sums and say so next to the result.
    pub(crate) fn rounded(numerator: u128, denominator: u128) -> Option<Self> {
        let doubled = denominator.checked_mul(2)?;
        let hundredths = numerator
            .checked_mul(200)?
            .checked_add(denominator)?
            .checked_div(doubled)?;
        hundredths.checked_mul(SCALE / 100).map(Self)
    }

    /// `numerator / denominator` rounded down to two decimal places: the lower end of a range.
    pub(crate) fn rounded_down(numerator: u128, denominator: u128) -> Option<Self> {
        let hundredths = numerator.checked_mul(100)?.checked_div(denominator)?;
        hundredths.checked_mul(SCALE / 100).map(Self)
    }

    /// `numerator / denominator` rounded up to two decimal places: the upper end of a range.
    pub(crate) fn rounded_up(numerator: u128, denominator: u128) -> Option<Self> {
        let hundredths = numerator
            .checked_mul(100)?
            .checked_add(denominator.checked_sub(1)?)?
            .checked_div(denominator)?;
        hundredths.checked_mul(SCALE / 100).map(Self)
    }

    /// The product rounded down to six fractional digits, or `None` on overflow. For the
    /// lower end of a range.
    pub(crate) fn times_floor(self, other: Self) -> Option<Self> {
        self.0
            .checked_mul(other.0)
            .map(|product| Self(product / SCALE))
    }

    /// The product rounded up to six fractional digits, or `None` on overflow. For the upper
    /// end of a range.
    pub(crate) fn times_ceil(self, other: Self) -> Option<Self> {
        let product = self.0.checked_mul(other.0)?;
        product
            .checked_add(SCALE - 1)
            .map(|rounded| Self(rounded / SCALE))
    }

    /// The product, or `None` when it does not fit six fractional digits exactly.
    pub(crate) fn times(self, other: Self) -> Option<Self> {
        let product = self.0.checked_mul(other.0)?;
        (product % SCALE == 0).then_some(Self(product / SCALE))
    }
}

impl fmt::Display for Micro {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let (whole, fraction) = (self.0 / SCALE, self.0 % SCALE);
        if fraction == 0 {
            return write!(f, "{whole}");
        }
        let digits = format!("{fraction:06}");
        write!(f, "{whole}.{}", digits.trim_end_matches('0'))
    }
}

#[cfg(test)]
mod tests {
    #![allow(clippy::unwrap_used)]
    use super::Micro;

    #[test]
    fn division_rounds_half_up_to_two_places() {
        let rounded = |n, d| Micro::rounded(n, d).map(|m| m.to_string());
        assert_eq!(rounded(561_875, 1000).as_deref(), Some("561.88"));
        assert_eq!(rounded(5, 1000).as_deref(), Some("0.01"));
        assert_eq!(rounded(4, 1000).as_deref(), Some("0"));
        assert_eq!(rounded(1, 3).as_deref(), Some("0.33"));
        assert_eq!(rounded(2, 3).as_deref(), Some("0.67"));
        assert_eq!(rounded(1, 0), None);
        assert_eq!(rounded(u128::MAX, 1), None);
        let grams = Micro::parse("4.2").unwrap();
        assert_eq!(
            grams.product(Micro::parse("3.33").unwrap()),
            Some(13_986_000_000_000)
        );
    }

    #[test]
    fn decimals_round_trip_and_multiply_exactly() {
        for text in ["0", "250", "0.5", "1.000001", "999999999999.999999"] {
            assert_eq!(
                Micro::parse(text).map(|m| m.to_string()).as_deref(),
                Some(text)
            );
        }
        assert_eq!(
            Micro::parse("1.50").map(|m| m.to_string()).as_deref(),
            Some("1.5")
        );
        assert_eq!(Micro::parse("1,5"), None);
        let product = Micro::parse("1.5")
            .zip(Micro::parse("2.1"))
            .and_then(|(a, b)| a.times(b));
        assert_eq!(product.map(|m| m.to_string()).as_deref(), Some("3.15"));
        let inexact = Micro::parse("0.000001")
            .zip(Micro::parse("0.5"))
            .and_then(|(a, b)| a.times(b));
        assert_eq!(inexact, None);
        assert!(Micro::parse("2") > Micro::parse("1.999999"));
        assert_eq!(Micro::whole(3).to_string(), "3");
    }
}
