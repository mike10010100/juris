#![forbid(unsafe_code)]
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

use juris_core::calendar::{
    add_business_days, builtin_calendar, business_days_between, is_business_day, next_business_day,
    prev_business_day,
};
use juris_core::date::{
    add_duration, civil_from_days, days_between, days_from_civil, days_in_month, duration_to_hours,
    is_leap_year, parse_iso_date,
};
use juris_core::decimal::ExactDecimal;
use juris_core::types::Ty;
use juris_syntax::ast::{DateValue, DurationUnit, EvidenceStandard};
use proptest::prelude::*;

fn arb_date() -> impl Strategy<Value = DateValue> {
    (-500_i32..=2400_i32, 1_u8..=12_u8).prop_flat_map(|(year, month)| {
        let max_d = days_in_month(year, month);
        (Just(year), Just(month), 1_u8..=max_d).prop_map(|(y, m, d)| DateValue {
            year: y,
            month: m,
            day: d,
        })
    })
}

#[test]
fn date_leap_years_months_years_and_iso_validation() {
    // Leap-year rules: /4, /100, /400
    assert!(is_leap_year(2000));
    assert!(is_leap_year(2024));
    assert!(!is_leap_year(1900));
    assert!(!is_leap_year(2023));
    assert_eq!(days_in_month(2024, 2), 29);
    assert_eq!(days_in_month(2023, 2), 28);
    assert_eq!(days_in_month(2023, 4), 30);
    assert_eq!(days_in_month(2023, 1), 31);

    // BCE / pre-epoch round-trip (exercises negative era branches)
    for d in [
        DateValue {
            year: -400,
            month: 1,
            day: 1,
        },
        DateValue {
            year: -1,
            month: 12,
            day: 31,
        },
        DateValue {
            year: 0,
            month: 2,
            day: 29,
        },
        DateValue {
            year: 1970,
            month: 1,
            day: 1,
        },
    ] {
        let serial = days_from_civil(d);
        assert_eq!(civil_from_days(serial), d);
    }
    assert_eq!(
        days_from_civil(DateValue {
            year: 1970,
            month: 1,
            day: 1
        }),
        0
    );
    assert_eq!(
        days_from_civil(DateValue {
            year: -1,
            month: 12,
            day: 31
        }),
        -719_529
    );

    // Months and years duration arithmetic (positive, negative, leap clamping)
    let jan31 = DateValue {
        year: 2023,
        month: 1,
        day: 31,
    };
    assert_eq!(
        add_duration(jan31, 1, DurationUnit::Months),
        DateValue {
            year: 2023,
            month: 2,
            day: 28
        }
    );
    assert_eq!(
        add_duration(
            DateValue {
                year: 2024,
                month: 1,
                day: 31
            },
            1,
            DurationUnit::Months
        ),
        DateValue {
            year: 2024,
            month: 2,
            day: 29
        }
    );
    assert_eq!(
        add_duration(
            DateValue {
                year: 2024,
                month: 11,
                day: 15
            },
            3,
            DurationUnit::Months
        ),
        DateValue {
            year: 2025,
            month: 2,
            day: 15
        }
    );
    assert_eq!(
        add_duration(
            DateValue {
                year: 2024,
                month: 2,
                day: 15
            },
            -3,
            DurationUnit::Months
        ),
        DateValue {
            year: 2023,
            month: 11,
            day: 15
        }
    );
    assert_eq!(
        add_duration(
            DateValue {
                year: 2024,
                month: 2,
                day: 29
            },
            1,
            DurationUnit::Years
        ),
        DateValue {
            year: 2025,
            month: 2,
            day: 28
        }
    );

    // Canonical whole-hours duration conversion & Hours arithmetic
    assert_eq!(duration_to_hours(72, DurationUnit::Hours), 72);
    assert_eq!(duration_to_hours(3, DurationUnit::Days), 72);
    assert_eq!(duration_to_hours(2, DurationUnit::Months), 1_440);
    assert_eq!(duration_to_hours(2, DurationUnit::Years), 17_520);
    assert_eq!(
        add_duration(
            DateValue {
                year: 2026,
                month: 6,
                day: 1
            },
            72,
            DurationUnit::Hours
        ),
        DateValue {
            year: 2026,
            month: 6,
            day: 4
        }
    );
    assert_eq!(
        add_duration(
            DateValue {
                year: 2026,
                month: 6,
                day: 1
            },
            25,
            DurationUnit::Hours
        ),
        DateValue {
            year: 2026,
            month: 6,
            day: 2
        }
    );
    assert_eq!(
        add_duration(
            DateValue {
                year: 2026,
                month: 6,
                day: 4
            },
            -48,
            DurationUnit::Hours
        ),
        DateValue {
            year: 2026,
            month: 6,
            day: 2
        }
    );

    // ISO date parsing valid & invalid boundaries
    assert_eq!(
        parse_iso_date("2024-02-29").unwrap(),
        DateValue {
            year: 2024,
            month: 2,
            day: 29
        }
    );
    assert_eq!(
        parse_iso_date("2024-01-01").unwrap(),
        DateValue {
            year: 2024,
            month: 1,
            day: 1
        }
    );
    assert!(parse_iso_date("2023-02-29").is_err());
    assert!(parse_iso_date("2024-00-10").is_err());
    assert!(parse_iso_date("2024-13-10").is_err());
    assert!(parse_iso_date("2024-01-00").is_err());
    assert!(parse_iso_date("2024-01-32").is_err());
    assert!(parse_iso_date("2024-01").is_err());
    assert!(parse_iso_date("2024-01-01-01").is_err());
}

