//! Business-day & legal-holiday calendar math (`Weekdays`, `USFederal`, `USBanking`, and custom `calendar` blocks).
//!
//! All operations use exact Gregorian civil-day arithmetic from [`crate::date`] with zero
//! timezone drift or floating-point rounding.
//!
//! Note on U.S. Federal holidays (`USFederal`): implements the 11 nationwide legal public
//! holidays enumerated in `5 U.S.C. § 6103(a)` with Saturday→Friday / Sunday→Monday observance
//! (`5 U.S.C. § 6103(b)` / EO 11582). Inauguration Day (`5 U.S.C. § 6103(c)`) applies only to
//! federal employees in the Washington, D.C. metropolitan area and is intentionally omitted from
//! the nationwide preset; declare a custom `calendar` extending `USFederal` with
//! `date(2029-01-20)` when modeling D.C.-specific filings.

use crate::date::{civil_from_days, days_from_civil, days_in_month};
use juris_syntax::ast::{DateValue, HolidayRule, ObservedPolicy, Weekday};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;

/// Fully resolved business-day calendar ready for evaluation, codegen, Z3, and Lean 4.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ResolvedCalendar {
    /// Calendar identifier (`Weekdays`, `USFederal`, `USBanking`, or custom declared name).
    pub name: String,
    /// Source file declaring this calendar (`"<builtin>"` for built-in presets).
    #[serde(default)]
    pub source_file: String,
    /// Days of the week treated as non-business weekends (typically `[Saturday, Sunday]`).
    pub weekends: Vec<Weekday>,
    /// Weekend observance shift applied to [`HolidayRule::Fixed`] entries.
    pub observed: ObservedPolicy,
    /// Active holiday rules after resolving `extends` and `exclude`.
    pub holidays: Vec<HolidayRule>,
    /// Optional statutory or contractual citation.
    #[serde(default)]
    pub cite: Option<String>,
}

/// Return the ISO-8601 day of week (`1` = Monday .. `7` = Sunday) for a Gregorian [`DateValue`].
#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
pub const fn day_of_week_iso(date: DateValue) -> u8 {
    // 1970-01-01 (epoch day 0) was a Thursday (4).
    ((days_from_civil(date) + 3).rem_euclid(7) + 1) as u8
}

/// Return the [`Weekday`] for a Gregorian [`DateValue`].
pub const fn day_of_week(date: DateValue) -> Weekday {
    match day_of_week_iso(date) {
        1 => Weekday::Monday,
        2 => Weekday::Tuesday,
        3 => Weekday::Wednesday,
        4 => Weekday::Thursday,
        5 => Weekday::Friday,
        6 => Weekday::Saturday,
        _ => Weekday::Sunday,
    }
}

/// Return `true` if `date` falls on Saturday or Sunday.
pub const fn is_weekend(date: DateValue) -> bool {
    day_of_week_iso(date) >= 6
}

/// Return the built-in calendar preset for `name` (`"Weekdays"`, `"USFederal"`, or `"USBanking"`).
pub fn builtin_calendar(name: &str) -> Option<ResolvedCalendar> {
    match name {
        "Weekdays" => Some(ResolvedCalendar {
            name: "Weekdays".to_string(),
            source_file: "<builtin>".to_string(),
            weekends: vec![Weekday::Saturday, Weekday::Sunday],
            observed: ObservedPolicy::None,
            holidays: Vec::new(),
            cite: Some("Standard Monday-Friday Weekdays (no statutory holidays)".to_string()),
        }),
        "USFederal" => Some(ResolvedCalendar {
            name: "USFederal".to_string(),
            source_file: "<builtin>".to_string(),
            weekends: vec![Weekday::Saturday, Weekday::Sunday],
            observed: ObservedPolicy::NearestWeekday,
            holidays: us_federal_holiday_rules(),
            cite: Some(
                "5 U.S.C. § 6103(a)-(b) & EO 11582 (U.S. Federal Legal Holidays)".to_string(),
            ),
        }),
        "USBanking" => Some(ResolvedCalendar {
            name: "USBanking".to_string(),
            source_file: "<builtin>".to_string(),
            weekends: vec![Weekday::Saturday, Weekday::Sunday],
            observed: ObservedPolicy::MondayIfSunday,
            holidays: us_federal_holiday_rules(),
            cite: Some(
                "Federal Reserve System Banking Holidays (Sunday observed Monday)".to_string(),
            ),
        }),
        _ => None,
    }
}

/// Names of all built-in business-day calendars.
pub const BUILTIN_CALENDAR_NAMES: &[&str] = &["Weekdays", "USFederal", "USBanking"];

