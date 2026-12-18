# EU General Data Protection Regulation (GDPR) — Articles 6, 9, 33, 44–46 & 83

Formalization of Regulation (EU) 2016/679 core cross-border compliance rules:

- **Articles 6 & 9 (Lawfulness & Special Categories)**: Models static documentation-threshold
  provenance tags (`Proven<Bool, ClearAndConvincing>` for explicit consent vs. `Proven<Bool, Preponderance>`
  for contractual necessity—mapping GDPR's Art. 7 accountability documentation standard onto `juris`'s
  provenance lattice rather than literal U.S. trial burdens), supports both explicit consent (`Art. 9(2)(a)`)
  and statutory Art. 9(2)(b)–(j) exceptions (`has_art9_exception`) for special-category data, and isolates
  the open-textured Art. 6(1)(f) legitimate-interest balancing test inside a typed `discretionary` boundary
  adjudicated by `DataProtectionAuthority` (with Recital 47 fraud-prevention safe harbor).
- **Article 33 (72-Hour Breach Notification)**: Models `72.hours` (= `3.days`) supervisory-authority
  notification deadlines via whole-day `Date`/`Duration` arithmetic and a non-derogable deontic floor
  (note: whole-day `Date` granularity has up to 23h59m calendar-day rounding; sub-day compliance requires
  timestamp-level tooling).
- **Articles 44–46 (Chapter V Adequacy & Onward Transfers)**: Encodes the European
  Commission adequacy registry as a `Map<String, Bool>`, returns tagged enum verdicts
  (`TransferVerdict`), and detects multi-hop onward-transfer data laundering through
  adequate transit jurisdictions via a monotonic `fixpoint` rule verified in both Z3
  (bounded unrolling) and Lean 4.36 (total fuel-bounded recursion).
- **Article 83(4)–(5) (Two-Tier Administrative Fines)**: Returns typed tagged enum payloads
  (`GdprFine::Tier1(Money<USD>)` / `GdprFine::Tier2(Money<USD>)`); statutory Art. 83 caps are
  €10M/€20M in EUR (supported natively via `Money<EUR>` for standalone EU models) and expressed here
  in 1:1 USD-equivalent compliance accounting units for direct cross-border aggregation with CCPA `Money<USD>`.

