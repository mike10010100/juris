use serde::{Deserialize, Serialize};
use std::cmp::Ordering;
use std::fmt;
use std::ops::{Add, Div, Mul, Neg, Sub};

/// Exact fixed-point decimal with 6 fractional digits (`1_000_000` scale).
///
/// Prevents all floating-point drift in tax, money, percent, and zoning math.
#[derive(
    Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default, Serialize, Deserialize,
)]
pub struct ExactDecimal(pub i128);

impl ExactDecimal {
    /// Fixed-point denominator (`10^6`).
    pub const SCALE: i128 = 1_000_000;

    /// Exact zero (`0.000000`).
    pub const ZERO: Self = Self(0);
    /// Exact one (`1.000000`).
    pub const ONE: Self = Self(Self::SCALE);

    /// Construct an [`ExactDecimal`] from an exact integer.
    pub const fn from_int(n: i128) -> Self {
        Self(n.saturating_mul(Self::SCALE))
    }

    /// Construct directly from a pre-scaled micro-unit integer.
    pub const fn from_raw(raw: i128) -> Self {
        Self(raw)
    }

    /// Return the underlying micro-scaled integer representation.
    pub const fn raw(self) -> i128 {
        self.0
    }

    /// Return the absolute value.
    #[must_use]
    pub const fn abs(self) -> Self {
        Self(self.0.saturating_abs())
    }

    /// Parse a canonical decimal string such as `"250000.00"`, `"-12.5"`, `"0.0001"`, `"42"`.
    pub fn parse(s: &str) -> Result<Self, String> {
        let cleaned = s.trim().replace('_', "");
        if cleaned.is_empty() {
            return Err("empty decimal string".to_string());
        }
        let (neg, rest) = cleaned.strip_prefix('-').map_or_else(
            || {
                cleaned
                    .strip_prefix('+')
                    .map_or((false, cleaned.as_str()), |r| (false, r))
            },
            |r| (true, r),
        );

        let (whole_str, frac_str) = rest.split_once('.').unwrap_or((rest, ""));

        let whole: i128 = if whole_str.is_empty() {
            0
        } else {
            whole_str
                .parse()
                .map_err(|_| format!("invalid decimal integer part '{s}'"))?
        };

        let mut frac_scaled: i128 = 0;
        let mut factor = Self::SCALE / 10;
        for (i, ch) in frac_str.chars().enumerate() {
            if !ch.is_ascii_digit() {
                return Err(format!("invalid character in decimal '{s}'"));
            }
            if i < 6 {
                frac_scaled += i128::from(ch as u8 - b'0') * factor;
                factor /= 10;
            } else if i == 6 && ch >= '5' {
                frac_scaled += 1;
            }
        }

        let total = whole
            .checked_mul(Self::SCALE)
            .and_then(|v| v.checked_add(frac_scaled))
            .ok_or_else(|| format!("decimal overflow '{s}'"))?;
        Ok(Self(if neg { -total } else { total }))
    }

    /// Parse a percent literal string (`"5"` -> `0.05`, `"12.5"` -> `0.125`).
    pub fn parse_percent(s: &str) -> Result<Self, String> {
        let d = Self::parse(s)?;
        Ok(Self(d.0 / 100))
    }

    /// Statutory half-up rounding to `digits` fractional places (`0` = whole dollars, `2` = cents).
    #[must_use]
    pub const fn round_half_up(self, digits: u32) -> Self {
        if digits >= 6 {
            return self;
        }
        let unit = 10_i128.pow(6 - digits);
        let half = unit / 2;
        if self.0 >= 0 {
            Self(((self.0.saturating_add(half)) / unit) * unit)
        } else {
            Self(((self.0.saturating_sub(half)) / unit) * unit)
        }
    }

    /// Floor to whole integer units (IRS-style floor to whole dollars).
    #[must_use]
    pub const fn floor_whole(self) -> Self {
        let q = self.0.div_euclid(Self::SCALE);
        Self(q * Self::SCALE)
    }

    /// Ceiling to whole integer units.
    #[must_use]
    pub const fn ceil_whole(self) -> Self {
        let rem = self.0.rem_euclid(Self::SCALE);
        let q = self.0.div_euclid(Self::SCALE);
        if rem == 0 {
            Self(q * Self::SCALE)
        } else {
            Self((q + 1) * Self::SCALE)
        }
    }

    /// Truncate toward zero to a whole integer.
    pub const fn to_int_trunc(self) -> i128 {
        self.0 / Self::SCALE
    }

