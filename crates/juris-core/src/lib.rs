#![forbid(unsafe_code)]
#![deny(
    clippy::all,
    clippy::pedantic,
    clippy::nursery,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::todo,
    clippy::unimplemented,
    missing_docs,
    rust_2018_idioms
)]
#![allow(
    clippy::missing_errors_doc,
    clippy::too_many_lines,
    clippy::must_use_candidate
)]

//! # `juris-core`: Unified Core IR, Type/Effect/Evidence Checker & Statutory Auditor
//!
//! Performs static verification of `juris` programs:
//! - Lattice-indexed evidentiary subtyping (`Preponderance < ClearAndConvincing < BeyondReasonableDoubt < Stipulated`)
//! - Rust-`unsafe`-inspired `discretionary` effect propagation and `pure` enforcement
//! - Authority supremacy (`Constitution > Statute(Federal) > Regulation(Federal) > Statute(State) > Regulation(State) > Local > Contract`) & `non_derogable` floors
//! - Bitemporal rule resolution, retroactivity auditing, and temporal-gap detection
//!
//! ## Example
//!
//! ```rust
//! use juris_core::{audit_program, check_program};
//! use juris_syntax::parse_source;
//!
//! let src = "pure rule bracket(x: Money<USD>) -> Money<USD> { x * 20% }";
//! let parsed = parse_source(src, "tax.law").expect("parse");
//! let checked = check_program(&parsed).expect("check");
//! let report = audit_program(&checked);
//! assert_eq!(report.pure_rules, 1);
//! ```

/// `cargo-geiger`-style static transparency and discretionary-surface auditor.
pub mod audit;
/// Bitemporal rule resolution, amendment chains, and temporal-gap detection.
pub mod bitemporal;
/// Business-day & legal-holiday calendar math (`Weekdays`, `USFederal`, `USBanking`, custom calendars).
pub mod calendar;
/// Static type, evidentiary-lattice, effect, and authority supremacy checker.
pub mod checker;
/// Production code generation to zero-dependency exact-decimal Python, TypeScript, and Rust.
pub mod codegen;
/// Exact Gregorian calendar arithmetic without floating-point or timezone drift.
pub mod date;
/// Exact 6-decimal fixed-point arithmetic for money, percentages, and units.
pub mod decimal;
/// Hohfeldian delegation graph and transitive vacatur cascade analyzer.
pub mod delegation;
/// Pure-safe Rust Microsoft Word (`.docx` / OOXML) margin-comment annotator.
pub mod docx_annotate;
/// Pure-safe Rust Microsoft Word (`.docx` / OOXML) legislative and contract draft ingester.
pub mod docx_ingest;
/// Multi-file statutory dependency and authority-supremacy graph extraction and rendering.
pub mod graph;
/// Unified checked intermediate representation (`CheckedProgram`).
pub mod ir;
/// Structural statutory corpus linter, pending-bill amendment simulator, and Lean 4 certificate exporter.
pub mod lint;
/// Multi-file `import` and `juris.toml` statute graph loader and alias linker.
pub mod loader;
/// `juris.toml` legal package manifest parser and discovery utilities.
pub mod manifest;
/// Judicial precedent hierarchy, zombie-precedent tainting, and circuit-split analysis.
pub mod precedent;
/// Plain-English attorney review packets and branch-by-branch decision tables (`juris report`).
pub mod report;
/// Clause-level `.law` / `.law.md` ↔ official XML statutory drift & bill-impact synchronization (`juris sync`).
pub mod sync;
/// Canonical resolved type representation and evidentiary lattice subtyping.
pub mod types;
/// Streaming official legislative XML ingester (OLRC USLM, Congress.gov Bill DTD, and eCFR).
pub mod xml_ingest;

pub use audit::{AuditReport, audit_program};
pub use calendar::{
    BUILTIN_CALENDAR_NAMES, ResolvedCalendar, add_business_days, builtin_calendar,
    business_days_between, day_of_week, day_of_week_iso, is_business_day, is_holiday, is_weekend,
    next_business_day, prev_business_day,
};
pub use checker::{CheckDiagnostic, ModuleCheckInput, check_program, check_program_units};
pub use codegen::{
    CodegenArtifact, CodegenTarget, CodegenTestCase, PackageFile, compile_package, compile_program,
};
pub use decimal::ExactDecimal;
pub use delegation::{
    CascadeImpact, DelegationCascadeReport, analyze_delegation_cascade, is_internal_delegation_ref,
};
pub use docx_annotate::{annotate_docx_bytes, annotate_docx_file};
pub use docx_ingest::{parse_docx_bytes, parse_docx_file};
pub use graph::StatuteGraph;
pub use ir::{CheckedHolding, CheckedInterpretation, CheckedProgram, PrecedentStatus};
pub use lint::{
    ActCrosswalk, ActSectionRule, AmendmentOp, BaselineKey, BatchLintEntry, BatchLintReport,
    BillAmendmentPlan, CfrBackref, CfrImpact, CompactProvision, CompactRef, CorpusIndex,
    CrossTitleBackref, GlobalStatusIndex, InsertMode, LintBasis, LintFinding, LintKind, LintReport,
    LintSeverity, ParsedBillOp, RamseyerContext, ShardedIndexManifest, WatchBillEntry, WatchReport,
    baseline_finding_keys, build_usc_and_ecfr_index, build_usc_index, canonical_usc_title_key,
    discover_usc_title_files, lint_bill_against_corpus, lint_bill_against_corpus_full,
    lint_bill_against_corpus_with_backrefs, lint_bill_against_corpus_with_baseline,
    lint_bill_against_corpus_with_crosswalk, lint_checked_program, lint_corpus,
    lint_corpus_structural_only, lint_corpus_with_global_index, lint_ecfr_against_usc_index,
    load_backrefs_from_index, load_corpus_from_index, load_ecfr_backrefs_from_index,
    parse_bill_amendments, parse_bill_amendments_with_crosswalk, referenced_usc_titles,
    referenced_usc_titles_with_crosswalk,
};
pub use loader::{LoadError, LoadedWorkspace, load_and_check_path};
pub use manifest::{JurisManifest, ManifestError, PackageSummary, discover_manifest};
pub use precedent::{
    CircuitSplitCandidate, ZombiePrecedentFinding, compute_holding_statuses, court_binds_forum,
    find_appellate_split_candidates, find_zombie_precedents, holding_status_as_of,
    resolve_binding_holding_for_court,
};
pub use report::{
    DecisionRow, LawyerReport, ReportFormat, RuleBrief, build_lawyer_report, render_lawyer_report,
};
pub use sync::{
    SyncItem, SyncReport, SyncStatus, bound_usc_title_keys, compute_provision_hash,
    provision_node_hash, sync_program_with_bill, sync_program_with_corpus,
};
pub use types::Ty;
pub use xml_ingest::{
    CfrUscEdge, CfrUscEdgeKind, CrossRef, CrossRefKind, IngestOptions, ProvisionNode,
    ProvisionStatus, QuotedInsertion, StatutoryCorpus, SubdivisionKind, XmlIngestError,
    XmlSchemaKind, corpus_to_law_md, extract_usc_cites_from_prose, parse_xml_file, parse_xml_str,
};

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]
mod tests {
    use super::*;
    use juris_syntax::parse_source;

    #[test]
    fn rejects_undeclared_discretionary_in_pure_rule() {
        let src = r#"
rule sneaky_tax(x: Money<USD>) -> Money<USD> {
    let ok = discretionary("IRC §162(a)") adjudicator TaxCourt returns Bool {
        ask("Is this reasonable?")
    };
    if ok { x } else { $0.00 }
}
"#;
        let prog = parse_source(src, "sneaky.law").unwrap();
        let errs = check_program(&prog).expect_err("should reject undeclared discretionary effect");
        assert!(errs.iter().any(|e| e.code == "E0202"));
    }

    #[test]
    fn enforces_evidentiary_lattice_subtyping() {
        let bad_src = "
rule criminal_conviction(guilt: Proven<Bool, Preponderance>) -> Proven<Bool, BeyondReasonableDoubt> {
    guilt
}
";
        let bad_prog = parse_source(bad_src, "bad_evid.law").unwrap();
        let errs = check_program(&bad_prog)
            .expect_err("Preponderance must NOT satisfy BeyondReasonableDoubt");
        assert!(
            errs.iter()
                .any(|e| e.message.contains("insufficient evidentiary standard"))
        );

        let good_src = "
rule civil_from_criminal(guilt: Proven<Bool, BeyondReasonableDoubt>) -> Proven<Bool, Preponderance> {
    guilt
}
";
        let good_prog = parse_source(good_src, "good_evid.law").unwrap();
        check_program(&good_prog).expect("BeyondReasonableDoubt must satisfy Preponderance");
    }

    #[test]
    fn enforces_non_derogable_statutory_authority() {
        let src = "
authority Statute(State) non_derogable;
rule minimum_habitability(x: Bool) -> Bool { true }

authority Contract;
rule landlord_override(x: Bool) -> Bool overrides minimum_habitability { false }
";
        let prog = parse_source(src, "override_fail.law").unwrap();
        let errs = check_program(&prog)
            .expect_err("Contract must not override non_derogable State Statute");
        assert!(errs.iter().any(|e| e.code == "E0302"));
    }

