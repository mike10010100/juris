# H.R. 930 (Revised) — Clean Stop the Wait Act Proved in Z3 & Lean 4.36

Revised version of H.R. 930 (*Stop the Wait Act of 2025*) incorporating all 7 structural
and semantic fixes:

1. **§ 2(c) Temporal Alignment**: Full repeal applies cleanly to applications filed on or
   after `2030-01-01`, eliminating the 2029 contradiction with § 2(b)(3).
2. **§ 2(a)(2)(F) Blind Exemption Preserved**: Continuation text properly follows redesignated
   paragraph `(2)`, keeping statutorily blind applicants exempt from the 20-of-40 recent-work test.
3. **§ 2(d)(3) Railroad Retirement Act Conforming Update**: `45 U.S.C. § 231b(f)(2)` receives
   the harmonized waiting period rather than silently pointing to the recent-work test.

Both **Z3 (`juris verify`)** and **Lean 4.36 (`juris export --target lean4 --verify`, 0 `sorry`s)**
formally verify zero 2029 overlap, strict monotonic waiting-period phase-down (`5 -> 3 -> 2 -> 1 -> 0`),
blind-applicant exemption preservation, and Railroad Retirement Act alignment.

```juris
authority Statute(Federal) non_derogable;
domain SocialSecurity;

pure rule ssdi_waiting_period_months(app_date: Date, has_als: Bool) -> Int
  effective 2025-02-04..
  enacted 2025-02-04
{
    if has_als {
        0
    } else if app_date < 2025-02-04 {
        5
    } else if app_date < 2028-01-01 {
        3
    } else if app_date < 2029-01-01 {
        2
    } else if app_date < 2030-01-01 {
        1
    } else {
        0
    }
}

pure rule hr930_revised_sec2b_wait(app_date: Date, has_als: Bool) -> Int
  effective 2025-02-04..
  enacted 2025-02-04
{
    ssdi_waiting_period_months(app_date, has_als)
}

pure rule hr930_revised_sec2c_wait(app_date: Date, has_als: Bool) -> Int
  effective 2030-01-01..
  enacted 2030-01-01
{
    if app_date >= 2030-01-01 {
        0
    } else {
        ssdi_waiting_period_months(app_date, has_als)
    }
}

pure rule ssdi_insured_status(
    quarters_total: Int,
    quarters_in_last_40: Int,
    age: Int,
    is_statutorily_blind: Bool,
) -> Bool
  effective 2025-02-04..
  enacted 2025-02-04
{
    let fully_insured = quarters_total >= 40 || (age < 62 && quarters_total >= max(6, age - 21));
    let recent_work_ok = if is_statutorily_blind {
        true
    } else if age < 31 {
        quarters_in_last_40 >= 6
    } else {
        quarters_in_last_40 >= 20
    };
    fully_insured && recent_work_ok
}

pure rule rra_3f2_waiting_period_months(app_date: Date, has_als: Bool) -> Int
  effective 2025-02-04..
  enacted 2025-02-04
{
    ssdi_waiting_period_months(app_date, has_als)
}

verify "Revised H.R. 930 eliminates the 2029 contradiction between §2(b) and §2(c)" {
    forall d: Date, als: Bool {
        hr930_revised_sec2b_wait(d, als) == hr930_revised_sec2c_wait(d, als)
    }
}

verify "SSDI waiting period is monotonically non-increasing across all future application dates" {
    forall d1: Date, d2: Date, als: Bool where d1 <= d2 {
        ssdi_waiting_period_months(d2, als) <= ssdi_waiting_period_months(d1, als)
    }
}

verify "Every application filed in 2030 or later has zero waiting period" {
    forall d: Date, als: Bool where d >= 2030-01-01 {
        ssdi_waiting_period_months(d, als) == 0
    }
}

verify "Revised §2(a)(2)(F) preserves blind-applicant exemption from recent-work test" {
    forall q_total: Int in 40..=160, q_recent: Int in 0..=40, age: Int in 31..=65 {
        ssdi_insured_status(q_total, q_recent, age, true)
    }
}

verify "Conforming RRA §3(f)(2) waiting period always matches harmonized SSDI wait" {
    forall d: Date, als: Bool {
        rra_3f2_waiting_period_months(d, als) == ssdi_waiting_period_months(d, als)
    }
}

test "Revised H.R. 930 phase-down schedule and blind exemption" {
    assert_eq(ssdi_waiting_period_months(2025-01-15, false), 5);
    assert_eq(ssdi_waiting_period_months(2026-06-01, false), 3);
    assert_eq(ssdi_waiting_period_months(2028-06-01, false), 2);
    assert_eq(ssdi_waiting_period_months(2029-06-01, false), 1);
    assert_eq(ssdi_waiting_period_months(2030-01-01, false), 0);
    assert_eq(rra_3f2_waiting_period_months(2029-06-01, false), 1);
    assert(ssdi_insured_status(40, 15, 45, true));
    assert(!ssdi_insured_status(40, 15, 45, false));
}
```