    /// Format as currency with 2 decimal places (e.g., `"$250000.00"` or `"-$42.50"`).
    pub fn format_money(self, currency: &str) -> String {
        let rounded = self.round_half_up(2);
        let neg = rounded.0 < 0;
        let abs = rounded.0.saturating_abs();
        let whole = abs / Self::SCALE;
        let cents = (abs % Self::SCALE) / 10_000;
        let prefix = if currency == "USD" {
            "$".to_string()
        } else {
            format!("{currency} ")
        };
        if neg {
            format!("-{prefix}{whole}.{cents:02}")
        } else {
            format!("{prefix}{whole}.{cents:02}")
        }
    }

    /// Format as exact currency preserving sub-cent fractional precision when present
    /// (at least 2 decimal places, up to 6 without trailing zeros beyond cents).
    pub fn format_money_exact(self, currency: &str) -> String {
        let neg = self.0 < 0;
        let abs = self.0.saturating_abs();
        let whole = abs / Self::SCALE;
        let frac = abs % Self::SCALE;
        let mut frac_s = format!("{frac:06}");
        while frac_s.len() > 2 && frac_s.ends_with('0') {
            frac_s.pop();
        }
        let prefix = if currency == "USD" {
            "$".to_string()
        } else {
            format!("{currency} ")
        };
        if neg {
            format!("-{prefix}{whole}.{frac_s}")
        } else {
            format!("{prefix}{whole}.{frac_s}")
        }
    }

    /// Format as percentage (e.g., `0.05` -> `"5%"`, `0.125` -> `"12.5%"`).
    pub fn format_percent(self) -> String {
        let pct = Self(self.0.saturating_mul(100));
        format!("{pct}%")
    }

    /// Format as exact SMT-LIB2 `Real` rational literal.
    pub fn to_smt_real(self) -> String {
        match self.0.cmp(&0) {
            Ordering::Equal => "0.0".to_string(),
            Ordering::Greater => {
                if self.0 % Self::SCALE == 0 {
                    format!("{}.0", self.0 / Self::SCALE)
                } else {
                    format!("(/ {}.0 {}.0)", self.0, Self::SCALE)
                }
            }
            Ordering::Less => {
                let abs = self.0.saturating_neg();
                if self.0 % Self::SCALE == 0 {
                    format!("(- {}.0)", abs / Self::SCALE)
                } else {
                    format!("(- (/ {abs}.0 {}.0))", Self::SCALE)
                }
            }
        }
    }
}

impl fmt::Display for ExactDecimal {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let neg = self.0 < 0;
        let abs = self.0.saturating_abs();
        let whole = abs / Self::SCALE;
        let frac = abs % Self::SCALE;
        if neg {
            write!(f, "-")?;
        }
        if frac == 0 {
            write!(f, "{whole}")
        } else {
            let mut frac_s = format!("{frac:06}");
            while frac_s.ends_with('0') {
                frac_s.pop();
            }
            write!(f, "{whole}.{frac_s}")
        }
    }
}

impl Add for ExactDecimal {
    type Output = Self;
    fn add(self, rhs: Self) -> Self {
        Self(self.0.saturating_add(rhs.0))
    }
}

impl Sub for ExactDecimal {
    type Output = Self;
    fn sub(self, rhs: Self) -> Self {
        Self(self.0.saturating_sub(rhs.0))
    }
}

impl Mul for ExactDecimal {
    type Output = Self;
    fn mul(self, rhs: Self) -> Self {
        self.0.checked_mul(rhs.0).map_or_else(
            || {
                let a_hi = self.0 / Self::SCALE;
                let a_lo = self.0 % Self::SCALE;
                let b_hi = rhs.0 / Self::SCALE;
                let b_lo = rhs.0 % Self::SCALE;
                Self(
                    a_hi.saturating_mul(b_hi)
                        .saturating_mul(Self::SCALE)
                        .saturating_add(a_hi.saturating_mul(b_lo))
                        .saturating_add(a_lo.saturating_mul(b_hi))
                        .saturating_add((a_lo.saturating_mul(b_lo)) / Self::SCALE),
                )
            },
            |p| Self(p / Self::SCALE),
        )
    }
}

impl Div for ExactDecimal {
    type Output = Self;

    #[allow(clippy::suspicious_arithmetic_impl)]
    fn div(self, rhs: Self) -> Self {
        if rhs.0 == 0 {
            return Self::ZERO;
        }
        self.0.checked_mul(Self::SCALE).map_or_else(
            || {
                let q = self.0 / rhs.0;
                let r = self.0 % rhs.0;
                Self(
                    q.saturating_mul(Self::SCALE)
                        .saturating_add((r.saturating_mul(Self::SCALE)) / rhs.0),
                )
            },
            |num| Self(num / rhs.0),
        )
    }
}

