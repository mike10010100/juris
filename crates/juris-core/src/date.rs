use juris_syntax::ast::{DateValue, DurationUnit};

/// Convert a Gregorian [`DateValue`] to days since Unix epoch (`1970-01-01`)
/// using Howard Hinnant's exact civil-from-days algorithm.
pub const fn days_from_civil(date: DateValue) -> i64 {
    let y = (date.year as i64) - if date.month <= 2 { 1 } else { 0 };
    let era = if y >= 0 { y } else { y - 399 } / 400;
    let yoe = y - era * 400;
    let m = date.month as i64;
    let d = date.day as i64;
    let doy = (153 * (m + if m > 2 { -3 } else { 9 }) + 2) / 5 + d - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

/// Convert days since Unix epoch (`1970-01-01`) back to a Gregorian [`DateValue`].
#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
pub const fn civil_from_days(z: i64) -> DateValue {
    let shifted = z + 719_468;
    let era = if shifted >= 0 {
        shifted
    } else {
        shifted - 146_096
    } / 146_097;
    let doe = shifted - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146_096) / 365;
    let y = yoe + era * 400;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = mp + if mp < 10 { 3 } else { -9 };
    let year = (y + if m <= 2 { 1 } else { 0 }) as i32;
    DateValue {
        year,
        month: m as u8,
        day: d as u8,
    }
}

/// Return `true` if `year` is a Gregorian leap year.
pub const fn is_leap_year(year: i32) -> bool {
    (year % 4 == 0 && year % 100 != 0) || (year % 400 == 0)
}

/// Return the number of calendar days in `(year, month)`.
pub const fn days_in_month(year: i32, month: u8) -> u8 {
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        2 => {
            if is_leap_year(year) {
                29
            } else {
                28
            }
        }
        _ => 30,
    }
}

/// Convert a [`DurationUnit`] quantity into canonical whole hours (`1.days == 24.hours`).
pub const fn duration_to_hours(amount: i128, unit: DurationUnit) -> i128 {
    match unit {
        DurationUnit::Hours => amount,
        DurationUnit::Days => amount.saturating_mul(24),
        DurationUnit::Months => amount.saturating_mul(30 * 24),
        DurationUnit::Years => amount.saturating_mul(365 * 24),
    }
}

/// Add a signed calendar duration (`Hours`, `Days`, `Months`, or `Years`) to a [`DateValue`],
/// clamping day-of-month to valid month ends (e.g., Jan 31 + 1 month -> Feb 28/29).
#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
pub fn add_duration(date: DateValue, amount: i64, unit: DurationUnit) -> DateValue {
    match unit {
        DurationUnit::Hours => civil_from_days(days_from_civil(date).saturating_add(amount / 24)),
        DurationUnit::Days => civil_from_days(days_from_civil(date).saturating_add(amount)),
        DurationUnit::Months => {
            let total_months = i64::from(date.year) * 12 + i64::from(date.month - 1) + amount;
            let new_year = total_months.div_euclid(12) as i32;
            let new_month = (total_months.rem_euclid(12) + 1) as u8;
            let max_day = days_in_month(new_year, new_month);
            DateValue {
                year: new_year,
                month: new_month,
                day: date.day.min(max_day),
            }
        }
        DurationUnit::Years => add_duration(date, amount.saturating_mul(12), DurationUnit::Months),
    }
}

/// Signed calendar day difference `end - start`.
pub const fn days_between(start: DateValue, end: DateValue) -> i64 {
    days_from_civil(end) - days_from_civil(start)
}

/// Parse an ISO 8601 date string (`YYYY-MM-DD`) and validate its calendar bounds.
pub fn parse_iso_date(s: &str) -> Result<DateValue, String> {
    let parts: Vec<&str> = s.trim().split('-').collect();
    if parts.len() != 3 {
        return Err(format!("expected ISO date YYYY-MM-DD, got '{s}'"));
    }
    let year: i32 = parts[0]
        .parse()
        .map_err(|_| format!("invalid year in '{s}'"))?;
    let month: u8 = parts[1]
        .parse()
        .map_err(|_| format!("invalid month in '{s}'"))?;
    let day: u8 = parts[2]
        .parse()
        .map_err(|_| format!("invalid day in '{s}'"))?;
    if !(1..=12).contains(&month) || day < 1 || day > days_in_month(year, month) {
        return Err(format!("invalid calendar date '{s}'"));
    }
    Ok(DateValue { year, month, day })
}

/// Deterministic default anchor date (`2026-01-01`) used when no explicit date is supplied.
pub const fn default_today() -> DateValue {
    DateValue {
        year: 2026,
        month: 1,
        day: 1,
    }
}
