# California Labor Code §§ 510, 515 & 1182.12 — Daily/7th-Day Overtime & Higher Floor

## Cal. Lab. Code § 1182.12 — 2026 Statewide Minimum Wage

Effective January 1, 2026, the California minimum wage for all employers is
`$16.90` per hour (superseding the `$7.25` federal floor as a more worker-protective standard).

## Cal. Lab. Code § 510(a) — Daily, Double-Time & 7th Consecutive Day Overtime

Any work in excess of 8 hours in one workday and any work in excess of 40 hours
in any one workweek and the first 8 hours worked on the seventh day of work in
any one workweek shall be compensated at 1.5x the regular rate of pay. Any work
in excess of 12 hours in one day, and any work in excess of 8 hours on any
seventh day of a workweek, shall be compensated at 2.0x the regular rate of pay.
Daily overtime hours are excluded from weekly overtime (anti-pyramiding rule).

## Cal. Lab. Code § 515(a), (e) — Executive Exemption Salary Floor & Quantitative `> 50%` Test

California requires a monthly salary equivalent to no less than two times the
state minimum wage for full-time employment (`$16.90 × 2 × 40 = $1,352.00/week`,
or `$70,304/year` in 2026), **plus** California's stricter quantitative "primarily engaged" test
(`Cal. Lab. Code § 515(e)`: spending **more than 50%** of work time on exempt duties, adjudicated by
`CaliforniaDLSE` / California courts rather than the federal DOL qualitative primary-duty test).

