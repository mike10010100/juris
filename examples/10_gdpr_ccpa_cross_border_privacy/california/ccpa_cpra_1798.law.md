# California Consumer Privacy Act / CPRA (Cal. Civ. Code §§ 1798.105, 1798.120, 1798.155)

Formalization of California's statutory privacy floor:

- **Cal. Civ. Code § 1798.105(c) & 11 CCR § 7021**: Consumer deletion requests must be
  fulfilled within 45 calendar days, with a single permitted 45-day extension (90 days total).
- **Cal. Civ. Code § 1798.120 (Right to Opt-Out / Minor Opt-In)**: Tracks consumer
  "Do Not Sell or Share" elections in a `Map<String, Bool>` and requires affirmative
  opt-in for consumers under age 16.
- **Cal. Civ. Code § 1798.155 (Administrative Fines)**: Returns a tagged enum payload
  (`CcpaPenalty`) assessing $2,500 per unintentional violation and $7,500 per intentional
  violation or violation involving a minor under age 16.

```juris
authority Statute(CA) non_derogable;
domain Privacy;

party Business, ServiceProvider, Consumer, CaliforniaAttorneyGeneral;

enum CcpaPenalty {
    Compliant,
    Unintentional(Money<USD>),
    Intentional(Money<USD>),
}

pure rule ccpa_deletion_deadline(request_date: Date, extended: Bool) -> Date
  effective 2023-01-01..
  enacted 2020-11-03
{
    if extended {
        request_date + 90.days
    } else {
        request_date + 45.days
    }
}

pure rule ccpa_record_opt_out(
    opt_out_registry: Map<String, Bool>,
    consumer_id: String,
) -> Map<String, Bool>
  effective 2023-01-01..
  enacted 2020-11-03
{
    insert(opt_out_registry, consumer_id, true)
}

pure rule ccpa_sale_permitted(
    opt_out_registry: Map<String, Bool>,
    consumer_id: String,
    is_minor_under_16: Bool,
    minor_opt_in: Bool,
) -> Bool
  effective 2023-01-01..
  enacted 2020-11-03
{
    let opted_out = get_or(opt_out_registry, consumer_id, false);
    if opted_out {
        false
    } else if is_minor_under_16 {
        minor_opt_in
    } else {
        true
    }
}

pure rule ccpa_statutory_penalty(
    violations: Int,
    intentional: Bool,
    involves_minor: Bool,
) -> CcpaPenalty
  effective 2023-01-01..
  enacted 2020-11-03
{
    let count = max(0, violations);
    if count == 0 {
        CcpaPenalty::Compliant
    } else if intentional || involves_minor {
        CcpaPenalty::Intentional($7_500.00 * count)
    } else {
        CcpaPenalty::Unintentional($2_500.00 * count)
    }
}

pure rule ccpa_penalty_amount(penalty: CcpaPenalty) -> Money<USD>
  effective 2023-01-01..
  enacted 2020-11-03
{
    match penalty {
        CcpaPenalty::Compliant => $0.00,
        CcpaPenalty::Unintentional(amt) => amt,
        CcpaPenalty::Intentional(amt) => amt,
    }
}

verify "Recording a CCPA Do-Not-Sell opt-out blocks subsequent personal-info sale" {
    forall reg: Map<String, Bool>, cid: String, minor: Bool, opt_in: Bool {
        !ccpa_sale_permitted(ccpa_record_opt_out(reg, cid), cid, minor, opt_in)
    }
}

verify "CCPA intentional or minor penalty is always triple unintentional penalty" {
    forall v: Int in 0..=10000 {
        ccpa_penalty_amount(ccpa_statutory_penalty(v, true, false))
            == ccpa_penalty_amount(ccpa_statutory_penalty(v, false, false)) * 3
    }
}
```
