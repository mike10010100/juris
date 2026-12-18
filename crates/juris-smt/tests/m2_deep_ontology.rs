#![allow(clippy::unwrap_used, clippy::expect_used)]

use juris_core::{analyze_delegation_cascade, check_program, load_and_check_path};
use juris_eval::run_tests;
use juris_smt::{
    ExposureOptions, ExposureStatus, OptimizeOutcome, VerifyOutcome, analyze_exposure,
    verify_program,
};
use juris_syntax::parse_source;
use std::path::Path;

#[test]
fn showcase_13_checks_verifies_tests_exposes_and_cascades() {
    let manifest_dir = Path::new(env!("CARGO_MANIFEST_DIR"));
    let showcase = manifest_dir
        .join("../../examples/13_preemption_ambiguity_and_hohfeldian/preemption_ambiguity_delegation.law.md");
    let ws = load_and_check_path(&showcase).expect("showcase 13 should check cleanly");

    // 1. All in-file tests pass
    let test_reports = run_tests(&ws.program);
    assert!(!test_reports.is_empty());
    for tr in &test_reports {
        assert!(tr.passed, "test `{}` failed: {:?}", tr.name, tr.error);
    }

    // 2. All formal verify properties pass (including Z3 `preemption_sound`, `no_zombie_precedent`, `deontic_consistent`)
    let vrep = verify_program(&ws.program);
    assert!(
        vrep.all_passed(),
        "expected all Showcase 13 verify properties to pass:\n{}",
        vrep.render_pretty()
    );

    // 3. Z3 ambiguity exposure quantifies FDCPA statutory damages cap divergence (`$999,000.00`)
    let erep = analyze_exposure(&ws.program, &ExposureOptions::default());
    assert!(
        erep.divergent_pairs >= 1,
        "expected divergent FDCPA pair:\n{}",
        erep.render_pretty()
    );
    let fdcpa_pair = erep
        .pairs
        .iter()
        .find(|p| {
            p.target == "fdcpa_statutory_damages_cap"
                && ((p.interp_a.name == "fdcpa_per_action"
                    && p.interp_b.name == "fdcpa_per_violation")
                    || (p.interp_a.name == "fdcpa_per_violation"
                        && p.interp_b.name == "fdcpa_per_action"))
        })
        .expect("FDCPA per-action vs per-violation pair present");
    assert_eq!(fdcpa_pair.status, ExposureStatus::Divergent);
    assert!(fdcpa_pair.divergence_witness.is_some());
    let max_b = fdcpa_pair
        .max_b_over_a
        .as_ref()
        .or(fdcpa_pair.max_a_over_b.as_ref())
        .expect("numeric exposure solved");
    let max_a = fdcpa_pair
        .max_a_over_b
        .as_ref()
        .expect("numeric exposure solved");
    assert_eq!(max_a.outcome, OptimizeOutcome::Optimal);
    let max_delta_a = max_a.max_delta.as_deref().unwrap_or("");
    let max_delta_b = max_b.max_delta.as_deref().unwrap_or("");
    assert!(
        max_delta_a.contains("999000") || max_delta_b.contains("999000"),
        "expected $999,000 max FDCPA cap exposure, got a={max_delta_a:?}, b={max_delta_b:?}"
    );

    // 4. Transitive delegation cascade traces multi-hop vacatur from CleanAirActDelegation::emissions_rulemaking
    let cascade = analyze_delegation_cascade(
        &ws.program,
        &["CleanAirActDelegation::emissions_rulemaking".to_string()],
    );
    assert_eq!(cascade.unknown_roots.len(), 0);
    assert_eq!(
        cascade.total_invalidated,
        4,
        "expected 4 invalidated/mooted downstream provisions (EPA rule, delegated SIP, EPA reading, and challenger reading of the vacated rule):\n{}",
        cascade.render_pretty()
    );
    let names: Vec<&str> = cascade.impacts.iter().map(|i| i.name.as_str()).collect();
    assert!(names.contains(&"epa_carbon_standard"));
    assert!(names.contains(&"state_sip_111d_plan"));
    assert!(names.contains(&"epa_broad_emissions"));
    assert!(names.contains(&"epa_narrow_textualist_emissions"));
}

