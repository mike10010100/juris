# Showcase 16: Business-Day Calendars, Legal Holidays & Deadline Rollover

Models statutory and contractual deadline computation across **federal**, **banking**, and **Oregon** business-day calendars:

- **Built-in `USFederal`** (`5 U.S.C. § 6103(a)–(b)` & Executive Order 11582): all 11 nationwide federal public holidays with Saturday→Friday / Sunday→Monday observed rules (including Juneteenth starting 2021 and cross-year observance such as Friday `2027-12-31` observing Saturday `2028-01-01`).
- **Built-in `USBanking`**: Federal Reserve banking holiday convention (Sunday observed Monday; Saturday stays Saturday—illustrating why Friday `2026-07-03` is a federal agency holiday under `USFederal` while banks remain open under `USBanking`).
- **Custom `calendar OregonLegal`** (`ORS 187.010` & `ORS 174.120(2)`): extends `USFederal` and excludes Columbus Day (`nth_weekday(10, Monday, 2)`), keeping Oregon's statutory NearestWeekday observance (`ORS 187.010(2)`).
- **Custom `calendar OregonAgency`** (`OregonLegal` + Day After Thanksgiving `nth_weekday(11, Thursday, 4) + 1`, handling years like 2024 where Nov 1 is a Friday so Day After Thanksgiving is the 5th Friday of November!).
- **Deontic Rollover & Business-Day Deadlines (`CommercialRolloverLease`)**: demonstrates `within 2.days of MonthStart rollover USFederal` (rolling Friday `2026-07-03` to Monday `2026-07-06`), `within 3.business_days(OregonAgency) of CureNotice`, and `within 10.days of InvoiceDate rollover prev USBanking` (preceding business-day convention).

> **Scope note:** `USFederal` intentionally omits Inauguration Day (`5 U.S.C. § 6103(c)`), which applies only to federal employees in the Washington, D.C. metro area; extend `USFederal` with `date(2029-01-20)` when modeling D.C.-specific filings. Emergency weather or court closures (`FRCP 6(a)(3)`) should be declared explicitly via `date(YYYY-MM-DD)` entries.

```juris
authority Statute(Federal);
domain Procedure;
```

## 1. Custom State & Agency Calendars (`ORS 187.010`)

```juris
#[cite("ORS 187.010 — Oregon Statutory Legal Holidays (omits Columbus Day; NearestWeekday observance)")]
calendar OregonLegal extends USFederal {
    observed: NearestWeekday;
    exclude: [
        nth_weekday(10, Monday, 2),
    ];
}

#[cite("ORS 187.010 & Oregon Executive Branch Closure Calendar (adds Day After Thanksgiving)")]
calendar OregonAgency extends OregonLegal {
    holidays: [
        nth_weekday(11, Thursday, 4) + 1,
    ];
}
```

## 2. Statutory & Contractual Deadline Rollover Rules

```juris
#[cite("FRCP 6(a)(1)(C) & 26 U.S.C. § 7503 — 30-Day Federal Calendar Deadline with Next-Business-Day Rollover")]
pure rule federal_30day_rollover(trigger: Date) -> Date {
    next_business_day(trigger + 30.days, USFederal)
}

#[cite("FRCP 6(a)(1)(C) — Exact Rollover of Any Computed Calendar Date")]
pure rule federal_filing_due(raw_due: Date) -> Date {
    next_business_day(raw_due, USFederal)
}

#[cite("Federal Reserve Banking Settlement Rollover (Saturday stays Saturday; Sunday -> Monday)")]
pure rule banking_settlement_due(raw_due: Date) -> Date {
    next_business_day(raw_due, USBanking)
}

#[cite("ORS 174.120(2) — Oregon Statutory Time Computation Rollover")]
pure rule oregon_statutory_due(raw_due: Date) -> Date {
    next_business_day(raw_due, OregonLegal)
}

#[cite("5 U.S.C. § 552(a)(6)(A) — 20-Working-Day Federal FOIA Determination Deadline")]
pure rule foia_response_due(received: Date) -> Date {
    add_business_days(received, 20, USFederal)
}

#[cite("Oregon Agency 5-Business-Day Cure Window (excludes Thanksgiving + Day After Thanksgiving)")]
pure rule oregon_agency_cure_due(notice_date: Date) -> Date {
    add_business_days(notice_date, 5, OregonAgency)
}

#[cite("Commercial Preceding Business-Day Payment Convention")]
pure rule bond_coupon_payment_date(scheduled: Date) -> Date {
    prev_business_day(scheduled, USBanking)
}
```

## 3. Deontic Contract with Rollover & Business-Day Deadlines

