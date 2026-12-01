# California Housing & Tenant Protection Code (State Statutory Floor)

## Cal. Gov. Code § 66324 — Statewide ADU Impact-Fee Exemption

A local agency shall not impose any impact fee upon the development of an
accessory dwelling unit less than 750 square feet in floor area.

## Cal. Civ. Code § 1947.12 — Statewide Rent Stabilization Ceiling

Annual residential rent increases shall not exceed 5 percent plus local CPI,
or 10 percent of the current rent, whichever is lower.

```juris
import "fair_housing" as fed;

authority Statute(State) non_derogable;
domain Housing;

pure rule state_adu_impact_fee_exempt(plan: fed::AduSitePlan) -> Bool
  effective 2020-01-01..
  enacted 2019-10-09
{
    plan.adu_area < 750.sqft
}

pure rule state_max_rent_increase(current_rent: Money<USD>, cpi: Percent) -> Money<USD>
  effective 2020-01-01..
  enacted 2019-10-08
{
    let cpi_formula = current_rent * (5% + cpi);
    let hard_cap = current_rent * 10%;
    min(cpi_formula, hard_cap)
}

deontic state_housing_floor()
  effective 2020-01-01..
  enacted 2019-10-08
{
    prohibition no_habitability_waiver:
        bearer Landlord
        must_not WaiveHabitability
        on_breach => remedy VoidClause + StatutoryDamages($2_000.00)

    prohibition no_retaliatory_eviction:
        bearer Landlord
        must_not RetaliatoryEviction
        on_breach => remedy VoidNotice + StatutoryDamages($2_500.00)
}

verify "State rent cap never exceeds 10 percent of current rent" {
    forall r: Money<USD> in $0.00..=$25_000.00, cpi: Percent in 0%..=20% {
        state_max_rent_increase(r, cpi) <= r * 10%
    }
}
```
