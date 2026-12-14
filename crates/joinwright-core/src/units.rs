//! Exact lengths stored as whole micrometers.

use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::fmt;
use std::ops::{Add, AddAssign, Div, Mul, Neg, Sub, SubAssign};
use thiserror::Error;

const UM_PER_MM: i64 = 1000;

/// A length stored as whole micrometers. No floating point is ever involved.
///
/// Arithmetic panics on overflow in every build profile, because a wrapped value
/// would be a silently wrong dimension. The workspace enables overflow checks in
/// release builds too.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub struct Length(i64);

#[derive(Debug, Clone, PartialEq, Eq, Error)]
pub enum ParseLengthError {
    #[error("empty length")]
    Empty,
    #[error("invalid length {0:?}: expected millimeters such as 18 or 18.5")]
    Invalid(String),
    #[error("length {0:?} is more precise than 1 micrometer")]
    TooPrecise(String),
    #[error("length {0:?} is too large")]
    OutOfRange(String),
}

impl Length {
    pub const ZERO: Length = Length(0);

    pub const fn from_um(um: i64) -> Self {
        Length(um)
    }

    pub const fn mm(mm: i64) -> Self {
        Length(mm * UM_PER_MM)
    }

    /// Tenths of a millimeter: `Length::tenth_mm(25)` is 2.5 mm.
    pub const fn tenth_mm(tenths: i64) -> Self {
        Length(tenths * 100)
    }

    pub const fn um(self) -> i64 {
        self.0
    }

    /// Parses decimal millimeters exactly. Accepted forms are an optional `-`, then
    /// digits with an optional fraction (`18`, `18.5`, `5.`) or a bare fraction (`.5`).
    /// More than three decimals are accepted only when the extra digits are zeros.
    pub fn parse_mm(text: &str) -> Result<Self, ParseLengthError> {
        let text = text.trim();
        if text.is_empty() {
            return Err(ParseLengthError::Empty);
        }
        let invalid = || ParseLengthError::Invalid(text.to_string());
        let out_of_range = || ParseLengthError::OutOfRange(text.to_string());
        let (negative, digits) = match text.strip_prefix('-') {
            Some(rest) => (true, rest),
            None => (false, text),
        };
        let (whole, frac) = digits.split_once('.').unwrap_or((digits, ""));
        let all_digits = |part: &str| part.chars().all(|c| c.is_ascii_digit());
        if (whole.is_empty() && frac.is_empty()) || !all_digits(whole) || !all_digits(frac) {
            return Err(invalid());
        }
        let (frac, extra) = frac.split_at(frac.len().min(3));
        if extra.chars().any(|c| c != '0') {
            return Err(ParseLengthError::TooPrecise(text.to_string()));
        }
        let whole_mm: i128 = if whole.is_empty() {
            0
        } else {
            whole.parse().map_err(|_| out_of_range())?
        };
        let frac_um: i128 = if frac.is_empty() {
            0
        } else {
            format!("{frac:0<3}").parse().map_err(|_| invalid())?
        };
        let magnitude = whole_mm
            .checked_mul(i128::from(UM_PER_MM))
            .and_then(|um| um.checked_add(frac_um))
            .ok_or_else(out_of_range)?;
        let um = if negative { -magnitude } else { magnitude };
        i64::try_from(um).map(Length).map_err(|_| out_of_range())
    }
}

impl fmt::Display for Length {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let sign = if self.0 < 0 { "-" } else { "" };
        let abs = self.0.unsigned_abs();
        let whole = abs / 1000;
        let frac = abs % 1000;
        if frac == 0 {
            write!(f, "{sign}{whole}")
        } else {
            let frac = format!("{frac:03}");
            write!(f, "{sign}{whole}.{}", frac.trim_end_matches('0'))
        }
    }
}

impl Serialize for Length {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&self.to_string())
    }
}

/// Reads millimeters from a decimal string or a number. A number is turned into its
/// shortest decimal text and parsed exactly like a string, so `18.5` is exactly 18.5 mm.
struct LengthVisitor;

impl LengthVisitor {
    fn parse<E: serde::de::Error>(text: &str) -> Result<Length, E> {
        Length::parse_mm(text).map_err(E::custom)
    }
}

impl serde::de::Visitor<'_> for LengthVisitor {
    type Value = Length;

    fn expecting(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("millimeters as a number or a decimal string, such as 18 or \"18.5\"")
    }

    fn visit_str<E: serde::de::Error>(self, value: &str) -> Result<Length, E> {
        Self::parse(value)
    }

    fn visit_i64<E: serde::de::Error>(self, value: i64) -> Result<Length, E> {
        Self::parse(&value.to_string())
    }

    fn visit_u64<E: serde::de::Error>(self, value: u64) -> Result<Length, E> {
        Self::parse(&value.to_string())
    }

    fn visit_f64<E: serde::de::Error>(self, value: f64) -> Result<Length, E> {
        if !value.is_finite() {
            return Err(E::custom(format!("length {value} is not a finite number")));
        }
        // Display prints the shortest decimal text that reads back as the same float,
        // and never uses an exponent, so the text is always one parse_mm reads.
        Self::parse(&format!("{value}"))
    }
}

