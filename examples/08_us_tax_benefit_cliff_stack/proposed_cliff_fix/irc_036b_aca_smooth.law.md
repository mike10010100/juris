# Proposed Reform to 26 U.S.C. § 36B — Permanent 8.5% Uncapped Affordability (No 400% Cliff)

This reform bill permanently restores and smooths the ARPA/IRA § 36B affordability curve:
- Eliminates the discontinuous **133% FPL jump** (continuous linear ramp from 0% at 100% FPL up to 8.5% at 400% FPL).
- Eliminates the **400% FPL subsidy cliff** by keeping benchmark Silver-plan premiums capped at
  **8.50%** of household income above 400% FPL so subsidies phase out smoothly to `$0.00`.

```juris
import "irc1" as irc1;

authority Statute(Federal);
domain HealthCare;

pure rule irc_36b_fpl_2025(household_size: Int) -> Money<USD>
  effective 2025-01-15..
  enacted 2025-01-15
{
    let members = max(1, household_size);
    $15_060.00 + $5_380.00 * (members - 1)
}

pure rule irc_36b_required_contribution(
    household_income: Money<USD>,
    fpl: Money<USD>
) -> Money<USD>
  effective 2026-01-01..
  enacted 2025-09-01
{
    // Continuous piecewise-linear household contribution (0% below 150% FPL,
    // climbing smoothly to 8.50% at 400% FPL and capped at 8.50% above 400% FPL)
    let fpl_150 = fpl * 150%;
    let fpl_400 = fpl * 400%;
    if household_income <= fpl_150 {
        $0.00
    } else if household_income <= fpl_400 {
        let excess = household_income - fpl_150;
        let span = fpl_400 - fpl_150;
        let cap_at_400 = fpl_400 * 8.50%;
        cap_at_400 * (excess / span)
    } else {
        household_income * 8.50%
    }
}

pure rule irc_36b_aca_ptc(
    status: irc1::FilingStatus,
    household_income: Money<USD>,
    household_size: Int,
    slcsp_annual_premium: Money<USD>
) -> Money<USD>
  effective 2026-01-01..
  enacted 2025-09-01
{
    require status != irc1::FilingStatus::MarriedFilingSeparately else return $0.00;
    require slcsp_annual_premium > $0.00 else return $0.00;

    let fpl = irc_36b_fpl_2025(household_size);
    require household_income >= fpl else return $0.00;

    // Reform: NO 400% FPL hard cutoff!
    let contrib = irc_36b_required_contribution(household_income, fpl);
    max($0.00, slcsp_annual_premium - contrib)
}

verify "REFORMED § 36B: +$1 wages NEVER drops ACA PTC by more than $0.14 for a family of 4 (400% & 133% cliffs eliminated!)" {
    forall status: irc1::FilingStatus,
           income: Money<USD> in $31_200.00..=$300_000.00,
           slcsp: Money<USD> in $0.00..=$36_000.00
    {
        irc_36b_aca_ptc(status, income, 4, slcsp)
            - irc_36b_aca_ptc(status, income + $1.00, 4, slcsp)
            <= $0.14
    }
}
```
