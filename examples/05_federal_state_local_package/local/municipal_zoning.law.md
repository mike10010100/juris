# Bay City Municipal Code Ch. 21.40 — Accessory Dwelling Units & Local Rent Cap

## BMC § 21.40.040 — Local ADU Impact Fee Schedule

Units under 750 square feet are exempt per state law (`state::state_adu_impact_fee_exempt`).
Larger units pay $4.00 per square foot above the 750 square foot threshold, capped at $6,000.00.

## BMC § 21.40.080 — Ministerial By-Right ADU Approval vs. Zoning Board Variance

Standard ADUs on lots of at least 4,000 square feet with floor area up to 800 square feet,
height up to 16 feet, and rear setback of at least 4 feet qualify ministerially by right.
Larger or tighter proposals require discretionary variance review by `ZoningBoard`.

```juris
import "fair_housing" as fed;
import "state_housing" as state;

authority Local(BayCity);
domain Zoning;

adjudicator ZoningBoard;

pure rule bay_city_adu_permit_fee(plan: fed::AduSitePlan) -> Money<USD>
  effective 2024-01-01..
  enacted 2023-11-15
{
    require !state::state_adu_impact_fee_exempt(plan) else return $0.00;
    let excess_sqft = (plan.adu_area - 750.sqft) / 1.sqft;
    min($6_000.00, $4.00 * excess_sqft)
}

rule bay_city_adu_approval(plan: fed::AduSitePlan) -> Bool ! Discretionary<ZoningBoard>
  effective 2024-01-01..
  enacted 2023-11-15
{
    require fed::federal_min_habitable_area(plan.adu_area) else return false;
    require plan.adu_area <= 1200.sqft else return false;

    discretionary("BMC § 21.40.080")
        adjudicator ZoningBoard
        returns Bool
        factors ["neighborhood character", "solar access", "street parking impact"]
    {
        safe_harbor "Ministerial By-Right ADU"
            when plan.lot_area >= 4000.sqft
                && plan.adu_area <= 800.sqft
                && plan.height <= 16.ft
                && plan.rear_setback >= 4.ft
            => true;
        ask("Should Bay City ZoningBoard grant a discretionary ADU variance?")
    }
}

pure rule bay_city_rent_cap(current_rent: Money<USD>, cpi: Percent) -> Money<USD>
  effective 2024-01-01..
  enacted 2023-11-15
{
    let state_ceiling = state::state_max_rent_increase(current_rent, cpi);
    let local_ceiling = current_rent * 7%;
    min(state_ceiling, local_ceiling)
}

verify "Bay City ADU fee strictly honors state <750 sqft exemption" {
    forall p: fed::AduSitePlan
    where p.adu_area >= 0.sqft && p.adu_area < 750.sqft {
        bay_city_adu_permit_fee(p) == $0.00
    }
}

verify "Bay City ADU fee is monotonic with zero cliff" {
    forall a: fed::AduSitePlan, b: fed::AduSitePlan
    where a.adu_area >= 0.sqft && b.adu_area >= a.adu_area && b.adu_area <= 3000.sqft {
        bay_city_adu_permit_fee(a) <= bay_city_adu_permit_fee(b)
    }
}

verify "Bay City local rent cap never exceeds state statutory ceiling" {
    forall r: Money<USD> in $0.00..=$25_000.00, cpi: Percent in 0%..=20% {
        bay_city_rent_cap(r, cpi) <= state::state_max_rent_increase(r, cpi)
    }
}

test "Cross-file federal/state/local ADU rules work end-to-end" {
    let small = fed::AduSitePlan {
        lot_area: 4500.sqft,
        adu_area: 700.sqft,
        height: 14.ft,
        rear_setback: 5.ft,
    };
    assert_eq(bay_city_adu_permit_fee(small), $0.00);
    assert_pure(bay_city_adu_approval(small));
    assert_eq(bay_city_adu_approval(small), true);

    let big = fed::AduSitePlan {
        lot_area: 5000.sqft,
        adu_area: 950.sqft,
        height: 15.ft,
        rear_setback: 4.ft,
    };
    assert_eq(bay_city_adu_permit_fee(big), $800.00);
    assert_needs_adjudication(bay_city_adu_approval(big));
}
```