impl Neg for ExactDecimal {
    type Output = Self;
    fn neg(self) -> Self {
        Self(self.0.saturating_neg())
    }
}

/// Compare two [`ExactDecimal`] values.
pub fn cmp_decimal(a: ExactDecimal, b: ExactDecimal) -> Ordering {
    a.0.cmp(&b.0)
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]
mod tests {
    use super::*;

    #[test]
    fn parse_raw_percent_rounding_formatting_and_smt_real_cover_all_branches() {
        assert_eq!(ExactDecimal::ZERO.raw(), 0);
        assert_eq!(ExactDecimal::from_raw(42).raw(), 42);
        assert_eq!(ExactDecimal::from_raw(-7).raw(), -7);

        // 6-digit exact parsing + 7th-digit rounding boundary (<5, ==5, >5) + 8th digit ignored
        assert_eq!(ExactDecimal::parse("1.123456").unwrap().raw(), 1_123_456);
        assert_eq!(ExactDecimal::parse("1.0000014").unwrap().raw(), 1_000_001);
        assert_eq!(ExactDecimal::parse("1.0000015").unwrap().raw(), 1_000_002);
        assert_eq!(ExactDecimal::parse("1.0000019").unwrap().raw(), 1_000_002);
        assert_eq!(ExactDecimal::parse("1.00000149").unwrap().raw(), 1_000_001);
        assert_eq!(ExactDecimal::parse("+2.5").unwrap().raw(), 2_500_000);
        assert_eq!(ExactDecimal::parse("-2.5").unwrap().raw(), -2_500_000);

        // parse_percent
        assert_eq!(ExactDecimal::parse_percent("12.5").unwrap().raw(), 125_000);
        assert_eq!(ExactDecimal::parse_percent("5").unwrap().raw(), 50_000);

        // round_half_up: digits >= 6, digits == 2, digits == 0, positive & negative
        let tiny = ExactDecimal::from_raw(1_234_567);
        assert_eq!(tiny.round_half_up(6), tiny);
        assert_eq!(tiny.round_half_up(7), tiny);
        assert_eq!(
            ExactDecimal::parse("1.234").unwrap().round_half_up(2),
            ExactDecimal::parse("1.23").unwrap()
        );
        assert_eq!(
            ExactDecimal::parse("1.235").unwrap().round_half_up(2),
            ExactDecimal::parse("1.24").unwrap()
        );
        assert_eq!(
            ExactDecimal::parse("1.5").unwrap().round_half_up(0),
            ExactDecimal::from_int(2)
        );
        assert_eq!(
            ExactDecimal::parse("1.4").unwrap().round_half_up(0),
            ExactDecimal::from_int(1)
        );
        assert_eq!(
            ExactDecimal::parse("-1.5").unwrap().round_half_up(0),
            ExactDecimal::from_int(-2)
        );
        assert_eq!(
            ExactDecimal::parse("-1.4").unwrap().round_half_up(0),
            ExactDecimal::from_int(-1)
        );

        // ceil_whole exact integer vs fractional
        assert_eq!(
            ExactDecimal::from_int(3).ceil_whole(),
            ExactDecimal::from_int(3)
        );
        assert_eq!(
            ExactDecimal::parse("3.01").unwrap().ceil_whole(),
            ExactDecimal::from_int(4)
        );
        assert_eq!(
            ExactDecimal::from_int(-3).ceil_whole(),
            ExactDecimal::from_int(-3)
        );
        assert_eq!(
            ExactDecimal::parse("-3.25").unwrap().ceil_whole(),
            ExactDecimal::from_int(-3)
        );

        // to_int_trunc
        assert_eq!(ExactDecimal::ZERO.to_int_trunc(), 0);
        assert_eq!(ExactDecimal::parse("1.9").unwrap().to_int_trunc(), 1);
        assert_eq!(ExactDecimal::parse("-1.9").unwrap().to_int_trunc(), -1);
        assert_eq!(ExactDecimal::parse("42.5").unwrap().to_int_trunc(), 42);

        // format_money (USD & non-USD, zero, positive, negative)
        assert_eq!(ExactDecimal::ZERO.format_money("USD"), "$0.00");
        assert_eq!(
            ExactDecimal::parse("12.34").unwrap().format_money("USD"),
            "$12.34"
        );
        assert_eq!(
            ExactDecimal::parse("-12.34").unwrap().format_money("USD"),
            "-$12.34"
        );
        assert_eq!(
            ExactDecimal::parse("12.34").unwrap().format_money("EUR"),
            "EUR 12.34"
        );
        assert_eq!(
            ExactDecimal::parse("-0.05").unwrap().format_money("EUR"),
            "-EUR 0.05"
        );

        // format_money_exact: preserves 2dp for cent-exact values and exact sub-cent digits otherwise
        assert_eq!(ExactDecimal::ZERO.format_money_exact("USD"), "$0.00");
        assert_eq!(
            ExactDecimal::parse("12.30")
                .unwrap()
                .format_money_exact("USD"),
            "$12.30"
        );
        assert_eq!(
            ExactDecimal::parse("-12.34")
                .unwrap()
                .format_money_exact("USD"),
            "-$12.34"
        );
        assert_eq!(
            ExactDecimal::parse("0.504")
                .unwrap()
                .format_money_exact("USD"),
            "$0.504"
        );
        assert_eq!(
            ExactDecimal::parse("-0.504")
                .unwrap()
                .format_money_exact("USD"),
            "-$0.504"
        );
        assert_eq!(
            ExactDecimal::parse("0.504")
                .unwrap()
                .format_money_exact("EUR"),
            "EUR 0.504"
        );
        assert_eq!(
            ExactDecimal::parse("-0.000001")
                .unwrap()
                .format_money_exact("USD"),
            "-$0.000001"
        );
        assert_eq!(
            ExactDecimal::parse("1.504000")
                .unwrap()
                .format_money_exact("USD"),
            "$1.504"
        );

        // format_percent & Display
        assert_eq!(
            ExactDecimal::parse("0.125").unwrap().format_percent(),
            "12.5%"
        );
        assert_eq!(ExactDecimal::ZERO.to_string(), "0");
        assert_eq!(ExactDecimal::parse("-0.5").unwrap().to_string(), "-0.5");

        // to_smt_real: zero, pos int, neg int, pos frac, neg frac
        assert_eq!(ExactDecimal::ZERO.to_smt_real(), "0.0");
        assert_eq!(ExactDecimal::from_int(5).to_smt_real(), "5.0");
        assert_eq!(ExactDecimal::from_int(-5).to_smt_real(), "(- 5.0)");
        assert_eq!(
            ExactDecimal::parse("1.5").unwrap().to_smt_real(),
            "(/ 1500000.0 1000000.0)"
        );
        assert_eq!(
            ExactDecimal::parse("-1.5").unwrap().to_smt_real(),
            "(- (/ 1500000.0 1000000.0))"
        );
    }

