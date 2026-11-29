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

    pub(crate) fn is_zero(self) -> bool {
        self.0 == 0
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
    use super::Micro;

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