/// Return the 11 statutory U.S. federal holiday rules under `5 U.S.C. § 6103(a)`.
pub fn us_federal_holiday_rules() -> Vec<HolidayRule> {
    vec![
        // New Year's Day (Jan 1)
        HolidayRule::Fixed {
            month: 1,
            day: 1,
            since: None,
        },
        // Birthday of Martin Luther King, Jr. (3rd Monday in January, effective 1986)
        HolidayRule::NthWeekday {
            month: 1,
            weekday: Weekday::Monday,
            nth: 3,
            day_offset: 0,
            since: Some(1986),
        },
        // Washington's Birthday (3rd Monday in February)
        HolidayRule::NthWeekday {
            month: 2,
            weekday: Weekday::Monday,
            nth: 3,
            day_offset: 0,
            since: None,
        },
        // Memorial Day (last Monday in May)
        HolidayRule::LastWeekday {
            month: 5,
            weekday: Weekday::Monday,
            day_offset: 0,
            since: None,
        },
        // Juneteenth National Independence Day (June 19, Pub. L. 117-17, effective 2021)
        HolidayRule::Fixed {
            month: 6,
            day: 19,
            since: Some(2021),
        },
        // Independence Day (July 4)
        HolidayRule::Fixed {
            month: 7,
            day: 4,
            since: None,
        },
        // Labor Day (1st Monday in September)
        HolidayRule::NthWeekday {
            month: 9,
            weekday: Weekday::Monday,
            nth: 1,
            day_offset: 0,
            since: None,
        },
        // Columbus Day (2nd Monday in October)
        HolidayRule::NthWeekday {
            month: 10,
            weekday: Weekday::Monday,
            nth: 2,
            day_offset: 0,
            since: None,
        },
        // Veterans Day (November 11)
        HolidayRule::Fixed {
            month: 11,
            day: 11,
            since: None,
        },
        // Thanksgiving Day (4th Thursday in November)
        HolidayRule::NthWeekday {
            month: 11,
            weekday: Weekday::Thursday,
            nth: 4,
            day_offset: 0,
            since: None,
        },
        // Christmas Day (December 25)
        HolidayRule::Fixed {
            month: 12,
            day: 25,
            since: None,
        },
    ]
}

/// Return `true` if `excluded` matches `rule` for `calendar ... { exclude: [...] }` filtering.
///
/// When `excluded` omits `since`, it matches any `since` year on the inherited rule so users
/// can write `exclude: [nth_weekday(10, Monday, 2)]` or `exclude: [fixed(6, 19)]` cleanly.
pub fn holiday_rule_matches_exclusion(rule: &HolidayRule, excluded: &HolidayRule) -> bool {
    match (rule, excluded) {
        (
            HolidayRule::Fixed {
                month: m1,
                day: d1,
                since: s1,
            },
            HolidayRule::Fixed {
                month: m2,
                day: d2,
                since: s2,
            },
        ) => m1 == m2 && d1 == d2 && (s2.is_none() || s1 == s2),
        (
            HolidayRule::NthWeekday {
                month: m1,
                weekday: w1,
                nth: n1,
                day_offset: o1,
                since: s1,
            },
            HolidayRule::NthWeekday {
                month: m2,
                weekday: w2,
                nth: n2,
                day_offset: o2,
                since: s2,
            },
        ) => m1 == m2 && w1 == w2 && n1 == n2 && o1 == o2 && (s2.is_none() || s1 == s2),
        (
            HolidayRule::LastWeekday {
                month: m1,
                weekday: w1,
                day_offset: o1,
                since: s1,
            },
            HolidayRule::LastWeekday {
                month: m2,
                weekday: w2,
                day_offset: o2,
                since: s2,
            },
        ) => m1 == m2 && w1 == w2 && o1 == o2 && (s2.is_none() || s1 == s2),
        (HolidayRule::SpecificDate(a), HolidayRule::SpecificDate(b)) => a == b,
        _ => false,
    }
}

