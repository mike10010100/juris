# Cross-Border SaaS Vendor Data Processing Addendum (DPA)

Contractual DPA harmonizing EU GDPR and California CCPA/CPRA obligations for a cloud
SaaS vendor processing personal data of both EU and California residents:

- **Stricter Contractual SLAs**: Commits the vendor to `48.hours` breach notification
  (beating GDPR's `72.hours` statutory ceiling) and `30.days` consumer deletion turnaround
  (beating CCPA's `45.days` statutory ceiling).
- **Combined Cross-Border Regulatory Exposure**: Sums GDPR Art. 83 tagged-enum fine caps
  and CCPA § 1798.155 statutory penalty caps, with exact Z3 `MaxSMT` worst-case exposure
  bounds (`optimize` blocks).
- **Symbolic Deontic Verification**: Verifies the vendor DPA state machine (`saas_vendor_dpa`)
  is free of Catch-22s, GDPR non-derogable floor violations, and deadlocks across all event
  timings and breach cascades.

```juris
import "gdpr" as eu;
import "ccpa" as ca;

authority Contract;
domain Privacy;

party Customer, SaasVendor;

pure rule dpa_breach_deadline(discovered: Date) -> Date
  effective 2026-01-01..
{
    discovered + 48.hours
}

pure rule dpa_deletion_deadline(request_date: Date) -> Date
  effective 2026-01-01..
{
    request_date + 30.days
}

pure rule combined_max_exposure(
    global_turnover: Money<USD>,
    ca_violations: Int,
    gdpr_tier2: Bool,
    ccpa_intentional: Bool,
) -> Money<USD>
  effective 2026-01-01..
{
    let eu_fine = eu::gdpr_fine_amount(eu::gdpr_art83_fine(global_turnover, gdpr_tier2, true));
    let ca_fine = ca::ccpa_penalty_amount(ca::ccpa_statutory_penalty(ca_violations, ccpa_intentional, false));
    eu_fine + ca_fine
}

deontic saas_vendor_dpa(
    customer: Party,
    vendor: Party,
)
  effective 2026-01-01..
{
    obligation vendor_breach_notice:
        bearer vendor
        beneficiary customer
        must NotifyBreach within 48.hours of BreachDiscovered
        on_breach => remedy ServiceCredit($50_000.00)

    obligation vendor_delete_data:
        bearer vendor
        beneficiary customer
        must DeletePersonalData within 30.days of DeletionRequested
        on_breach => remedy TerminationForCause

    permission vendor_engage_subprocessor:
        bearer vendor
        may EngageSubprocessor
}

verify "DPA 48-hour breach SLA strictly satisfies GDPR 72-hour statutory deadline" {
    forall d: Date {
        dpa_breach_deadline(d) <= eu::gdpr_breach_deadline(d)
    }
}

verify "DPA 30-day deletion SLA strictly satisfies CCPA 45-day statutory deadline" {
    forall d: Date, ext: Bool {
        dpa_deletion_deadline(d) <= ca::ccpa_deletion_deadline(d, ext)
    }
}

verify "Combined EU+CA regulatory exposure never falls below standalone GDPR fine" {
    forall turnover: Money<USD> in $0.00..=$1_000_000_000.00,
           v: Int in 0..=5000,
           t2: Bool,
           intent: Bool
    {
        combined_max_exposure(turnover, v, t2, intent)
            >= eu::gdpr_fine_amount(eu::gdpr_art83_fine(turnover, t2, true))
    }
}

verify "SaaS Vendor DPA is symbolically free of Catch-22s, GDPR floor violations, and deadlocks" {
    deontic_consistent saas_vendor_dpa
}

optimize "Worst-case combined EU GDPR Art. 83(5) + CA CCPA exposure ($750M turnover, <= 2,000 CA violations)" {
    maximize forall turnover: Money<USD> in $0.00..=$750_000_000.00,
                    v: Int in 0..=2000,
                    t2: Bool,
                    intent: Bool
    {
        combined_max_exposure(turnover, v, t2, intent)
    }
}

optimize "Maximum GDPR Tier 1 fine ceiling for a $600M enterprise" {
    maximize forall turnover: Money<USD> in $0.00..=$600_000_000.00 {
        eu::gdpr_fine_amount(eu::gdpr_art83_fine(turnover, false, true))
    }
}

test "Cross-border GDPR + CCPA + DPA rules execute end-to-end" {
    // 1. Duration & Date arithmetic: 72.hours == 3.days, 48.hours == 2.days
    assert_eq(72.hours, 3.days);
    assert_eq(eu::gdpr_breach_deadline(2026-06-01), 2026-06-04);
    assert_eq(dpa_breach_deadline(2026-06-01), 2026-06-03);
    assert_eq(dpa_deletion_deadline(2026-06-01), 2026-07-01);
    assert_eq(ca::ccpa_deletion_deadline(2026-06-01, false), 2026-07-16);

    // 2. Map adequacy & opt-out registries
    let reg = eu::eu_adequacy_registry();
    assert_eq(len(reg), 6);
    assert("UK" in reg);
    assert(eu::is_adequate_country(reg, "JP"));
    assert(!eu::is_adequate_country(reg, "XX"));
    let updated = eu::grant_adequacy(reg, "BR");
    assert(eu::is_adequate_country(updated, "BR"));
    let revoked = eu::revoke_adequacy(updated, "UK");
    assert(!eu::is_adequate_country(revoked, "UK"));

    let ca_opts = ca::ccpa_record_opt_out(map {}, "consumer-42");
    assert(!ca::ccpa_sale_permitted(ca_opts, "consumer-42", false, false));
    assert(ca::ccpa_sale_permitted(ca_opts, "consumer-99", false, false));
    assert(!ca::ccpa_sale_permitted(ca_opts, "minor-1", true, false));
    assert(ca::ccpa_sale_permitted(ca_opts, "minor-1", true, true));

    // 3. Tagged enum payloads & exhaustive destructuring
    let tier2 = eu::gdpr_art83_fine($750_000_000.00, true, true);
    assert_eq(tier2, eu::GdprFine::Tier2($30_000_000.00));
    assert_eq(eu::gdpr_fine_amount(tier2), $30_000_000.00);
    assert_eq(eu::gdpr_direct_transfer(reg, "XX", false), eu::TransferVerdict::Blocked("XX"));
    assert(eu::transfer_is_blocked(eu::gdpr_direct_transfer(reg, "XX", false)));
    assert(!eu::transfer_is_blocked(eu::gdpr_direct_transfer(reg, "XX", true)));
    assert_eq(ca::ccpa_statutory_penalty(10, true, false), ca::CcpaPenalty::Intentional($75_000.00));

    // 4. Transitive sub-processor onward-transfer laundering fixpoint
    let launder_chain = [
        eu::ProcessorLink { from_region: "EU", to_region: "UK", has_sccs: false },
        eu::ProcessorLink { from_region: "UK", to_region: "XX", has_sccs: false },
    ];
    let safe_chain = [
        eu::ProcessorLink { from_region: "EU", to_region: "UK", has_sccs: false },
        eu::ProcessorLink { from_region: "UK", to_region: "XX", has_sccs: true },
    ];
    assert(eu::subprocessor_launders_data("EU", launder_chain, reg));
    assert(!eu::subprocessor_launders_data("EU", safe_chain, reg));

    // 5. Combined EU + CA worst-case exposure matches Z3 MaxSMT optimum
    assert_eq(combined_max_exposure($750_000_000.00, 2000, true, true), $45_000_000.00);
}
```