```juris
authority Statute(Federal) non_derogable;
domain Privacy;

party Controller, Processor, SupervisoryAuthority, DataSubject;
adjudicator DataProtectionAuthority;

enum LawfulBasis {
    Consent,
    ContractNecessity,
    LegalObligation,
    LegitimateInterest,
}

enum GdprFine {
    NoViolation,
    Tier1(Money<USD>),
    Tier2(Money<USD>),
}

enum TransferVerdict {
    Adequate,
    SafeguardedSccs,
    Blocked(String),
}

struct ProcessorLink {
    from_region: String,
    to_region: String,
    has_sccs: Bool,
}

pure rule eu_adequacy_registry() -> Map<String, Bool>
  effective 2018-05-25..
  enacted 2016-04-27
{
    map {
        "EU" => true,
        "UK" => true,
        "JP" => true,
        "CH" => true,
        "CA" => true,
        "KR" => true,
    }
}

pure rule is_adequate_country(adequacy: Map<String, Bool>, country: String) -> Bool
  effective 2018-05-25..
  enacted 2016-04-27
{
    get_or(adequacy, country, false)
}

pure rule grant_adequacy(adequacy: Map<String, Bool>, country: String) -> Map<String, Bool>
  effective 2018-05-25..
  enacted 2016-04-27
{
    insert(adequacy, country, true)
}

pure rule revoke_adequacy(adequacy: Map<String, Bool>, country: String) -> Map<String, Bool>
  effective 2018-05-25..
  enacted 2016-04-27
{
    insert(adequacy, country, false)
}

rule gdpr_art6_lawful(
    basis: LawfulBasis,
    explicit_consent: Proven<Bool, ClearAndConvincing>,
    contract_needed: Proven<Bool, Preponderance>,
    is_special_category: Bool,
    has_art9_exception: Bool,
    fraud_prevention: Bool,
) -> Bool ! Discretionary<DataProtectionAuthority>
  effective 2018-05-25..
  enacted 2016-04-27
{
    let art6_ok = match basis {
        LawfulBasis::Consent => evidence(explicit_consent),
        LawfulBasis::ContractNecessity => evidence(contract_needed),
        LawfulBasis::LegalObligation => true,
        LawfulBasis::LegitimateInterest => discretionary("GDPR Art. 6(1)(f)")
            adjudicator DataProtectionAuthority
            returns Bool
        {
            safe_harbor "Recital 47 Fraud Prevention" when fraud_prevention => true;
            ask("Do the controller's legitimate interests avoid being overridden by the data subject's fundamental rights and freedoms?")
        },
    };
    if is_special_category {
        // GDPR Art. 9(2): requires BOTH an Art. 6 lawful basis AND either Art. 9(2)(a) explicit
        // consent or another pre-classified Art. 9(2)(b)-(j) exception (employment, vital interests,
        // legal claims, public health, etc.).
        art6_ok
            && ((basis == LawfulBasis::Consent && evidence(explicit_consent))
                || has_art9_exception)
    } else {
        art6_ok
    }
}

pure rule gdpr_breach_deadline(discovered: Date) -> Date
  effective 2018-05-25..
  enacted 2016-04-27
{
    discovered + 72.hours
}

pure rule gdpr_breach_timely(discovered: Date, notified: Date) -> Bool
  effective 2018-05-25..
  enacted 2016-04-27
{
    notified <= gdpr_breach_deadline(discovered)
}

pure rule gdpr_breach_elapsed(discovered: Date, notified: Date) -> Duration
  effective 2018-05-25..
  enacted 2016-04-27
{
    notified - discovered
}

pure rule gdpr_direct_transfer(
    adequacy: Map<String, Bool>,
    dest_country: String,
    has_sccs: Bool,
) -> TransferVerdict
  effective 2018-05-25..
  enacted 2016-04-27
{
    if get_or(adequacy, dest_country, false) {
        TransferVerdict::Adequate
    } else if has_sccs {
        TransferVerdict::SafeguardedSccs
    } else {
        TransferVerdict::Blocked(dest_country)
    }
}

pure rule transfer_is_blocked(verdict: TransferVerdict) -> Bool
  effective 2018-05-25..
  enacted 2016-04-27
{
    match verdict {
        TransferVerdict::Adequate => false,
        TransferVerdict::SafeguardedSccs => false,
        TransferVerdict::Blocked(_) => true,
    }
}

fixpoint subprocessor_launders_data(
    region: String,
    links: List<ProcessorLink>,
    adequacy: Map<String, Bool>,
) -> Bool
  max_iters 4
{
    any(links, |e|
        e.from_region == region
        && !e.has_sccs
        && (!get_or(adequacy, e.to_region, false)
            || subprocessor_launders_data(e.to_region, links, adequacy))
    )
}

pure rule gdpr_art83_fine(
    global_turnover: Money<USD>,
    tier2_violation: Bool,
    tier1_violation: Bool,
) -> GdprFine
  effective 2018-05-25..
  enacted 2016-04-27
{
    if tier2_violation {
        GdprFine::Tier2(max($20_000_000.00, global_turnover * 4%))
    } else if tier1_violation {
        GdprFine::Tier1(max($10_000_000.00, global_turnover * 2%))
    } else {
        GdprFine::NoViolation
    }
}

pure rule gdpr_fine_amount(fine: GdprFine) -> Money<USD>
  effective 2018-05-25..
  enacted 2016-04-27
{
    match fine {
        GdprFine::NoViolation => $0.00,
        GdprFine::Tier1(amt) => amt,
        GdprFine::Tier2(amt) => amt,
    }
}

deontic gdpr_art33_floor()
  effective 2018-05-25..
  enacted 2016-04-27
{
    obligation notify_supervisory_authority:
        bearer Controller
        beneficiary SupervisoryAuthority
        must NotifyBreach within 72.hours of BreachDiscovered
        on_breach => remedy AdministrativeFine($10_000_000.00)

    prohibition no_breach_concealment:
        bearer Processor
        must_not ConcealBreach
        on_breach => remedy AdministrativeFine($20_000_000.00)
}

verify "GDPR 72-hour breach deadline equals 3 calendar days" {
    forall d: Date {
        gdpr_breach_deadline(d) == d + 3.days && 72.hours == 3.days
    }
}

verify "Granting adequacy immediately makes country adequate in Map registry" {
    forall reg: Map<String, Bool>, c: String {
        is_adequate_country(grant_adequacy(reg, c), c) && c in grant_adequacy(reg, c)
    }
}

verify "GDPR Art. 83(5) Tier 2 ceiling dominates Tier 1 and never falls below $20M" {
    forall turnover: Money<USD> in $0.00..=$5_000_000_000.00 {
        gdpr_fine_amount(gdpr_art83_fine(turnover, true, true))
            >= gdpr_fine_amount(gdpr_art83_fine(turnover, false, true))
        && gdpr_fine_amount(gdpr_art83_fine(turnover, true, false)) >= $20_000_000.00
    }
}

verify "Standard Contractual Clauses prevent direct Chapter V transfer blocking" {
    forall reg: Map<String, Bool>, dest: String {
        !transfer_is_blocked(gdpr_direct_transfer(reg, dest, true))
    }
}

verify "Two-hop EU -> UK -> non-adequate onward transfer without SCCs is caught by fixpoint" {
    forall dst: String
        where dst != "EU" && dst != "UK" && dst != "JP" && dst != "CH" && dst != "CA" && dst != "KR"
    {
        subprocessor_launders_data(
            "EU",
            [
                ProcessorLink { from_region: "EU", to_region: "UK", has_sccs: false },
                ProcessorLink { from_region: "UK", to_region: dst, has_sccs: false },
            ],
            eu_adequacy_registry()
        )
    }
}
```