/// Materialize the observed [`DateValue`] (if any) produced by `rule` for calendar `year`.
#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
pub fn evaluate_holiday_rule_for_year(
    rule: &HolidayRule,
    year: i32,
    observed: ObservedPolicy,
) -> Option<DateValue> {
    match rule {
        HolidayRule::Fixed { month, day, since } => {
            if since.is_some_and(|s| year < s) {
                return None;
            }
            if !(1..=12).contains(month) || *day < 1 || *day > days_in_month(year, *month) {
                return None;
            }
            let raw = DateValue {
                year,
                month: *month,
                day: *day,
            };
            Some(apply_observed(raw, observed))
        }
        HolidayRule::NthWeekday {
            month,
            weekday,
            nth,
            day_offset,
            since,
        } => {
            if since.is_some_and(|s| year < s) || !(1..=12).contains(month) || *nth == 0 {
                return None;
            }
            let first = DateValue {
                year,
                month: *month,
                day: 1,
            };
            let first_dow = i64::from(day_of_week_iso(first));
            let target_dow = i64::from(weekday.iso_number());
            let delta = (target_dow - first_dow).rem_euclid(7);
            let day_num = 1 + delta + i64::from(*nth - 1) * 7;
            if day_num > i64::from(days_in_month(year, *month)) {
                return None;
            }
            let base = DateValue {
                year,
                month: *month,
                day: day_num as u8,
            };
            Some(civil_from_days(
                days_from_civil(base) + i64::from(*day_offset),
            ))
        }
        HolidayRule::LastWeekday {
            month,
            weekday,
            day_offset,
            since,
        } => {
            if since.is_some_and(|s| year < s) || !(1..=12).contains(month) {
                return None;
            }
            let dim = days_in_month(year, *month);
            let last = DateValue {
                year,
                month: *month,
                day: dim,
            };
            let last_dow = i64::from(day_of_week_iso(last));
            let target_dow = i64::from(weekday.iso_number());
            let back = (last_dow - target_dow).rem_euclid(7);
            let base = DateValue {
                year,
                month: *month,
                day: (i64::from(dim) - back) as u8,
            };
            Some(civil_from_days(
                days_from_civil(base) + i64::from(*day_offset),
            ))
        }
        HolidayRule::SpecificDate(d) => (d.year == year).then_some(*d),
    }
}

const fn apply_observed(date: DateValue, observed: ObservedPolicy) -> DateValue {
    match observed {
        ObservedPolicy::NearestWeekday => match day_of_week(date) {
            Weekday::Saturday => civil_from_days(days_from_civil(date) - 1),
            Weekday::Sunday => civil_from_days(days_from_civil(date) + 1),
            _ => date,
        },
        ObservedPolicy::MondayIfSunday => match day_of_week(date) {
            Weekday::Sunday => civil_from_days(days_from_civil(date) + 1),
            _ => date,
        },
        ObservedPolicy::None => date,
    }
}

/// Return `true` if `date` is an observed or specific holiday under `cal` (including year-boundary
/// observances such as Friday `2027-12-31` observing Saturday `2028-01-01`).
pub fn is_holiday(date: DateValue, cal: &ResolvedCalendar) -> bool {
    if cal.holidays.is_empty() {
        return false;
    }
    let y = date.year;
    for probe_year in [y.saturating_sub(1), y, y.saturating_add(1)] {
        for rule in &cal.holidays {
            if evaluate_holiday_rule_for_year(rule, probe_year, cal.observed) == Some(date) {
                return true;
            }
        }
    }
    false
}

/// Return `true` if `date` is a business day (neither a weekend nor a holiday) under `cal`.
pub fn is_business_day(date: DateValue, cal: &ResolvedCalendar) -> bool {
    let wd = day_of_week(date);
    if cal.weekends.contains(&wd) {
        return false;
    }
    !is_holiday(date, cal)
}

/// Rollover forward: return `date` if it is already a business day under `cal`, otherwise the
/// earliest subsequent business day (`FRCP 6(a)(1)(C)`, `ORS 174.120(2)`, `26 U.S.C. § 7503`).
pub fn next_business_day(date: DateValue, cal: &ResolvedCalendar) -> DateValue {
    let mut z = days_from_civil(date);
    // Bounded defensively so even a pathological 7-day-weekend calendar cannot loop forever.
    for _ in 0..3660 {
        let cur = civil_from_days(z);
        if is_business_day(cur, cal) {
            return cur;
        }
        z = z.saturating_add(1);
    }
    date
}

/// Rollover backward: return `date` if it is already a business day under `cal`, otherwise the
/// latest preceding business day.
pub fn prev_business_day(date: DateValue, cal: &ResolvedCalendar) -> DateValue {
    let mut z = days_from_civil(date);
    for _ in 0..3660 {
        let cur = civil_from_days(z);
        if is_business_day(cur, cal) {
            return cur;
        }
        z = z.saturating_sub(1);
    }
    date
}

