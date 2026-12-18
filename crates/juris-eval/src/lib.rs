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

//! # `juris-eval`: Kleene 3-Valued Evaluator, Oracles, Fixpoints & Deontic Simulator
//!
//! Executes checked `juris` programs with:
//! - Strong Kleene 3-valued partial-information evaluation (`Known`, `Unknown`, `NeedsAdjudication`)
//! - Deterministic `safe_harbor` bypasses and bounded judicial/agency `OracleMap` validation
//! - Bounded monotonic Jacobi `fixpoint` iteration for cyclic ownership attribution
//! - Event-driven deontic contract timeline simulation with `on_breach` cascades
//!
//! ## Example
//!
//! ```rust
//! use juris_core::check_program;
//! use juris_eval::{EvalOptions, EvalVal, Value, eval_rule};
//! use juris_syntax::parse_source;
//!
//! let src = "pure rule eligible(age: Int, felony: Bool) -> Bool { age >= 18 && !felony }";
//! let checked = check_program(&parse_source(src, "e.law").expect("parse")).expect("check");
//! let out = eval_rule(
//!     &checked,
//!     "eligible",
//!     vec![EvalVal::known(Value::Int(16)), EvalVal::unknown_fact("felony")],
//!     EvalOptions::default(),
//! ).expect("eval");
//! assert_eq!(out.result, EvalVal::known(Value::Bool(false)));
//! ```

/// Event-driven deontic state machine simulator and normative consistency analyzer.
pub mod deontic;
/// Kleene 3-valued rule interpreter, bitemporal resolver, fixpoints, and test runner.
pub mod eval;
/// Kleene 3-valued minimal-fact adaptive intake solver (`next_questions`).
pub mod intake;
/// Pluggable judicial/agency Oracle map and statutory return-bound validator.
pub mod oracle;
/// Auditable legal justification and statutory citation proof trace.
pub mod trace;
/// Runtime values, 3-valued `EvalVal`, and JSON decoding.
pub mod value;

