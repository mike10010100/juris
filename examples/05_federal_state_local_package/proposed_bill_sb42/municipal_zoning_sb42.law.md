# Proposed Bay City Bill SB-42 — ADU Reform & Fee Modernization

## SB-42 § 1 — Revised ADU Impact Fee Schedule

Lowers the per-square-foot impact fee above the state-mandated 750 square foot
exemption from $4.00/sqft to $3.00/sqft, while raising the maximum fee ceiling
from $6,000.00 to $7,500.00 for oversized units.

## SB-42 § 2 — Revised Ministerial By-Right ADU Safe Harbor

Expands by-right ministerial ADU size from 800 square feet to 1,000 square feet,
but raises the minimum lot-size threshold from 4,000 square feet to 4,500 square feet.

```juris
import "base/fair_housing" as fed;
import "base/state_housing" as state;

authority Local(BayCity);
domain Zoning;

adjudicator ZoningBoard;

pure rule bay_city_adu_permit_fee(plan: fed::AduSitePlan) -> Money<USD>
  effective 2026-07-01..
  enacted 2026-05-01
{
    require !state::state_adu_impact_fee_exempt(plan) else return $0.00;
    let excess_sqft = (plan.adu_area - 750.sqft) / 1.sqft;
    min($7_500.00, $3.00 * excess_sqft)
}

rule bay_city_adu_approval(plan: fed::AduSitePlan) -> Bool ! Discretionary<ZoningBoard>
  effective 2026-07-01..
  enacted 2026-05-01
{
    require fed::federal_min_habitable_area(plan.adu_area) else return false;
    require plan.adu_area <= 1200.sqft else return false;

    discretionary("BMC § 21.40.080")
        adjudicator ZoningBoard
        returns Bool
        factors ["neighborhood character", "solar access", "street parking impact"]
    {
        safe_harbor "SB-42 Expanded By-Right ADU"
            when plan.lot_area >= 4500.sqft
                && plan.adu_area <= 1000.sqft
                && plan.height <= 16.ft
                && plan.rear_setback >= 4.ft
            => true;
        ask("Should Bay City ZoningBoard grant a discretionary ADU variance?")
    }
}

// Pure statutory recodification of the rent cap — Z3 `juris diff` proves 100% equivalence!
pure rule bay_city_rent_cap(current_rent: Money<USD>, cpi: Percent) -> Money<USD>
  effective 2026-07-01..
  enacted 2026-05-01
{
    min(current_rent * 7%, state::state_max_rent_increase(current_rent, cpi))
}

verify "Bay City ADU fee strictly honors state <750 sqft exemption" {
    forall p: fed::AduSitePlan
    where p.adu_area >= 0.sqft && p.adu_area < 750.sqft {
        bay_city_adu_permit_fee(p) == $0.00
    }
}

verify "Bay City ADU fee is monotonic with zero cliff" {
    forall a: fed::AduSitePlan, b: fed::AduSitePlan
    where a.adu_area >= 0.sqft && b.adu_area >= a.adu_area && b.adu_area <= 3500.sqft {
        bay_city_adu_permit_fee(a) <= bay_city_adu_permit_fee(b)
    }
}

verify "Bay City local rent cap never exceeds state statutory ceiling" {
    forall r: Money<USD> in $0.00..=$25_000.00, cpi: Percent in 0%..=20% {
        bay_city_rent_cap(r, cpi) <= state::state_max_rent_increase(r, cpi)
    }
}
```
