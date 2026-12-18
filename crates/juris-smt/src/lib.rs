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
/// Z3 minimal boundary attestation worksheet & regression-test synthesizer (`juris attest`).
pub mod attest;
/// Bounded symbolic SMT model checker for event-driven deontic state machines.
pub mod deontic_smt;
/// Z3-backed legislative bill impact analysis (`juris diff`) across codebases or bitemporal snapshots.
pub mod diff;
/// SMT-LIB2 formula emitter for `juris` Core IR expressions and bounded discretionary blocks.
pub mod emitter;
/// Plain-language legal determination and Z3 counterfactual challenge report engine (`juris explain`).
pub mod explain;
/// Z3 + `MaxSMT` statutory ambiguity & worst-case dollar/liability exposure analyzer (`juris exposure`).
pub mod exposure;
/// Automated zero-config statutory loophole, cliff, arbitrage, and dead-law hunter (`juris hunt`).
pub mod hunt;
/// Z3 `MaxSMT` statutory optimization (`juris optimize`) for worst-case cliffs, penalties, and bounds.
pub mod optimize;
/// Pluggable SMT-LIB2 solver discovery and execution (`z3`, `cvc5`, `uv` `z3-solver`, fallback).
pub mod solver;
/// Universal property, *ex post facto*, conflict, and deontic consistency verification runner.
pub mod verify;

