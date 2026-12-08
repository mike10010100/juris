# Current Federal Law — 42 U.S.C. § 423 (SSA § 223) & 45 U.S.C. § 231b(f)(2)

Formalization of current Social Security Disability Insurance (SSDI) waiting period and
insured-status rules prior to H.R. 930:

- **42 U.S.C. § 423(c)(2) (Waiting Period)**: 5 full calendar months for ordinary disability
  applicants (waived for ALS under P.L. 116-250).
- **42 U.S.C. § 423(c)(1) (Insured Status & Blind Exemption)**: Requires fully insured status
  plus the 20-of-40 quarters recent-work test under subparagraph `(B)`—**except** statutorily
  blind applicants, who are exempt from the recent-work test under the continuation clause
  following `(c)(1)(B)`.
- **45 U.S.C. § 231b(f)(2) (Railroad Retirement Act § 3(f)(2))**: Incorporates the SSA
  § 223(c)(2) waiting period into railroad disability annuity computation.

```juris
authority Statute(Federal) non_derogable;
domain SocialSecurity;

struct SsdiApplicant {
    quarters_total: Int,
    quarters_in_last_40: Int,
    age: Int,
    is_statutorily_blind: Bool,
    has_als: Bool,
}

pure rule ssdi_waiting_period_months(app_date: Date, has_als: Bool) -> Int
  effective 1956-08-01..
  enacted 1956-08-01
{
    if has_als { 0 } else { 5 }
}

pure rule ssdi_insured_status(
    quarters_total: Int,
    quarters_in_last_40: Int,
    age: Int,
    is_statutorily_blind: Bool,
) -> Bool
  effective 1956-08-01..
  enacted 1956-08-01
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
  effective 1974-10-16..
  enacted 1974-10-16
{
    ssdi_waiting_period_months(app_date, has_als)
}

verify "Current law imposes 5-month wait for non-ALS applicants" {
    forall d: Date {
        ssdi_waiting_period_months(d, false) == 5 && ssdi_waiting_period_months(d, true) == 0
    }
}

verify "Statutorily blind fully insured applicants bypass the 20-of-40 recent-work test" {
    forall q_total: Int in 40..=160, q_recent: Int in 0..=40, age: Int in 31..=65 {
        ssdi_insured_status(q_total, q_recent, age, true)
    }
}

test "Current 42 U.S.C. § 423 baseline checks" {
    assert_eq(ssdi_waiting_period_months(2026-06-01, false), 5);
    assert_eq(ssdi_waiting_period_months(2029-06-01, false), 5);
    assert(ssdi_insured_status(40, 15, 45, true));
    assert(!ssdi_insured_status(40, 15, 45, false));
    assert(ssdi_insured_status(40, 20, 45, false));
}
```
