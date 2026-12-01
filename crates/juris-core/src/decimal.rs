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

    /// Format as percentage (e.g., `0.05` -> `"5%"`, `0.125` -> `"12.5%"`).
    pub fn format_percent(self) -> String {
        let pct = Self(self.0.saturating_mul(100));
        format!("{pct}%")
    }

    /// Format as exact SMT-LIB2 `Real` rational literal.
    pub fn to_smt_real(self) -> String {
        if self.0 == 0 {
            "0.0".to_string()
        } else if self.0 % Self::SCALE == 0 {
            let n = self.0 / Self::SCALE;
            if n < 0 {
                format!("(- {}.0)", n.saturating_neg())
            } else {
                format!("{n}.0")
            }
        } else if self.0 < 0 {
            format!("(- (/ {}.0 {}.0))", self.0.saturating_neg(), Self::SCALE)
        } else {
            format!("(/ {}.0 {}.0)", self.0, Self::SCALE)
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