    #[test]
    fn rejects_contract_violating_non_derogable_deontic_prohibition() {
        let src = "
authority Statute(State) non_derogable;
party Landlord, Tenant;

deontic state_housing_act() {
    prohibition no_waiver:
        bearer Landlord
        must_not WaiveHabitability
        on_breach => remedy VoidClause
}

authority Contract;
deontic sketchy_lease() {
    permission landlord_waives:
        bearer Landlord
        may WaiveHabitability
}
";
        let prog = parse_source(src, "lease_floor.law").unwrap();
        let errs = check_program(&prog).expect_err(
            "Contract deontic permission must not violate non_derogable statutory prohibition",
        );
        assert!(errs.iter().any(|e| e.code == "E0303"));
    }

    #[test]
    fn audits_discretionary_surfaces_and_retroactivity() {
        let src = r#"
authority Statute(Federal);
domain Tax;

rule pure_bracket(income: Money<USD>) -> Money<USD>
  effective 2024-01-01..
  enacted 2023-12-01
{
    income * 22%
}

rule retro_credit(income: Money<USD>) -> Money<USD> ! Discretionary<TaxCourt>
  effective 2023-01-01..
  enacted 2024-06-15
{
    let ok = discretionary("IRC §999") adjudicator TaxCourt returns Bool {
        safe_harbor "Standard" when income <= $50_000.00 => true;
        ask("Qualifies under hardship?")
    };
    if ok { $1_000.00 } else { $0.00 }
}
"#;
        let prog = parse_source(src, "audit.law").unwrap();
        let checked = check_program(&prog).expect("should check cleanly");
        let report = audit_program(&checked);
        assert_eq!(report.total_rules, 2);
        assert_eq!(report.pure_rules, 1);
        assert_eq!(report.discretionary_rules, 1);
        assert_eq!(report.discretionary_sites.len(), 1);
        assert_eq!(report.discretionary_sites[0].safe_harbor_count, 1);
        assert_eq!(report.retroactive_rules.len(), 1);
        assert_eq!(report.retroactive_rules[0].name, "retro_credit");
    }