impl<'de> Deserialize<'de> for Length {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        deserializer.deserialize_any(LengthVisitor)
    }
}

/// The decimal strings `Length::parse_mm` reads: optional surrounding whitespace, an
/// optional `-`, then digits with an optional fraction or a bare fraction, with at most
/// 3 decimals unless the extra ones are zeros. It cannot express the size limit.
#[cfg(feature = "schema")]
const LENGTH_PATTERN: &str = r"^\s*-?([0-9]+(\.[0-9]{0,3}0*)?|\.[0-9]{1,3}0*)\s*$";

#[cfg(feature = "schema")]
impl schemars::JsonSchema for Length {
    fn schema_name() -> std::borrow::Cow<'static, str> {
        "Length".into()
    }

    fn json_schema(_: &mut schemars::SchemaGenerator) -> schemars::Schema {
        // The number limits are the whole millimeters an i64 of micrometers holds. They
        // are exact: an integer past them overflows, and a float this large has no
        // fraction left to fall between them and the true limit.
        schemars::json_schema!({
            "description": "Millimeters, exact to 1 micrometer, so at most 3 decimals: a number such as 18 or 18.5, or the same as a decimal string such as \"18.5\". Always returned as a string.",
            "oneOf": [
                {
                    "type": "number",
                    "minimum": -9_223_372_036_854_775_i64,
                    "maximum": 9_223_372_036_854_775_i64
                },
                {
                    "type": "string",
                    "pattern": LENGTH_PATTERN
                }
            ]
        })
    }
}

impl Add for Length {
    type Output = Length;
    fn add(self, other: Length) -> Length {
        Length(self.0 + other.0)
    }
}

impl Sub for Length {
    type Output = Length;
    fn sub(self, other: Length) -> Length {
        Length(self.0 - other.0)
    }
}

impl AddAssign for Length {
    fn add_assign(&mut self, other: Length) {
        self.0 += other.0;
    }
}

impl SubAssign for Length {
    fn sub_assign(&mut self, other: Length) {
        self.0 -= other.0;
    }
}

impl Neg for Length {
    type Output = Length;
    fn neg(self) -> Length {
        Length(-self.0)
    }
}

impl Mul<i64> for Length {
    type Output = Length;
    fn mul(self, factor: i64) -> Length {
        Length(self.0 * factor)
    }
}

