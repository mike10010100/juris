#![allow(clippy::unwrap_used, clippy::expect_used)]

use juris_core::{
    ActCrosswalk, IngestOptions, SyncStatus, check_program, corpus_to_law_md, load_and_check_path,
    parse_xml_file, provision_node_hash, sync_program_with_bill, sync_program_with_corpus,
};
use juris_eval::run_tests;
use juris_smt::{AttestFormat, AttestOptions, attest_program};
use juris_syntax::parse_source;
use std::path::Path;

#[test]
fn clause_sync_detects_in_sync_drift_missing_and_pending_hr930_bill_impact() {
    let manifest_dir = Path::new(env!("CARGO_MANIFEST_DIR"));
    let base_xml = manifest_dir
        .join("../../examples/11_hr930_bill_lint_and_uslm/xml/usc_42_45_ssa_rra_extract.xml");
    let bill_xml =
        manifest_dir.join("../../examples/11_hr930_bill_lint_and_uslm/xml/hr930_as_introduced.xml");

    let base_corpus = parse_xml_file(&base_xml, &[]).expect("parse base USLM XML");
    let bill_corpus = parse_xml_file(&bill_xml, &[]).expect("parse H.R. 930 XML");

    // 1. Verify `corpus_to_law_md` stamps cryptographic provision hashes & binding hints
    let ingested_md = corpus_to_law_md(&base_corpus, &IngestOptions::default());
    assert!(
        ingested_md.contains("juris-provision-hash:"),
        "ingested .law.md should embed provision hash metadata"
    );
    assert!(
        ingested_md.contains("#[provision_hash("),
        "ingested .law.md should emit copy-paste binding attributes"
    );

    // Compute live hash for `/us/usc/t42/s423/a/1`
    let target_uri = "/us/usc/t42/s423/a/1";
    let node = base_corpus
        .provisions
        .get(target_uri)
        .expect("42 U.S.C. 423(a)(1) exists in Showcase 11 XML");
    let live_hash = provision_node_hash(node);

    let law_src = format!(
        r#"
#[cite("42 U.S.C. § 423(a)(1)")]
#[usc("{target_uri}")]
#[provision_hash("{live_hash}")]
pure rule ssdi_waiting_period(months: Int) -> Bool {{ months >= 5 }}

#[usc("{target_uri}")]
#[provision_hash("deadbeef00000000")]
pure rule stale_ssdi_rule(months: Int) -> Bool {{ months >= 6 }}

#[usc("/us/usc/t42/s99999/z")]
pure rule broken_link_rule(x: Int) -> Int {{ x }}
"#
    );
    let checked = check_program(&parse_source(&law_src, "ssdi_bound.law").unwrap()).unwrap();

    // 2. Sync against base XML: 1 InSync, 1 TextDrifted, 1 MissingUri
    let rep = sync_program_with_corpus(&checked, &base_corpus);
    assert_eq!(rep.bound_declarations, 3);
    assert_eq!(rep.in_sync, 1, "{}", rep.render_pretty());
    assert_eq!(rep.drifted, 1, "{}", rep.render_pretty());
    assert_eq!(rep.missing, 1, "{}", rep.render_pretty());
    assert!(!rep.is_clean());
    assert_eq!(
        rep.items
            .iter()
            .find(|i| i.name == "ssdi_waiting_period")
            .unwrap()
            .status,
        SyncStatus::InSync
    );
    assert_eq!(
        rep.items
            .iter()
            .find(|i| i.name == "stale_ssdi_rule")
            .unwrap()
            .status,
        SyncStatus::TextDrifted
    );

    // 3. Sync against pending H.R. 930 bill: bound `/us/usc/t42/s423/a/1` rules flagged as `BillImpacted`!
    let bill_rep = sync_program_with_bill(
        &checked,
        &base_corpus,
        &bill_corpus,
        &ActCrosswalk::builtin_federal(),
    );
    assert!(
        bill_rep.bill_impacted >= 2,
        "expected H.R. 930 to flag bound 42 U.S.C. 423(a)(1) rules as BillImpacted:\n{}",
        bill_rep.render_pretty()
    );
    let ssdi_item = bill_rep
        .items
        .iter()
        .find(|i| i.name == "ssdi_waiting_period")
        .unwrap();
    assert_eq!(ssdi_item.status, SyncStatus::BillImpacted);
    assert!(!ssdi_item.bill_ops.is_empty());
}