#[test]
fn three_d_preemption_rejects_field_violation_and_catches_floor_ceiling_counterexamples() {
    // 1. Field preemption (`E0304`) statically rejects lower-authority rule in occupied domain
    let field_violation = r"
domain NuclearSafety;
authority Statute(Federal) field;
pure rule fed_nuclear(mw: Int) -> Bool { mw > 0 }

authority Statute(State:CA);
pure rule ca_nuclear(mw: Int) -> Bool { mw > 10 }
";
    let errs = check_program(&parse_source(field_violation, "field.law").unwrap()).unwrap_err();
    assert!(
        errs.iter()
            .any(|e| e.code == "E0304" && !e.related.is_empty()),
        "expected E0304 with RelatedSpan, got: {errs:?}"
    );

    // 2. Ceiling repeal rejected statically with `E0305`
    let ceiling_repeal = r"
authority Statute(Federal) ceiling;
pure rule fed_cap(x: Money<USD>) -> Money<USD> { $500.00 }

authority Statute(State:TX);
repeals fed_cap;
";
    let errs2 = check_program(&parse_source(ceiling_repeal, "ceil_rep.law").unwrap()).unwrap_err();
    assert!(
        errs2.iter().any(|e| e.code == "E0305"),
        "expected E0305 on lower-tier repeal of ceiling rule, got: {errs2:?}"
    );

    // 3. Floor violation caught by Z3 `preemption_sound` with concrete counterexample
    let bad_floor = r#"
authority Statute(Federal) floor;
pure rule min_wage(tipped: Bool) -> Money<USD> { if tipped { $2.13 } else { $7.25 } }

authority Statute(State:WY);
pure rule wy_wage(tipped: Bool) -> Money<USD> overrides min_wage { $5.15 }

verify "State wage respects federal floor" { preemption_sound }
"#;
    let checked = check_program(&parse_source(bad_floor, "bad_floor.law").unwrap()).unwrap();
    let vrep = verify_program(&checked);
    assert_eq!(vrep.results.len(), 1);
    assert_eq!(
        vrep.results[0].outcome,
        VerifyOutcome::CounterexampleFound,
        "expected Z3 counterexample for floor violation: {}",
        vrep.render_pretty()
    );

    // 4. Ceiling violation caught by Z3 `preemption_sound` with concrete counterexample
    let bad_ceiling = r#"
authority Statute(Federal) ceiling;
pure rule fee_cap(loan: Money<USD> in $0.00..=$100_000.00) -> Money<USD> { $500.00 }

authority Statute(State:FL);
pure rule fl_fee(loan: Money<USD> in $0.00..=$100_000.00) -> Money<USD> overrides fee_cap { loan * 2% }

verify "State fee respects federal ceiling" { preemption_sound on fee_cap }
"#;
    let checked_ceil = check_program(&parse_source(bad_ceiling, "bad_ceil.law").unwrap()).unwrap();
    let vrep_ceil = verify_program(&checked_ceil);
    assert_eq!(vrep_ceil.results.len(), 1);
    assert_eq!(
        vrep_ceil.results[0].outcome,
        VerifyOutcome::CounterexampleFound,
        "expected Z3 counterexample for ceiling violation: {}",
        vrep_ceil.render_pretty()
    );
}

#[test]
fn hohfeldian_immunity_rejects_lower_power_and_detects_delegation_errors() {
    // 1. Lower-authority `power` violating higher-authority `immunity` emits `E0306`
    let imm_violation = r"
party Citizen, Agency;

authority Constitution non_derogable;
deontic BillOfRights(c: Party) {
    immunity fourth_amendment:
        bearer c
        immune_from WarrantlessSearch
}

authority Regulation(Federal:DHS);
deontic AgencyDirective(a: Party, c: Party) {
    power warrantless_power:
        bearer a
        beneficiary c
        delegates WarrantlessSearch
}
";
    let errs = check_program(&parse_source(imm_violation, "imm.law").unwrap()).unwrap_err();
    assert!(
        errs.iter()
            .any(|e| e.code == "E0306" && !e.related.is_empty()),
        "expected E0306 with RelatedSpan, got: {errs:?}"
    );

    // 2. Unknown internal `delegated_by` target emits `E0307`
    let bad_deleg = r"
authority Regulation(Federal:EPA);
pure rule orphan_reg(x: Int) -> Int delegated_by NonExistentStatute::missing_power { x }
";
    let errs_deleg = check_program(&parse_source(bad_deleg, "deleg.law").unwrap()).unwrap_err();
    assert!(
        errs_deleg.iter().any(|e| e.code == "E0307"),
        "expected E0307, got: {errs_deleg:?}"
    );

    // 3. Equivalent interpretations proved `Equivalent` by Z3
    let equiv_src = r#"
interpretation reading_a of linear_fee by "Agency" (x: Int in 0..=1000) -> Int {
    (x + 10) * 2
}
interpretation reading_b of linear_fee by "Challenger" (x: Int in 0..=1000) -> Int {
    2 * x + 20
}
"#;
    let checked_eq = check_program(&parse_source(equiv_src, "equiv.law").unwrap()).unwrap();
    let erep = analyze_exposure(&checked_eq, &ExposureOptions::default());
    assert_eq!(erep.pairs_analyzed, 1);
    assert_eq!(erep.equivalent_pairs, 1);
    assert_eq!(erep.pairs[0].status, ExposureStatus::Equivalent);
}