    #[test]
    fn mul_and_div_cover_standard_and_checked_overflow_split_paths() {
        // Standard Mul & Div
        let a = ExactDecimal::parse("12.5").unwrap();
        let b = ExactDecimal::parse("3.25").unwrap();
        assert_eq!(a * b, ExactDecimal::parse("40.625").unwrap());
        assert_eq!(
            ExactDecimal::parse("7.5").unwrap() / ExactDecimal::parse("2.5").unwrap(),
            ExactDecimal::from_int(3)
        );
        assert_eq!(a / ExactDecimal::ZERO, ExactDecimal::ZERO);

        // Overflow-fallback Mul: a.0 * b.0 overflows i128, but split exact product fits in i128!
        let big_a =
            ExactDecimal::from_raw(1_000_000_000_000_000_i128 * ExactDecimal::SCALE + 400_000);
        let big_b =
            ExactDecimal::from_raw(20_000_000_000_000_000_i128 * ExactDecimal::SCALE + 500_000);
        assert!(big_a.raw().checked_mul(big_b.raw()).is_none());
        let expected_mul_raw = (1_000_000_000_000_000_i128 * 20_000_000_000_000_000_i128)
            * ExactDecimal::SCALE
            + 1_000_000_000_000_000_i128 * 500_000
            + 400_000 * 20_000_000_000_000_000_i128
            + (400_000_i128 * 500_000_i128) / ExactDecimal::SCALE;
        assert_eq!((big_a * big_b).raw(), expected_mul_raw);

        // Overflow-fallback Div: num.0 * SCALE overflows i128, rhs = 7.0 leaves non-zero remainder!
        let big_num = ExactDecimal::from_raw(3_000_000_000_000_000_000_000_000_000_000_003_i128);
        assert!(big_num.raw().checked_mul(ExactDecimal::SCALE).is_none());
        let div_by = ExactDecimal::from_int(7);
        let q = big_num.raw() / div_by.raw();
        let r = big_num.raw() % div_by.raw();
        assert_ne!(r, 0);
        let expected_div_raw = q * ExactDecimal::SCALE + (r * ExactDecimal::SCALE) / div_by.raw();
        assert_eq!((big_num / div_by).raw(), expected_div_raw);
    }
}