#[test]
fn z3_attest_synthesizes_tax_cliff_boundaries_and_passing_regression_tests() {
    // 1. Test on a cliff-bearing tax credit + discretionary safe harbor rule, and verify emitted `test` blocks compile & PASS!
    let src = r#"
adjudicator TaxCourt;

#[cite("26 U.S.C. § 32(i) (model)")]
pure rule credit_with_cliff(gross: Money<USD> in $0.00..=$100_000.00, inv: Money<USD> in $0.00..=$50_000.00) -> Money<USD> {
    require inv <= $11_600.00 else return $0.00;
    if gross <= $50_000.00 {
        $5_000.00
    } else {
        $0.00
    }
}

#[cite("IRC § 162(a) (model)")]
rule business_deduction(amount: Money<USD> in $0.00..=$50_000.00) -> Bool ! Discretionary<TaxCourt> {
    discretionary("IRC § 162(a)")
      adjudicator TaxCourt
      returns Bool {
        safe_harbor "SmallExpense" when amount <= $500.00 => true;
        ask("Is the expense ordinary and necessary?")
    }
}
"#;
    let checked = check_program(&parse_source(src, "cliff.law").unwrap()).unwrap();
    let rep = attest_program(&checked, &AttestOptions::default());

    assert_eq!(rep.rules_attested, 2);
    assert!(rep.total_scenarios >= 5, "{}", rep.render_markdown());

    // Confirm Z3 hit BOTH sides of the $11,600.00 cliff ($11600.00 and $11600.01) or $50,000.00 cliff!
    let cliff_rule = rep
        .rules
        .iter()
        .find(|r| r.rule_name == "credit_with_cliff")
        .unwrap();
    let md = rep.render(AttestFormat::Markdown);
    assert!(
        md.contains("$11600.00"),
        "expected on-threshold $11600.00 in:\n{md}"
    );
    assert!(
        md.contains("$11600.01"),
        "expected cliff neighbor $11600.01 in:\n{md}"
    );
    assert!(
        md.contains("[ ] PASS"),
        "expected sign-off checkbox in Markdown"
    );

    let html = rep.render(AttestFormat::Html);
    assert!(html.contains("<!DOCTYPE html>"));
    assert!(html.contains("DISPUTED"));

    // Confirm discretionary rule synthesized BOTH a Resolved safe-harbor witness AND a NeedsAdjudication witness!
    let disc_rule = rep
        .rules
        .iter()
        .find(|r| r.rule_name == "business_deduction")
        .unwrap();
    assert!(
        disc_rule
            .scenarios
            .iter()
            .any(|s| s.outcome_kind == "Resolved"),
        "expected safe-harbor Resolved scenario"
    );
    assert!(
        disc_rule
            .scenarios
            .iter()
            .any(|s| s.outcome_kind == "NeedsAdjudication"),
        "expected discretionary NeedsAdjudication scenario"
    );
    assert!(cliff_rule.scenarios.len() >= 3);

    // 2. Round-trip proof: append emitted `juris attest --format tests` directly onto the source, parse, check, and RUN!
    let emitted_tests = rep.render(AttestFormat::Tests);
    let combined = format!("{src}\n{emitted_tests}");
    let checked_combined = check_program(&parse_source(&combined, "attested.law").unwrap())
        .expect("emitted attest tests must parse and type-check cleanly");
    let test_results = run_tests(&checked_combined);
    assert!(
        !test_results.is_empty(),
        "expected emitted test blocks:\n{emitted_tests}"
    );
    for tr in &test_results {
        assert!(
            tr.passed,
            "emitted test `{}` failed: {:?}\n{emitted_tests}",
            tr.name, tr.error
        );
    }

    // 3. Also attest real Showcase 08 (`irc_32_eitc`) end-to-end!
    let manifest_dir = Path::new(env!("CARGO_MANIFEST_DIR"));
    let sc08 = manifest_dir.join("../../examples/08_us_tax_benefit_cliff_stack");
    let ws08 = load_and_check_path(&sc08).expect("load showcase 08");
    let rep08 = attest_program(
        &ws08.program,
        &AttestOptions {
            rule_filter: Some("irc_32_eitc".to_string()),
            ..Default::default()
        },
    );
    assert_eq!(rep08.rules_attested, 1);
    assert!(
        rep08.total_scenarios >= 3,
        "expected multiple EITC boundary scenarios:\n{}",
        rep08.render_markdown()
    );
}