```juris
import "flsa" as fed;

authority Statute(State);
domain Labor;
adjudicator CaliforniaDLSE;

pure rule ca_effective_rate(hourly_rate: Money<USD>) -> Money<USD>
  effective 2026-01-01..2026-12-31
  enacted 2016-04-04
{
    max(fed::flsa_effective_rate(hourly_rate), $16.90)
}

pure rule ca_day_regular_hours(h: Decimal) -> Decimal
  effective 2000-01-01..
  enacted 1999-07-20
{
    min(h, 8.0)
}

pure rule ca_day_ot15_hours(h: Decimal) -> Decimal
  effective 2000-01-01..
  enacted 1999-07-20
{
    max(0.0, min(h, 12.0) - 8.0)
}

pure rule ca_day_dt20_hours(h: Decimal) -> Decimal
  effective 2000-01-01..
  enacted 1999-07-20
{
    max(0.0, h - 12.0)
}

pure rule ca_equivalent_hours(w: fed::Workweek) -> Decimal
  effective 2000-01-01..
  enacted 1999-07-20
{
    let worked_all_six =
        w.day1_hours > 0.0
        && w.day2_hours > 0.0
        && w.day3_hours > 0.0
        && w.day4_hours > 0.0
        && w.day5_hours > 0.0
        && w.day6_hours > 0.0;

    // Days 1-6 breakdown
    let reg_1_6 =
        ca_day_regular_hours(w.day1_hours)
        + ca_day_regular_hours(w.day2_hours)
        + ca_day_regular_hours(w.day3_hours)
        + ca_day_regular_hours(w.day4_hours)
        + ca_day_regular_hours(w.day5_hours)
        + ca_day_regular_hours(w.day6_hours);
    let ot15_1_6 =
        ca_day_ot15_hours(w.day1_hours)
        + ca_day_ot15_hours(w.day2_hours)
        + ca_day_ot15_hours(w.day3_hours)
        + ca_day_ot15_hours(w.day4_hours)
        + ca_day_ot15_hours(w.day5_hours)
        + ca_day_ot15_hours(w.day6_hours);
    let dt20_1_6 =
        ca_day_dt20_hours(w.day1_hours)
        + ca_day_dt20_hours(w.day2_hours)
        + ca_day_dt20_hours(w.day3_hours)
        + ca_day_dt20_hours(w.day4_hours)
        + ca_day_dt20_hours(w.day5_hours)
        + ca_day_dt20_hours(w.day6_hours);

    // Day 7: 7th consecutive day rule vs ordinary daily rule
    let reg_7 = if worked_all_six { 0.0 } else { ca_day_regular_hours(w.day7_hours) };
    let ot15_7 = if worked_all_six { min(w.day7_hours, 8.0) } else { ca_day_ot15_hours(w.day7_hours) };
    let dt20_7 = if worked_all_six { max(0.0, w.day7_hours - 8.0) } else { ca_day_dt20_hours(w.day7_hours) };

    // Anti-pyramiding weekly >40h rule: only excess straight-time hours upgrade to 1.5x
    let raw_reg = reg_1_6 + reg_7;
    let weekly_ot_upgrade = max(0.0, raw_reg - 40.0);
    let final_reg = min(raw_reg, 40.0);
    let final_ot15 = ot15_1_6 + ot15_7 + weekly_ot_upgrade;
    let final_dt20 = dt20_1_6 + dt20_7;

    final_reg + 150% * final_ot15 + 200% * final_dt20
}

pure rule ca_weekly_pay(w: fed::Workweek) -> Money<USD>
  effective 2026-01-01..2026-12-31
  enacted 2016-04-04
{
    ca_effective_rate(w.hourly_rate) * ca_equivalent_hours(w)
}

rule ca_executive_exempt(role: fed::SalariedRole) -> Bool ! Discretionary<CaliforniaDLSE>
  effective 2026-01-01..2026-12-31
  enacted 2016-04-04
{
    // Cal. Lab. Code § 515(a): 2x 2026 state minimum wage ($16.90 * 2 * 40h = $1,352/wk)
    require role.paid_on_salary_basis else return false;
    require role.weekly_salary >= $1_352.00 else return false;
    require role.supervises_two_or_more else return false;

    // Cal. Lab. Code § 515(e): California's stricter quantitative >50% time test
    // (distinct from the federal 29 C.F.R. § 541.700 qualitative primary-duty test).
    discretionary("Cal. Lab. Code § 515(a), (e)")
        adjudicator CaliforniaDLSE
        returns Bool
        factors [
            "whether more than 50% of work time is actually spent on exempt executive duties",
            "customary and regular exercise of discretionary and independent judgment",
            "realistic requirements of the job under Ramirez v. Yosemite Water Co., 20 Cal. 4th 785 (1999)"
        ]
    {
        ask("Does the employee spend more than 50% of work time on exempt executive duties under Cal. Lab. Code § 515(e)?")
    }
}

verify "California Lab. Code § 1182.12 effective rate ALWAYS meets or exceeds FLSA § 206 floor" {
    forall r: Money<USD> where r >= $0.00 && r <= $500.00 {
        ca_effective_rate(r) >= fed::flsa_effective_rate(r)
    }
}

verify "California § 510 single-day partition conserves all non-negative daily hours" {
    forall h: Decimal where h >= 0.0 {
        ca_day_regular_hours(h) + ca_day_ot15_hours(h) + ca_day_dt20_hours(h) == h
        && ca_day_regular_hours(h) >= 0.0
        && ca_day_ot15_hours(h) >= 0.0
        && ca_day_dt20_hours(h) >= 0.0
    }
}

verify "California Lab. Code § 510 overtime-equivalent hours ALWAYS meet or exceed FLSA § 207 across all 7-day schedules" {
    forall w: fed::Workweek
    where w.day1_hours >= 0.0 && w.day1_hours <= 24.0
        && w.day2_hours >= 0.0 && w.day2_hours <= 24.0
        && w.day3_hours >= 0.0 && w.day3_hours <= 24.0
        && w.day4_hours >= 0.0 && w.day4_hours <= 24.0
        && w.day5_hours >= 0.0 && w.day5_hours <= 24.0
        && w.day6_hours >= 0.0 && w.day6_hours <= 24.0
        && w.day7_hours >= 0.0 && w.day7_hours <= 24.0
    {
        ca_equivalent_hours(w) >= fed::flsa_equivalent_hours(w)
    }
}

verify "California weekly pay ALWAYS meets or exceeds FLSA weekly pay across all rates and 7-day schedules (unfactored bilinear)" {
    forall w: fed::Workweek
    where w.hourly_rate >= $0.00 && w.hourly_rate <= $500.00
        && w.day1_hours >= 0.0 && w.day1_hours <= 24.0
        && w.day2_hours >= 0.0 && w.day2_hours <= 24.0
        && w.day3_hours >= 0.0 && w.day3_hours <= 24.0
        && w.day4_hours >= 0.0 && w.day4_hours <= 24.0
        && w.day5_hours >= 0.0 && w.day5_hours <= 24.0
        && w.day6_hours >= 0.0 && w.day6_hours <= 24.0
        && w.day7_hours >= 0.0 && w.day7_hours <= 24.0
    {
        ca_weekly_pay(w) >= fed::flsa_weekly_pay(w)
    }
}

verify "California § 515 exemption is strictly narrower than FLSA § 213: no one under $1,352/wk is exempt" {
    forall r: fed::SalariedRole where r.weekly_salary < $1_352.00 {
        !ca_executive_exempt(r)
    }
}

test "Real-world FLSA vs California daily, double-time, 7th-day, and exemption cases" {
    // 1. Single 14-hour crunch day at $20/hr:
    //    FLSA: 14h <= 40h -> 14 * $20 = $280.00
    //    CA §510: 8h@$20 ($160) + 4h@$30 ($120) + 2h@$40 ($80) = $360.00
    let crunch = fed::Workweek {
        day1_hours: 14.0,
        day2_hours: 0.0,
        day3_hours: 0.0,
        day4_hours: 0.0,
        day5_hours: 0.0,
        day6_hours: 0.0,
        day7_hours: 0.0,
        hourly_rate: $20.00,
    };
    assert_eq(fed::flsa_weekly_pay(crunch), $280.00);
    assert_eq(ca_weekly_pay(crunch), $360.00);

    // 2. 7 consecutive 8-hour days (56h) at $20/hr:
    //    FLSA: 40h@$20 ($800) + 16h@$30 ($480) = $1,280.00
    //    CA §510: days 1-6 give 48h reg -> 40h@$20 + 8h@$30; day 7 gives 8h@$30 -> $1,280.00
    let seven_days = fed::Workweek {
        day1_hours: 8.0,
        day2_hours: 8.0,
        day3_hours: 8.0,
        day4_hours: 8.0,
        day5_hours: 8.0,
        day6_hours: 8.0,
        day7_hours: 8.0,
        hourly_rate: $20.00,
    };
    assert_eq(fed::flsa_weekly_pay(seven_days), $1_280.00);
    assert_eq(ca_weekly_pay(seven_days), $1_280.00);

    // 3. 7th consecutive day with 10 hours on day 7 (days 1-6: 4h/day = 24h; day 7: 10h = 34h total):
    //    FLSA: 34h <= 40h -> 34 * $20 = $680.00
    //    CA §510: 24h@$20 ($480) + 8h@$30 ($240) + 2h@$40 ($80) = $800.00!
    let seventh_day_double = fed::Workweek {
        day1_hours: 4.0,
        day2_hours: 4.0,
        day3_hours: 4.0,
        day4_hours: 4.0,
        day5_hours: 4.0,
        day6_hours: 4.0,
        day7_hours: 10.0,
        hourly_rate: $20.00,
    };
    assert_eq(fed::flsa_weekly_pay(seventh_day_double), $680.00);
    assert_eq(ca_weekly_pay(seventh_day_double), $800.00);

    // 4. Manager earning $1,000/wk ($52,000/yr):
    //    Under FLSA ($684 threshold): suspends for DOL primary-duty test!
    //    Under CA §515 ($1,352 threshold in 2026): PURELY non-exempt (false) without touching CaliforniaDLSE!
    let mid_mgr = fed::SalariedRole {
        weekly_salary: $1_000.00,
        paid_on_salary_basis: true,
        supervises_two_or_more: true,
    };
    assert_needs_adjudication(fed::flsa_executive_exempt(mid_mgr));
    assert_pure(ca_executive_exempt(mid_mgr));
    assert_eq(ca_executive_exempt(mid_mgr), false);
}
```