pub use deontic::{
    DeonticConsistencyIssue, DeonticSimulationResult, TimelineEvent, check_deontic_consistency,
    simulate_deontic,
};
pub use eval::{
    EvalError, EvalOptions, EvalOutput, TestReport, eval_rule, eval_rule_from_json, run_tests,
};
pub use intake::{IntakeQuestion, IntakeResult, IntakeStatus, next_questions, rule_input_schema};
pub use oracle::{OracleMap, OracleRuling};
pub use trace::{ProofTrace, TraceEntry, TraceKind};
pub use value::{AdjudicationRequest, EvalVal, Value};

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
    use juris_core::decimal::ExactDecimal;
    use juris_syntax::ast::DateValue;
    use juris_syntax::parse_source;

    #[test]
    fn evaluates_safe_harbor_purely_and_suspends_when_discretionary() {
        let src = r#"
authority Statute(Federal);
domain Tax;

enum Category { Payroll, Entertainment }

struct Expense {
    amount: Money<USD>,
    category: Category,
}

rule deductible(exp: Expense) -> Money<USD> ! Discretionary<TaxCourt> {
    let ok = discretionary("IRC §162(a)")
        adjudicator TaxCourt
        returns Bool
        factors ["customary in trade", "helpful and appropriate"]
    {
        safe_harbor "Payroll" when exp.category == Category::Payroll && exp.amount <= $250_000.00 => true;
        ask("Is this expense ordinary and necessary?")
    };
    if ok { exp.amount } else { $0.00 }
}

test "Payroll hits safe harbor purely" {
    let r = deductible(Expense { amount: $80_000.00, category: Category::Payroll });
    assert_pure(r);
    assert_eq(r, $80_000.00);
}

test "Entertainment suspends for TaxCourt without oracle" {
    let r = deductible(Expense { amount: $12_000.00, category: Category::Entertainment });
    assert_needs_adjudication(r);
}

test "TaxCourt oracle resolves Entertainment" {
    let r = with_oracle("IRC §162(a)", false, || {
        deductible(Expense { amount: $12_000.00, category: Category::Entertainment })
    });
    assert_eq(r, $0.00);
}
"#;
        let prog = parse_source(src, "tax162.law").unwrap();
        let checked = check_program(&prog).unwrap();
        let reports = run_tests(&checked);
        assert_eq!(reports.len(), 3);
        for rep in &reports {
            assert!(rep.passed, "test `{}` failed: {:?}", rep.name, rep.error);
        }
    }

    #[test]
    fn enforces_bounded_discretionary_oracle_contract() {
        let src = r#"
rule civil_penalty(severity: Int) -> Money<USD> ! Discretionary<Judge> {
    discretionary("Stat §99")
        adjudicator Judge
        returns Money<USD> in $0.00..=$10_000.00
    {
        ask("Set statutory fine")
    }
}
"#;
        let prog = parse_source(src, "bounds.law").unwrap();
        let checked = check_program(&prog).unwrap();

        let mut bad_oracles = OracleMap::new();
        bad_oracles.insert(
            "Stat §99",
            Value::Money {
                currency: "USD".to_string(),
                amount: ExactDecimal::parse("50000.00").unwrap(),
            },
            None,
        );
        let err = eval_rule(
            &checked,
            "civil_penalty",
            vec![EvalVal::known(Value::Int(5))],
            EvalOptions {
                oracles: bad_oracles,
                ..Default::default()
            },
        )
        .expect_err("oracle exceeding statutory cap must be rejected");
        assert!(matches!(err, EvalError::OracleBoundsViolation(_)));
    }

    #[test]
    fn kleene_three_valued_logic_prunes_irrelevant_unknowns() {
        let src = r#"
rule eligible(age: Int, has_felony: Bool, residency_years: Int) -> Bool {
    age >= 18 && !has_felony && residency_years >= 2
}
"#;
        let prog = parse_source(src, "kleene.law").unwrap();
        let checked = check_program(&prog).unwrap();

        // age = 15 makes whole conjunction false even though residency_years is Unknown!
        let out = eval_rule(
            &checked,
            "eligible",
            vec![
                EvalVal::known(Value::Int(15)),
                EvalVal::unknown_fact("has_felony"),
                EvalVal::unknown_fact("residency_years"),
            ],
            EvalOptions::default(),
        )
        .unwrap();
        assert_eq!(out.result, EvalVal::known(Value::Bool(false)));

        // age = 25, has_felony = false, residency_years = Unknown -> reports ONLY residency_years!
        let out2 = eval_rule(
            &checked,
            "eligible",
            vec![
                EvalVal::known(Value::Int(25)),
                EvalVal::known(Value::Bool(false)),
                EvalVal::unknown_fact("residency_years"),
            ],
            EvalOptions::default(),
        )
        .unwrap();
        match out2.result {
            EvalVal::Unknown { missing_facts } => {
                assert_eq!(missing_facts.len(), 1);
                assert!(missing_facts.contains("residency_years"));
            }
            other => panic!("expected Unknown(residency_years), got {other}"),
        }
    }

    #[test]
    fn cyclic_corporate_ownership_fixpoint_converges() {
        let src = r#"
struct Edge {
    from: String,
    to: String,
    share: Percent,
}

fixpoint effective_ownership(owner: String, target: String, edges: List<Edge>) -> Percent
  max_iters 100
  tolerance 0.0001
{
    let direct = sum(filter(edges, |e| e.from == owner && e.to == target), |e| e.share);
    let indirect = sum(filter(edges, |e| e.from == owner && e.to != target), |e| {
        e.share * effective_ownership(e.to, target, edges)
    });
    min(100%, direct + indirect)
}
"#;
        let prog = parse_source(src, "cycle.law").unwrap();
        let checked = check_program(&prog).unwrap();

        // Cycle: A -> B (50%), B -> C (50%), C -> B (20%)
        // Wait: B -> C (50%) directly; also B -> C (50%) -> B (20%) -> C (50%) ...
        // Or simple cycle A <-> B with A -> B (50%), B -> A (50%), B -> Target (50%):
        // A's ownership of Target = 0.5 * B(Target); B(Target) = 0.5 + 0.5 * A(Target)
        // => B(Target) = 0.5 / (1 - 0.25) = 2/3 = 66.6667%, A(Target) = 1/3 = 33.3333%!
        let make_edge = |from: &str, to: &str, pct: &str| {
            let mut fields = std::collections::BTreeMap::new();
            fields.insert(
                "from".to_string(),
                EvalVal::known(Value::String(from.to_string())),
            );
            fields.insert(
                "to".to_string(),
                EvalVal::known(Value::String(to.to_string())),
            );
            fields.insert(
                "share".to_string(),
                EvalVal::known(Value::Percent(ExactDecimal::parse_percent(pct).unwrap())),
            );
            EvalVal::known(Value::Struct {
                name: "Edge".to_string(),
                fields,
            })
        };
        let edges = EvalVal::known(Value::List(vec![
            make_edge("A", "B", "50"),
            make_edge("B", "A", "50"),
            make_edge("B", "Target", "50"),
        ]));

        let out = eval_rule(
            &checked,
            "effective_ownership",
            vec![
                EvalVal::known(Value::String("A".to_string())),
                EvalVal::known(Value::String("Target".to_string())),
                edges,
            ],
            EvalOptions::default(),
        )
        .unwrap();

        match out.result {
            EvalVal::Known {
                value: Value::Percent(d),
                ..
            } => {
                let expected = ExactDecimal::parse("0.333333").unwrap();
                assert!(
                    (d - expected).abs() <= ExactDecimal::parse("0.0005").unwrap(),
                    "expected ~33.33%, got {d}"
                );
            }
            other => panic!("expected Percent, got {other}"),
        }
    }

    #[test]
    fn bitemporal_retroactive_amendment_and_grandfather_clause() {
        let src = r#"
authority Statute(Federal);
domain Tax;

rule energy_credit(filing_date: Date) -> Money<USD>
  effective 2023-01-01..
  enacted 2022-08-16
{
    $7_500.00
}

rule energy_credit_retro_cut(filing_date: Date) -> Money<USD>
  effective 2023-01-01..
  enacted 2024-07-01
  amends energy_credit
  grandfather_if filing_date < 2024-04-15
{
    $3_750.00
}
"#;
        let prog = parse_source(src, "retro.law").unwrap();
        let checked = check_program(&prog).unwrap();
        let event_2023 = DateValue {
            year: 2023,
            month: 6,
            day: 1,
        };

        // Before the retroactive amendment was enacted (as_of 2024-03-01): gets $7,500
        let before = eval_rule(
            &checked,
            "energy_credit",
            vec![EvalVal::known(Value::Date(DateValue {
                year: 2024,
                month: 5,
                day: 1,
            }))],
            EvalOptions {
                event_date: event_2023,
                as_of: DateValue {
                    year: 2024,
                    month: 3,
                    day: 1,
                },
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(
            before.result,
            EvalVal::known(Value::Money {
                currency: "USD".to_string(),
                amount: ExactDecimal::parse("7500.00").unwrap(),
            })
        );

        // After enactment (as_of 2024-09-01), late filer (filed 2024-05-01): gets reduced $3,750
        let after_late = eval_rule(
            &checked,
            "energy_credit",
            vec![EvalVal::known(Value::Date(DateValue {
                year: 2024,
                month: 5,
                day: 1,
            }))],
            EvalOptions {
                event_date: event_2023,
                as_of: DateValue {
                    year: 2024,
                    month: 9,
                    day: 1,
                },
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(
            after_late.result,
            EvalVal::known(Value::Money {
                currency: "USD".to_string(),
                amount: ExactDecimal::parse("3750.00").unwrap(),
            })
        );

        // After enactment (as_of 2024-09-01), early filer (filed 2024-03-10): GRANDFATHERED at $7,500!
        let after_early = eval_rule(
            &checked,
            "energy_credit",
            vec![EvalVal::known(Value::Date(DateValue {
                year: 2024,
                month: 3,
                day: 10,
            }))],
            EvalOptions {
                event_date: event_2023,
                as_of: DateValue {
                    year: 2024,
                    month: 9,
                    day: 1,
                },
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(
            after_early.result,
            EvalVal::known(Value::Money {
                currency: "USD".to_string(),
                amount: ExactDecimal::parse("7500.00").unwrap(),
            })
        );
    }

    #[test]
    fn simulates_deontic_breach_cascade_and_non_derogable_statutory_floor() {
        let src = r#"
authority Statute(State) non_derogable;
party Landlord, Tenant;

deontic housing_floor() {
    prohibition no_habitability_waiver:
        bearer Landlord
        must_not WaiveHabitability
        on_breach => remedy VoidClause + StatutoryDamages($1_000.00)
}

authority Contract;
deontic lease(tenant: Party, landlord: Party, rent: Money<USD>) {
    obligation pay_rent:
        bearer tenant
        beneficiary landlord
        must Pay(rent) within 5.days of MonthStart
        on_breach => {
            obligation late_fee:
                bearer tenant
                beneficiary landlord
                must Pay(min(rent * 5%, $75.00)) within 10.days of Breach
                on_breach => permission evict: bearer landlord may InitiateEvictionNotice
        }
}
"#;
        let prog = parse_source(src, "lease.law").unwrap();
        let checked = check_program(&prog).unwrap();

        assert!(
            check_deontic_consistency(&checked, "lease")
                .unwrap()
                .is_empty()
        );

        let mut params = std::collections::BTreeMap::new();
        params.insert(
            "tenant".to_string(),
            EvalVal::known(Value::Party("Alice".to_string())),
        );
        params.insert(
            "landlord".to_string(),
            EvalVal::known(Value::Party("Landlord".to_string())),
        );
        params.insert(
            "rent".to_string(),
            EvalVal::known(Value::Money {
                currency: "USD".to_string(),
                amount: ExactDecimal::parse("2000.00").unwrap(),
            }),
        );

        // Scenario: MonthStart on Jan 1, Alice never pays -> pay_rent breaches Jan 6 ->
        // late_fee ($75) breaches Jan 16 -> Landlord gets InitiateEvictionNotice permission!
        // Meanwhile Landlord attempts WaiveHabitability on Jan 10 -> triggers non-derogable statutory remedy!
        let events = vec![
            TimelineEvent {
                date: DateValue {
                    year: 2026,
                    month: 1,
                    day: 1,
                },
                actor: None,
                action: "MonthStart".to_string(),
                amount: None,
            },
            TimelineEvent {
                date: DateValue {
                    year: 2026,
                    month: 1,
                    day: 10,
                },
                actor: Some("Landlord".to_string()),
                action: "WaiveHabitability".to_string(),
                amount: None,
            },
        ];

        let sim = simulate_deontic(
            &checked,
            "lease",
            params,
            events,
            DateValue {
                year: 2026,
                month: 1,
                day: 20,
            },
            &EvalOptions::default(),
        )
        .unwrap();

        assert!(!sim.compliant);
        assert_eq!(sim.breaches.len(), 3); // pay_rent, WaiveHabitability, late_fee
        assert!(
            sim.active_permissions
                .iter()
                .any(|p| p.action == "InitiateEvictionNotice")
        );
        assert!(
            sim.remedies_triggered
                .iter()
                .any(|r| r.contains("VoidClause"))
        );
        assert!(
            sim.remedies_triggered
                .iter()
                .any(|r| r.contains("StatutoryDamages($1000.00)"))
        );
    }

    #[test]
    fn detects_simultaneous_must_and_must_not_deontic_contradiction() {
        let src = r#"
party Vendor;
deontic broken_contract() {
    obligation must_disclose:
        bearer Vendor
        must DiscloseSource
    prohibition ban_disclose:
        bearer Vendor
        must_not DiscloseSource
}
"#;
        let prog = parse_source(src, "broken.law").unwrap();
        let checked = check_program(&prog).unwrap();
        let issues = check_deontic_consistency(&checked, "broken_contract").unwrap();
        assert_eq!(issues.len(), 1);
        assert_eq!(issues[0].kind, "NormativeContradiction");
    }

    #[test]
    fn assert_pure_is_isolated_from_earlier_discretionary_calls_in_same_test() {
        let src = r#"
adjudicator Agency;

rule disc_rule(x: Money<USD>) -> Bool ! Discretionary<Agency> {
    require x >= $500.00 else return false;
    discretionary("REG §1")
        adjudicator Agency
        returns Bool
    {
        ask("Exempt?")
    }
}

rule stricter_rule(x: Money<USD>) -> Bool ! Discretionary<Agency> {
    require x >= $1_000.00 else return false;
    disc_rule(x)
}

test "assert_pure after assert_needs_adjudication stays isolated" {
    assert_needs_adjudication(disc_rule($750.00));
    assert_pure(stricter_rule($750.00));
    assert_eq(stricter_rule($750.00), false);
    assert_eq(150% * 4.0 + 150% * 2, 9.0);
}
"#;
        let prog = parse_source(src, "pure_isolation.law").unwrap();
        let checked = check_program(&prog).unwrap();
        let reps = run_tests(&checked);
        assert_eq!(reps.len(), 1);
        assert!(reps[0].passed, "expected pass, got: {:?}", reps[0]);
    }

    #[test]
    fn evaluates_tagged_enums_maps_hours_and_json_roundtrip() {
        let src = r#"
enum Fine {
    None,
    Assessed(Money<USD>),
}

pure rule fine_amount(f: Fine) -> Money<USD> {
    match f {
        Fine::None => $0.00,
        Fine::Assessed(amt) => amt,
    }
}

pure rule lookup_flag(m: Map<String, Bool>, k: String) -> Bool {
    get_or(m, k, false)
}

test "Tagged enums, maps, and hours duration arithmetic" {
    assert_eq(72.hours, 3.days);
    assert_eq(2026-06-01 + 72.hours, 2026-06-04);
    assert_eq(2026-06-04 - 2026-06-01, 72.hours);

    let m = map { "EU" => true, "US" => false };
    assert_eq(len(m), 2);
    assert("EU" in m);
    assert(contains_key(m, "US"));
    assert_eq(m["EU"], true);
    assert_eq(get_or(m, "JP", false), false);
    let m2 = insert(m, "US", true);
    assert_eq(get_or(m2, "US", false), true);
    assert_eq(len(m2), 2);

    let f = Fine::Assessed($12_500.00);
    assert_eq(f, Fine::Assessed($12_500.00));
    assert_eq(fine_amount(f), $12_500.00);
    assert_eq(fine_amount(Fine::None), $0.00);
}
"#;
        let prog = parse_source(src, "phase6_eval.law").unwrap();
        let checked = check_program(&prog).unwrap();
        let reps = run_tests(&checked);
        assert_eq!(reps.len(), 1);
        assert!(reps[0].passed, "expected pass, got: {:?}", reps[0]);

        // JSON decoding for tagged enum payload + Map
        let enum_val = Value::from_json_with_program(
            &checked,
            &serde_json::json!({"Assessed": "$4200.00"}),
            &juris_core::types::Ty::Enum("Fine".to_string()),
            "f",
        )
        .unwrap();
        let out = eval_rule(
            &checked,
            "fine_amount",
            vec![enum_val],
            EvalOptions::default(),
        )
        .unwrap();
        assert_eq!(
            out.result,
            EvalVal::known(Value::Money {
                currency: "USD".to_string(),
                amount: ExactDecimal::parse("4200.00").unwrap(),
            })
        );

        let map_val = Value::from_json_with_program(
            &checked,
            &serde_json::json!({"EU": true, "XX": false}),
            &juris_core::types::Ty::Map(
                Box::new(juris_core::types::Ty::String),
                Box::new(juris_core::types::Ty::Bool),
            ),
            "m",
        )
        .unwrap();
        let out2 = eval_rule(
            &checked,
            "lookup_flag",
            vec![map_val, EvalVal::known(Value::String("EU".to_string()))],
            EvalOptions::default(),
        )
        .unwrap();
        assert_eq!(out2.result, EvalVal::known(Value::Bool(true)));
    }

    #[test]
    fn evaluates_binding_precedent_by_court_and_bitemporal_overruling() {
        let src = r#"
adjudicator FederalCourt;

rule agency_review(ambiguous: Bool, reasonable: Bool, best: Bool) -> Bool ! Discretionary<FederalCourt> {
    discretionary("APA §706") adjudicator FederalCourt returns Bool {
        ask("Uphold agency?")
    }
}

holding chevron
  court SupremeCourt
  decided 1984-06-25
  cite "467 U.S. 837 (1984)"
  interprets "APA §706"
  (ambiguous: Bool, reasonable: Bool, best: Bool) -> Bool
{
    if ambiguous { reasonable } else { best }
}

holding loper_bright
  court SupremeCourt
  decided 2024-06-28
  cite "603 U.S. 369 (2024)"
  interprets "APA §706"
  overrules chevron
  (ambiguous: Bool, reasonable: Bool, best: Bool) -> Bool
{
    best
}

rule expense_ok(expense: Money<USD>) -> Bool ! Discretionary<FederalCourt> {
    discretionary("IRC §162") adjudicator FederalCourt returns Bool {
        ask("Ordinary and necessary?")
    }
}

holding ca2_strict
  court Appellate(CA2)
  decided 2024-09-01
  interprets "IRC §162"
  (expense: Money<USD>) -> Bool
{
    expense <= $10_000.00
}

holding ca9_broad
  court Appellate(CA9)
  decided 2024-09-01
  interprets "IRC §162"
  (expense: Money<USD>) -> Bool
{
    expense <= $25_000.00
}
"#;
        let checked = check_program(&parse_source(src, "precedent_eval.law").unwrap()).unwrap();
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
        let args = vec![
            EvalVal::known(Value::Bool(true)),
            EvalVal::known(Value::Bool(true)),
            EvalVal::known(Value::Bool(false)),
        ];

        // 2020 SupremeCourt -> Chevron in force -> true!
        let r2020 = eval_rule(
            &checked,
            "agency_review",
            args.clone(),
            EvalOptions {
                event_date: d2020,
                as_of: d2020,
                court: Some("SupremeCourt".to_string()),
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(r2020.result, EvalVal::known(Value::Bool(true)));

        // 2025 SupremeCourt -> Loper Bright overruled Chevron -> false!
        let r2025 = eval_rule(
            &checked,
            "agency_review",
            args,
            EvalOptions {
                event_date: d2025,
                as_of: d2025,
                court: Some("SupremeCourt".to_string()),
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(r2025.result, EvalVal::known(Value::Bool(false)));

        // Circuit split: $15,000 expense -> CA2 false, CA9 true, CA5 NeedsAdjudication!
        let exp_arg = vec![EvalVal::known(Value::Money {
            currency: "USD".to_string(),
            amount: ExactDecimal::from_int(15_000),
        })];
        let r_ca2 = eval_rule(
            &checked,
            "expense_ok",
            exp_arg.clone(),
            EvalOptions {
                as_of: d2025,
                court: Some("CA2".to_string()),
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(r_ca2.result, EvalVal::known(Value::Bool(false)));

        let r_ca9 = eval_rule(
            &checked,
            "expense_ok",
            exp_arg.clone(),
            EvalOptions {
                as_of: d2025,
                court: Some("CA9".to_string()),
                ..Default::default()
            },
        )
        .unwrap();
        assert_eq!(r_ca9.result, EvalVal::known(Value::Bool(true)));

        let r_ca5 = eval_rule(
            &checked,
            "expense_ok",
            exp_arg,
            EvalOptions {
                as_of: d2025,
                court: Some("CA5".to_string()),
                ..Default::default()
            },
        )
        .unwrap();
        assert!(r_ca5.result.is_needs_adjudication());
    }

    #[test]
    fn early_return_inside_if_statement_unwinds_and_preserves_kleene_unknown() {
        let src = r#"
adjudicator Specialist;
enum Outcome { Exempt, Clear, Rejected }

rule early_check(exempt: Bool, flagged: Bool) -> Outcome ! Discretionary<Specialist> {
    if exempt {
        return Outcome::Exempt;
    }
    discretionary("Review") adjudicator Specialist returns Outcome {
        safe_harbor "Unflagged" when !flagged => Outcome::Clear;
        ask("Review flagged?")
    }
}
"#;
        let checked = check_program(&parse_source(src, "early_ret.law").unwrap()).unwrap();

        // exempt == true must return Outcome::Exempt immediately without hitting discretionary.
        let r_exempt = eval_rule(
            &checked,
            "early_check",
            vec![
                EvalVal::known(Value::Bool(true)),
                EvalVal::known(Value::Bool(true)),
            ],
            EvalOptions::default(),
        )
        .unwrap();
        assert_eq!(
            r_exempt.result,
            EvalVal::known(Value::Enum {
                enum_name: "Outcome".to_string(),
                variant: "Exempt".to_string(),
                payload: None,
            })
        );

        // exempt == false, flagged == true must fall through to discretionary suspension.
        let r_flagged = eval_rule(
            &checked,
            "early_check",
            vec![
                EvalVal::known(Value::Bool(false)),
                EvalVal::known(Value::Bool(true)),
            ],
            EvalOptions::default(),
        )
        .unwrap();
        assert!(r_flagged.result.is_needs_adjudication());

        // exempt == Unknown must not silently skip the guard when flagged == false.
        let r_unknown = eval_rule(
            &checked,
            "early_check",
            vec![
                EvalVal::unknown_fact("exempt"),
                EvalVal::known(Value::Bool(false)),
            ],
            EvalOptions::default(),
        )
        .unwrap();
        assert!(
            matches!(r_unknown.result, EvalVal::Unknown { ref missing_facts } if missing_facts.contains("exempt")),
            "expected Unknown(exempt), got {:?}",
            r_unknown.result
        );
    }

    #[test]
    fn evaluates_business_day_calendars_and_deontic_rollover_timelines() {
        let src = r#"
calendar OregonAgency extends USFederal {
    observed: NearestWeekday;
    holidays: [nth_weekday(11, Thursday, 4) + 1];
    exclude: [nth_weekday(10, Monday, 2)];
}

pure rule federal_filing_due(trigger: Date) -> Date {
    next_business_day(trigger + 30.days, USFederal)
}

pure rule oregon_agency_due(trigger: Date) -> Date {
    add_business_days(trigger, 2, OregonAgency)
}

party Tenant, Landlord;
deontic RolloverLease(tenant: Party, rent: Money<USD>) {
    obligation pay_rent:
        bearer tenant
        must Pay(rent) within 2.days of MonthStart rollover USFederal;
    obligation cure_notice:
        bearer tenant
        must Cure within 3.business_days(OregonAgency) of Notice;
}

test "Business-day rollover & holiday calendars" {
    assert_eq(day_of_week(2026-07-04), 6);
    assert(is_weekend(2026-07-04));
    assert(!is_business_day(2026-07-03, USFederal));
    assert(is_business_day(2026-07-03, USBanking));
    // June 3 + 30 days = Fri July 3 (federal Independence Day observed) -> rolls to Mon July 6!
    assert_eq(federal_filing_due(2026-06-03), 2026-07-06);
    assert_eq(prev_business_day(2026-07-05, USFederal), 2026-07-02);
    // Nov 25, 2026 (Wed) + 2 OregonAgency business days skips Thu Nov 26 (Thanksgiving) + Fri Nov 27 (Day After) + weekend -> Tue Dec 1!
    assert_eq(oregon_agency_due(2026-11-25), 2026-12-01);
    // Columbus Day Oct 12, 2026 excluded in OregonAgency -> business day!
    assert(is_business_day(2026-10-12, OregonAgency));
    assert(!is_business_day(2026-10-12, USFederal));
    assert_eq(business_days_between(2026-07-02, 2026-07-06, USFederal), 1);
    assert_eq(business_days_between(2026-07-02, 2026-07-06, Weekdays), 2);
}
"#;
        let checked = check_program(&parse_source(src, "bdays.law").unwrap()).unwrap();
        let reps = run_tests(&checked);
        assert_eq!(reps.len(), 1);
        assert!(reps[0].passed, "expected pass, got: {:?}", reps[0]);

        // Deontic simulation: MonthStart on 2026-07-01 + 2.days = 2026-07-03 (Fri observed July 4) -> rolls to 2026-07-06!
        // Payment on Monday 2026-07-06 MUST be compliant!
        let mut params = std::collections::BTreeMap::new();
        params.insert(
            "tenant".to_string(),
            EvalVal::known(Value::Party("Alice".to_string())),
        );
        params.insert(
            "rent".to_string(),
            EvalVal::known(Value::Money {
                currency: "USD".to_string(),
                amount: ExactDecimal::from_int(2000),
            }),
        );
        let events = vec![
            TimelineEvent {
                date: DateValue {
                    year: 2026,
                    month: 7,
                    day: 1,
                },
                actor: None,
                action: "MonthStart".to_string(),
                amount: None,
            },
            TimelineEvent {
                date: DateValue {
                    year: 2026,
                    month: 7,
                    day: 6,
                },
                actor: Some("Alice".to_string()),
                action: "Pay".to_string(),
                amount: Some(ExactDecimal::from_int(2000)),
            },
        ];
        let sim = simulate_deontic(
            &checked,
            "RolloverLease",
            params,
            events,
            DateValue {
                year: 2026,
                month: 7,
                day: 10,
            },
            &EvalOptions::default(),
        )
        .unwrap();
        assert!(
            sim.compliant,
            "Monday July 6 rollover payment should comply: {:?}",
            sim.breaches
        );
        assert_eq!(sim.fulfilled_obligations, vec!["pay_rent".to_string()]);
    }
}