/// Shift `date` by `n` business days under `cal` (`n == 0` returns `date`; `n > 0` advances `n`
/// business days; `n < 0` steps backward `|n|` business days).
pub fn add_business_days(date: DateValue, n: i64, cal: &ResolvedCalendar) -> DateValue {
    if n == 0 {
        return date;
    }
    let step: i64 = if n > 0 { 1 } else { -1 };
    let mut remaining = n.unsigned_abs();
    let mut z = days_from_civil(date);
    // Safety cap: at least 1 business day per week guarantees termination in <= 8*n + 3660 steps.
    let max_iters = remaining.saturating_mul(16).saturating_add(3660);
    for _ in 0..max_iters {
        z = z.saturating_add(step);
        let cur = civil_from_days(z);
        if is_business_day(cur, cal) {
            remaining -= 1;
            if remaining == 0 {
                return cur;
            }
        }
    }
    civil_from_days(z)
}

/// Signed count of business days between `start` and `end` under `cal`.
///
/// When `end >= start`, counts business days in the half-open interval `(start, end]`; when
/// `end < start`, returns the negated count of `(end, start]`. Satisfies
/// `business_days_between(d, add_business_days(d, n, cal), cal) == n` whenever `d` is a business day.
pub fn business_days_between(start: DateValue, end: DateValue, cal: &ResolvedCalendar) -> i64 {
    let a = days_from_civil(start);
    let b = days_from_civil(end);
    if a == b {
        return 0;
    }
    let (lo, hi, sign) = if b > a { (a, b, 1_i64) } else { (b, a, -1_i64) };
    let lo_year = civil_from_days(lo).year;
    let hi_year = civil_from_days(hi).year;

    // Fast O(1) path for standard Mon-Fri weekends with zero holidays.
    if cal.holidays.is_empty()
        && cal.weekends.len() == 2
        && cal.weekends.contains(&Weekday::Saturday)
        && cal.weekends.contains(&Weekday::Sunday)
    {
        let total_days = hi - lo;
        let full_weeks = total_days / 7;
        let rem = total_days % 7;
        let mut count = full_weeks * 5;
        for offset in 1..=rem {
            let dow = ((lo + offset + 3).rem_euclid(7)) + 1;
            if dow <= 5 {
                count += 1;
            }
        }
        return count * sign;
    }

    // Materialize observed holidays once across the spanned years for fast lookup.
    let holidays: BTreeSet<i64> = holiday_epoch_days_in_range(cal, lo_year, hi_year)
        .into_iter()
        .collect();
    let mut count = 0_i64;
    let mut z = lo + 1;
    while z <= hi {
        let wd = day_of_week(civil_from_days(z));
        if !cal.weekends.contains(&wd) && !holidays.contains(&z) {
            count += 1;
        }
        z += 1;
    }
    count * sign
}

/// Materialize sorted, deduplicated epoch-day integers (`days_from_civil`) for all holidays in
/// `cal` whose observed date falls within `start_year..=end_year` (inclusive).
pub fn holiday_epoch_days_in_range(
    cal: &ResolvedCalendar,
    start_year: i32,
    end_year: i32,
) -> Vec<i64> {
    if cal.holidays.is_empty() || start_year > end_year {
        return Vec::new();
    }
    let min_day = days_from_civil(DateValue {
        year: start_year,
        month: 1,
        day: 1,
    });
    let max_day = days_from_civil(DateValue {
        year: end_year,
        month: 12,
        day: 31,
    });
    let mut set = BTreeSet::new();
    let scan_lo = start_year.saturating_sub(1);
    let scan_hi = end_year.saturating_add(1);
    for y in scan_lo..=scan_hi {
        for rule in &cal.holidays {
            if let Some(d) = evaluate_holiday_rule_for_year(rule, y, cal.observed) {
                let z = days_from_civil(d);
                if z >= min_day && z <= max_day {
                    set.insert(z);
                }
            }
        }
    }
    set.into_iter().collect()
}

