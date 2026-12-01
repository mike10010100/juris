# Municipal Code Chapter 14 — Accessory Dwelling Unit (ADU) Permitting

Demonstrates:
- Typed physical units (`Feet`, `SqFt`) preventing unit-confusion bugs
- Deterministic by-right permitting (`safe_harbor`) vs. `discretionary` `ZoningBoard` variance
- Kleene 3-valued partial-info evaluation & Z3 **abduction** (`juris abduce`) to synthesize legal dimensions

## § 14.20 — By-Right Ministerial ADU Standards
A detached ADU is approved ministerially (without discretionary review) if the lot is at least 4,000 sq ft, the ADU floor area is between 200 and 800 sq ft (not exceeding 40% of lot area), height is at most 16 ft, and rear and side setbacks are each at least 4 ft.

```juris
authority Local(MetroCity);
domain Zoning;
adjudicator ZoningBoard;

struct AduProposal {
    lot_area: SqFt,
    adu_area: SqFt,
    height: Feet,
    rear_setback: Feet,
    side_setback: Feet,
}

pure rule adu_by_right(p: AduProposal) -> Bool
  effective 2025-01-01..
  enacted 2024-10-01
{
    p.lot_area >= 4000.sqft
        && p.adu_area >= 200.sqft
        && p.adu_area <= 800.sqft
        && p.adu_area <= p.lot_area * 40%
        && p.height >= 8.ft
        && p.height <= 16.ft
        && p.rear_setback >= 4.ft
        && p.side_setback >= 4.ft
}
```

## § 14.22 — Discretionary Hardship Variance
Proposals exceeding ministerial height or setback standards up to 22 ft height and 2 ft setbacks may still be approved via a discretionary Zoning Board variance upon showing unique lot topography or practical hardship.

```juris
rule adu_permit_decision(p: AduProposal) -> Bool ! Discretionary<ZoningBoard>
  effective 2025-01-01..
  enacted 2024-10-01
{
    // Hard statutory ceiling: ZoningBoard cannot grant variances above 22 ft or under 2 ft setback
    require p.height <= 22.ft else return false;
    require p.rear_setback >= 2.ft else return false;
    require p.side_setback >= 2.ft else return false;
    require p.adu_area <= 1200.sqft else return false;

    discretionary("Muni §14.22 Variance")
        adjudicator ZoningBoard
        returns Bool
        factors [
            "unique lot topography or irregular parcel shape",
            "no adverse light or privacy impact on adjacent parcels",
            "consistency with neighborhood scale",
        ]
    {
        safe_harbor "Ministerial By-Right ADU (§14.20)"
            when adu_by_right(p)
            => true;

        ask("Does unique lot topography justify a variance for this ADU?")
    }
}

verify "By-right ADUs always satisfy the 800 sqft cap" {
    forall p: AduProposal {
        !adu_by_right(p) || p.adu_area <= 800.sqft
    }
}

verify "No ADU over 22ft can EVER be approved even by ZoningBoard" {
    forall p: AduProposal
    where p.height > 22.ft {
        !adu_permit_decision(p)
    }
}

test "By-right ADU approves purely without ZoningBoard" {
    let ok = adu_permit_decision(AduProposal {
        lot_area: 5000.sqft,
        adu_area: 650.sqft,
        height: 14.ft,
        rear_setback: 5.ft,
        side_setback: 5.ft,
    });
    assert_pure(ok);
    assert_eq(ok, true);
}

test "19ft ADU suspends for ZoningBoard variance" {
    let res = adu_permit_decision(AduProposal {
        lot_area: 5000.sqft,
        adu_area: 650.sqft,
        height: 19.ft,
        rear_setback: 4.ft,
        side_setback: 4.ft,
    });
    assert_needs_adjudication(res);
}

test "25ft ADU fails hard ceiling purely without wasting ZoningBoard time" {
    let res = adu_permit_decision(AduProposal {
        lot_area: 5000.sqft,
        adu_area: 650.sqft,
        height: 25.ft,
        rear_setback: 5.ft,
        side_setback: 5.ft,
    });
    assert_pure(res);
    assert_eq(res, false);
}
```