```juris
authority Contract;
domain CommercialLease;
party Tenant, Landlord;

#[cite("Commercial Lease §§ 3.1, 8.2 — Rent Rollover & Business-Day Cure")]
deontic CommercialRolloverLease(tenant: Party, landlord: Party, rent: Money<USD>) {
    obligation pay_rent:
        bearer tenant
        beneficiary landlord
        must Pay(rent) within 2.days of MonthStart rollover USFederal
        on_breach => remedy LateFee($150.00);

    obligation cure_default:
        bearer tenant
        beneficiary landlord
        must Cure within 3.business_days(OregonAgency) of CureNotice
        on_breach => permission terminate:
        bearer landlord
        may TerminateLease;

    obligation bond_escrow:
        bearer tenant
        beneficiary landlord
        must FundEscrow($500.00) within 10.days of InvoiceDate rollover prev USBanking;
}
```

## 4. Formal Verification (Z3 SMT + Zero-`sorry` Lean 4.36 Kernel)

```juris
verify "Federal rollover always lands on a valid USFederal business day >= raw due date across all of 2026" {
    forall d: Date in 2026-01-01..=2026-12-31 {
        federal_filing_due(d) >= d && is_business_day(federal_filing_due(d), USFederal)
    }
}

verify "Oregon statutory rollover always lands on a valid OregonLegal business day >= raw due date across all of 2026" {
    forall d: Date in 2026-01-01..=2026-12-31 {
        oregon_statutory_due(d) >= d && is_business_day(oregon_statutory_due(d), OregonLegal)
    }
}

verify "Oregon agency 5-business-day cure window round-trips cleanly via business_days_between across all of 2026" {
    forall d: Date in 2026-01-01..=2026-12-31 where is_business_day(d, OregonAgency) {
        business_days_between(d, oregon_agency_cure_due(d), OregonAgency) == 5
    }
}

verify "Unbounded federal and banking rollovers always preserve directional monotonicity" {
    forall d: Date {
        next_business_day(d, USFederal) >= d && prev_business_day(d, USBanking) <= d
    }
}

verify "CommercialRolloverLease deontic state machine is consistent" {
    deontic_consistent CommercialRolloverLease
}
```

## 5. Executable Regression Tests

```juris
test "July 4, 2026 (Saturday): USFederal observes Friday July 3; USBanking stays open Friday July 3" {
    assert_eq(day_of_week(2026-07-04), 6);
    assert(is_weekend(2026-07-04));
    assert(!is_business_day(2026-07-03, USFederal));
    assert(is_business_day(2026-07-03, USBanking));
    // Trigger 2026-06-03 + 30.days = Fri 2026-07-03 -> rolls to Mon 2026-07-06 under USFederal!
    assert_eq(federal_30day_rollover(2026-06-03), 2026-07-06);
    assert_eq(federal_filing_due(2026-07-03), 2026-07-06);
    assert_eq(banking_settlement_due(2026-07-03), 2026-07-03);
    assert_eq(bond_coupon_payment_date(2026-07-04), 2026-07-03);
}

test "Oregon ORS 187.010 excludes Columbus Day while OregonAgency adds Day After Thanksgiving" {
    // Oct 12, 2026 (Columbus Day): closed federally, open under OregonLegal & OregonAgency
    assert(!is_business_day(2026-10-12, USFederal));
    assert(is_business_day(2026-10-12, OregonLegal));
    assert_eq(oregon_statutory_due(2026-10-12), 2026-10-12);

    // Nov 25, 2026 (Wed) + 5 OregonAgency business days skips Thu Nov 26 + Fri Nov 27 + Sat/Sun -> Fri Dec 4
    assert(!is_business_day(2026-11-26, OregonAgency));
    assert(!is_business_day(2026-11-27, OregonAgency));
    assert(is_business_day(2026-11-27, OregonLegal));
    assert_eq(oregon_agency_cure_due(2026-11-25), 2026-12-04);

    // Year-2024 Nov 1 Friday edge case: 4th Thu = Nov 28, Day After Thanksgiving = 5th Fri Nov 29!
    assert(!is_business_day(2024-11-29, OregonAgency));
}

test "Cross-year New Year's Day observance (Jan 1, 2028 Saturday observed Fri Dec 31, 2027) and FOIA 20 working days" {
    assert_eq(day_of_week(2028-01-01), 6);
    assert(!is_business_day(2027-12-31, USFederal));
    assert_eq(federal_filing_due(2027-12-31), 2028-01-03);

    // FOIA request received Fri 2026-06-12 + 20 USFederal working days skips Juneteenth (Jun 19) & Jul 3 observed -> Tue 2026-07-14
    assert_eq(foia_response_due(2026-06-12), 2026-07-14);
    assert_eq(business_days_between(2026-06-12, 2026-07-14, USFederal), 20);
    assert_eq(business_days_between(2026-06-12, 2026-07-14, Weekdays), 22);
}
```