fn arb_standard() -> impl Strategy<Value = EvidenceStandard> {
    prop_oneof![
        Just(EvidenceStandard::Unproven),
        Just(EvidenceStandard::Alleged),
        Just(EvidenceStandard::ReasonableSuspicion),
        Just(EvidenceStandard::ProbableCause),
        Just(EvidenceStandard::Preponderance),
        Just(EvidenceStandard::ClearAndConvincing),
        Just(EvidenceStandard::BeyondReasonableDoubt),
        Just(EvidenceStandard::Stipulated),
    ]
}

proptest! {
    #![proptest_config(ProptestConfig::with_cases(300))]

    #[test]
    fn exact_decimal_display_parse_roundtrip(raw in -1_000_000_000_000_i128..=1_000_000_000_000_i128) {
        let d = ExactDecimal::from_raw(raw);
        let reparsed = ExactDecimal::parse(&d.to_string()).expect("formatted decimal parses back");
        prop_assert_eq!(d, reparsed);
    }

    #[test]
    fn exact_decimal_algebraic_and_rounding_invariants(
        a_raw in -10_000_000_000_i128..=10_000_000_000_i128,
        b_raw in -10_000_000_000_i128..=10_000_000_000_i128,
    ) {
        let a = ExactDecimal::from_raw(a_raw);
        let b = ExactDecimal::from_raw(b_raw);
        prop_assert_eq!(a + b, b + a);
        prop_assert_eq!((a + b) - b, a);
        prop_assert_eq!(a + (-a), ExactDecimal::ZERO);
        prop_assert!(a.floor_whole() <= a);
        prop_assert!(a <= a.ceil_whole());
        prop_assert!(a.abs() >= ExactDecimal::ZERO);
    }

    #[test]
    fn gregorian_calendar_civil_roundtrip(date in arb_date(), delta_days in -30_000_i64..=30_000_i64) {
        let serial = days_from_civil(date);
        prop_assert_eq!(civil_from_days(serial), date);

        let shifted = add_duration(date, delta_days, DurationUnit::Days);
        prop_assert_eq!(days_between(date, shifted), delta_days);
        prop_assert!(shifted.month >= 1 && shifted.month <= 12);
        prop_assert!(shifted.day >= 1 && shifted.day <= days_in_month(shifted.year, shifted.month));
    }

    #[test]
    fn evidentiary_lattice_subtyping_matches_total_order(
        actual in arb_standard(),
        required in arb_standard(),
    ) {
        let a_ty = Ty::Proven(Box::new(Ty::Bool), actual);
        let r_ty = Ty::Proven(Box::new(Ty::Bool), required);
        let assignable = a_ty.is_assignable_to(&r_ty).is_ok();
        prop_assert_eq!(assignable, actual >= required);
    }

    #[test]
    fn business_day_rollover_and_counting_invariants(
        year in 1990_i32..=2040_i32,
        month in 1_u8..=12_u8,
        day_raw in 1_u8..=31_u8,
        shift in -45_i64..=45_i64,
        cal_idx in 0_usize..3_usize,
    ) {
        let cal_name = ["Weekdays", "USFederal", "USBanking"][cal_idx];
        let cal = builtin_calendar(cal_name).expect("builtin calendar");
        let day = day_raw.min(days_in_month(year, month));
        let d = DateValue { year, month, day };

        let nxt = next_business_day(d, &cal);
        let prv = prev_business_day(d, &cal);
        prop_assert!(nxt >= d);
        prop_assert!(prv <= d);
        prop_assert!(is_business_day(nxt, &cal));
        prop_assert!(is_business_day(prv, &cal));
        prop_assert_eq!(next_business_day(nxt, &cal), nxt);
        prop_assert_eq!(prev_business_day(prv, &cal), prv);

        let moved = add_business_days(nxt, shift, &cal);
        prop_assert!(is_business_day(moved, &cal));
        prop_assert_eq!(business_days_between(nxt, moved, &cal), shift);
        prop_assert_eq!(business_days_between(moved, nxt, &cal), -shift);
    }
}
