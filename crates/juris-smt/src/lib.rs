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

//! # `juris-smt`: SMT-LIB2 Formal Verifier & Abductive What-If Solver
//!
//! Lowers `juris` Core IR (including bounded symbolic `discretionary` decisions) to SMT-LIB2,
//! proves universal `verify` invariants, hunts statutory contradictions and welfare cliffs with
//! concrete counterexamples, and solves abductive "what-if" queries over partial facts.
//!
//! ## Example
//!
//! ```rust
//! use juris_core::check_program;
//! use juris_smt::verify_program;
//! use juris_syntax::parse_source;
//!
//! let src = r#"
//! domain Criminal;
//! pure rule forward_only(x: Bool) -> Bool effective 2026-01-01.. enacted 2025-12-01 { x }
//! verify "Ex post facto" { forbid_retroactive where domain == Criminal }
//! "#;
//! let checked = check_program(&parse_source(src, "c.law").expect("parse")).expect("check");
//! let report = verify_program(&checked);
//! assert!(report.all_passed());
//! ```

/// Abductive what-if solver synthesizing missing facts to achieve target legal outcomes.
pub mod abduce;
/// Z3-backed legislative bill impact analysis (`juris diff`) across codebases or bitemporal snapshots.
pub mod diff;
/// SMT-LIB2 formula emitter for `juris` Core IR expressions and bounded discretionary blocks.
pub mod emitter;
/// Pluggable SMT-LIB2 solver discovery and execution (`z3`, `cvc5`, `uv` `z3-solver`, fallback).
pub mod solver;
/// Universal property, *ex post facto*, conflict, and deontic consistency verification runner.
pub mod verify;

pub use abduce::{AbductionResult, abduce_rule};
pub use diff::{
    AuditDelta, DiffOptions, DiffWitness, DirectionalImpact, DiscretionaryExposureDelta,
    LegislativeDiffReport, RuleDiffResult, SemanticDiffStatus, StructuralDelta, VerifyDelta,
    VerifyRegression, diff_programs,
};
pub use solver::{SmtRunResult, SmtStatus, SolverEngine, detect_solver, run_smt2_batch};
pub use verify::{PropertyResult, VerificationReport, VerifyOutcome, verify_program};

#[cfg(test)]
#[allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::needless_raw_string_hashes,
    missing_docs
)]
mod tests {
    use super::*;
    use juris_core::check_program;
    use juris_syntax::parse_source;

    #[test]
    fn z3_catches_real_welfare_cliff_and_proves_fixed_version() {
        let cliff_src = r#"
rule net_income_buggy(gross: Money<USD>) -> Money<USD> {
    let credit = if gross <= $50_000.00 { $5_000.00 } else { $0.00 };
    gross + credit
}

verify "Buggy credit has welfare cliff" {
    forall a: Money<USD> in $0.00..=$100_000.00, b: Money<USD> in $0.00..=$100_000.00
    where a < b {
        net_income_buggy(a) <= net_income_buggy(b)
    }
}

rule net_income_smooth(gross: Money<USD>) -> Money<USD> {
    let phaseout = max($0.00, (gross - $50_000.00) * 20%);
    let credit = max($0.00, $5_000.00 - phaseout);
    gross + credit
}

verify "Smooth phaseout has no welfare cliff" {
    forall a: Money<USD> in $0.00..=$100_000.00, b: Money<USD> in $0.00..=$100_000.00
    where a < b {
        net_income_smooth(a) <= net_income_smooth(b)
    }
}
"#;
        let prog = parse_source(cliff_src, "cliff.law").unwrap();
        let checked = check_program(&prog).unwrap();
        let report = verify_program(&checked);

        assert_eq!(report.total_properties, 2);
        // Property 1 MUST find a concrete counterexample via Z3!
        assert_eq!(
            report.results[0].outcome,
            VerifyOutcome::CounterexampleFound
        );
        assert!(report.results[0].counterexample.is_some());
        // Property 2 MUST be universally PROVED via Z3!
        assert_eq!(report.results[1].outcome, VerifyOutcome::Proved);
    }

