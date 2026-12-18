# 26 U.S.C. § 36B — ACA Premium Tax Credit (Post-ARPA 2026 Schedule & 400% FPL Cliff)

## Statutory Source: IRS Rev. Proc. 2025-25 (Tax Year 2026) & 2025 HHS Poverty Guidelines

For Tax Year 2026 (following expiration of the temporary ARPA/IRA enhanced subsidies at the end of
2025), **26 U.S.C. § 36B(b)(3)(A)** as indexed by **IRS Rev. Proc. 2025-25** restores two notorious
discontinuities in federal health-care affordability:

1. **The 400% FPL Subsidy Cliff (`26 U.S.C. § 36B(c)(1)(A)`)**: A household at **400.0% FPL**
   (official 2025 HHS Poverty Guidelines applicable to TY 2026 under `26 U.S.C. § 36B(d)(3)(B)`:
   `$15,650 + $5,500 × (n - 1)` → `$62,600` for 1 person; `$128,600` for a family of 4) caps
   benchmark Silver-plan (SLCSP) premiums at **9.96%** of household income. Earning **$1 more**
   (`> 400% FPL`) drops the Premium Tax Credit instantly to **$0.00**, potentially costing a family
   **$10,000–$20,000+ in a single dollar**.
2. **The 133% FPL Contribution Jump**: Below 133% FPL, the required contribution is a flat **2.10%**
   of household income; at 133% FPL it jumps discontinuously to **3.14%** (linearly climbing to
   4.19% at 150% FPL, 6.60% at 200% FPL, 8.44% at 250% FPL, and 9.96% at 300%–400% FPL).

Married Filing Separately is generally disqualified under **26 U.S.C. § 36B(c)(1)(C)**.

```juris
import "irc1" as irc1;

authority Statute(Federal);
domain HealthCare;

pure rule irc_36b_fpl_2025(household_size: Int) -> Money<USD>
  effective 2025-01-15..
  enacted 2025-01-15
{
    let members = max(1, household_size);
    $15_650.00 + $5_500.00 * (members - 1)
}

pure rule irc_36b_required_contribution(
    household_income: Money<USD>,
    fpl: Money<USD>
) -> Money<USD>
  effective 2026-01-01..
  enacted 2025-07-18
{
    let fpl_133 = fpl * 133%;
    let fpl_150 = fpl * 150%;
    let fpl_200 = fpl * 200%;
    let fpl_250 = fpl * 250%;
    let fpl_300 = fpl * 300%;

    if household_income < fpl_133 {
        household_income * 2.10%
    } else if household_income < fpl_150 {
        let t = (household_income - fpl_133) / (fpl_150 - fpl_133);
        let pct = 0.0314 + (0.0419 - 0.0314) * t;
        household_income * pct
    } else if household_income < fpl_200 {
        let t = (household_income - fpl_150) / (fpl_200 - fpl_150);
        let pct = 0.0419 + (0.0660 - 0.0419) * t;
        household_income * pct
    } else if household_income < fpl_250 {
        let t = (household_income - fpl_200) / (fpl_250 - fpl_200);
        let pct = 0.0660 + (0.0844 - 0.0660) * t;
        household_income * pct
    } else if household_income < fpl_300 {
        let t = (household_income - fpl_250) / (fpl_300 - fpl_250);
        let pct = 0.0844 + (0.0996 - 0.0844) * t;
        household_income * pct
    } else {
        household_income * 9.96%
    }
}

pure rule irc_36b_aca_ptc(
    status: irc1::FilingStatus,
    household_income: Money<USD>,
    household_size: Int,
    slcsp_annual_premium: Money<USD>
) -> Money<USD>
  effective 2026-01-01..
  enacted 2025-07-18
{
    // 26 U.S.C. § 36B(c)(1)(C): MFS generally ineligible
    require status != irc1::FilingStatus::MarriedFilingSeparately else return $0.00;
    require slcsp_annual_premium > $0.00 else return $0.00;

    let fpl = irc_36b_fpl_2025(household_size);
    // 26 U.S.C. § 36B(c)(1)(A): Eligible strictly within 100%..=400% FPL (the 400% cliff!)
    require household_income >= fpl else return $0.00;
    require household_income <= fpl * 400% else return $0.00;

    let contrib = irc_36b_required_contribution(household_income, fpl);
    max($0.00, slcsp_annual_premium - contrib)
}

verify "IRC § 36B ACA PTC is always non-negative and never exceeds SLCSP benchmark premium" {
    forall status: irc1::FilingStatus,
           income: Money<USD> in $0.00..=$250_000.00,
           slcsp: Money<USD> in $0.00..=$36_000.00
    {
        irc_36b_aca_ptc(status, income, 4, slcsp) >= $0.00
        && irc_36b_aca_ptc(status, income, 4, slcsp) <= slcsp
    }
}

verify "IRC § 36B(c)(1)(A) cuts ACA Premium Tax Credit strictly to $0 above 400% FPL for a family of 4" {
    forall status: irc1::FilingStatus,
           income: Money<USD> in $128_600.01..=$300_000.00,
           slcsp: Money<USD> in $1_000.00..=$36_000.00
    {
        irc_36b_aca_ptc(status, income, 4, slcsp) == $0.00
    }
}
```