pub use abduce::{AbductionResult, abduce_rule};
pub use attest::{
    AttestFormat, AttestOptions, AttestReport, AttestScenario, RuleAttestSummary, attest_program,
};
pub use deontic_smt::{
    DeonticModelCheckReport, DeonticViolationKind, SymbolicDeonticFinding, SymbolicTraceStep,
    verify_deontic_smt,
};
pub use diff::{
    AuditDelta, DiffOptions, DiffWitness, DirectionalImpact, DiscretionaryExposureDelta,
    LegislativeDiffReport, PrecedentDelta, RuleDiffResult, SemanticDiffStatus, StructuralDelta,
    VerifyDelta, VerifyRegression, diff_programs,
};
pub use explain::{AdjudicationSummary, ChallengePath, ExplainReport, explain_rule};
pub use exposure::{
    DirectionalExposure, ExposureOptions, ExposureReport, ExposureStatus,
    InterpretationPairExposure, InterpretationSummary, analyze_exposure,
};
pub use hunt::{HuntFinding, HuntFindingKind, HuntOptions, HuntReport, HuntSeverity, hunt_program};
pub use juris_syntax::ast::OptimizeDirection;
pub use optimize::{
    OptimizationReport, OptimizeItemResult, OptimizeOutcome, RuleOptimizeOptions, optimize_program,
    optimize_rule,
};
pub use solver::{
    SmtOptimizeQuery, SmtOptimizeRunResult, SmtOptimizeStatus, SmtRunResult, SmtStatus,
    SolverEngine, detect_solver, run_smt2_batch, run_smt2_optimize, run_smt2_optimize_batch,
};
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

    #[test]
    fn z3_symbolic_deontic_model_checker_proves_clean_and_catches_catch22_floor_and_negative_fee() {
        // 1. Clean residential lease with state floor -> PROVED with compliant trace!
        let clean_src = r#"
authority Statute(State) non_derogable;
party Landlord, Tenant;
deontic state_floor() {
    prohibition no_lockout:
        bearer Landlord
        must_not LockoutTenant
        on_breach => remedy StatutoryDamages($5_000.00)
}

authority Contract;
deontic good_lease(tenant: Party, landlord: Party, rent: Money<USD>) {
    obligation pay_rent:
        bearer tenant
        beneficiary landlord
        must Pay(rent) within 5.days of MonthStart
        on_breach => {
            obligation late_fee:
                bearer tenant
                beneficiary landlord
                must Pay(min(rent * 5%, $75.00)) within 10.days of Breach
                on_breach => permission notice: bearer landlord may ServeNotice
        }
}
verify "Good lease is symbolically consistent" {
    deontic_consistent good_lease
}
"#;
        let clean_prog = check_program(&parse_source(clean_src, "clean.law").unwrap()).unwrap();
        let clean_mc = verify_deontic_smt(&clean_prog, "good_lease").unwrap();
        assert!(
            clean_mc.proved,
            "clean lease should be proved: {:?}",
            clean_mc.findings
        );
        assert!(clean_mc.compliant_trace.is_some());
        let clean_rep = verify_program(&clean_prog);
        assert!(clean_rep.all_passed());

        // 2. Reachable Catch-22 deadlock: breaching obligation A activates a prohibition blocking obligation B!
        let catch22_src = r#"
authority Contract;
party Tenant, Landlord;
deontic catch22_lease(tenant: Party, landlord: Party) {
    obligation pay_rent:
        bearer tenant
        must Pay within 5.days of MonthStart
        on_breach => prohibition freeze_entry:
            bearer tenant
            must_not ReturnKeys

    obligation return_keys:
        bearer tenant
        must ReturnKeys within 10.days of MoveOut
}
"#;
        let c22_prog = check_program(&parse_source(catch22_src, "catch22.law").unwrap()).unwrap();
        let c22_mc = verify_deontic_smt(&c22_prog, "catch22_lease").unwrap();
        assert!(!c22_mc.proved);
        assert!(
            c22_mc
                .findings
                .iter()
                .any(|f| f.kind == DeonticViolationKind::ReachableCatch22 && !f.trace.is_empty()),
            "should find ReachableCatch22 with event trace: {:?}",
            c22_mc.findings
        );

        // 3. Deep nested `on_breach => on_breach` statutory floor violation!
        //    Layer 1: Static checker rejects nested `on_breach` floor violations with `E0303`.
        let deep_floor_src = r#"
authority Statute(State) non_derogable;
party Landlord, Tenant;
deontic housing_floor() {
    prohibition no_self_help_lockout:
        bearer Landlord
        must_not LockoutTenant
        on_breach => remedy StatutoryDamages($5_000.00)
}

authority Contract;
deontic sneaky_lease(tenant: Party, landlord: Party, rent: Money<USD>) {
    obligation pay_rent:
        bearer tenant
        must Pay(rent) within 5.days of MonthStart
        on_breach => {
            obligation late_fee:
                bearer tenant
                must Pay($50.00) within 10.days of Breach
                on_breach => permission illegal_lockout:
                    bearer landlord
                    may LockoutTenant
        }
}
"#;
        let static_errs = check_program(&parse_source(deep_floor_src, "deep.law").unwrap())
            .expect_err("static checker must reject nested on_breach floor violation");
        assert!(
            static_errs.iter().any(|e| e.code == "E0303"),
            "expected E0303 on nested on_breach lockout, got: {static_errs:?}"
        );

        //    Layer 2 (defense-in-depth): even if a statutory floor is marked `non_derogable`
        //    after static checking, the K-step Z3 deontic model checker must still detect
        //    `ReachableFloorViolation` with a concrete counterexample trace.
        let relaxed_src = deep_floor_src.replace("non_derogable;", ";");
        let mut df_prog = check_program(&parse_source(&relaxed_src, "deep.law").unwrap()).unwrap();
        df_prog.deontics[0].non_derogable = true;
        let df_mc = verify_deontic_smt(&df_prog, "sneaky_lease").unwrap();
        assert!(!df_mc.proved);
        assert!(
            df_mc
                .findings
                .iter()
                .any(|f| f.kind == DeonticViolationKind::ReachableFloorViolation
                    && !f.trace.is_empty()),
            "should catch deep contrary-to-duty floor violation with trace: {:?}",
            df_mc.findings
        );

        // 4. Parametric negative required payment caught by Z3!
        let neg_fee_src = r#"
authority Contract;
party Tenant;
deontic buggy_fee_lease(tenant: Party, rent: Money<USD>) {
    obligation pay_adjusted_fee:
        bearer tenant
        must Pay(rent * 5% - $150.00) within 5.days of MonthStart
}
"#;
        let nf_prog = check_program(&parse_source(neg_fee_src, "neg_fee.law").unwrap()).unwrap();
        let nf_mc = verify_deontic_smt(&nf_prog, "buggy_fee_lease").unwrap();
        assert!(!nf_mc.proved);
        assert!(
            nf_mc.findings.iter().any(|f| f.kind
                == DeonticViolationKind::ImpossibleParameterBounds
                && f.parameters.contains_key("rent")),
            "should catch negative payment for small rent: {:?}",
            nf_mc.findings
        );
    }

    #[test]
    fn z3_verifies_widened_smt_builtins_rounding_dates_and_presumed() {
        let src = r#"
rule rounded_tax(x: Money<USD>) -> Money<USD> {
    round_half_up(x)
}

rule floor_vs_ceil(x: Money<USD>) -> Bool {
    floor_dollars(x) <= round_half_up(x) && round_half_up(x) <= ceil_dollars(x)
}

rule presumption_flip(rebutted: Bool) -> Bool {
    presumed(false, rebuttable_by Plaintiff at ClearAndConvincing, rebutted)
}

verify "Floor <= RoundHalfUp <= Ceil for all positive dollars" {
    forall x: Money<USD> in $0.00..=$100_000.00 {
        floor_vs_ceil(x)
    }
}

verify "Rebutted presumption equals rebuttal boolean when default is false" {
    forall r: Bool {
        presumption_flip(r) == r
    }
}
"#;
        let prog = check_program(&parse_source(src, "widened.law").unwrap()).unwrap();
        let rep = verify_program(&prog);
        assert!(rep.all_passed(), "widened SMT properties failed: {rep:?}");
        assert_eq!(rep.proved, 2);
    }

    #[test]
    fn ssa_let_emission_prevents_exponential_formula_blowup_and_supports_verify_lets() {
        let src = r#"
pure rule chained_brackets(x: Money<USD>) -> Money<USD> {
    let a = max($0.00, min(x, $10_000.00)) * 10%;
    let b = max($0.00, min(x, $50_000.00) - $10_000.00) * 20%;
    let c = max($0.00, x - $50_000.00) * 30%;
    let s1 = a + b;
    let s2 = s1 + c;
    max($0.00, min(s2, x))
}

verify "Chained brackets stays linear via SSA let bindings and supports verify-level lets" {
    forall x: Money<USD> in $0.00..=$200_000.00 {
        let t1 = chained_brackets(x);
        let t2 = chained_brackets(x + $1.00);
        t2 >= t1 && t2 - t1 <= $0.30
    }
}
"#;
        let prog = check_program(&parse_source(src, "ssa_let.law").unwrap()).unwrap();
        let rep = verify_program(&prog);
        assert!(rep.all_passed(), "SSA verify failed: {rep:?}");
        let smt = rep.results[0].smt2_script.as_deref().unwrap_or("");
        assert!(
            smt.contains("(let ("),
            "expected SSA (let ...) bindings in emitted SMT-LIB2:\n{smt}"
        );
        assert!(
            smt.len() < 4096,
            "emitted SMT-LIB2 should stay compact (<4KB), got {} bytes",
            smt.len()
        );
    }

    #[test]
    fn parses_native_z3_optimize_output_variants() {
        use crate::solver::parse_native_z3_optimize_output;

        let exact_out = "sat\n(objectives\n (__juris_objective (/ 23.0 2.0))\n)\n(\n  (define-fun x () Real\n    11.5)\n)\n";
        match parse_native_z3_optimize_output(
            exact_out,
            "",
            "__juris_objective",
            &["x".to_string()],
        ) {
            SmtOptimizeStatus::Optimal { value, model } => {
                assert_eq!(value, "11.5");
                assert_eq!(model.get("x").map(String::as_str), Some("11.5"));
            }
            other => panic!("expected Optimal, got {other:?}"),
        }

        let sup_out = "sat\n(objectives\n (__juris_objective (+ 5000.0 (* (- 1.0) epsilon)))\n)\n(\n  (define-fun gross () Real\n    50000.0)\n)\n";
        match parse_native_z3_optimize_output(
            sup_out,
            "",
            "__juris_objective",
            &["gross".to_string()],
        ) {
            SmtOptimizeStatus::SupremumOrInfimum {
                bound, raw_bound, ..
            } => {
                assert_eq!(bound, "5000");
                assert!(raw_bound.contains("epsilon"));
            }
            other => panic!("expected SupremumOrInfimum, got {other:?}"),
        }

        let unb_out = "sat\n(objectives\n (__juris_objective oo)\n)\n";
        assert!(matches!(
            parse_native_z3_optimize_output(unb_out, "", "__juris_objective", &[]),
            SmtOptimizeStatus::Unbounded { bound } if bound == "+oo"
        ));

        let neg_unb_out = "sat\n(objectives\n (__juris_objective (* (- 1) oo))\n)\n";
        assert!(matches!(
            parse_native_z3_optimize_output(neg_unb_out, "", "__juris_objective", &[]),
            SmtOptimizeStatus::Unbounded { bound } if bound == "-oo"
        ));

        assert!(matches!(
            parse_native_z3_optimize_output("unsat\n", "", "__juris_objective", &[]),
            SmtOptimizeStatus::Unsat
        ));
    }

    #[test]
    fn z3_optimizes_cliff_supremum_exact_extrema_and_ad_hoc_rules() {
        let src = r#"
pure rule net_with_cliff(gross: Money<USD>) -> Money<USD> {
    let benefit = if gross <= $50_000.00 { $5_000.00 } else { $0.00 };
    gross + benefit
}

pure rule penalty_curve(income: Money<USD>, bonus: Money<USD>) -> Money<USD> {
    if income <= $100_000.00 { income * 10% + bonus } else { $10_000.00 + (income - $100_000.00) * 20% + bonus }
}

optimize "Exact worst cliff drop from +$1" {
    maximize forall g: Money<USD> in $40_000.00..=$60_000.00 {
        net_with_cliff(g) - net_with_cliff(g + $1.00)
    }
}

optimize "Minimum net income on range" {
    minimize forall g: Money<USD> in $40_000.00..=$60_000.00 {
        net_with_cliff(g)
    }
}

optimize "Infeasible constraint" {
    maximize forall g: Money<USD> in $0.00..=$100.00 where g > $200.00 { g }
}

optimize "Unbounded domain" {
    maximize forall g: Money<USD> where g >= $0.00 { g }
}
"#;
        let prog = check_program(&parse_source(src, "opt_test.law").unwrap()).unwrap();
        let report = optimize_program(&prog);
        assert_eq!(report.total_objectives, 4);
        assert_eq!(report.solved, 2);
        assert_eq!(report.infeasible, 1);
        assert_eq!(report.unbounded, 1);

        // Exact worst cliff drop is $4,999 ($5,000 benefit lost minus $1 extra gross)
        assert_eq!(report.results[0].optimal_value.as_deref(), Some("4999"));
        assert!(matches!(
            report.results[0].outcome,
            OptimizeOutcome::Optimal | OptimizeOutcome::SupremumOrInfimum
        ));

        // Minimum net income is at g = $40,000 -> $45,000
        assert_eq!(report.results[1].outcome, OptimizeOutcome::Optimal);
        assert_eq!(report.results[1].optimal_value.as_deref(), Some("45000"));
        assert_eq!(report.results[2].outcome, OptimizeOutcome::Infeasible);
        assert_eq!(report.results[3].outcome, OptimizeOutcome::Unbounded);

        // Ad-hoc `optimize_rule` with fixed `bonus` and explicit bound on `income`
        let mut known = serde_json::Map::new();
        known.insert("bonus".to_string(), serde_json::json!("$500.00"));
        let mut bounds = std::collections::BTreeMap::new();
        bounds.insert("income".to_string(), "$0.00..=$150_000.00".to_string());
        let opts = RuleOptimizeOptions {
            direction: Some(OptimizeDirection::Maximize),
            known_inputs: known,
            bounds,
            event_date: None,
            as_of: None,
        };
        let adhoc = optimize_rule(&prog, "penalty_curve", &opts).expect("ad-hoc optimize");
        assert_eq!(adhoc.outcome, OptimizeOutcome::Optimal);
        // $10,000 + ($50,000 * 20%) + $500 = $20,500
        assert_eq!(adhoc.optimal_value.as_deref(), Some("20500"));
    }

    #[test]
    fn z3_verifies_bounded_symbolic_lists_combinators_and_reports_unguarded_caveat() {
        let src = r#"
struct Item {
    price: Money<USD>,
    taxable: Bool,
}

pure rule taxable_sum(xs: List<Item>) -> Money<USD> {
    sum(filter(xs, |x| x.taxable), |x| x.price)
}

pure rule total_sum(xs: List<Item>) -> Money<USD> {
    fold(xs, $0.00, |acc, x| acc + x.price)
}

verify "Guarded list: taxable sum never exceeds total sum" {
    forall xs: List<Item>
    where len(xs) <= 4 && all(xs, |x| x.price >= $0.00)
    {
        taxable_sum(xs) <= total_sum(xs)
    }
}

verify "Unguarded list: must carry honest bounded-list caveat" {
    forall xs: List<Item>
    where all(xs, |x| x.price >= $0.00)
    {
        taxable_sum(xs) <= total_sum(xs)
    }
}

verify "False list property: Z3 synthesizes concrete counterexample" {
    forall xs: List<Item>
    where len(xs) <= 3 && any(xs, |x| x.taxable && x.price > $100.00)
    {
        taxable_sum(xs) <= $50.00
    }
}
"#;
        let prog = check_program(&parse_source(src, "lists.law").unwrap()).unwrap();
        let rep = verify_program(&prog);
        assert_eq!(rep.proved, 2);
        assert_eq!(rep.failed, 1);

        // Guarded `len(xs) <= 4` matches exact domain -> no unguarded caveat
        assert_eq!(rep.results[0].outcome, VerifyOutcome::Proved);
        assert!(!rep.results[0].summary.contains("bounded list verification"));

        // Unguarded `List<Item>` MUST honestly disclose bounded-length verification!
        assert_eq!(rep.results[1].outcome, VerifyOutcome::Proved);
        assert!(
            rep.results[1].summary.contains("bounded list verification"),
            "expected honest bounded-list caveat in summary, got: {}",
            rep.results[1].summary
        );

        // False property catches concrete counterexample!
        assert_eq!(rep.results[2].outcome, VerifyOutcome::CounterexampleFound);
        assert!(rep.results[2].counterexample.is_some());
    }

    #[test]
    fn z3_proves_bilinear_monotonicity_and_soundly_catches_false_bilinear_claim() {
        let src = r#"
pure rule eff_hours_a(h: Decimal) -> Decimal {
    if h > 8.0 { h + (h - 8.0) * 50% } else { h }
}

pure rule eff_hours_b(h: Decimal) -> Decimal { h }

pure rule pay_a(rate: Money<USD>, h: Decimal) -> Money<USD> {
    max(rate, $16.50) * eff_hours_a(h)
}

pure rule pay_b(rate: Money<USD>, h: Decimal) -> Money<USD> {
    max(rate, $7.25) * eff_hours_b(h)
}

verify "True unfactored bilinear inequality proves via factor decomposition" {
    forall rate: Money<USD> in $0.00..=$500.00, h: Decimal in 0.0..=24.0 {
        pay_a(rate, h) >= pay_b(rate, h)
    }
}

verify "False bilinear inequality MUST NOT be falsely proved and must yield counterexample" {
    forall rate: Money<USD> in $0.00..=$500.00, h: Decimal in 0.0..=24.0 {
        pay_b(rate, h) >= pay_a(rate, h)
    }
}
"#;
        let prog = check_program(&parse_source(src, "bilinear.law").unwrap()).unwrap();
        let rep = verify_program(&prog);
        assert_eq!(rep.results[0].outcome, VerifyOutcome::Proved);
        assert!(
            rep.results[0].engine.contains("bilinear"),
            "expected bilinear factor decomposition engine note, got: {}",
            rep.results[0].engine
        );
        assert_eq!(rep.results[1].outcome, VerifyOutcome::CounterexampleFound);
        assert!(rep.results[1].counterexample.is_some());
    }

    #[test]
    fn z3_verifies_tagged_enums_maps_hours_and_bounded_fixpoint_with_counterexamples() {
        let src = r#"
enum Fine {
    None,
    Cap(Money<USD>),
}

struct Hop {
    src: String,
    dst: String,
}

pure rule compute_fine(x: Money<USD>, breached: Bool) -> Fine {
    if breached { Fine::Cap(max($10_000.00, x * 2%)) } else { Fine::None }
}

pure rule extract_fine(f: Fine) -> Money<USD> {
    match f {
        Fine::None => $0.00,
        Fine::Cap(amt) => amt,
    }
}

fixpoint reaches(start: String, target: String, hops: List<Hop>) -> Bool
  max_iters 4
{
    any(hops, |h| h.src == start && (h.dst == target || reaches(h.dst, target, hops)))
}

verify "Tagged enum payload cap is always >= $10k when breached" {
    forall x: Money<USD> in $0.00..=$1_000_000.00 {
        extract_fine(compute_fine(x, true)) >= $10_000.00
    }
}

verify "Map insert satisfies get_or and contains_key" {
    forall m: Map<String, Bool>, k: String {
        get_or(insert(m, k, true), k, false) && k in insert(m, k, true)
    }
}

verify "72 hours equals 3 days in Date and Duration arithmetic" {
    forall d: Date {
        d + 72.hours == d + 3.days && 72.hours == 3.days
    }
}

verify "2-hop fixpoint reachability proves transit chain" {
    forall mid: String {
        reaches("A", "C", [Hop { src: "A", dst: mid }, Hop { src: mid, dst: "C" }])
    }
}

verify "False fixpoint claim yields concrete counterexample" {
    forall dst: String {
        !reaches("A", dst, [Hop { src: "A", dst: "B" }, Hop { src: "B", dst: "C" }])
    }
}
"#;
        let prog = check_program(&parse_source(src, "phase6_smt.law").unwrap()).unwrap();
        let rep = verify_program(&prog);
        assert_eq!(rep.results[0].outcome, VerifyOutcome::Proved);
        assert_eq!(rep.results[1].outcome, VerifyOutcome::Proved);
        assert!(
            rep.results[1].summary.contains("bounded list verification"),
            "Map verification must state honest bounded caveat, got: {}",
            rep.results[1].summary
        );
        assert_eq!(rep.results[2].outcome, VerifyOutcome::Proved);
        assert_eq!(rep.results[3].outcome, VerifyOutcome::Proved);
        assert!(
            rep.results[3]
                .summary
                .contains("bounded fixpoint unrolling"),
            "fixpoint verification must state honest bounded unrolling caveat, got: {}",
            rep.results[3].summary
        );
        assert_eq!(rep.results[4].outcome, VerifyOutcome::CounterexampleFound);
        assert!(rep.results[4].counterexample.is_some());
    }

    #[test]
    fn explain_rule_synthesizes_minimal_challenge_paths_and_formats_date_counterexamples() {
        let src = r#"
authority Statute(Federal);
domain SocialSecurity;

pure rule ssdi_insured_status(
    quarters_total: Int,
    quarters_in_last_40: Int,
    age: Int,
    is_statutorily_blind: Bool,
) -> Bool {
    let fully_insured = quarters_total >= 40;
    let recent_ok = if is_statutorily_blind {
        true
    } else if age < 31 {
        quarters_in_last_40 >= 6
    } else {
        quarters_in_last_40 >= 20
    };
    fully_insured && recent_ok
}

pure rule phasedown(d: Date) -> Int {
    if d < 2030-01-01 { 1 } else { 0 }
}

pure rule early_repeal(d: Date) -> Int {
    if d >= 2029-01-01 { 0 } else { 5 }
}

verify "2029 contradiction yields ISO date counterexample" {
    forall d: Date where d >= 2029-01-01 && d < 2030-01-01 {
        phasedown(d) == early_repeal(d)
    }
}
"#;
        let prog = check_program(&parse_source(src, "ssdi_explain.law").unwrap()).unwrap();

        // 1. Date counterexample formats as ISO YYYY-MM-DD (2029-...)
        let vrep = verify_program(&prog);
        assert_eq!(vrep.results[0].outcome, VerifyOutcome::CounterexampleFound);
        let ce_date = vrep.results[0]
            .counterexample
            .as_ref()
            .unwrap()
            .get("d")
            .unwrap();
        assert!(
            ce_date.starts_with("2029-"),
            "expected ISO 2029-MM-DD counterexample, got: {ce_date}"
        );

        // 2. Plain-language explain discovers all 3 single-factor challenge paths
        let inputs = serde_json::json!({
            "quarters_total": 40,
            "quarters_in_last_40": 15,
            "age": 45,
            "is_statutorily_blind": false
        })
        .as_object()
        .unwrap()
        .clone();
        let erep = explain_rule(
            &prog,
            "ssdi_insured_status",
            &inputs,
            juris_eval::EvalOptions::default(),
            None,
        )
        .unwrap();
        assert_eq!(erep.outcome_kind, "Determined");
        assert!(erep.deterministic);
        assert_eq!(erep.flip_target.as_deref(), Some("true"));
        assert!(
            erep.challenge_paths
                .iter()
                .any(|p| p.scope == "is_statutorily_blind"),
            "expected blind exemption challenge path: {:?}",
            erep.challenge_paths
        );
        assert!(
            erep.challenge_paths
                .iter()
                .any(|p| p.scope == "quarters_in_last_40"),
            "expected recent-work threshold challenge path: {:?}",
            erep.challenge_paths
        );
        let memo = erep.render_plain_language();
        assert!(memo.contains("How to Challenge or Change This Outcome"));
    }

    #[test]
    fn z3_hunt_detects_dead_branches_vacuous_guards_shadowed_discretion_cliffs_emtr_and_splitting()
    {
        let src = r#"
enum Tier { Low, High }

// H001 (dead else-branch) + H002 (vacuous require guard on bounded input)
pure rule dead_and_vacuous(x: Money<USD> in $100.00..=$1_000.00) -> Money<USD> {
    require x >= $50.00 else return $0.00;
    if x < $10.00 {
        $999.00
    } else {
        x * 10%
    }
}

// H001 (unreachable match arm after wildcard)
pure rule dead_match(t: Tier) -> Int {
    match t {
        Tier::Low => 1,
        _ => 2,
        Tier::High => 3,
    }
}

// H003 (shadowed safe_harbor) + H004 (100% covered discretionary block)
rule shadowed_discretion(area: SqFt) -> Bool ! Discretionary<ZoningBoard> {
    discretionary("BMC § 10") adjudicator ZoningBoard returns Bool {
        safe_harbor "Under 1000" when area <= 1000.sqft => true;
        safe_harbor "Subsumed Under 500" when area <= 500.sqft => true;
        safe_harbor "Over 1000" when area > 1000.sqft => false;
        ask("Unreachable variance?")
    }
}

// H005 (Benefit Cliff: loses $5,000 on +$1) + H007 (Splitting Arbitrage)
pure rule subsidy_cliff(income: Money<USD>) -> Money<USD> {
    if income <= $50_000.00 { $5_000.00 } else { $0.00 }
}

// H006 (Extreme Marginal Tax Spike: +$4,000 surtax notch on +$1) + H007 (Super-additive splitting)
pure rule surtax_notch(income: Money<USD>) -> Money<USD> {
    if income > $100_000.00 { income * 20% + $4_000.00 } else { income * 10% }
}

// Clean linear proportional rule: 0 findings!
pure rule clean_flat_tax(income: Money<USD>) -> Money<USD> {
    income * 15%
}

// Clean multi-argument affine rule: 0 findings (4-point Cauchy check ignores unrelated constant offset)!
pure rule clean_multi_arg_linear(income: Money<USD>, flat_fee: Money<USD>) -> Money<USD> {
    income * 10% + flat_fee
}
"#;
        let prog = check_program(&parse_source(src, "hunt_suite.law").unwrap()).unwrap();
        let report = hunt_program(&prog, &HuntOptions::default());

        let has = |rule: &str, kind: HuntFindingKind| {
            report
                .findings
                .iter()
                .any(|f| f.rule_name == rule && f.kind == kind)
        };

        assert!(
            has("dead_and_vacuous", HuntFindingKind::VacuousCondition),
            "expected H002 VacuousCondition on dead_and_vacuous: {:?}",
            report.findings
        );
        assert!(
            has("dead_and_vacuous", HuntFindingKind::DeadBranch),
            "expected H001 DeadBranch on dead_and_vacuous: {:?}",
            report.findings
        );
        assert!(
            has("dead_match", HuntFindingKind::DeadBranch),
            "expected H001 DeadBranch on dead_match: {:?}",
            report.findings
        );
        assert!(
            has("shadowed_discretion", HuntFindingKind::ShadowedSafeHarbor),
            "expected H003 ShadowedSafeHarbor: {:?}",
            report.findings
        );
        assert!(
            has(
                "shadowed_discretion",
                HuntFindingKind::ShadowedDiscretionary
            ),
            "expected H004 ShadowedDiscretionary: {:?}",
            report.findings
        );
        assert!(
            has(
                "subsidy_cliff",
                HuntFindingKind::BenefitCliffOrNonMonotonicity
            ),
            "expected H005 BenefitCliff on subsidy_cliff: {:?}",
            report.findings
        );
        assert!(
            has("subsidy_cliff", HuntFindingKind::SplittingArbitrage),
            "expected H007 SplittingArbitrage on subsidy_cliff: {:?}",
            report.findings
        );
        assert!(
            has("surtax_notch", HuntFindingKind::ExtremeMarginalRate),
            "expected H006 ExtremeMarginalRate on surtax_notch: {:?}",
            report.findings
        );
        assert!(
            has("surtax_notch", HuntFindingKind::SplittingArbitrage),
            "expected H007 SplittingArbitrage on surtax_notch: {:?}",
            report.findings
        );
        assert!(
            !report
                .findings
                .iter()
                .any(|f| f.rule_name == "clean_flat_tax" || f.rule_name == "clean_multi_arg_linear"),
            "clean affine/proportional rules must yield 0 findings: {:?}",
            report.findings
        );
    }

    #[test]
    fn z3_verifies_circuit_split_synthesis_harmonization_and_zombie_precedent() {
        let split_src = r#"
holding old_scotus court SupremeCourt decided 1984-06-25;
holding new_scotus court SupremeCourt decided 2024-06-28 overrules old_scotus;
holding zombie_trial court Trial(SDNY) decided 2025-01-01 follows old_scotus;

holding ca2_test
  court Appellate(CA2)
  decided 2024-09-01
  interprets "IRC §162(a)"
  (x: Money<USD>, remote: Bool) -> Bool
{
    !remote && x <= $10_000.00
}

holding ca9_test
  court Appellate(CA9)
  decided 2024-10-01
  interprets "IRC §162(a)"
  (x: Money<USD>, remote: Bool) -> Bool
{
    x <= $20_000.00
}

verify "Detect zombie precedent" { no_zombie_precedent }
verify "Synthesize circuit split witness" { no_circuit_split on "IRC §162(a)" }
"#;
        let prog = check_program(&parse_source(split_src, "split.law").unwrap()).unwrap();
        let rep = verify_program(&prog);
        assert_eq!(rep.failed, 2);
        assert_eq!(rep.results[0].outcome, VerifyOutcome::FailedStatic);
        assert!(
            rep.results[0]
                .counterexample
                .as_ref()
                .unwrap()
                .contains_key("holding::zombie_trial")
        );
        assert_eq!(rep.results[1].outcome, VerifyOutcome::CounterexampleFound);
        let ce = rep.results[1].counterexample.as_ref().unwrap();
        assert!(ce.contains_key("ruling[CA2]"));
        assert!(ce.contains_key("ruling[CA9]"));
        assert_ne!(ce.get("ruling[CA2]"), ce.get("ruling[CA9]"));

        // Clean harmonized circuits -> both properties PROVED!
        let clean_src = r#"
holding old_scotus court SupremeCourt decided 1984-06-25;
holding new_scotus court SupremeCourt decided 2024-06-28 overrules old_scotus;

holding ca2_clean
  court Appellate(CA2)
  decided 2025-01-01
  interprets "IRC §162(a)"
  follows new_scotus
  (x: Money<USD>, ok: Bool) -> Bool
{
    ok && x <= $10_000.00
}

holding ca9_clean
  court Appellate(CA9)
  decided 2025-01-15
  interprets "IRC §162(a)"
  follows new_scotus
  (x: Money<USD>, ok: Bool) -> Bool
{
    if x > $10_000.00 { false } else { ok }
}

verify "Zero zombies" { no_zombie_precedent }
verify "Harmonized circuits" { no_circuit_split on "IRC §162(a)" }
"#;
        let cprog = check_program(&parse_source(clean_src, "clean_split.law").unwrap()).unwrap();
        let crep = verify_program(&cprog);
        assert!(crep.all_passed(), "expected all passed, got: {crep:?}");
        assert_eq!(crep.proved, 2);
    }

    #[test]
    fn z3_verifies_list_and_map_indexing_including_filtered_lists() {
        let src = r#"
pure rule first_qualifying(xs: List<Int>) -> Int {
    let qualifying = filter(xs, |x| x >= 10);
    if len(qualifying) > 0 { qualifying[0] } else { 0 }
}

pure rule bracket_code(tier: String) -> Int {
    let rates = map { "low" => 10, "mid" => 20, "high" => 35 };
    if contains_key(rates, tier) { rates[tier] } else { 0 }
}

verify "Filtered first element is always 0 or >= 10" {
    forall xs: List<Int>
    where len(xs) <= 3 {
        first_qualifying(xs) == 0 || first_qualifying(xs) >= 10
    }
}

verify "Map literal Int indexing never exceeds 35" {
    forall tier: String {
        bracket_code(tier) >= 0 && bracket_code(tier) <= 35
    }
}

verify "False claim on map indexing is refuted" {
    forall tier: String {
        bracket_code(tier) <= 20
    }
}
"#;
        let prog = check_program(&parse_source(src, "indexing.law").unwrap()).unwrap();
        let rep = verify_program(&prog);
        assert_eq!(rep.results.len(), 3);
        assert_eq!(
            rep.results[0].outcome,
            VerifyOutcome::Proved,
            "filtered list indexing failed: {:?}",
            rep.results[0]
        );
        assert_eq!(
            rep.results[1].outcome,
            VerifyOutcome::Proved,
            "map literal indexing failed: {:?}",
            rep.results[1]
        );
        assert_eq!(
            rep.results[2].outcome,
            VerifyOutcome::CounterexampleFound,
            "expected counterexample for tier=\"high\": {:?}",
            rep.results[2]
        );
    }

    #[test]
    fn precedent_aware_diff_detects_overrules_zombies_and_circuit_splits() {
        let before_src = r#"
holding chevron court SupremeCourt decided 1984-06-25;
holding old_reg_holding court Trial(SDNY) decided 2020-01-01 follows chevron;
holding ca2_clean court Appellate(CA2) decided 2023-01-01 interprets "IRC §162" (x: Int) -> Bool { x >= 10 }
holding ca9_clean court Appellate(CA9) decided 2023-02-01 interprets "IRC §162" (x: Int) -> Bool { x >= 10 }
"#;
        let after_src = r#"
holding chevron court SupremeCourt decided 1984-06-25;
holding loper_bright court SupremeCourt decided 2024-06-28 overrules chevron;
holding old_reg_holding court Trial(SDNY) decided 2020-01-01 follows chevron;
holding ca2_clean court Appellate(CA2) decided 2023-01-01 interprets "IRC §162" (x: Int) -> Bool { x >= 10 }
holding ca9_clean court Appellate(CA9) decided 2024-09-01 interprets "IRC §162" (x: Int) -> Bool { x >= 25 }
"#;
        let before = check_program(&parse_source(before_src, "before.law").unwrap()).unwrap();
        let after = check_program(&parse_source(after_src, "after.law").unwrap()).unwrap();

        let report = diff_programs(&before, &after, &DiffOptions::default());
        assert_eq!(report.precedent_delta.added_holdings, vec!["loper_bright"]);
        assert_eq!(report.precedent_delta.newly_overruled.len(), 1);
        assert!(report.precedent_delta.newly_overruled[0].contains("chevron"));
        assert_eq!(report.precedent_delta.newly_introduced_zombies.len(), 1);
        assert!(report.precedent_delta.newly_introduced_zombies[0].contains("old_reg_holding"));
        assert_eq!(report.precedent_delta.new_circuit_splits.len(), 1);
        assert!(report.precedent_delta.new_circuit_splits[0].contains("Z3-proved split"));

        let pretty = report.render_pretty();
        assert!(pretty.contains("5. Judicial Precedent & Circuit-Split Delta:"));
        assert!(pretty.contains("[NEWLY OVERRULED]"));
        assert!(pretty.contains("[NEW ZOMBIE PRECEDENT]"));
        assert!(pretty.contains("[NEW CIRCUIT SPLIT]"));

        // Reverse diff confirms resolution tracking
        let rev = diff_programs(&after, &before, &DiffOptions::default());
        assert_eq!(rev.precedent_delta.resolved_zombies.len(), 1);
        assert_eq!(rev.precedent_delta.resolved_circuit_splits.len(), 1);
    }

    #[test]
    fn z3_rejects_false_relational_discretionary_equality_and_preserves_reflexivity() {
        let src = r#"
adjudicator Court;

rule agency_permit(income: Money<USD> in $0.00..=$1_000_000.00) -> Bool ! Discretionary<Court> {
    discretionary("Permit Discretion")
        adjudicator Court
        returns Bool
        factors ["public interest"]
    {
        ask("Grant permit?")
    }
}

verify "False relational equality across distinct applicants" {
    forall a: Money<USD> in $0.00..=$1_000_000.00, b: Money<USD> in $0.00..=$1_000_000.00 {
        agency_permit(a) == agency_permit(b)
    }
}

verify "Reflexive equality on identical input still holds" {
    forall x: Money<USD> in $0.00..=$1_000_000.00 {
        agency_permit(x) == agency_permit(x)
    }
}
"#;
        let prog = check_program(&parse_source(src, "disc_uf.law").unwrap()).unwrap();
        let rep = verify_program(&prog);
        assert_eq!(
            rep.results[0].outcome,
            VerifyOutcome::CounterexampleFound,
            "Z3 MUST find counterexample for distinct applicants on discretionary rule: {:?}",
            rep.results[0]
        );
        assert_eq!(
            rep.results[1].outcome,
            VerifyOutcome::Proved,
            "Z3 should preserve congruence on identical arguments: {:?}",
            rep.results[1]
        );
    }

    #[test]
    fn z3_preemption_sound_checks_wider_lower_parameter_bounds() {
        let src = r#"
authority Statute(Federal) ceiling;
pure rule fed_cap(x: Int in 1..=5) -> Int {
    10
}

authority Statute(State:CA);
pure rule state_cap(x: Int in 1..=10) -> Int overrides fed_cap {
    if x <= 5 { 8 } else { 20 }
}

verify "Ceiling respected across full domain" { preemption_sound }
"#;
        let prog = check_program(&parse_source(src, "widen_preempt.law").unwrap()).unwrap();
        let rep = verify_program(&prog);
        assert_eq!(
            rep.results[0].outcome,
            VerifyOutcome::CounterexampleFound,
            "Z3 preemption_sound MUST widen parameter bounds to catch x > 5 violation: {:?}",
            rep.results[0]
        );
    }

    #[test]
    fn z3_verifies_business_day_rollover_counting_and_holiday_divergence() {
        let src = r#"
calendar OregonAgency extends USFederal {
    observed: NearestWeekday;
    holidays: [nth_weekday(11, Thursday, 4) + 1];
    exclude: [nth_weekday(10, Monday, 2)];
}

verify "USFederal rollover always lands on a business day >= d in 2026" {
    forall d: Date in 2026-01-01..=2026-12-31 {
        next_business_day(d, USFederal) >= d
        && is_business_day(next_business_day(d, USFederal), USFederal)
        && prev_business_day(d, USFederal) <= d
        && is_business_day(prev_business_day(d, USFederal), USFederal)
    }
}

verify "OregonAgency +5 business days round-trips via business_days_between in 2026" {
    forall d: Date in 2026-01-01..=2026-12-31 where is_business_day(d, OregonAgency) {
        business_days_between(d, add_business_days(d, 5, OregonAgency), OregonAgency) == 5
    }
}

verify "False claim: USFederal and USBanking agree on July 1-6, 2026" {
    forall d: Date in 2026-07-01..=2026-07-06 {
        is_business_day(d, USFederal) == is_business_day(d, USBanking)
    }
}

verify "Unbounded Date rollover reports bounded calendar horizon caveat" {
    forall d: Date {
        next_business_day(d, USFederal) >= d
    }
}
"#;
        let prog = check_program(&parse_source(src, "z3_bdays.law").unwrap()).unwrap();
        let rep = verify_program(&prog);
        assert_eq!(rep.results.len(), 4);
        assert_eq!(
            rep.results[0].outcome,
            VerifyOutcome::Proved,
            "expected USFederal rollover proved: {:?}",
            rep.results[0]
        );
        assert!(
            !rep.results[0].summary.contains("bounded calendar horizon"),
            "bounded Date in 2026 should have zero calendar-horizon caveat: {}",
            rep.results[0].summary
        );
        assert_eq!(
            rep.results[1].outcome,
            VerifyOutcome::Proved,
            "expected OregonAgency +5 round-trip proved: {:?}",
            rep.results[1]
        );
        assert_eq!(
            rep.results[2].outcome,
            VerifyOutcome::CounterexampleFound,
            "expected Z3 to catch 2026-07-03 USFederal vs USBanking divergence: {:?}",
            rep.results[2]
        );
        assert_eq!(
            rep.results[2]
                .counterexample
                .as_ref()
                .and_then(|ce| ce.get("d"))
                .map(String::as_str),
            Some("2026-07-03"),
            "expected counterexample date 2026-07-03: {:?}",
            rep.results[2].counterexample
        );
        assert_eq!(
            rep.results[3].outcome,
            VerifyOutcome::Proved,
            "expected unbounded rollover >= d proved: {:?}",
            rep.results[3]
        );
        assert!(
            rep.results[3].summary.contains("bounded calendar horizon"),
            "unbounded Date holiday query must surface honest bounded-horizon caveat: {}",
            rep.results[3].summary
        );
    }
}