    fn make_temp_dir(label: &str) -> std::path::PathBuf {
        let nanos = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0, |d| d.as_nanos());
        let dir = std::env::temp_dir().join(format!(
            "juris_test_{label}_{}_{}",
            std::process::id(),
            nanos
        ));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn loads_multifile_package_with_aliases_diamonds_and_authority_isolation() {
        let root = make_temp_dir("multifile_ok");
        std::fs::create_dir_all(root.join("federal")).unwrap();
        std::fs::create_dir_all(root.join("state")).unwrap();
        std::fs::create_dir_all(root.join("local")).unwrap();

        std::fs::write(
            root.join("juris.toml"),
            r#"
[package]
name = "demo-housing-pkg"
version = "0.2.0"
jurisdiction = "US-CA-Demo"
entry = "local/ordinance.law.md"

[modules]
fair_housing = "federal/fair_housing.law"
state_code = "state/housing.law"
"#,
        )
        .unwrap();

        std::fs::write(
            root.join("federal/fair_housing.law"),
            r"
authority Statute(Federal) non_derogable;
domain Housing;

struct Dwelling {
    area: SqFt,
    monthly_rent: Money<USD>,
}

rule federal_minimum_area(d: Dwelling) -> Bool {
    d.area >= 150.sqft
}
",
        )
        .unwrap();

        std::fs::write(
            root.join("state/housing.law"),
            r#"
import "fair_housing" as fed;
authority Statute(State) non_derogable;
domain Housing;

rule state_adu_max_fee(d: fed::Dwelling) -> Money<USD> {
    if d.area < 750.sqft { $0.00 } else { $2_000.00 }
}
"#,
        )
        .unwrap();

        // Notice: diamond import (`fair_housing` imported by both state and local)
        // AND local declares its own authority tier without leaking from state/federal.
        std::fs::write(
            root.join("local/ordinance.law.md"),
            r#"# Bay City ADU Ordinance

```juris
import "fair_housing" as fed;
import "state_code" as state;

authority Local(BayCity);
domain Zoning;

rule local_adu_eligible(d: fed::Dwelling) -> Bool {
    fed::federal_minimum_area(d) && state::state_adu_max_fee(d) <= $2_000.00
}
```
"#,
        )
        .unwrap();

        let ws = load_and_check_path(&root).expect("package directory should load and check");
        assert_eq!(
            ws.program.package.as_ref().unwrap().name,
            "demo-housing-pkg"
        );
        assert_eq!(ws.program.modules.len(), 3);
        assert_eq!(ws.program.rules.len(), 3);

        // Verify per-module authority isolation
        let fed_rule = ws
            .program
            .rules
            .iter()
            .find(|r| r.name == "federal_minimum_area")
            .unwrap();
        let local_rule = ws
            .program
            .rules
            .iter()
            .find(|r| r.name == "local_adu_eligible")
            .unwrap();
        assert!(fed_rule.non_derogable);
        assert!(!local_rule.non_derogable);
        assert_eq!(local_rule.domain, "Zoning");

        let graph = StatuteGraph::from_program(&ws.program);
        assert_eq!(graph.modules.len(), 3);
        assert_eq!(graph.import_edges.len(), 3);
        assert!(graph.render_mermaid().contains("flowchart TD"));
        assert!(graph.render_dot().contains("digraph juris_statutes"));

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn rejects_cross_file_non_derogable_override_and_import_cycles() {
        let root = make_temp_dir("multifile_err");

        // Case 1: Cross-file non-derogable override violation
        std::fs::write(
            root.join("state.law"),
            r"
authority Statute(State) non_derogable;
rule tenant_shield(x: Bool) -> Bool { true }
",
        )
        .unwrap();
        std::fs::write(
            root.join("lease.law"),
            r#"
import "./state.law" as st;
authority Contract;
rule sneaky_waiver(x: Bool) -> Bool overrides st::tenant_shield { false }
"#,
        )
        .unwrap();

        let err = load_and_check_path(&root.join("lease.law"))
            .expect_err("Contract in separate file must not override non_derogable State Statute");
        let rendered = err.render();
        assert!(rendered.contains("E0302"), "got: {rendered}");
        assert!(rendered.contains("lease.law"), "got: {rendered}");

        // Case 2: Import cycle detection
        std::fs::write(root.join("a.law"), "import \"./b.law\";\n").unwrap();
        std::fs::write(root.join("b.law"), "import \"./a.law\";\n").unwrap();
        let cycle_err =
            load_and_check_path(&root.join("a.law")).expect_err("cyclic import must fail cleanly");
        assert!(matches!(cycle_err, LoadError::ImportCycle { .. }));
        assert!(cycle_err.render().contains("cyclic import detected"));

        // Case 3: Missing symbol on alias
        std::fs::write(
            root.join("bad_alias.law"),
            r#"
import "./state.law" as st;
rule broken(x: Bool) -> Bool { st::nonexistent_rule(x) }
"#,
        )
        .unwrap();
        let alias_err = load_and_check_path(&root.join("bad_alias.law"))
            .expect_err("unknown exported symbol on alias must fail");
        assert!(alias_err.render().contains("E0605"));

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn checks_symmetric_percent_decimal_and_int_scaling() {
        let src = r"
pure rule overtime_equiv(reg: Decimal, ot: Decimal) -> Decimal {
    reg + 150% * ot + ot * 200% + 150% * 2
}
";
        let prog = parse_source(src, "pct_scale.law").unwrap();
        let checked = check_program(&prog).expect("Percent * Decimal/Int must yield Decimal");
        assert_eq!(checked.rules.len(), 1);
    }

    #[test]
    fn type_checks_optimize_blocks_and_rejects_non_numeric_objectives() {
        let ok_src = r#"
pure rule fee(x: Money<USD>) -> Money<USD> { x * 5% }
optimize "Max fee" {
    maximize forall x: Money<USD> in $0.00..=$1_000.00 where x >= $10.00 { fee(x) }
}
"#;
        let checked = check_program(&parse_source(ok_src, "ok_opt.law").unwrap())
            .expect("numeric optimize block should typecheck");
        assert_eq!(checked.optimizes.len(), 1);

        let bad_obj = r#"
optimize "Bool objective invalid" {
    maximize forall x: Money<USD> in $0.00..=$1_000.00 { x > $10.00 }
}
"#;
        let errs = check_program(&parse_source(bad_obj, "bad_obj.law").unwrap())
            .expect_err("Bool optimize objective must fail with E0505");
        assert!(errs.iter().any(|e| e.code == "E0505"));

        let bad_guard = r#"
optimize "Non-bool guard invalid" {
    minimize forall x: Money<USD> in $0.00..=$1_000.00 where x + $1.00 { x }
}
"#;
        let errs2 = check_program(&parse_source(bad_guard, "bad_guard.law").unwrap())
            .expect_err("non-Bool optimize guard must fail with E0504");
        assert!(errs2.iter().any(|e| e.code == "E0504"));
    }

    #[test]
    fn type_checks_tagged_enums_exhaustiveness_maps_and_hours_durations() {
        let ok_src = r#"
enum Fine {
    None,
    Assessed(Money<USD>),
}

pure rule check_all(m: Map<String, Bool>, d: Date, x: Money<USD>) -> Money<USD> {
    let f = if get_or(m, "EU", false) && "EU" in m {
        Fine::None
    } else {
        Fine::Assessed(x)
    };
    let m2 = insert(m, "JP", true);
    let _flag = contains_key(m2, "JP");
    let _dl = d + 72.hours;
    let _same = 72.hours == 3.days;
    match f {
        Fine::None => $0.00,
        Fine::Assessed(amt) => amt,
    }
}
"#;
        check_program(&parse_source(ok_src, "phase6_ok.law").unwrap())
            .expect("valid Phase 6 program must typecheck");

        // Non-exhaustive enum match -> E0126
        let non_exhaustive = r"
enum Fine { None, Assessed(Money<USD>) }
pure rule bad(f: Fine) -> Money<USD> {
    match f {
        Fine::Assessed(amt) => amt,
    }
}
";
        let errs = check_program(&parse_source(non_exhaustive, "ne.law").unwrap())
            .expect_err("non-exhaustive match must fail with E0126");
        assert!(errs.iter().any(|e| e.code == "E0126"), "got: {errs:?}");

        // Missing payload on construction -> E0142
        let missing_payload = r"
enum Fine { None, Assessed(Money<USD>) }
pure rule bad() -> Fine { Fine::Assessed }
";
        let errs2 = check_program(&parse_source(missing_payload, "mp.law").unwrap())
            .expect_err("missing payload on tagged variant must fail with E0142");
        assert!(errs2.iter().any(|e| e.code == "E0142"), "got: {errs2:?}");

        // Payload binding on unit variant -> E0125
        let bad_bind = r"
enum Fine { None, Assessed(Money<USD>) }
pure rule bad(f: Fine) -> Money<USD> {
    match f {
        Fine::None(x) => $0.00,
        Fine::Assessed(amt) => amt,
    }
}
";
        let errs3 = check_program(&parse_source(bad_bind, "bb.law").unwrap())
            .expect_err("binding payload on unit variant must fail with E0125");
        assert!(errs3.iter().any(|e| e.code == "E0125"), "got: {errs3:?}");

        // Payload arg passed to unit variant -> E0141
        let extra_payload = r"
enum Fine { None, Assessed(Money<USD>) }
pure rule bad() -> Fine { Fine::None($10.00) }
";
        let errs4 = check_program(&parse_source(extra_payload, "ep.law").unwrap())
            .expect_err("payload arg on unit variant must fail with E0141");
        assert!(errs4.iter().any(|e| e.code == "E0141"), "got: {errs4:?}");
    }

    #[test]
    fn ingests_uslm_and_ecfr_xml_and_lints_structural_and_circular_defects() {
        let uslm_xml = r#"<?xml version="1.0" encoding="UTF-8"?>
<uscDoc xmlns="http://xml.house.gov/schemas/uslm/1.0">
  <main>
    <title identifier="/us/usc/t99">
      <section identifier="/us/usc/t99/s1">
        <num value="1">§ 1.</num><heading>Active Section</heading>
        <subsection identifier="/us/usc/t99/s1/a">
          <num value="a">(a)</num>
          <content>See <ref href="/us/usc/t99/s2">section 2</ref> and <ref href="/us/usc/t99/s999">section 999</ref>.</content>
        </subsection>
      </section>
      <section identifier="/us/usc/t99/s2" status="repealed">
        <num value="2">§ 2.</num><heading>[Repealed]</heading>
      </section>
    </title>
  </main>
</uscDoc>"#;
        let corpus = parse_xml_str(uslm_xml, "t99.xml", &[]).unwrap();
        assert_eq!(corpus.schema, XmlSchemaKind::Uslm);
        assert_eq!(corpus.section_count(), 2);

        // Scaffolded .law.md must parse and typecheck cleanly
        let md = corpus_to_law_md(&corpus, &IngestOptions::default());
        assert!(md.contains("§ 1 — Active Section"));
        let parsed = parse_source(&md, "t99.law.md").unwrap();
        check_program(&parsed).expect("ingested .law.md must check cleanly");

        // Linter must catch BOTH repealed ref (L002) and dangling ref (L001)
        let rep = lint_corpus(&corpus);
        assert!(
            rep.findings
                .iter()
                .any(|f| f.kind == LintKind::RepealedOrReservedReference),
            "expected L002, got: {:?}",
            rep.findings
        );
        assert!(
            rep.findings
                .iter()
                .any(|f| f.kind == LintKind::DanglingReference),
            "expected L001, got: {:?}",
            rep.findings
        );
        let lean_cert = rep.to_lean4_certificate("Title99");
        assert!(lean_cert.contains("theorem structural_lint_fault_count"));
        assert!(!lean_cert.contains("sorry"));

        // eCFR ingestion
        let ecfr_xml = r#"<ECFRBRWS><DIV1 N="17"><DIV8 N="§ 240.10b-5"><HEAD>Employment of manipulative devices.</HEAD><P>It shall be unlawful for any person...</P></DIV8></DIV1></ECFRBRWS>"#;
        let ecfr = parse_xml_str(ecfr_xml, "cfr17.xml", &[]).unwrap();
        assert_eq!(ecfr.schema, XmlSchemaKind::Ecfr);
        assert!(ecfr.provisions.contains_key("/us/cfr/t17/s240.10b-5"));

        // Non-fixpoint circular definition check (L009)
        let cyclic_src = r"
pure rule a(x: Int) -> Int { b(x) }
pure rule b(x: Int) -> Int { a(x) }
";
        let checked = check_program(&parse_source(cyclic_src, "cycle.law").unwrap()).unwrap();
        let lrep = lint_checked_program(&checked);
        assert!(
            lrep.findings
                .iter()
                .any(|f| f.kind == LintKind::CircularDefinition),
            "expected L009 CircularDefinition, got: {:?}",
            lrep.findings
        );
    }

    #[test]
    fn lints_real_hr930_bill_xml_original_vs_revised() {
        let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .unwrap()
            .parent()
            .unwrap()
            .join("examples/11_hr930_bill_lint_and_uslm/xml");
        let base = parse_xml_file(&root.join("usc_42_45_ssa_rra_extract.xml"), &[]).unwrap();
        let base_rep = lint_corpus(&base);
        assert!(
            base_rep.is_clean(),
            "baseline USLM extract must have 0 faults, got: {:?}",
            base_rep.findings
        );

        let hr930_orig = parse_xml_file(&root.join("hr930_as_introduced.xml"), &[]).unwrap();
        let orig_rep = lint_bill_against_corpus(&base, &hr930_orig);
        assert_eq!(orig_rep.findings.len(), 9, "got: {:?}", orig_rep.findings);
        for expected in [
            LintKind::DanglingReference,
            LintKind::OrphanedMatterReference,
            LintKind::TemporalOverlapConflict,
            LintKind::SilentCrossReferenceRedirect,
            LintKind::DraftingTypo,
            LintKind::WrongLevelWord,
            LintKind::DesignationGap,
            LintKind::DuplicateDesignation,
        ] {
            assert!(
                orig_rep.findings.iter().any(|f| f.kind == expected),
                "missing expected H.R. 930 finding {expected:?} in {:?}",
                orig_rep.findings
            );
        }

        let hr930_rev = parse_xml_file(&root.join("hr930_revised.xml"), &[]).unwrap();
        let rev_rep = lint_bill_against_corpus(&base, &hr930_rev);
        assert!(
            rev_rep.is_clean(),
            "revised H.R. 930 must have 0 faults, got: {:?}",
            rev_rep.findings
        );
        let lean_clean = rev_rep.to_lean4_certificate("HR930Revised");
        assert!(lean_clean.contains("theorem structural_lint_clean : lintFaults = [] := by"));
    }

    #[test]
    fn enforces_court_hierarchy_anachronism_cycles_zombies_and_bitemporal_precedent() {
        // 1. E0701: Lower court / sibling circuit cannot overrule SupremeCourt or another circuit
        let bad_hier = r"
holding scotus_base court SupremeCourt decided 1984-06-25;
holding rogue_trial court Trial(SDNY) decided 2025-01-01 overrules scotus_base;
holding ca2_rule court Appellate(CA2) decided 2020-01-01;
holding rogue_ca9 court Appellate(CA9) decided 2024-01-01 overrules ca2_rule;
";
        let errs = check_program(&parse_source(bad_hier, "bad_hier.law").unwrap())
            .expect_err("lower court and sibling circuit overrides must fail E0701");
        let e701_count = errs.iter().filter(|e| e.code == "E0701").count();
        assert_eq!(e701_count, 2, "expected 2 E0701 errors, got: {errs:?}");

        // 2. E0702 unknown holding, E0703 anachronistic overrule, E0704 cycle
        let bad_refs = r"
holding future_case court SupremeCourt decided 2025-01-01;
holding past_case court SupremeCourt decided 2020-01-01 overrules future_case follows missing_h;
holding cyc_a court Appellate(CA2) decided 2021-01-01 follows cyc_b;
holding cyc_b court Appellate(CA2) decided 2022-01-01 follows cyc_a;
";
        let errs2 = check_program(&parse_source(bad_refs, "bad_refs.law").unwrap())
            .expect_err("unknown/anachronistic/cyclic holdings must fail");
        assert!(errs2.iter().any(|e| e.code == "E0702"), "{errs2:?}");
        assert!(errs2.iter().any(|e| e.code == "E0703"), "{errs2:?}");
        assert!(errs2.iter().any(|e| e.code == "E0704"), "{errs2:?}");

        // 3. Valid overruling, statutory abrogation, transitive zombie taint (L012), graph edges & bitemporal lookup
        let valid_src = r#"
holding chevron court SupremeCourt decided 1984-06-25;
holding loper court SupremeCourt decided 2024-06-28 overrules chevron;
holding smith court SupremeCourt decided 1990-04-17 abrogated_by "RFRA" on 1993-11-16;
holding hop1 court Trial(SDNY) decided 2025-01-01 follows chevron;
holding hop2 court Trial(EDNY) decided 2025-02-01 follows hop1;
pure rule agency_reg(x: Bool) -> Bool follows smith { x }
"#;
        let prog = check_program(&parse_source(valid_src, "prec.law").unwrap()).unwrap();
        let audit = audit_program(&prog);
        assert_eq!(audit.total_holdings, 5);
        assert_eq!(audit.overruled_holdings.len(), 1);
        assert_eq!(audit.abrogated_holdings.len(), 1);
        assert_eq!(audit.zombie_precedents.len(), 3);

        let lint = lint_checked_program(&prog);
        assert_eq!(
            lint.findings
                .iter()
                .filter(|f| f.kind == LintKind::ZombiePrecedent)
                .count(),
            3
        );

        let graph = StatuteGraph::from_program(&prog);
        assert!(
            graph
                .normative_edges
                .iter()
                .any(|e| e.kind == crate::graph::NormativeEdgeKind::Overrules)
        );
        assert!(
            graph
                .normative_edges
                .iter()
                .any(|e| e.kind == crate::graph::NormativeEdgeKind::Abrogates)
        );

        let chev = prog.find_holding("chevron").unwrap();
        let d2020 = juris_syntax::ast::DateValue {
            year: 2020,
            month: 1,
            day: 1,
        };
        let d2025 = juris_syntax::ast::DateValue {
            year: 2025,
            month: 1,
            day: 1,
        };
        assert_eq!(
            holding_status_as_of(&prog, chev, d2020),
            Some(PrecedentStatus::GoodLaw)
        );
        assert!(matches!(
            holding_status_as_of(&prog, chev, d2025),
            Some(PrecedentStatus::Overruled { .. })
        ));
    }

    #[test]
    fn renders_cross_file_multispan_diagnostics() {
        let dir = make_temp_dir("multispan_diag");
        std::fs::write(
            dir.join("statute.law"),
            r"
authority Statute(State) non_derogable;
pure rule habitability_floor(ok: Bool) -> Bool { ok }
holding scotus_rule court SupremeCourt decided 1984-06-25;
",
        )
        .unwrap();
        std::fs::write(
            dir.join("contract.law"),
            r#"
import "./statute.law";
authority Contract;
pure rule waive_floor(ok: Bool) -> Bool overrides habitability_floor { false }
holding rogue_trial court Trial(SDNY) decided 2025-01-01 overrules scotus_rule;
"#,
        )
        .unwrap();

        let err = load_and_check_path(&dir.join("contract.law"))
            .expect_err("should fail with multi-span E0302 and E0701");
        let rendered = err.render();
        assert!(rendered.contains("E0302"), "missing E0302:\n{rendered}");
        assert!(rendered.contains("E0701"), "missing E0701:\n{rendered}");
        assert!(
            rendered.contains("note:"),
            "expected multi-span note snippet:\n{rendered}"
        );
        assert!(
            rendered.contains("statute.law"),
            "expected cross-file reference to statute.law:\n{rendered}"
        );
        assert!(
            rendered.contains("habitability_floor") && rendered.contains("scotus_rule"),
            "expected related source lines:\n{rendered}"
        );
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn recovers_multiple_syntax_errors_in_single_pass() {
        let dir = make_temp_dir("syntax_recovery");
        std::fs::write(
            dir.join("broken.law"),
            r"
pure rule first_broken(x: Int -> Int { x }
pure rule good_middle(x: Int) -> Int { x + 1 }
pure rule second_broken(y: Bool) -> { y }
",
        )
        .unwrap();

        let err = load_and_check_path(&dir.join("broken.law"))
            .expect_err("should fail with multiple recovered syntax errors");
        match &err {
            LoadError::Syntax { errors, .. } => {
                assert!(
                    errors.len() >= 2,
                    "expected >=2 recovered syntax errors, got {}: {errors:?}",
                    errors.len()
                );
            }
            other => panic!("expected LoadError::Syntax, got {other:?}"),
        }
        let rendered = err.render();
        assert!(rendered.contains("first_broken"), "{rendered}");
        assert!(rendered.contains("second_broken"), "{rendered}");
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn handles_real_world_govinfo_uslm_plaw_ecfr_multivolume_and_drafting_patterns() {
        // 1. Multi-volume GovInfo Bulk eCFR (<DLPSTEXTCLASS>, <IDNO TYPE="title">, multiple <DIV1 N="1"/"2">)
        //    must preserve true CFR title across volumes, check cross-volume § citations, ignore foreign CFR titles
        //    and <NOTE> blocks, catch real [Reserved] L002, dangling L001, and missing-space/missing-of L008.
        let ecfr_bulk = r#"<?xml version="1.0" encoding="UTF-8"?>
<DLPSTEXTCLASS>
  <HEADER><FILEDESC><PUBLICATIONSTMT><IDNO TYPE="title">16</IDNO></PUBLICATIONSTMT></FILEDESC></HEADER>
  <TEXT><BODY>
    <DIV1 N="1" NODE="16:1" TYPE="TITLE">
      <DIV8 N="§ 1.1" TYPE="SECTION">
        <HEAD>§ 1.1 Cross-volume valid and broken citations.</HEAD>
        <P>Cross-volume valid ref to § 1500.20 and foreign 45 CFR 164.528(a)(2) disclosure under § 164.528(a)(2).</P>
        <P>NEPA ref § 1508.27 of the NEPA regulations should not trigger local L001.</P>
        <P>Genuine transposed typo cites § 1034.3 and reserved section § 1115.9.</P>
        <NOTE><HED>Note:</HED><P>Historical editorial note citing § 302.6(c) from 1965.</P></NOTE>
      </DIV8>
      <DIV8 N="§ 1115.9" TYPE="SECTION">
        <HEAD>§ 1115.9 [Reserved]</HEAD>
      </DIV8>
    </DIV1>
    <DIV1 N="2" NODE="16:2" TYPE="TITLE">
      <DIV8 N="§ 1500.20" TYPE="SECTION">
        <HEAD>§ 1500.20 Missing space typo.</HEAD>
        <P>Pursuant to section 24(c)of the Act.</P>
        <P>Valid English: after section 223 the following applies, and under section 6(b)(5) the Commission may act.</P>
      </DIV8>
      <DIV8 N="§ 1610.40" TYPE="SECTION">
        <HEAD>§ 1610.40 Missing word of typo.</HEAD>
        <P>Under section 8 the Act.</P>
      </DIV8>
    </DIV1>
  </BODY></TEXT>
</DLPSTEXTCLASS>"#;
        let ecfr = parse_xml_str(ecfr_bulk, "ECFR-title16.xml", &[]).unwrap();
        assert_eq!(ecfr.schema, XmlSchemaKind::Ecfr);
        assert!(ecfr.provisions.contains_key("/us/cfr/t16/s1.1"));
        assert!(ecfr.provisions.contains_key("/us/cfr/t16/s1500.20"));
        assert!(!ecfr.provisions.contains_key("/us/cfr/t2/s1500.20"));
        let ecfr_rep = lint_corpus(&ecfr);
        assert_eq!(
            ecfr_rep.findings.len(),
            4,
            "expected exactly 1 L001 (§ 1034.3), 1 L002 (§ 1115.9), and 2 L008s; got: {:?}",
            ecfr_rep.findings
        );
        assert!(ecfr_rep.findings.iter().any(|f| {
            f.kind == LintKind::DanglingReference
                && f.target.as_deref() == Some("/us/cfr/t16/s1034.3")
        }));
        assert!(ecfr_rep.findings.iter().any(|f| {
            f.kind == LintKind::RepealedOrReservedReference
                && f.target.as_deref() == Some("/us/cfr/t16/s1115.9")
        }));
        assert_eq!(
            ecfr_rep
                .findings
                .iter()
                .filter(|f| f.kind == LintKind::DraftingTypo)
                .count(),
            2
        );

        // 2. USLM 2.0 Public Law (<pLaw>) with:
        //    - amendment clauses ("by transferring subparagraph (F)...", "by moving the margins of subparagraphs (M)...")
        //    - qualified ranges ("subparagraph (B) or (C) of paragraph (1)", "subparagraph (A) through (E) of paragraph (1)")
        //    - chained parens qualified elsewhere ("subparagraphs (B)(i) and (B)(ii) of such program")
        //    - ONE genuine enacted dangling reference (paragraph (2) citing non-existent subparagraph (A))
        let plaw_xml = r#"<?xml version="1.0" encoding="UTF-8"?>
<pLaw xmlns="http://schemas.gpo.gov/xml/uslm">
  <main>
    <section identifier="/us/pl/119/21/s100">
      <num value="100">SEC. 100.</num><heading>Amendments and Ranges</heading>
      <subsection identifier="/us/pl/119/21/s100/a">
        <num value="a">(a)</num>
        <paragraph identifier="/us/pl/119/21/s100/a/1">
          <num value="1">(1)</num>
          <subparagraph identifier="/us/pl/119/21/s100/a/1/A">
            <num value="A">(A)</num><content>by transferring subparagraph (F) so as to appear after subparagraph (A);</content>
          </subparagraph>
          <subparagraph identifier="/us/pl/119/21/s100/a/1/B">
            <num value="B">(B)</num><content>by moving the margins of subparagraphs (M) through (O) 2 ems to the left;</content>
          </subparagraph>
        </paragraph>
        <paragraph identifier="/us/pl/119/21/s100/a/2">
          <num value="2">(2)</num>
          <content>Funds under subparagraph (A) or (B) of paragraph (1) and subparagraph (A) through (E) of paragraph (1) and subparagraphs (B)(i) and (B)(ii) of such program are available.</content>
        </paragraph>
      </subsection>
    </section>
    <section identifier="/us/pl/119/21/s100010">
      <num value="100010">SEC. 100010.</num><heading>Genuine Phantom Subparagraph</heading>
      <subsection identifier="/us/pl/119/21/s100010/c">
        <num value="c">(c)</num>
        <paragraph identifier="/us/pl/119/21/s100010/c/1">
          <num value="1">(1)</num>
          <subparagraph identifier="/us/pl/119/21/s100010/c/1/A">
            <num value="A">(A)</num><content>shall be credited to USCIS;</content>
          </subparagraph>
        </paragraph>
        <paragraph identifier="/us/pl/119/21/s100010/c/2">
          <num value="2">(2)</num>
          <content>amounts not credited pursuant to subparagraph (A) shall be deposited into the Treasury.</content>
        </paragraph>
      </subsection>
    </section>
  </main>
</pLaw>"#;
        let plaw = parse_xml_str(plaw_xml, "PLAW-119publ21.xml", &[]).unwrap();
        assert_eq!(plaw.schema, XmlSchemaKind::Uslm);
        let plaw_rep = lint_corpus(&plaw);
        assert_eq!(
            plaw_rep.findings.len(),
            1,
            "expected only the single genuine dangling ref in s100010/c/2, got: {:?}",
            plaw_rep.findings
        );
        assert_eq!(plaw_rep.findings[0].site, "/us/pl/119/21/s100010/c/2");
        assert_eq!(
            plaw_rep.findings[0].target.as_deref(),
            Some("/us/pl/119/21/s100010/c/2/A")
        );

        // 3. Unnumbered bill sections must get distinct IDs instead of colliding as false L004 duplicates.
        let unnumbered_bill = r#"<?xml version="1.0" encoding="UTF-8"?>
<bill>
  <form><legis-num>H. R. 1968</legis-num></form>
  <legis-body>
    <section><header>Title I Appropriations</header><text>First proviso.</text></section>
    <section><header>Title II Appropriations</header><text>Second proviso.</text></section>
  </legis-body>
</bill>"#;
        let bill = parse_xml_str(unnumbered_bill, "hr1968.xml", &[]).unwrap();
        let bill_rep = lint_corpus(&bill);
        assert!(
            bill_rep.is_clean(),
            "unnumbered bill sections must not collide as L004 duplicates, got: {:?}",
            bill_rep.findings
        );
    }

    #[test]
    fn handles_real_world_olrc_usc_ranges_runins_grandfathering_and_anaphora() {
        let usc_xml = r#"<?xml version="1.0" encoding="UTF-8"?>
<uscDoc xmlns="http://xml.house.gov/schemas/uslm/1.0">
  <main>
    <title identifier="/us/usc/t45">
      <section identifier="/us/usc/t45/s100">
        <num value="100">§ 100.</num><heading>Range, Run-In, Grandfathering, and Short Title</heading>
        <subsection identifier="/us/usc/t45/s100/a">
          <num value="a">(a)</num>
          <paragraph identifier="/us/usc/t45/s100/a/1">
            <num value="1">(1)</num>
            <content>Cross-ref to repealed range <ref href="/us/usc/t45/s762">section 762</ref> and run-in <ref href="/us/usc/t45/s100/a/2/A">paragraph (2)(A)</ref>.</content>
          </paragraph>
          <paragraph identifier="/us/usc/t45/s100/a/6">
            <num value="6">(6)</num>
            <content>Historical ref <ref href="/us/usc/t45/s763">section 763</ref> as such sections were in effect before September 30, 1996.</content>
          </paragraph>
          <paragraph identifier="/us/usc/t45/s100/a/2">
            <num value="2">(2)</num>
            <content>The term means (A) any person described in section 100 et seq., and (B) any spouse. This subsection may be cited as the “Doug Bereuter Section 502 Single Family Housing Loan Guarantee Act”.</content>
          </paragraph>
          <paragraph identifier="/us/usc/t45/s100/a/3">
            <num value="3">(3)</num>
            <content>In applying subparagraph (C) of section 318(a)(2), stock used in subparagraph (C) is excluded. Paragraph (4) (other than subparagraph (B)(i)) also applies.</content>
          </paragraph>
          <paragraph identifier="/us/usc/t45/s100/a/4">
            <num value="4">(4)</num>
            <chapeau>For purposes of this chapter, subsection (g) of section 3121 shall be treated as reading:</chapeau>
            <subparagraph identifier="/us/usc/t45/s100/a/4/B">
              <num value="B">(B)</num>
              <content>in the performance of service described in subparagraph (A).</content>
            </subparagraph>
          </paragraph>
          <paragraph identifier="/us/usc/t45/s100/a/5">
            <num value="5">(5)</num>
            <content>Repealed. Pub. L. 97–304, § 4(b), Oct. 13, 1982, 96 Stat. 1420.</content>
          </paragraph>
        </subsection>
        <subsection identifier="/us/usc/t45/s100/b">
          <num value="b">(b)</num>
          <paragraph identifier="/us/usc/t45/s100/b/4">
            <num value="4">(4)</num>
            <subparagraph identifier="/us/usc/t45/s100/b/4/A"><num value="A">(A)</num><content>First copy.</content></subparagraph>
          </paragraph>
          <paragraph identifier="/us/usc/t45/s100/b/4">
            <num value="4">(4)</num>
            <subparagraph identifier="/us/usc/t45/s100/b/4/A"><num value="A">(A)</num><content>Second copy (descendant L004 must be suppressed).</content></subparagraph>
          </paragraph>
        </subsection>
        <subsection identifier="/us/usc/t45/s100/c">
          <num value="c">(c)</num>
          <content>Section 3(2) Endangered Species Act of 1973 requires consultation.</content>
        </subsection>
      </section>
      <section identifier="/us/usc/t45/s761...769c" status="repealed">
        <num value="761...769c">§§ 761 to 769c.</num><heading>Repealed.</heading>
      </section>
    </title>
  </main>
</uscDoc>"#;
        let corpus = parse_xml_str(usc_xml, "usc45.xml", &[]).unwrap();
        assert_eq!(
            corpus.provisions["/us/usc/t45/s100/a/5"].status,
            ProvisionStatus::Repealed
        );
        let rep = lint_corpus(&corpus);
        assert_eq!(
            rep.findings.len(),
            3,
            "expected exactly 1 L002 (s762 in range s761...769c), 1 non-cascading L004 (s100/b/4), and 1 L008 (Section 3(2) Endangered Species Act); got: {:?}",
            rep.findings
        );
        assert!(rep.findings.iter().any(|f| {
            f.kind == LintKind::RepealedOrReservedReference
                && f.target.as_deref() == Some("/us/usc/t45/s762")
        }));
        assert_eq!(
            rep.findings
                .iter()
                .filter(|f| f.kind == LintKind::DuplicateDesignation)
                .count(),
            1,
            "cascading child L004 under duplicated parent must be suppressed"
        );
        assert!(rep.findings.iter().any(|f| {
            f.kind == LintKind::DraftingTypo
                && f.message.contains("Section 3(2) Endangered Species Act")
        }));
    }

    #[test]
    fn handles_real_world_bill_amendment_simulation_and_baseline_diff() {
        let base_usc = r#"<?xml version="1.0" encoding="UTF-8"?>
<uscDoc xmlns="http://xml.house.gov/schemas/uslm/1.0">
  <main>
    <title identifier="/us/usc/t26">
      <section identifier="/us/usc/t26/s45E">
        <num value="45E">§ 45E.</num><heading>Startup Credit</heading>
        <subsection identifier="/us/usc/t26/s45E/e">
          <num value="e">(e)</num>
          <paragraph identifier="/us/usc/t26/s45E/e/4"><num value="4">(4)</num><content>Existing SECURE 2.0 paragraph.</content></paragraph>
        </subsection>
      </section>
      <section identifier="/us/usc/t26/s1202">
        <num value="1202">§ 1202.</num><heading>Pre-Existing Baseline Duplicate</heading>
        <subsection identifier="/us/usc/t26/s1202/b">
          <num value="b">(b)</num>
          <paragraph identifier="/us/usc/t26/s1202/b/4"><num value="4">(4)</num><content>First.</content></paragraph>
          <paragraph identifier="/us/usc/t26/s1202/b/4"><num value="4">(4)</num><content>Second.</content></paragraph>
        </subsection>
      </section>
    </title>
    <title identifier="/us/usc/t20">
      <section identifier="/us/usc/t20/s1094">
        <num value="1094">§ 1094.</num><heading>Higher Education Act</heading>
        <subsection identifier="/us/usc/t20/s1094/a">
          <num value="a">(a)</num>
          <paragraph identifier="/us/usc/t20/s1094/a/1"><num value="1">(1)</num><content>First.</content></paragraph>
          <paragraph identifier="/us/usc/t20/s1094/a/2"><num value="2">(2)</num><content>Second.</content></paragraph>
        </subsection>
      </section>
    </title>
    <title identifier="/us/usc/t16">
      <section identifier="/us/usc/t16/s1532">
        <num value="1532">§ 1532.</num><heading>Definitions</heading>
        <paragraph identifier="/us/usc/t16/s1532/5"><num value="5">(5)</num><content>Fifth.</content></paragraph>
        <paragraph identifier="/us/usc/t16/s1532/6">
          <num value="6">(6)</num>
          <subparagraph identifier="/us/usc/t16/s1532/6/A"><num value="A">(A)</num><content>Sub A.</content></subparagraph>
          <subparagraph identifier="/us/usc/t16/s1532/6/B"><num value="B">(B)</num><content>As defined in subparagraph (A).</content></subparagraph>
        </paragraph>
        <paragraph identifier="/us/usc/t16/s1532/7"><num value="7">(7)</num><content>Repealed. Pub. L. 97–304.</content></paragraph>
      </section>
      <section identifier="/us/usc/t16/s6542">
        <num value="6542">§ 6542.</num><heading>Watershed Agreements</heading>
        <subsection identifier="/us/usc/t16/s6542/a"><num value="a">(a)</num><content>Old A.</content></subsection>
        <subsection identifier="/us/usc/t16/s6542/b"><num value="b">(b)</num><content>Old B.</content></subsection>
      </section>
    </title>
  </main>
</uscDoc>"#;

        let bill_xml = r#"<?xml version="1.0" encoding="UTF-8"?>
<bill>
  <form><legis-num>H. R. 9999</legis-num></form>
  <legis-body>
    <section id="S1"><enum>1.</enum><header>Collision via display-text xref</header>
      <text><external-xref legal-doc="usc" parsable-cite="usc/26/45E">Section 45E(e)</external-xref> of the Internal Revenue Code of 1986 is amended by adding at the end the following new paragraph:</text>
      <quoted-block><paragraph><enum>(4)</enum><text>Colliding paragraph.</text></paragraph></quoted-block>
    </section>
    <section id="S2"><enum>2.</enum><header>Bare USC section refined by Act cite</header>
      <text>Section 487(a) of the Higher Education Act of 1965 (<external-xref legal-doc="usc" parsable-cite="usc/20/1094">20 U.S.C. 1094</external-xref>) is amended by adding at the end the following:</text>
      <quoted-block><paragraph><enum>(3)</enum><text>Valid new paragraph.</text></paragraph></quoted-block>
    </section>
    <section id="S3"><enum>3.</enum><header>Range redesignation into vacated Repealed slot + L008</header>
      <text>Section 3(2) Endangered Species Act of 1973 (<external-xref legal-doc="usc" parsable-cite="usc/16/1532">16 U.S.C. 1532</external-xref>) is amended by redesignating paragraphs (5) through (6) as paragraphs (6) through (7), respectively, and inserting after paragraph (4) the following:</text>
      <quoted-block><paragraph><enum>(5)</enum><text>New fifth.</text></paragraph></quoted-block>
    </section>
    <section id="S4"><enum>4.</enum><header>Plural strike + inline insert + add at end</header>
      <text>Section 303 (<external-xref legal-doc="usc" parsable-cite="usc/16/6542">16 U.S.C. 6542</external-xref>) is amended—</text>
      <paragraph id="S4P1"><enum>(1)</enum><text>by striking subsections (a) and (b) and inserting the following:</text>
        <quoted-block><subsection><enum>(a)</enum><text>New A.</text></subsection><subsection><enum>(b)</enum><text>New B.</text><paragraph><enum>(1)</enum><text>Inline first.</text></paragraph></subsection></quoted-block>
      </paragraph>
      <paragraph id="S4P2"><enum>(2)</enum><text>in subsection (b), by adding at the end the following:</text>
        <quoted-block><paragraph><enum>(2)</enum><text>Second after inline first.</text></paragraph></quoted-block>
      </paragraph>
    </section>
  </legis-body>
</bill>"#;

        let base = parse_xml_str(base_usc, "usc_combo.xml", &[]).unwrap();
        let bill = parse_xml_str(bill_xml, "hr9999.xml", &[]).unwrap();
        // Verify baseline itself has the pre-existing L004 on 26 USC 1202(b)(4)
        assert_eq!(lint_corpus(&base).findings.len(), 1);

        let rep = lint_bill_against_corpus(&base, &bill);
        assert_eq!(
            rep.findings.len(),
            2,
            "expected exactly 1 new L004 (s45E/e/4) and 1 L008 (Endangered Species Act), with baseline s1202/b/4 filtered and all other edits clean; got: {:?}",
            rep.findings
        );
        assert!(rep.findings.iter().any(|f| {
            f.kind == LintKind::DuplicateDesignation
                && f.target.as_deref() == Some("/us/usc/t26/s45E/e/4")
        }));
        assert!(rep.findings.iter().any(|f| {
            f.kind == LintKind::DraftingTypo
                && f.message.contains("Section 3(2) Endangered Species Act")
        }));
    }

    #[test]
    fn handles_full_54_title_olrc_and_200_bill_hardening_patterns() {
        // 1. Canonical title key + mixed-case appendix filename normalization
        assert_eq!(canonical_usc_title_key("07").as_deref(), Some("7"));
        assert_eq!(canonical_usc_title_key("05A").as_deref(), Some("5a"));
        assert_eq!(canonical_usc_title_key("11a").as_deref(), Some("11a"));
        assert_eq!(canonical_usc_title_key("42").as_deref(), Some("42"));
        assert_eq!(canonical_usc_title_key("bad"), None);

        // 2. OLRC corpus patterns: substantive headings with "reserved"/"transferred",
        //    en-dash section ranges (live vs repealed), NEPA chapeau run-in, Medicaid single-child run-in.
        let usc_xml = r#"<?xml version="1.0" encoding="UTF-8"?>
<uscDoc xmlns="http://xml.house.gov/schemas/uslm/1.0">
  <main>
    <title identifier="/us/usc/t16">
      <section identifier="/us/usc/t16/s1" status="repealed"><num value="1">§ 1.</num><heading>Repealed.</heading></section>
      <section identifier="/us/usc/t16/s528"><num value="528">§ 528.</num><heading>Lands subject to disposition; helium rights reserved</heading>
        <content>Cross-ref to live range <ref href="/us/usc/t16/s528–531">sections 528–531</ref> and repealed range <ref href="/us/usc/t16/s1–4">sections 1–4</ref>.</content>
      </section>
      <section identifier="/us/usc/t16/s531"><num value="531">§ 531.</num><heading>Travel expenses of employees transferred</heading>
        <content>Cites <ref href="/us/usc/t16/s528">section 528</ref> and <ref href="/us/usc/t16/s531">section 531</ref> et seq.</content>
      </section>
    </title>
    <title identifier="/us/usc/t42">
      <section identifier="/us/usc/t42/s4332"><num value="4332">§ 4332.</num><heading>NEPA</heading>
        <chapeau>To the fullest extent possible: (1) policies shall comply, and (2) all agencies shall—</chapeau>
        <subparagraph identifier="/us/usc/t42/s4332/C"><num value="C">(C)</num><content>include a detailed statement.</content></subparagraph>
      </section>
      <section identifier="/us/usc/t42/s1396d"><num value="1396d">§ 1396d.</num><heading>Medicaid</heading>
        <subsection identifier="/us/usc/t42/s1396d/a"><num value="a">(a)</num>
          <paragraph identifier="/us/usc/t42/s1396d/a/4"><num value="4">(4)</num>
            <subparagraph identifier="/us/usc/t42/s1396d/a/4/A"><num value="A">(A)</num><content>nursing services; (B) screening services; (C) family planning services.</content></subparagraph>
          </paragraph>
        </subsection>
      </section>
      <section identifier="/us/usc/t42/s5000"><num value="5000">§ 5000.</num><heading>Valid Refs</heading>
        <content>Cites <ref href="/us/usc/t42/s4332/2/C">section 4332(2)(C)</ref> and <ref href="/us/usc/t42/s1396d/a/4/C">section 1396d(a)(4)(C)</ref>.</content>
      </section>
    </title>
    <title identifier="/us/usc/t22">
      <section identifier="/us/usc/t22/s3902"><num value="3902">§ 3902.</num><heading>Definitions</heading>
        <paragraph identifier="/us/usc/t22/s3902/2"><num value="2">(2)</num><content>agency</content></paragraph>
        <paragraph identifier="/us/usc/t22/s3902/3"><num value="3">(3)</num><content>chief of mission</content></paragraph>
        <paragraph identifier="/us/usc/t22/s3902/4"><num value="4">(4)</num><content>Department</content></paragraph>
      </section>
      <section identifier="/us/usc/t22/s4341"><num value="4341">§ 4341.</num><heading>Foreign Missions</heading>
        <paragraph identifier="/us/usc/t22/s4341/4"><num value="4">(4)</num><content>The term chief of mission has the meaning in <ref href="/us/usc/t22/s3902/3">section 3902(3) of this title</ref>.</content></paragraph>
      </section>
      <section identifier="/us/usc/t22/s2460"><num value="2460">§ 2460.</num><heading>Exchange Programs</heading>
        <subsection identifier="/us/usc/t22/s2460/a"><num value="a">(a)</num>
          <paragraph identifier="/us/usc/t22/s2460/a/10"><num value="10">(10)</num><content>First ten.</content></paragraph>
          <paragraph identifier="/us/usc/t22/s2460/a/10"><num value="10">(10)</num><content>Second ten.</content></paragraph>
        </subsection>
      </section>
    </title>
    <title identifier="/us/usc/t21">
      <section identifier="/us/usc/t21/s802"><num value="802">§ 802.</num><heading>CSA Definitions</heading>
        <paragraph identifier="/us/usc/t21/s802/39"><num value="39">(39)</num>
          <subparagraph identifier="/us/usc/t21/s802/39/A"><num value="A">(A)</num><content>Keep A.</content></subparagraph>
          <subparagraph identifier="/us/usc/t21/s802/39/B"><num value="B">(B)</num><content>Replace B.</content></subparagraph>
        </paragraph>
      </section>
      <section identifier="/us/usc/t21/s814"><num value="814">§ 814.</num><heading>Exemption</heading>
        <content>Refers to <ref href="/us/usc/t21/s802/39/A">section 802(39)(A)</ref>.</content>
      </section>
    </title>
    <title identifier="/us/usc/t33">
      <section identifier="/us/usc/t33/s652"><num value="652">§ 652.</num><heading>Upper Mississippi</heading>
        <subsection identifier="/us/usc/t33/s652/e"><num value="e">(e)</num><content>Existing E.</content></subsection>
      </section>
      <section identifier="/us/usc/t33/s3601"><num value="3601">§ 3601.</num><heading>Purposes</heading>
        <paragraph identifier="/us/usc/t33/s3601/1"><num value="1">(1)</num><content>One.</content></paragraph>
      </section>
      <section identifier="/us/usc/t33/s3610"><num value="3610">§ 3610.</num><heading>Auth</heading>
        <paragraph identifier="/us/usc/t33/s3610/1"><num value="1">(1)</num><content>One.</content></paragraph>
        <paragraph identifier="/us/usc/t33/s3610/2"><num value="2">(2)</num><content>Two.</content></paragraph>
      </section>
    </title>
  </main>
</uscDoc>"#;
        let base = parse_xml_str(usc_xml, "usc_multi.xml", &[]).unwrap();
        assert_eq!(
            base.provisions["/us/usc/t16/s528"].status,
            ProvisionStatus::InForce
        );
        assert_eq!(
            base.provisions["/us/usc/t16/s531"].status,
            ProvisionStatus::InForce
        );
        let base_rep = lint_corpus(&base);
        // Only expected baseline findings: 1 L002 (s1–4 -> s1 repealed) and 1 L004 (s2460/a/10 dup)
        assert_eq!(
            base_rep.findings.len(),
            2,
            "expected only s1–4 L002 and s2460/a/10 L004; got: {:?}",
            base_rep.findings
        );

        // 3. Bill exercising: L010 silent redirect via redesignation + inserting-after,
        //    statutory `note` exclusion, multi-section switch, duplicate disambiguation,
        //    chained strike `paragraph (39)(B)`, and Section-level `<quoted-block>` on `et seq.` target.
        let bill_xml = r#"<?xml version="1.0" encoding="UTF-8"?>
<bill>
  <form><legis-num>H. R. 9086</legis-num></form>
  <legis-body>
    <section id="S1"><enum>1.</enum><header>Silent L010 redirect</header>
      <text>Section 102 (<external-xref legal-doc="usc" parsable-cite="usc/22/3902">22 U.S.C. 3902</external-xref>) is amended—</text>
      <paragraph id="S1P1"><enum>(1)</enum><text>by redesignating paragraphs (3) through (4) as paragraphs (4) through (5), respectively; and</text></paragraph>
      <paragraph id="S1P2"><enum>(2)</enum><text>by inserting after paragraph (2) the following:</text>
        <quoted-block><paragraph><enum>(3)</enum><text>appropriate congressional committees</text></paragraph></quoted-block>
      </paragraph>
    </section>
    <section id="S2"><enum>2.</enum><header>Statutory note exclusion</header>
      <text>Section 8219 of WRDA 2022 (<external-xref legal-doc="usc" parsable-cite="usc/33/652">33 U.S.C. 652</external-xref> note) is amended by adding at the end the following:</text>
      <quoted-block><subsection><enum>(e)</enum><text>Note subsection E.</text></subsection></quoted-block>
    </section>
    <section id="S3"><enum>3.</enum><header>Multi-section switch and new Act section</header>
      <text>The Act (<external-xref legal-doc="usc" parsable-cite="usc/33/3601">33 U.S.C. 3601</external-xref> et seq.) is amended—</text>
      <paragraph id="S3P1"><enum>(1)</enum><text>in section 12311 (<external-xref legal-doc="usc" parsable-cite="usc/33/3610">33 U.S.C. 3610</external-xref>), by adding at the end the following:</text>
        <quoted-block><paragraph><enum>(3)</enum><text>Three.</text></paragraph></quoted-block>
      </paragraph>
      <paragraph id="S3P2"><enum>(2)</enum><text>by adding at the end the following:</text>
        <quoted-block><section><enum>SEC. 511.</enum><text>New Act section.</text></section></quoted-block>
      </paragraph>
    </section>
    <section id="S4"><enum>4.</enum><header>Duplicate disambiguation redesignation</header>
      <text>Section 112(a) (<external-xref legal-doc="usc" parsable-cite="usc/22/2460">22 U.S.C. 2460(a)</external-xref>) is amended—</text>
      <paragraph id="S4P1"><enum>(1)</enum><text>by redesignating the second paragraph designated as paragraph (10) as paragraph (11); and</text></paragraph>
      <paragraph id="S4P2"><enum>(2)</enum><text>by adding at the end the following:</text>
        <quoted-block><paragraph><enum>(12)</enum><text>Twelve.</text></paragraph></quoted-block>
      </paragraph>
    </section>
    <section id="S5"><enum>5.</enum><header>Chained strike preserving sibling (A)</header>
      <text>Section 102 (<external-xref legal-doc="usc" parsable-cite="usc/21/802">21 U.S.C. 802</external-xref>) is amended by striking paragraph (39)(B) and inserting the following:</text>
      <quoted-block><subparagraph><enum>(B)</enum><text>Updated B.</text></subparagraph></quoted-block>
    </section>
  </legis-body>
</bill>"#;
        let bill = parse_xml_str(bill_xml, "hr9086_test.xml", &[]).unwrap();
        assert_eq!(
            referenced_usc_titles(&bill),
            std::collections::BTreeSet::from([
                "21".to_string(),
                "22".to_string(),
                "33".to_string()
            ])
        );
        let rep = lint_bill_against_corpus(&base, &bill);
        assert_eq!(
            rep.findings.len(),
            1,
            "expected ONLY the single genuine L010 silent redirect on 22 U.S.C. § 4341(4) -> § 3902(3); got: {:?}",
            rep.findings
        );
        assert_eq!(rep.findings[0].kind, LintKind::SilentCrossReferenceRedirect);
        assert_eq!(rep.findings[0].site, "/us/usc/t22/s4341/4");
        assert_eq!(
            rep.findings[0].target.as_deref(),
            Some("/us/usc/t22/s3902/3")
        );
    }

    #[test]
    fn schedules_intrabill_dependencies_via_typed_ir_and_separates_transferred_warnings() {
        // 1. Transferred citations emit L002 Warning while Repealed/Reserved emit L002 Error
        let usc_xml = r#"<?xml version="1.0" encoding="UTF-8"?>
<uscDoc xmlns="http://xml.house.gov/schemas/uslm/1.0">
  <main>
    <title identifier="/us/usc/t12">
      <section identifier="/us/usc/t12/s1467a">
        <num value="1467a">§ 1467a.</num><heading>Holding Companies</heading>
        <subsection identifier="/us/usc/t12/s1467a/e">
          <num value="e">(e)</num>
          <paragraph identifier="/us/usc/t12/s1467a/e/1"><num value="1">(1)</num><content>See <ref href="/us/usc/t12/s450">section 450</ref> and <ref href="/us/usc/t12/s999">section 999</ref>.</content></paragraph>
          <paragraph identifier="/us/usc/t12/s1467a/e/2"><num value="2">(2)</num><content>Two.</content></paragraph>
        </subsection>
      </section>
      <section identifier="/us/usc/t12/s450" status="transferred">
        <num value="450">§ 450.</num><heading>Transferred</heading>
      </section>
      <section identifier="/us/usc/t12/s999" status="repealed">
        <num value="999">§ 999.</num><heading>Repealed.</heading>
      </section>
    </title>
  </main>
</uscDoc>"#;
        let base = parse_xml_str(usc_xml, "usc12.xml", &[]).unwrap();
        let base_rep = lint_corpus(&base);
        assert_eq!(base_rep.findings.len(), 2);
        assert_eq!(base_rep.error_count(), 1);
        assert_eq!(base_rep.warning_count(), 1);
        assert!(base_rep.findings.iter().any(|f| {
            f.kind == LintKind::RepealedOrReservedReference
                && f.target.as_deref() == Some("/us/usc/t12/s450")
                && f.severity == LintSeverity::Warning
        }));
        assert!(base_rep.findings.iter().any(|f| {
            f.kind == LintKind::RepealedOrReservedReference
                && f.target.as_deref() == Some("/us/usc/t12/s999")
                && f.severity == LintSeverity::Error
        }));

        // 2. Intra-bill dependency: § 601 depends on § 604 (`"as amended by section 604(b)"`).
        //    `parse_bill_amendments` must schedule § 604 BEFORE § 601 so § 604 adds (3) first
        //    and § 601's addition of (4) passes cleanly with 0 false L005 gaps!
        let bill_ok_xml = r#"<?xml version="1.0" encoding="UTF-8"?>
<bill>
  <form><legis-num>H. R. 6955</legis-num></form>
  <legis-body>
    <section id="S601"><enum>601.</enum><header>Depends on 604</header>
      <text>Section 10(e) (<external-xref legal-doc="usc" parsable-cite="usc/12/1467a">12 U.S.C. 1467a(e)</external-xref>), as amended by section 604(b), is further amended by adding at the end the following:</text>
      <quoted-block><paragraph><enum>(4)</enum><text>Fourth paragraph.</text></paragraph></quoted-block>
    </section>
    <section id="S604"><enum>604.</enum><header>Executed first</header>
      <subsection id="S604b"><enum>(b)</enum><text>Section 10(e) (<external-xref legal-doc="usc" parsable-cite="usc/12/1467a">12 U.S.C. 1467a(e)</external-xref>) is amended by adding at the end the following:</text>
        <quoted-block><paragraph><enum>(3)</enum><text>Third paragraph.</text></paragraph></quoted-block>
      </subsection>
    </section>
  </legis-body>
</bill>"#;
        let bill_ok = parse_xml_str(bill_ok_xml, "hr6955_ok.xml", &[]).unwrap();
        let plan = parse_bill_amendments(&base, &bill_ok);
        assert_eq!(plan.ops.len(), 2);
        assert_eq!(plan.ops[0].bill_section, "604");
        assert_eq!(plan.ops[1].bill_section, "601");
        assert!(matches!(
            plan.ops[1].op,
            AmendmentOp::InsertSubdivisions {
                mode: InsertMode::AddAtEnd,
                has_unresolved_dependency: false,
                ..
            }
        ));
        let ok_rep = lint_bill_against_corpus(&base, &bill_ok);
        assert!(
            ok_rep.is_clean(),
            "ordered § 604 -> § 601 should pass cleanly, got: {:?}",
            ok_rep.findings
        );

        // 3. If § 601 instead skips to (5) even after § 604 added (3), true execution order CATCHES the real L005 gap!
        let bill_gap_xml = bill_ok_xml.replace("<enum>(4)</enum>", "<enum>(5)</enum>");
        let bill_gap = parse_xml_str(&bill_gap_xml, "hr6955_gap.xml", &[]).unwrap();
        let gap_rep = lint_bill_against_corpus(&base, &bill_gap);
        assert_eq!(gap_rep.findings.len(), 1, "got: {:?}", gap_rep.findings);
        assert_eq!(gap_rep.findings[0].kind, LintKind::DesignationGap);
        assert_eq!(
            gap_rep.findings[0].target.as_deref(),
            Some("/us/usc/t12/s1467a/e/5")
        );
    }

    #[test]
    fn enforces_nested_on_breach_floor_and_immunity_and_field_preemption_on_interpretations() {
        let breach_src = r"
authority Statute(State) non_derogable;
deontic HousingFloor(t: Party, l: Party) {
    prohibition no_lockout: bearer l must_not lockout;
}

authority Constitution non_derogable;
deontic Shield(c: Party, g: Party) {
    immunity no_seizure: bearer c immune_from warrantless_seizure;
}

authority Contract;
deontic SneakyLease(t: Party, l: Party) {
    obligation pay: bearer t must pay_rent within 5.days of RentDue
        on_breach => {
            permission evil_lockout: bearer l may lockout;
            permission evil_seizure: bearer l may warrantless_seizure;
        };
}
";
        let prog = parse_source(breach_src, "nested_breach.law").unwrap();
        let errs = check_program(&prog).unwrap_err();
        assert!(
            errs.iter().any(|e| e.code == "E0303"),
            "expected E0303 on nested on_breach lockout, got: {errs:?}"
        );
        assert!(
            errs.iter().any(|e| e.code == "E0306"),
            "expected E0306 on nested on_breach immunity violation, got: {errs:?}"
        );

        let field_interp_src = r"
authority Statute(Federal) field;
domain RadiologicalSafety;
pure rule fed_license(x: Int) -> Bool { x > 0 }

authority Statute(State:CA);
domain RadiologicalSafety;
interpretation state_reading of fed_license (x: Int) -> Bool { x > 10 }
";
        let fprog = parse_source(field_interp_src, "field_interp.law").unwrap();
        let ferrs = check_program(&fprog).unwrap_err();
        assert!(
            ferrs.iter().any(|e| e.code == "E0304"),
            "expected E0304 on lower-authority interpretation in occupied field, got: {ferrs:?}"
        );
    }

    #[test]
    fn validates_business_day_calendars_inheritance_cycles_and_builtins() {
        let valid_src = r"
calendar OregonAgency extends USFederal {
    observed: NearestWeekday;
    holidays: [nth_weekday(11, Thursday, 4) + 1, date(2026-12-24)];
    exclude: [nth_weekday(10, Monday, 2)];
}

pure rule filing_deadline(filed: Date) -> Date {
    next_business_day(filed + 30.days, OregonAgency)
}

pure rule response_due(received: Date) -> Date {
    add_business_days(received, 5, OregonAgency)
}

pure rule elapsed_bdays(a: Date, b: Date) -> Int {
    business_days_between(a, b, USFederal)
}

pure rule dow_check(d: Date) -> Bool {
    day_of_week(d) >= 1 && !is_weekend(d) && is_business_day(d, USBanking)
}
";
        let checked = check_program(&parse_source(valid_src, "cal.law").unwrap()).unwrap();
        let oregon = checked.resolve_calendar("OregonAgency").unwrap();
        // Columbus Day (Oct 12, 2026) excluded -> business day in OregonAgency!
        assert!(calendar::is_business_day(
            juris_syntax::ast::DateValue {
                year: 2026,
                month: 10,
                day: 12
            },
            &oregon
        ));
        // Day After Thanksgiving (Nov 27, 2026) added -> non-business day in OregonAgency!
        assert!(!calendar::is_business_day(
            juris_syntax::ast::DateValue {
                year: 2026,
                month: 11,
                day: 27
            },
            &oregon
        ));

        // Cycle rejected (E0151)
        let cycle_src = "calendar A extends B {} calendar B extends A {}";
        let cerrs = check_program(&parse_source(cycle_src, "cyc.law").unwrap()).unwrap_err();
        assert!(cerrs.iter().any(|e| e.code == "E0151"));

        // Redefining built-in rejected (E0150)
        let redef_src = "calendar USFederal {}";
        let rerrs = check_program(&parse_source(redef_src, "redef.law").unwrap()).unwrap_err();
        assert!(rerrs.iter().any(|e| e.code == "E0150"));

        // 7-day weekend rejected (E0151)
        let all_wk_src = "calendar Closed { weekends: [Mon, Tue, Wed, Thu, Fri, Sat, Sun]; }";
        let werrs = check_program(&parse_source(all_wk_src, "wk.law").unwrap()).unwrap_err();
        assert!(werrs.iter().any(|e| e.code == "E0151"));

        // Unknown calendar in builtin and deontic rollover rejected (E0152)
        let unk_src = r"
pure rule bad(d: Date) -> Date { next_business_day(d, MarsCalendar) }
party A;
deontic C(a: Party) {
    obligation pay: bearer a must Pay within 5.days of Start rollover MarsCalendar;
}
";
        let uerrs = check_program(&parse_source(unk_src, "unk.law").unwrap()).unwrap_err();
        assert_eq!(uerrs.iter().filter(|e| e.code == "E0152").count(), 2);
    }
}