/// Integer division in micrometers. It truncates toward zero, so only divide where
/// the result is exact.
///
/// # Panics
///
/// Panics if the divisor is zero, or on overflow (`i64::MIN / -1`).
impl Div<i64> for Length {
    type Output = Length;
    fn div(self, divisor: i64) -> Length {
        Length(self.0 / divisor)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use proptest::prelude::*;

    #[test]
    fn parses_whole_and_decimal_millimeters() {
        assert_eq!(Length::parse_mm("18"), Ok(Length::from_um(18_000)));
        assert_eq!(Length::parse_mm("18.5"), Ok(Length::from_um(18_500)));
        assert_eq!(Length::parse_mm("0.4"), Ok(Length::from_um(400)));
        assert_eq!(Length::parse_mm(".5"), Ok(Length::from_um(500)));
        assert_eq!(Length::parse_mm("5."), Ok(Length::mm(5)));
        assert_eq!(Length::parse_mm("-.5"), Ok(Length::from_um(-500)));
        assert_eq!(Length::parse_mm("-0"), Ok(Length::ZERO));
        assert_eq!(Length::parse_mm("1.5000"), Ok(Length::from_um(1_500)));
        assert_eq!(Length::parse_mm("-2.25"), Ok(Length::from_um(-2_250)));
        assert_eq!(Length::parse_mm(" 600 "), Ok(Length::mm(600)));
    }

    #[test]
    fn rejects_bad_input() {
        assert_eq!(Length::parse_mm(""), Err(ParseLengthError::Empty));
        for bad in [
            "abc",
            "-",
            ".",
            "1.2.3",
            "1,5",
            "12mm",
            "+5",
            "\u{0661}\u{0662}",
        ] {
            assert!(
                matches!(Length::parse_mm(bad), Err(ParseLengthError::Invalid(_))),
                "{bad}"
            );
        }
        assert!(matches!(
            Length::parse_mm("1.2345"),
            Err(ParseLengthError::TooPrecise(_))
        ));
        assert!(matches!(
            Length::parse_mm("-1.2345"),
            Err(ParseLengthError::TooPrecise(_))
        ));
        assert!(matches!(
            Length::parse_mm("1.0001"),
            Err(ParseLengthError::TooPrecise(_))
        ));
        assert!(matches!(
            Length::parse_mm("99999999999999999"),
            Err(ParseLengthError::OutOfRange(_))
        ));
    }

    #[test]
    fn displays_as_trimmed_millimeters() {
        assert_eq!(Length::from_um(18_000).to_string(), "18");
        assert_eq!(Length::from_um(18_500).to_string(), "18.5");
        assert_eq!(Length::from_um(400).to_string(), "0.4");
        assert_eq!(Length::from_um(-2_250).to_string(), "-2.25");
        assert_eq!(Length::from_um(1).to_string(), "0.001");
        assert_eq!(Length::ZERO.to_string(), "0");
    }

    #[test]
    fn arithmetic_is_exact() {
        assert_eq!(Length::mm(800) - Length::mm(18) * 2, Length::mm(764));
        assert_eq!(Length::mm(5) / 2, Length::tenth_mm(25));
        assert_eq!(-Length::mm(3), Length::mm(-3));
        assert_eq!(Length::from_um(-7) / 2, Length::from_um(-3));
        let mut total = Length::ZERO;
        total += Length::mm(10);
        total -= Length::mm(4);
        assert_eq!(total, Length::mm(6));
    }

    #[test]
    fn serializes_as_millimeter_strings() {
        let json = serde_json::to_string(&Length::from_um(18_500)).unwrap();
        assert_eq!(json, "\"18.5\"");
        let back: Length = serde_json::from_str("\"18.5\"").unwrap();
        assert_eq!(back, Length::from_um(18_500));
    }

    #[test]
    fn lengths_accept_json_numbers() {
        let parse = |json: &str| serde_json::from_str::<Length>(json);
        assert_eq!(parse("18").unwrap(), Length::mm(18));
        assert_eq!(parse("18.5").unwrap(), Length::tenth_mm(185));
        assert_eq!(parse("-3").unwrap(), Length::mm(-3));
        assert_eq!(parse("\"18.5\"").unwrap(), Length::tenth_mm(185));
        assert!(
            parse("0.0005")
                .unwrap_err()
                .to_string()
                .contains("more precise")
        );
        assert!(parse("1e30").unwrap_err().to_string().contains("too large"));
        assert!(parse("true").is_err());

        // Floats that only look short are refused as too precise.
        for json in ["1e-7", "0.30000000000000004"] {
            let error = parse(json).unwrap_err().to_string();
            assert!(error.contains("more precise"), "{json}: {error}");
        }
        // Exponents are read as numbers and parsed from their plain decimal text.
        assert!(parse("1e21").unwrap_err().to_string().contains("too large"));
        assert_eq!(parse("-0.0").unwrap(), Length::ZERO);
        assert_eq!(parse("1.5e2").unwrap(), Length::mm(150));
        assert_eq!(parse("1e-3").unwrap(), Length::from_um(1));
        // Integers above 2^53 stay exact, because they never pass through a float.
        assert_eq!(
            parse("9007199254740993").unwrap(),
            Length::mm(9_007_199_254_740_993)
        );
        // The integer limits, which the schema states as its minimum and maximum.
        assert_eq!(
            parse("9223372036854775").unwrap(),
            Length::mm(9_223_372_036_854_775)
        );
        assert_eq!(
            parse("-9223372036854775").unwrap(),
            Length::mm(-9_223_372_036_854_775)
        );
        for json in [
            "9223372036854776",
            "-9223372036854776",
            "18446744073709551616",
        ] {
            let error = parse(json).unwrap_err().to_string();
            assert!(error.contains("too large"), "{json}: {error}");
        }
        // A string is never read as an exponent, and null is no length.
        assert!(parse("\"1e2\"").is_err());
        assert!(parse("null").is_err());
        // Still written as a string.
        assert_eq!(
            serde_json::to_string(&Length::tenth_mm(185)).unwrap(),
            "\"18.5\""
        );
    }

    #[test]
    fn extremes_round_trip() {
        for um in [i64::MIN, i64::MAX, -1, 0, 1] {
            let length = Length::from_um(um);
            assert_eq!(Length::parse_mm(&length.to_string()), Ok(length), "{um}");
        }
    }

    #[test]
    #[should_panic]
    fn addition_overflow_panics() {
        let _ = Length::from_um(i64::MAX) + Length::from_um(1);
    }

    proptest! {
        #[test]
        fn display_then_parse_round_trips(um in any::<i64>()) {
            let length = Length::from_um(um);
            prop_assert_eq!(Length::parse_mm(&length.to_string()), Ok(length));
        }
    }
}
