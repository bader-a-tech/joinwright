//! Exact lengths stored as whole micrometers.

use serde::{Deserialize, Deserializer, Serialize, Serializer};
use std::fmt;
use std::ops::{Add, AddAssign, Div, Mul, Neg, Sub, SubAssign};
use thiserror::Error;

const UM_PER_MM: i64 = 1000;

/// A length stored as whole micrometers. No floating point is ever involved.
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

    /// Parses decimal millimeters such as "18", "18.5" or "-0.25" exactly.
    pub fn parse_mm(text: &str) -> Result<Self, ParseLengthError> {
        let text = text.trim();
        if text.is_empty() {
            return Err(ParseLengthError::Empty);
        }
        let invalid = || ParseLengthError::Invalid(text.to_string());
        let (negative, digits) = match text.strip_prefix('-') {
            Some(rest) => (true, rest),
            None => (false, text),
        };
        let (whole, frac) = digits.split_once('.').unwrap_or((digits, ""));
        let all_digits = |part: &str| part.chars().all(|c| c.is_ascii_digit());
        if (whole.is_empty() && frac.is_empty()) || !all_digits(whole) || !all_digits(frac) {
            return Err(invalid());
        }
        if frac.len() > 3 {
            return Err(ParseLengthError::TooPrecise(text.to_string()));
        }
        let whole_um = if whole.is_empty() {
            0
        } else {
            whole
                .parse::<i64>()
                .ok()
                .and_then(|mm| mm.checked_mul(UM_PER_MM))
                .ok_or_else(invalid)?
        };
        let frac_um = if frac.is_empty() {
            0
        } else {
            format!("{frac:0<3}")
                .parse::<i64>()
                .map_err(|_| invalid())?
        };
        let um = whole_um.checked_add(frac_um).ok_or_else(invalid)?;
        Ok(Length(if negative { -um } else { um }))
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

impl<'de> Deserialize<'de> for Length {
    fn deserialize<D: Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let text = String::deserialize(deserializer)?;
        Length::parse_mm(&text).map_err(serde::de::Error::custom)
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

/// Integer division in micrometers. It truncates, so only divide where the result is exact.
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
        assert_eq!(Length::parse_mm("-2.25"), Ok(Length::from_um(-2_250)));
        assert_eq!(Length::parse_mm(" 600 "), Ok(Length::mm(600)));
    }

    #[test]
    fn rejects_bad_input() {
        assert_eq!(Length::parse_mm(""), Err(ParseLengthError::Empty));
        for bad in ["abc", "-", ".", "1.2.3", "1,5", "12mm"] {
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
            Length::parse_mm("99999999999999999"),
            Err(ParseLengthError::Invalid(_))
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
        assert!(serde_json::from_str::<Length>("18.5").is_err());
    }

    proptest! {
        #[test]
        fn display_then_parse_round_trips(um in -1_000_000_000_000i64..1_000_000_000_000i64) {
            let length = Length::from_um(um);
            prop_assert_eq!(Length::parse_mm(&length.to_string()), Ok(length));
        }
    }
}