    #[test]
    fn z3_proves_invariant_across_all_bounded_discretionary_rulings() {
        let src = r#"
rule total_liability(base_tax: Money<USD>) -> Money<USD> ! Discretionary<Judge> {
    let fine = discretionary("IRC §6662")
        adjudicator Judge
        returns Money<USD> in $0.00..=$10_000.00
    {
        safe_harbor "Zero Base" when base_tax <= $0.00 => $0.00;
        ask("Assess accuracy-related penalty")
    };
    base_tax + fine
}

verify "Total liability never exceeds base + $10k under ANY judicial ruling" {
    forall b: Money<USD> in $0.00..=$1_000_000.00 {
        total_liability(b) <= b + $10_000.00
    }
}
"#;
        let prog = parse_source(src, "bounded_disc.law").unwrap();
        let checked = check_program(&prog).unwrap();
        let report = verify_program(&checked);
        assert_eq!(report.results[0].outcome, VerifyOutcome::Proved);
    }

    #[test]
    fn z3_abduces_legal_adu_dimensions_from_partial_facts() {
        let src = r#"
struct AduProposal {
    lot_area: SqFt,
    adu_area: SqFt,
    height: Feet,
    rear_setback: Feet,
}

rule adu_permitted(p: AduProposal) -> Bool {
    p.lot_area >= 4000.sqft
        && p.adu_area <= 800.sqft
        && p.adu_area >= 200.sqft
        && p.height <= 16.ft
        && p.height >= 8.ft
        && p.rear_setback >= 4.ft
}
"#;
        let prog = parse_source(src, "adu.law").unwrap();
        let checked = check_program(&prog).unwrap();

        let known: serde_json::Map<String, serde_json::Value> =
            serde_json::from_value(serde_json::json!({
                "p": {
                    "lot_area": "5000.sqft",
                    "adu_area": "unknown",
                    "height": "unknown",
                    "rear_setback": "unknown"
                }
            }))
            .unwrap();

        let res = abduce_rule(&checked, "adu_permitted", &known, "true").unwrap();
        assert!(
            res.satisfiable,
            "should find legal ADU dimensions: {}",
            res.summary
        );
        let sol = res.solution.unwrap();
        assert!(sol.contains_key("p__adu_area"));
        assert!(sol.contains_key("p__height"));
        assert!(sol.contains_key("p__rear_setback"));
    }

