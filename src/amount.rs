//! Exact amounts of money with four decimal places.

use std::fmt;

/// The number of decimal places an amount keeps.
const DECIMALS: usize = 4;

/// The number of ten-thousandths in one unit.
const SCALE: i64 = 10_000;

/// An exact amount of money, stored as a whole number of ten-thousandths.
///
/// For example, `1.5` is stored as `15_000`. The engine only adds and subtracts
/// amounts, so integer arithmetic is exact and never needs rounding.
#[derive(Debug, Default, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Amount(i64);

impl Amount {
    pub const ZERO: Amount = Amount(0);

    /// Parses an amount written as one or more digits, optionally followed by a
    /// decimal point and one to four digits, such as `1`, `1.5` or `0.0001`.
    ///
    /// Returns `None` for any other text, such as `-1`, `.5`, `1.23456` or
    /// `1e2`, and for values too large to represent.
    pub fn parse(text: &str) -> Option<Amount> {
        let (whole, fraction) = match text.split_once('.') {
            Some((_, "")) => return None,
            Some(parts) => parts,
            None => (text, ""),
        };
        let is_digits = |part: &str| part.bytes().all(|byte| byte.is_ascii_digit());
        if whole.is_empty()
            || fraction.len() > DECIMALS
            || !is_digits(whole)
            || !is_digits(fraction)
        {
            return None;
        }

        let whole_units = whole.parse::<i64>().ok()?.checked_mul(SCALE)?;
        // A fraction with fewer than four digits is padded on the right: "5" is 5000.
        let fraction_units = if fraction.is_empty() {
            0
        } else {
            fraction.parse::<i64>().ok()? * 10_i64.pow((DECIMALS - fraction.len()) as u32)
        };
        whole_units.checked_add(fraction_units).map(Amount)
    }

    /// Returns `None` if the result is out of range.
    pub fn checked_add(self, other: Amount) -> Option<Amount> {
        self.0.checked_add(other.0).map(Amount)
    }

    /// Returns `None` if the result is out of range.
    pub fn checked_sub(self, other: Amount) -> Option<Amount> {
        self.0.checked_sub(other.0).map(Amount)
    }

    /// Builds an amount from a number of ten-thousandths, for tests in other modules.
    #[cfg(test)]
    pub fn from_units(units: i64) -> Amount {
        Amount(units)
    }
}

impl fmt::Display for Amount {
    /// Writes the amount with exactly four decimal places, such as `-80.0000`.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let sign = if self.0 < 0 { "-" } else { "" };
        let units = self.0.unsigned_abs();
        let scale = SCALE as u64;
        write!(f, "{sign}{}.{:0DECIMALS$}", units / scale, units % scale)
    }
}

#[cfg(test)]
mod tests {
    use proptest::prelude::*;

    use super::*;

    const MAX: &str = "922337203685477.5807";

    #[test]
    fn parses_valid_amounts() {
        let cases = [
            ("1", 10_000),
            ("1.5", 15_000),
            ("0.0001", 1),
            ("1.2345", 12_345),
            ("007.50", 75_000),
            ("0", 0),
            (MAX, i64::MAX),
        ];
        for (text, units) in cases {
            assert_eq!(Amount::parse(text), Some(Amount(units)), "{text}");
        }
    }

    #[test]
    fn rejects_invalid_amounts() {
        let cases = [
            "",
            ".",
            "-1.0",
            "+1.0",
            "1.23456",
            "1.50000",
            ".5",
            "5.",
            "1e2",
            "1,000.50",
            "1.2.3",
            "abc",
            " 1",
            "922337203685477.5808",
            "9223372036854775807",
        ];
        for text in cases {
            assert_eq!(Amount::parse(text), None, "{text}");
        }
    }

    #[test]
    fn formats_with_four_decimal_places() {
        let cases = [
            (15_000, "1.5000"),
            (0, "0.0000"),
            (1, "0.0001"),
            (-800_000, "-80.0000"),
            (-5, "-0.0005"),
            (i64::MAX, MAX),
            (i64::MIN, "-922337203685477.5808"),
        ];
        for (units, text) in cases {
            assert_eq!(Amount(units).to_string(), text);
        }
    }

    #[test]
    fn arithmetic_reports_out_of_range_results() {
        let smallest = Amount(1);
        assert_eq!(Amount(i64::MAX).checked_add(smallest), None);
        assert_eq!(Amount(i64::MIN).checked_sub(smallest), None);
        assert_eq!(
            Amount(15_000).checked_sub(Amount(20_000)),
            Some(Amount(-5_000))
        );
    }

    proptest! {
        /// Mostly digit-like text, to reach the edge cases, plus arbitrary text.
        #[test]
        fn parsing_any_text_never_panics(text in "[0-9.+e-]{0,25}|.{0,25}") {
            let _ = Amount::parse(&text);
        }

        #[test]
        fn formatting_then_parsing_gives_the_same_amount(units in 0..=i64::MAX) {
            let amount = Amount(units);
            prop_assert_eq!(Amount::parse(&amount.to_string()), Some(amount));
        }
    }
}
