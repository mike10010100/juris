# Flawed Draft Bill AB-99 (Demonstrates Z3 Regression Detection in `juris diff`)

This draft inadvertently removes the state-mandated `< 750 sqft` ADU impact-fee
exemption by charging fees starting at `600 sqft`. Running `juris diff --fail-on-regression`
immediately flags the broken formal verification invariant with a concrete Z3 counterexample.

```juris
import "./federal/fair_housing.law.md" as fed;
import "./state/housing_code.law.md" as state;

authority Local(BayCity);
domain Zoning;

pure rule bay_city_adu_permit_fee(plan: fed::AduSitePlan) -> Money<USD>
  effective 2026-07-01..
  enacted 2026-05-01
{
    // BUG: ignores state::state_adu_impact_fee_exempt and charges above 600 sqft!
    require plan.adu_area >= 600.sqft else return $0.00;
    let excess_sqft = (plan.adu_area - 600.sqft) / 1.sqft;
    min($6_000.00, $4.00 * excess_sqft)
}

verify "Bay City ADU fee strictly honors state <750 sqft exemption" {
    forall p: fed::AduSitePlan
    where p.adu_area >= 0.sqft && p.adu_area < 750.sqft {
        bay_city_adu_permit_fee(p) == $0.00
    }
}
```