/// Compute the maximum streak of consecutive non-business days in `cal` across
/// `start_year..=end_year` (used to size exact unrolled rollover chains in Z3 SMT).
pub fn max_non_business_streak(cal: &ResolvedCalendar, start_year: i32, end_year: i32) -> usize {
    if start_year > end_year {
        return 4;
    }
    let holidays: BTreeSet<i64> = holiday_epoch_days_in_range(cal, start_year, end_year)
        .into_iter()
        .collect();
    let lo = days_from_civil(DateValue {
        year: start_year,
        month: 1,
        day: 1,
    });
    let hi = days_from_civil(DateValue {
        year: end_year,
        month: 12,
        day: 31,
    });
    let mut best = 0_usize;
    let mut cur = 0_usize;
    let mut z = lo;
    while z <= hi {
        let wd = day_of_week(civil_from_days(z));
        if cal.weekends.contains(&wd) || holidays.contains(&z) {
            cur += 1;
            if cur > best {
                best = cur;
            }
        } else {
            cur = 0;
        }
        z += 1;
    }
    best
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::*;

    fn d(year: i32, month: u8, day: u8) -> DateValue {
        DateValue { year, month, day }
    }

    #[test]
    fn verifies_us_federal_2026_holidays_and_year_boundary_observance() {
        let fed = builtin_calendar("USFederal").unwrap();
        let bank = builtin_calendar("USBanking").unwrap();

        // 1970-01-01 was Thursday
        assert_eq!(day_of_week(d(1970, 1, 1)), Weekday::Thursday);
        assert_eq!(day_of_week(d(2026, 7, 4)), Weekday::Saturday);

        // July 4, 2026 is Saturday -> USFederal observes Friday July 3; USBanking stays open Friday July 3!
        assert!(!is_business_day(d(2026, 7, 3), &fed));
        assert!(is_business_day(d(2026, 7, 3), &bank));
        assert_eq!(next_business_day(d(2026, 7, 3), &fed), d(2026, 7, 6));
        assert_eq!(next_business_day(d(2026, 7, 3), &bank), d(2026, 7, 3));
        assert_eq!(prev_business_day(d(2026, 7, 5), &fed), d(2026, 7, 2));

        // Memorial Day 2026 (last Monday of May = May 25)
        assert!(!is_business_day(d(2026, 5, 25), &fed));
        assert_eq!(next_business_day(d(2026, 5, 23), &fed), d(2026, 5, 26));

        // Thanksgiving 2026 (4th Thursday of Nov = Nov 26)
        assert!(!is_business_day(d(2026, 11, 26), &fed));
        assert!(is_business_day(d(2026, 11, 27), &fed));

        // Juneteenth effective starting 2021
        assert!(is_business_day(d(2020, 6, 19), &fed));
        assert!(!is_business_day(d(2021, 6, 18), &fed)); // June 19, 2021 was Saturday -> observed Fri June 18
        assert!(!is_business_day(d(2026, 6, 19), &fed)); // Friday

        // Year-boundary observance: Jan 1, 2028 is Saturday -> observed Friday Dec 31, 2027!
        assert_eq!(day_of_week(d(2028, 1, 1)), Weekday::Saturday);
        assert!(!is_business_day(d(2027, 12, 31), &fed));
        assert_eq!(next_business_day(d(2027, 12, 31), &fed), d(2028, 1, 3));
    }

    #[test]
    fn verifies_business_day_addition_subtraction_and_counting() {
        let fed = builtin_calendar("USFederal").unwrap();
        let wk = builtin_calendar("Weekdays").unwrap();

        // July 2, 2026 (Thu) + 1 USFederal business day = Mon July 6 (skips Fri July 3 observed + Sat + Sun)
        assert_eq!(add_business_days(d(2026, 7, 2), 1, &fed), d(2026, 7, 6));
        assert_eq!(add_business_days(d(2026, 7, 6), -1, &fed), d(2026, 7, 2));
        assert_eq!(business_days_between(d(2026, 7, 2), d(2026, 7, 6), &fed), 1);
        assert_eq!(
            business_days_between(d(2026, 7, 6), d(2026, 7, 2), &fed),
            -1
        );

        // Weekdays fast path: Thu July 2 -> Mon July 6 = 2 weekdays (Fri July 3 + Mon July 6)
        assert_eq!(add_business_days(d(2026, 7, 2), 2, &wk), d(2026, 7, 6));
        assert_eq!(business_days_between(d(2026, 7, 2), d(2026, 7, 6), &wk), 2);
        assert_eq!(business_days_between(d(2026, 7, 6), d(2026, 7, 2), &wk), -2);
    }

    #[test]
    fn verifies_day_after_thanksgiving_when_nov_1_is_friday() {
        // In 2024, Nov 1 was Friday: 4th Thursday = Nov 28, Day After Thanksgiving = Nov 29 (5th Friday!).
        let rule = HolidayRule::NthWeekday {
            month: 11,
            weekday: Weekday::Thursday,
            nth: 4,
            day_offset: 1,
            since: None,
        };
        assert_eq!(
            evaluate_holiday_rule_for_year(&rule, 2024, ObservedPolicy::NearestWeekday),
            Some(d(2024, 11, 29))
        );
        assert_eq!(
            evaluate_holiday_rule_for_year(&rule, 2026, ObservedPolicy::NearestWeekday),
            Some(d(2026, 11, 27))
        );
    }
}