    #[test]
    fn z3_diff_proves_equivalence_directional_impact_discretion_exposure_and_regressions() {
        let before_src = r#"
rule tax_credit(income: Money<USD>) -> Money<USD> {
    let phaseout = max($0.00, (income - $50_000.00) * 10%);
    max($0.00, $2_000.00 - phaseout)
}

rule unchanged_recodified(x: Money<USD>) -> Money<USD> {
    x * 20% + $100.00
}

rule adu_permit(area: SqFt) -> Bool ! Discretionary<ZoningBoard> {
    discretionary("BMC § 21.40") adjudicator ZoningBoard returns Bool {
        safe_harbor "Small ADU" when area <= 800.sqft => true;
        ask("Grant variance?")
    }
}

verify "Smooth credit has no cliff" {
    forall a: Money<USD> in $0.00..=$100_000.00, b: Money<USD> in $0.00..=$100_000.00
    where a < b {
        a + tax_credit(a) <= b + tax_credit(b)
    }
}
"#;
        // Proposed bill:
        // 1. `tax_credit`: raises base credit to $3,000 for <= $40k, cuts to $0 above $40k -> MIXED IMPACT + breaks welfare-cliff verify invariant!
        // 2. `unchanged_recodified`: algebraically rewritten `($500.00 + x) * 20%` -> PROVED EQUIVALENT!
        // 3. `adu_permit`: tightens safe harbor from 800.sqft to 600.sqft -> NEW DISCRETIONARY EXPOSURE!
        let after_src = r#"
rule tax_credit(income: Money<USD>) -> Money<USD> {
    if income <= $40_000.00 { $3_000.00 } else { $0.00 }
}

rule unchanged_recodified(x: Money<USD>) -> Money<USD> {
    ($500.00 + x) * 20%
}

rule adu_permit(area: SqFt) -> Bool ! Discretionary<ZoningBoard> {
    discretionary("BMC § 21.40") adjudicator ZoningBoard returns Bool {
        safe_harbor "Tighter Small ADU" when area <= 600.sqft => true;
        ask("Grant variance?")
    }
}

verify "Smooth credit has no cliff" {
    forall a: Money<USD> in $0.00..=$100_000.00, b: Money<USD> in $0.00..=$100_000.00
    where a < b {
        a + tax_credit(a) <= b + tax_credit(b)
    }
}
"#;
        let before = check_program(&parse_source(before_src, "before.law").unwrap()).unwrap();
        let after = check_program(&parse_source(after_src, "after.law").unwrap()).unwrap();

        let report = diff_programs(&before, &after, &DiffOptions::default());

        // Regression caught!
        assert!(!report.has_no_verify_regressions());
        assert_eq!(report.verify_delta.regressions.len(), 1);
        assert!(report.verify_delta.regressions[0].was_proved_before);

        // Algebraically rewritten rule is PROVED EQUIVALENT!
        let recod = report
            .rule_diffs
            .iter()
            .find(|r| r.rule_name == "unchanged_recodified")
            .unwrap();
        assert_eq!(recod.status, SemanticDiffStatus::ProvedEquivalent);

        // Tax credit change is MIXED (winners <= 40k, losers in 40k..70k)!
        let credit = report
            .rule_diffs
            .iter()
            .find(|r| r.rule_name == "tax_credit")
            .unwrap();
        assert_eq!(credit.status, SemanticDiffStatus::BehaviorChanged);
        assert_eq!(credit.direction, Some(DirectionalImpact::Mixed));
        assert!(credit.positive_witness.is_some());
        assert!(credit.negative_witness.is_some());

        // ADU safe harbor tightening detected as NEW DISCRETIONARY EXPOSURE!
        let adu = report
            .rule_diffs
            .iter()
            .find(|r| r.rule_name == "adu_permit")
            .unwrap();
        let disc_delta = adu
            .discretionary_exposure
            .as_ref()
            .expect("should detect discretionary exposure shift");
        assert!(disc_delta.newly_exposed_witness.is_some());
        assert!(disc_delta.newly_codified_witness.is_none());
    }

    #[test]
    fn z3_bitemporal_diff_detects_statutory_amendment_impact() {
        let src = r#"
authority Statute(Federal);
domain Tax;

rule rebate(income: Money<USD>) -> Money<USD>
  effective 2023-01-01..
  enacted 2022-12-01
{
    if income <= $100_000.00 { $500.00 } else { $0.00 }
}

rule rebate_2024_expansion(income: Money<USD>) -> Money<USD>
  amends rebate
  effective 2024-01-01..
  enacted 2024-03-01
{
    if income <= $120_000.00 { $750.00 } else { $0.00 }
}
"#;
        let prog = check_program(&parse_source(src, "rebate.law").unwrap()).unwrap();
        let opts = DiffOptions {
            rule_filter: Some("rebate".to_string()),
            before_event_date: Some(juris_syntax::ast::DateValue {
                year: 2024,
                month: 2,
                day: 1,
            }),
            before_as_of: Some(juris_syntax::ast::DateValue {
                year: 2024,
                month: 2,
                day: 1,
            }),
            after_event_date: Some(juris_syntax::ast::DateValue {
                year: 2024,
                month: 2,
                day: 1,
            }),
            after_as_of: Some(juris_syntax::ast::DateValue {
                year: 2024,
                month: 6,
                day: 1,
            }),
            include_smt: false,
        };
        let report = diff_programs(&prog, &prog, &opts);
        assert_eq!(report.rule_diffs.len(), 1);
        let r = &report.rule_diffs[0];
        assert_eq!(r.before_active_rule, "rebate");
        assert_eq!(r.after_active_rule, "rebate_2024_expansion");
        assert_eq!(r.status, SemanticDiffStatus::BehaviorChanged);
        assert_eq!(r.direction, Some(DirectionalImpact::StrictlyNonDecreasing));
        assert!(r.positive_witness.is_some());
        assert!(r.negative_witness.is_none());
    }
}
