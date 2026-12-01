# 42 U.S.C. § 3604 — Federal Fair Housing & Minimum Habitability Baseline

## § 3604(a)–(f) — Non-Derogable Federal Housing Protections

No state statute, municipal zoning ordinance, or private residential lease may
authorize housing discrimination against a protected class, deny a reasonable
disability accommodation, or permit an occupied dwelling unit smaller than the
federal minimum habitability standard of 150 square feet.

```juris
authority Statute(Federal) non_derogable;
domain Housing;

party Landlord, Tenant, CityPlanner;

struct AduSitePlan {
    lot_area: SqFt,
    adu_area: SqFt,
    height: Feet,
    rear_setback: Feet,
}

pure rule federal_min_habitable_area(area: SqFt) -> Bool
  effective 1968-04-11..
  enacted 1968-04-11
{
    area >= 150.sqft
}

deontic federal_fair_housing_floor()
  effective 1968-04-11..
  enacted 1968-04-11
{
    prohibition no_protected_class_discrimination:
        bearer Landlord
        must_not DiscriminateProtectedClass
        on_breach => remedy Injunction + StatutoryDamages($10_000.00)

    prohibition no_denial_of_accommodation:
        bearer Landlord
        must_not DenyReasonableAccommodation
        on_breach => remedy Injunction + StatutoryDamages($5_000.00)
}
```
