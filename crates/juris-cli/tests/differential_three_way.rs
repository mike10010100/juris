#![forbid(unsafe_code)]
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

//! Three-way semantic differential test suite comparing:
//! 1. `juris-eval` (exact Rust interpreter)
//! 2. `juris-smt` (Z3 SMT-LIB2 lowering & validity proof of `emitted(args) == eval_result`)
//! 3. `juris-lean` (Lean 4.36+ kernel-verified equality theorems with zero `sorry`s)
//!
//! Covers exact fixed-point arithmetic, signed statutory rounding (`floor_dollars`,
//! `ceil_dollars`, `round_half_up`), structs, tagged enum payloads + exhaustive `match`,
//! `Date`/`Duration` arithmetic, `List<T>` combinators (`len`, `filter`, `sum`, `any`, `all`,
//! `fold`, membership, compacted post-`filter` indexing), `Map<K, V>` lookup & shadowing,
//! and bounded `fixpoint` recursion.

use juris_core::check_program;
use juris_core::date::days_from_civil;
use juris_core::decimal::ExactDecimal;
use juris_eval::{EvalOptions, EvalVal, Value, eval_rule};
use juris_lean::{export_lean4, verify_lean4};
use juris_smt::emitter::{SmtEmitter, SmtVal, smt_val_eq};
use juris_smt::solver::{SmtStatus, run_smt2_batch};
use juris_syntax::ast::{DateValue, Expr, ExprKind};
use juris_syntax::parse_source;
use juris_syntax::span::Span;
use std::collections::BTreeMap;

const DIFF_CORPUS: &str = r#"
authority Statute(Federal);
domain Tax;

enum Verdict {
    Approve,
    Penalty(Money<USD>),
    Reject(Int),
}

struct Filing {
    gross: Money<USD>,
    deduction: Money<USD>,
    exempt: Bool,
}

pure rule helper_net(f: Filing) -> Money<USD> {
    max($0.00, f.gross - f.deduction)
}

pure rule signed_rounding_check(x: Money<USD>) -> Money<USD> {
    let fl = floor_dollars(x);
    let cl = ceil_dollars(x);
    let rh = round_half_up(x);
    fl + cl + rh
}

pure rule exact_rounding_half_up(x: Money<USD>) -> Money<USD> {
    round_half_up(x)
}

pure rule exact_floor_and_ceil(x: Money<USD>) -> Money<USD> {
    floor_dollars(x) + ceil_dollars(x)
}

pure rule bracket_math(f: Filing, rate: Percent, cap: Money<USD>) -> Money<USD> {
    require !f.exempt else { $0.00 };
    let net = helper_net(f);
    let raw = net * rate;
    let clamped = clamp(raw, $0.00, cap);
    round_half_up(clamped)
}

pure rule early_return_guard(a: Bool, b: Bool, x: Money<USD>) -> Money<USD> {
    if a {
        return $10.00;
    }
    if b {
        return $20.00;
    }
    x + $5.00
}

pure rule verdict_score(v: Verdict, bonus: Money<USD>) -> Money<USD> {
    match v {
        Verdict::Approve => bonus,
        Verdict::Penalty(amt) => abs(amt) + bonus,
        Verdict::Reject(code) => if code > 10 { $500.00 } else { $100.00 },
    }
}

pure rule deadline_check(filed: Date, cured: Date) -> Int {
    let deadline = filed + 72.hours;
    let grace = deadline + 4.days;
    if cured <= deadline {
        0
    } else if cured <= grace {
        days_between(deadline, cured)
    } else {
        days_between(filed, cured)
    }
}

pure rule list_pipeline(xs: List<Int>, floor_v: Int) -> Int {
    let kept = filter(xs, |x| x >= floor_v);
    let total = sum(kept, |x| x);
    let has_big = any(kept, |x| x >= 100);
    let all_pos = all(kept, |x| x > 0);
    let folded = fold(kept, 1, |acc, x| acc + x);
    let first_el = if len(kept) > 0 { kept[0] } else { 0 };
    let bonus = if has_big && all_pos { 10 } else { 0 };
    total + folded + first_el + bonus + len(kept)
}

pure rule map_pipeline(tier: String, override_k: String, override_v: Int) -> Int {
    let base = map { "a" => 10, "b" => 25, "c" => 40 };
    let updated = insert(base, override_k, override_v);
    let direct = if contains_key(updated, tier) { updated[tier] } else { 0 };
    let fallback = get_or(updated, "missing", 7);
    let present = if tier in updated { 1 } else { 0 };
    direct + fallback + present
}

fixpoint bounded_steps(n: Int) -> Int
    max_iters 12
{
    if n <= 0 {
        0
    } else {
        1 + bounded_steps(n - 1)
    }
}
"#;

fn sp() -> Span {
    Span::new("diff_corpus.law", 0, 0, 1, 1)
}

fn value_to_smt(val: &Value) -> SmtVal {
    match val {
        Value::Bool(b) => SmtVal::Atom(if *b { "true" } else { "false" }.to_string()),
        Value::Int(i) => SmtVal::Atom(if *i < 0 {
            format!("(- {})", i.saturating_neg())
        } else {
            i.to_string()
        }),
        Value::Decimal(d)
        | Value::Percent(d)
        | Value::Money { amount: d, .. }
        | Value::Physical { amount: d, .. } => SmtVal::Atom(d.to_smt_real()),
        Value::Date(d) => {
            let days = days_from_civil(*d);
            SmtVal::Atom(if days < 0 {
                format!("(- {})", -days)
            } else {
                days.to_string()
            })
        }
        Value::String(s) => SmtVal::Atom(format!("\"{}\"", s.replace('"', "\"\""))),
        other => panic!("unexpected value in differential test: {other:?}"),
    }
}

fn value_to_expr(val: &Value) -> Expr {
    let kind = match val {
        Value::Bool(b) => ExprKind::BoolLit(*b),
        Value::Int(i) => {
            if *i < 0 {
                ExprKind::Unary {
                    op: juris_syntax::ast::UnaryOp::Neg,
                    expr: Box::new(Expr {
                        kind: ExprKind::IntLit(i.saturating_neg()),
                        span: sp(),
                    }),
                }
            } else {
                ExprKind::IntLit(*i)
            }
        }
        Value::Money { currency, amount } => {
            let raw = amount.raw();
            if raw < 0 {
                ExprKind::Unary {
                    op: juris_syntax::ast::UnaryOp::Neg,
                    expr: Box::new(Expr {
                        kind: ExprKind::MoneyLit {
                            currency: currency.clone(),
                            amount: ExactDecimal::from_raw(raw.saturating_neg()).to_string(),
                        },
                        span: sp(),
                    }),
                }
            } else {
                ExprKind::MoneyLit {
                    currency: currency.clone(),
                    amount: amount.to_string(),
                }
            }
        }
        Value::Percent(d) => {
            let pct_raw = d.raw().saturating_mul(100);
            let pct_dec = ExactDecimal::from_raw(pct_raw);
            ExprKind::PercentLit(pct_dec.to_string())
        }
        Value::Date(d) => ExprKind::DateLit(*d),
        Value::String(s) => ExprKind::StringLit(s.clone()),
        Value::List(items) => ExprKind::ListLit(
            items
                .iter()
                .map(|ev| match ev {
                    EvalVal::Known { value, .. } => value_to_expr(value),
                    other => panic!("non-known list item: {other:?}"),
                })
                .collect(),
        ),
        Value::Struct { name, fields } => ExprKind::StructLit {
            name: name.clone(),
            fields: fields
                .iter()
                .map(|(k, ev)| match ev {
                    EvalVal::Known { value, .. } => (k.clone(), value_to_expr(value)),
                    other => panic!("non-known struct field: {other:?}"),
                })
                .collect(),
        },
        Value::Enum {
            enum_name,
            variant,
            payload,
        } => {
            let path = Expr {
                kind: ExprKind::Path(vec![enum_name.clone(), variant.clone()]),
                span: sp(),
            };
            if let Some(p) = payload {
                let p_expr = match p.as_ref() {
                    EvalVal::Known { value, .. } => value_to_expr(value),
                    other => panic!("non-known enum payload: {other:?}"),
                };
                ExprKind::Call {
                    callee: Box::new(path),
                    args: vec![p_expr],
                }
            } else {
                path.kind
            }
        }
        other => panic!("unsupported input value for expr conversion: {other:?}"),
    };
    Expr { kind, span: sp() }
}

fn value_to_lean(val: &Value) -> String {
    match val {
        Value::Bool(b) => if *b { "true" } else { "false" }.to_string(),
        Value::Int(i) => format!("({i} : Int)"),
        Value::Decimal(d)
        | Value::Percent(d)
        | Value::Money { amount: d, .. }
        | Value::Physical { amount: d, .. } => format!("({} : ExactNum)", d.raw()),
        Value::Date(d) => format!("({} : Int)", days_from_civil(*d)),
        Value::String(s) => format!("\"{}\"", s.replace('\\', "\\\\").replace('"', "\\\"")),
        Value::List(items) => {
            let elems: Vec<String> = items
                .iter()
                .map(|ev| match ev {
                    EvalVal::Known { value, .. } => value_to_lean(value),
                    other => panic!("non-known list elem: {other:?}"),
                })
                .collect();
            format!("[{}]", elems.join(", "))
        }
        Value::Struct { name, fields } => {
            let fstrs: Vec<String> = fields
                .iter()
                .map(|(k, ev)| match ev {
                    EvalVal::Known { value, .. } => format!("{k} := {}", value_to_lean(value)),
                    other => panic!("non-known struct field: {other:?}"),
                })
                .collect();
            format!("({{ {} }} : {name})", fstrs.join(", "))
        }
        Value::Enum {
            enum_name,
            variant,
            payload,
        } => {
            if let Some(p) = payload {
                let pv = match p.as_ref() {
                    EvalVal::Known { value, .. } => value_to_lean(value),
                    other => panic!("non-known enum payload: {other:?}"),
                };
                format!("({enum_name}.{variant} {pv})")
            } else {
                format!("{enum_name}.{variant}")
            }
        }
        other => panic!("unsupported Lean conversion for {other:?}"),
    }
}

fn usd(s: &str) -> Value {
    Value::Money {
        currency: "USD".to_string(),
        amount: ExactDecimal::parse(s).unwrap(),
    }
}

fn pct(s: &str) -> Value {
    Value::Percent(ExactDecimal::parse_percent(s).unwrap())
}

fn date(year: i32, month: u8, day: u8) -> Value {
    Value::Date(DateValue { year, month, day })
}

fn filing(gross: &str, deduction: &str, exempt: bool) -> Value {
    let mut fields = BTreeMap::new();
    fields.insert("gross".to_string(), EvalVal::known(usd(gross)));
    fields.insert("deduction".to_string(), EvalVal::known(usd(deduction)));
    fields.insert("exempt".to_string(), EvalVal::known(Value::Bool(exempt)));
    Value::Struct {
        name: "Filing".to_string(),
        fields,
    }
}

fn int_list(xs: &[i128]) -> Value {
    Value::List(xs.iter().map(|&x| EvalVal::known(Value::Int(x))).collect())
}

struct DiffCase {
    label: &'static str,
    rule: &'static str,
    args: Vec<(&'static str, Value)>,
    /// Rules using `jurisIndex` (`noncomputable`) or `jurisMapGetOr` use `simp` in Lean instead of `decide`.
    lean_uses_simp: bool,
}

#[test]
fn three_way_differential_eval_z3_and_lean4_agree_across_all_constructs() {
    let parsed = parse_source(DIFF_CORPUS, "diff_corpus.law").expect("parse diff corpus");
    let program = check_program(&parsed).expect("check diff corpus");

    let cases: Vec<DiffCase> = vec![
        // 1. Positive, zero, boundary, and NEGATIVE statutory rounding (caught -$1.50 divergence!)
        DiffCase {
            label: "rhu_pos_half",
            rule: "exact_rounding_half_up",
            args: vec![("x", usd("1.50"))],
            lean_uses_simp: false,
        },
        DiffCase {
            label: "rhu_pos_below",
            rule: "exact_rounding_half_up",
            args: vec![("x", usd("1.499999"))],
            lean_uses_simp: false,
        },
        DiffCase {
            label: "rhu_zero",
            rule: "exact_rounding_half_up",
            args: vec![("x", usd("0.00"))],
            lean_uses_simp: false,
        },
        DiffCase {
            label: "rhu_neg_half",
            rule: "exact_rounding_half_up",
            args: vec![("x", usd("-1.50"))],
            lean_uses_simp: false,
        },
        DiffCase {
            label: "rhu_neg_below_half",
            rule: "exact_rounding_half_up",
            args: vec![("x", usd("-1.40"))],
            lean_uses_simp: false,
        },
        DiffCase {
            label: "rhu_neg_above_half",
            rule: "exact_rounding_half_up",
            args: vec![("x", usd("-1.60"))],
            lean_uses_simp: false,
        },
        DiffCase {
            label: "rhu_neg_half_zero",
            rule: "exact_rounding_half_up",
            args: vec![("x", usd("-0.50"))],
            lean_uses_simp: false,
        },
        DiffCase {
            label: "floor_ceil_pos_exact",
            rule: "exact_floor_and_ceil",
            args: vec![("x", usd("42.00"))],
            lean_uses_simp: false,
        },
        DiffCase {
            label: "floor_ceil_pos_frac",
            rule: "exact_floor_and_ceil",
            args: vec![("x", usd("42.01"))],
            lean_uses_simp: false,
        },
        DiffCase {
            label: "floor_ceil_neg_exact",
            rule: "exact_floor_and_ceil",
            args: vec![("x", usd("-7.00"))],
            lean_uses_simp: false,
        },
        DiffCase {
            label: "floor_ceil_neg_frac",
            rule: "exact_floor_and_ceil",
            args: vec![("x", usd("-7.25"))],
            lean_uses_simp: false,
        },
        DiffCase {
            label: "signed_rounding_combo_neg",
            rule: "signed_rounding_check",
            args: vec![("x", usd("-12.50"))],
            lean_uses_simp: false,
        },
        DiffCase {
            label: "signed_rounding_combo_pos",
            rule: "signed_rounding_check",
            args: vec![("x", usd("99.50"))],
            lean_uses_simp: false,
        },
        // 2. Structs, require, helper calls, clamp, percent multiplication
        DiffCase {
            label: "bracket_exempt",
            rule: "bracket_math",
            args: vec![
                ("f", filing("100000.00", "10000.00", true)),
                ("rate", pct("25")),
                ("cap", usd("50000.00")),
            ],
            lean_uses_simp: false,
        },
        DiffCase {
            label: "bracket_normal",
            rule: "bracket_math",
            args: vec![
                ("f", filing("100000.00", "14600.00", false)),
                ("rate", pct("22")),
                ("cap", usd("50000.00")),
            ],
            lean_uses_simp: false,
        },
        DiffCase {
            label: "bracket_capped",
            rule: "bracket_math",
            args: vec![
                ("f", filing("500000.00", "20000.00", false)),
                ("rate", pct("35")),
                ("cap", usd("100000.00")),
            ],
            lean_uses_simp: false,
        },
        DiffCase {
            label: "bracket_deduction_exceeds_gross",
            rule: "bracket_math",
            args: vec![
                ("f", filing("5000.00", "12000.00", false)),
                ("rate", pct("10")),
                ("cap", usd("1000.00")),
            ],
            lean_uses_simp: false,
        },
        // 2b. Early return inside standalone `if` statements
        DiffCase {
            label: "early_return_first_if",
            rule: "early_return_guard",
            args: vec![
                ("a", Value::Bool(true)),
                ("b", Value::Bool(true)),
                ("x", usd("100.00")),
            ],
            lean_uses_simp: false,
        },
        DiffCase {
            label: "early_return_second_if",
            rule: "early_return_guard",
            args: vec![
                ("a", Value::Bool(false)),
                ("b", Value::Bool(true)),
                ("x", usd("100.00")),
            ],
            lean_uses_simp: false,
        },
        DiffCase {
            label: "early_return_fallthrough",
            rule: "early_return_guard",
            args: vec![
                ("a", Value::Bool(false)),
                ("b", Value::Bool(false)),
                ("x", usd("100.00")),
            ],
            lean_uses_simp: false,
        },
        // 3. Tagged enum payloads & exhaustive match + abs
        DiffCase {
            label: "verdict_approve",
            rule: "verdict_score",
            args: vec![
                (
                    "v",
                    Value::Enum {
                        enum_name: "Verdict".to_string(),
                        variant: "Approve".to_string(),
                        payload: None,
                    },
                ),
                ("bonus", usd("250.00")),
            ],
            lean_uses_simp: false,
        },
        DiffCase {
            label: "verdict_penalty_neg",
            rule: "verdict_score",
            args: vec![
                (
                    "v",
                    Value::Enum {
                        enum_name: "Verdict".to_string(),
                        variant: "Penalty".to_string(),
                        payload: Some(Box::new(EvalVal::known(usd("-750.50")))),
                    },
                ),
                ("bonus", usd("49.50")),
            ],
            lean_uses_simp: false,
        },
        DiffCase {
            label: "verdict_reject_high",
            rule: "verdict_score",
            args: vec![
                (
                    "v",
                    Value::Enum {
                        enum_name: "Verdict".to_string(),
                        variant: "Reject".to_string(),
                        payload: Some(Box::new(EvalVal::known(Value::Int(42)))),
                    },
                ),
                ("bonus", usd("10.00")),
            ],
            lean_uses_simp: false,
        },
        DiffCase {
            label: "verdict_reject_low",
            rule: "verdict_score",
            args: vec![
                (
                    "v",
                    Value::Enum {
                        enum_name: "Verdict".to_string(),
                        variant: "Reject".to_string(),
                        payload: Some(Box::new(EvalVal::known(Value::Int(5)))),
                    },
                ),
                ("bonus", usd("10.00")),
            ],
            lean_uses_simp: false,
        },
        // 4. Date & Duration arithmetic across leap year and year boundary
        DiffCase {
            label: "date_ontime_leap_year",
            rule: "deadline_check",
            args: vec![("filed", date(2024, 2, 27)), ("cured", date(2024, 3, 1))],
            lean_uses_simp: false,
        },
        DiffCase {
            label: "date_grace_period",
            rule: "deadline_check",
            args: vec![("filed", date(2025, 12, 29)), ("cured", date(2026, 1, 3))],
            lean_uses_simp: false,
        },
        DiffCase {
            label: "date_overdue",
            rule: "deadline_check",
            args: vec![("filed", date(2025, 6, 1)), ("cured", date(2025, 6, 20))],
            lean_uses_simp: false,
        },
        // 5. List<T> filter + sum + any + all + fold + sparse post-filter indexing!
        DiffCase {
            label: "list_empty",
            rule: "list_pipeline",
            args: vec![("xs", int_list(&[])), ("floor_v", Value::Int(10))],
            lean_uses_simp: true,
        },
        DiffCase {
            label: "list_all_filtered_out",
            rule: "list_pipeline",
            args: vec![("xs", int_list(&[-5, 0, 9])), ("floor_v", Value::Int(10))],
            lean_uses_simp: true,
        },
        DiffCase {
            label: "list_sparse_filter_first_at_idx_2",
            rule: "list_pipeline",
            args: vec![
                ("xs", int_list(&[-10, 5, 120, 30])),
                ("floor_v", Value::Int(10)),
            ],
            lean_uses_simp: true,
        },
        DiffCase {
            label: "list_mixed_neg_kept",
            rule: "list_pipeline",
            args: vec![
                ("xs", int_list(&[-2, 150, 20])),
                ("floor_v", Value::Int(-5)),
            ],
            lean_uses_simp: true,
        },
        // 6. Map<String, Int> literal, insert shadowing, contains_key, get_or, `in`, m[k]
        DiffCase {
            label: "map_existing_key",
            rule: "map_pipeline",
            args: vec![
                ("tier", Value::String("b".to_string())),
                ("override_k", Value::String("z".to_string())),
                ("override_v", Value::Int(99)),
            ],
            lean_uses_simp: true,
        },
        DiffCase {
            label: "map_shadowed_key",
            rule: "map_pipeline",
            args: vec![
                ("tier", Value::String("a".to_string())),
                ("override_k", Value::String("a".to_string())),
                ("override_v", Value::Int(77)),
            ],
            lean_uses_simp: true,
        },
        DiffCase {
            label: "map_missing_key",
            rule: "map_pipeline",
            args: vec![
                ("tier", Value::String("none".to_string())),
                ("override_k", Value::String("d".to_string())),
                ("override_v", Value::Int(5)),
            ],
            lean_uses_simp: true,
        },
        // 7. Bounded monotonic fixpoint recursion (converged within SMT unroll bound)
        DiffCase {
            label: "fixpoint_zero",
            rule: "bounded_steps",
            args: vec![("n", Value::Int(0))],
            lean_uses_simp: false,
        },
        DiffCase {
            label: "fixpoint_one",
            rule: "bounded_steps",
            args: vec![("n", Value::Int(1))],
            lean_uses_simp: false,
        },
        DiffCase {
            label: "fixpoint_three",
            rule: "bounded_steps",
            args: vec![("n", Value::Int(3))],
            lean_uses_simp: false,
        },
    ];

    // Step 1: Evaluate every case in `juris-eval` and build Z3 equivalence scripts + Lean 4 theorems
    let mut smt_queries: Vec<(String, Vec<String>)> = Vec::with_capacity(cases.len());
    let mut eval_results: Vec<(&'static str, Value)> = Vec::with_capacity(cases.len());
    let mut lean_theorems = String::new();

    for (idx, case) in cases.iter().enumerate() {
        let inputs: Vec<EvalVal> = case
            .args
            .iter()
            .map(|(_, pval)| EvalVal::known(pval.clone()))
            .collect();
        let res = eval_rule(&program, case.rule, inputs, EvalOptions::default())
            .unwrap_or_else(|e| panic!("eval failed on {}: {e}", case.label));
        let eval_val = match res.result {
            EvalVal::Known { value, .. } => value,
            other => panic!("expected Known result for {}, got {other:?}", case.label),
        };

        // Step 2: Emit SMT-LIB2 checking `(not (= rule(concrete_args) eval_val))` is UNSAT
        let mut emitter = SmtEmitter::new(&program);
        let arg_exprs: Vec<Expr> = case.args.iter().map(|(_, v)| value_to_expr(v)).collect();
        let call_expr = Expr {
            kind: ExprKind::Call {
                callee: Box::new(Expr {
                    kind: ExprKind::Ident(case.rule.to_string()),
                    span: sp(),
                }),
                args: arg_exprs,
            },
            span: sp(),
        };
        let env = BTreeMap::new();
        let smt_actual = emitter
            .emit_expr(&call_expr, &env)
            .unwrap_or_else(|e| panic!("SMT emit failed on {}: {e}", case.label));
        let smt_expected = value_to_smt(&eval_val);
        let eq_formula = smt_val_eq(&program, &smt_actual, &smt_expected)
            .unwrap_or_else(|e| panic!("SMT eq failed on {}: {e}", case.label));
        let script = emitter.build_script(&format!("(not {eq_formula})"));
        smt_queries.push((script, Vec::new()));

        // Step 3: Build Lean 4 kernel theorem asserting `rule <lean_args> = <lean_expected>`
        let lean_args: Vec<String> = case.args.iter().map(|(_, v)| value_to_lean(v)).collect();
        let lean_expected = value_to_lean(&eval_val);
        let proof = if case.lean_uses_simp {
            format!(
                "by simp [{} , jurisFilter, jurisSum, jurisAny, jurisAll, jurisFold, jurisLen, jurisIndex, jurisMapGetOr, jurisMapContains, jurisMapInsert, List.getD]",
                case.rule
            )
        } else {
            "by decide".to_string()
        };
        lean_theorems.push_str(&format!(
            "theorem diff_case_{idx}_{} : {} {} = {} := {}\n",
            case.label,
            case.rule,
            lean_args.join(" "),
            lean_expected,
            proof
        ));

        eval_results.push((case.label, eval_val));
    }

    // Batch-verify all Z3 differential equivalence queries
    let smt_runs = run_smt2_batch(&smt_queries);
    for ((label, eval_val), run) in eval_results.iter().zip(smt_runs.iter()) {
        assert!(
            matches!(run.status, SmtStatus::Unsat),
            "Z3 disagreed with juris-eval on `{label}` (eval={eval_val:?}, z3={:?})",
            run.status
        );
    }

    // Kernel-verify all Lean 4 differential equivalence theorems in one Lean invocation!
    let mut lean_src = export_lean4(&program);
    let end_marker = "end Juris.diff_corpus_law";
    assert!(
        lean_src.contains(end_marker),
        "unexpected Lean namespace end marker"
    );
    lean_src = lean_src.replace(
        end_marker,
        &format!("\n-- Differential equivalence theorems (eval == Lean 4.36)\n{lean_theorems}\n{end_marker}"),
    );

    let lean_report = verify_lean4(&lean_src);
    let require_lean = std::env::var("JURIS_REQUIRE_LEAN")
        .map(|v| v == "1" || v.eq_ignore_ascii_case("true"))
        .unwrap_or(false);
    if lean_report.lean_available || require_lean {
        assert!(
            lean_report.lean_available,
            "JURIS_REQUIRE_LEAN=1 is set, but `lean` binary was not found on PATH"
        );
        assert!(
            lean_report.verified && lean_report.sorry_count == 0,
            "Lean 4.36 disagreed with juris-eval or failed kernel verification:\nerrors={:?}\nwarnings={:?}",
            lean_report.errors,
            lean_report.warnings
        );
    }
}

#[test]
fn three_way_differential_seeded_randomized_sweep() {
    let parsed = parse_source(DIFF_CORPUS, "diff_corpus.law").expect("parse diff corpus");
    let program = check_program(&parsed).expect("check diff corpus");

    // Deterministic LCG PRNG for reproducible fuzzing across eval, Z3, and Lean 4.36
    let mut state: u64 = 0x5EED_1000_CAFE_BABEu64;
    let mut next_u64 = || -> u64 {
        state = state
            .wrapping_mul(6_364_136_223_846_793_005)
            .wrapping_add(1_442_695_040_888_963_407);
        state
    };

    let mut smt_queries = Vec::new();
    let mut labels = Vec::new();
    let mut lean_theorems = String::new();

    for i in 0..25 {
        // Test signed rounding on arbitrary cent-level amounts in [-500.00, +500.00]
        let cents = i128::from((next_u64() % 100_001) as i64 - 50_000);
        let raw_amount = cents * 10_000;
        let x_val = Value::Money {
            currency: "USD".to_string(),
            amount: ExactDecimal::from_raw(raw_amount),
        };
        let eval_out = eval_rule(
            &program,
            "signed_rounding_check",
            vec![EvalVal::known(x_val.clone())],
            EvalOptions::default(),
        )
        .expect("eval rounding");
        let EvalVal::Known {
            value: expected_val,
            ..
        } = eval_out.result
        else {
            panic!("expected Known");
        };

        let mut emitter = SmtEmitter::new(&program);
        let call_expr = Expr {
            kind: ExprKind::Call {
                callee: Box::new(Expr {
                    kind: ExprKind::Ident("signed_rounding_check".to_string()),
                    span: sp(),
                }),
                args: vec![value_to_expr(&x_val)],
            },
            span: sp(),
        };
        let smt_actual = emitter
            .emit_expr(&call_expr, &BTreeMap::new())
            .expect("emit smt");
        let eq = smt_val_eq(&program, &smt_actual, &value_to_smt(&expected_val)).expect("smt eq");
        smt_queries.push((emitter.build_script(&format!("(not {eq})")), Vec::new()));
        labels.push(format!("fuzz_rounding_{i}({x_val})"));

        lean_theorems.push_str(&format!(
            "theorem fuzz_rounding_{i} : signed_rounding_check {} = {} := by decide\n",
            value_to_lean(&x_val),
            value_to_lean(&expected_val)
        ));

        // Test bracket_math with whole-dollar gross/deduction & whole-percent rate (exact in 10^-6 micro-units)
        let gross_d = i128::from((next_u64() % 200_000) as i64);
        let ded_d = i128::from((next_u64() % 60_000) as i64);
        let exempt = (next_u64() % 5) == 0;
        let rate_pct = i128::from((next_u64() % 45) as i64);
        let cap_d = i128::from((next_u64() % 80_000) as i64 + 1_000);

        let f_val = filing(&format!("{gross_d}.00"), &format!("{ded_d}.00"), exempt);
        let r_val = pct(&rate_pct.to_string());
        let c_val = usd(&format!("{cap_d}.00"));

        let b_out = eval_rule(
            &program,
            "bracket_math",
            vec![
                EvalVal::known(f_val.clone()),
                EvalVal::known(r_val.clone()),
                EvalVal::known(c_val.clone()),
            ],
            EvalOptions::default(),
        )
        .expect("eval bracket");
        let EvalVal::Known {
            value: b_expected, ..
        } = b_out.result
        else {
            panic!("expected Known bracket");
        };

        let mut em2 = SmtEmitter::new(&program);
        let call2 = Expr {
            kind: ExprKind::Call {
                callee: Box::new(Expr {
                    kind: ExprKind::Ident("bracket_math".to_string()),
                    span: sp(),
                }),
                args: vec![
                    value_to_expr(&f_val),
                    value_to_expr(&r_val),
                    value_to_expr(&c_val),
                ],
            },
            span: sp(),
        };
        let actual2 = em2.emit_expr(&call2, &BTreeMap::new()).expect("emit smt 2");
        let eq2 = smt_val_eq(&program, &actual2, &value_to_smt(&b_expected)).expect("smt eq 2");
        smt_queries.push((em2.build_script(&format!("(not {eq2})")), Vec::new()));
        labels.push(format!("fuzz_bracket_{i}"));

        lean_theorems.push_str(&format!(
            "theorem fuzz_bracket_{i} : bracket_math {} {} {} = {} := by decide\n",
            value_to_lean(&f_val),
            value_to_lean(&r_val),
            value_to_lean(&c_val),
            value_to_lean(&b_expected)
        ));
    }

    let runs = run_smt2_batch(&smt_queries);
    for (label, run) in labels.iter().zip(runs.iter()) {
        assert!(
            matches!(run.status, SmtStatus::Unsat),
            "Z3 disagreed on {label}: {:?}",
            run.status
        );
    }

    let mut lean_src = export_lean4(&program);
    let end_marker = "end Juris.diff_corpus_law";
    lean_src = lean_src.replace(
        end_marker,
        &format!(
            "\n-- Seeded randomized differential proofs (50 cases)\n{lean_theorems}\n{end_marker}"
        ),
    );
    let lean_report = verify_lean4(&lean_src);
    let require_lean = std::env::var("JURIS_REQUIRE_LEAN")
        .map(|v| v == "1" || v.eq_ignore_ascii_case("true"))
        .unwrap_or(false);
    if lean_report.lean_available || require_lean {
        assert!(
            lean_report.lean_available,
            "lean required by JURIS_REQUIRE_LEAN"
        );
        assert!(
            lean_report.verified && lean_report.sorry_count == 0,
            "Lean 4.36 fuzz verification failed:\nerrors={:?}",
            lean_report.errors
        );
    }
}

#[test]
fn three_way_differential_business_day_calendars_and_rollovers() {
    let src = r"
calendar OregonAgency extends USFederal {
    observed: NearestWeekday;
    holidays: [nth_weekday(11, Thursday, 4) + 1];
    exclude: [nth_weekday(10, Monday, 2)];
}

pure rule fed_roll(d: Date) -> Date { next_business_day(d, USFederal) }
pure rule bank_roll(d: Date) -> Date { next_business_day(d, USBanking) }
pure rule or_add5(d: Date) -> Date { add_business_days(d, 5, OregonAgency) }
pure rule fed_prev(d: Date) -> Date { prev_business_day(d, USFederal) }
pure rule fed_between(a: Date, b: Date) -> Int { business_days_between(a, b, USFederal) }
pure rule wk_between(a: Date, b: Date) -> Int { business_days_between(a, b, Weekdays) }
";
    let parsed = parse_source(src, "diff_bdays.law").expect("parse");
    let program = check_program(&parsed).expect("check");

    let mk = |y: i32, m: u8, d: u8| {
        Value::Date(DateValue {
            year: y,
            month: m,
            day: d,
        })
    };
    let single_cases: Vec<(&str, Value)> = vec![
        ("fed_roll", mk(2026, 7, 3)),
        ("bank_roll", mk(2026, 7, 3)),
        ("fed_roll", mk(2027, 12, 31)),
        ("fed_prev", mk(2026, 7, 5)),
        ("or_add5", mk(2026, 11, 25)),
        ("or_add5", mk(2026, 10, 9)),
        ("or_add5", mk(2024, 11, 27)),
    ];
    let pair_cases: Vec<(&str, Value, Value)> = vec![
        ("fed_between", mk(2026, 7, 2), mk(2026, 7, 6)),
        ("wk_between", mk(2026, 7, 2), mk(2026, 7, 6)),
        ("fed_between", mk(2026, 6, 12), mk(2026, 7, 14)),
        ("fed_between", mk(2026, 7, 14), mk(2026, 6, 12)),
    ];

    let mut smt_queries = Vec::new();
    let mut labels = Vec::new();
    let mut lean_theorems = String::new();

    for (idx, (rule, arg)) in single_cases.iter().enumerate() {
        let out = eval_rule(
            &program,
            rule,
            vec![EvalVal::known(arg.clone())],
            EvalOptions::default(),
        )
        .expect("eval single");
        let EvalVal::Known {
            value: expected, ..
        } = out.result
        else {
            panic!("expected Known for {rule}");
        };
        let mut em = SmtEmitter::new(&program);
        let call = Expr {
            kind: ExprKind::Call {
                callee: Box::new(Expr {
                    kind: ExprKind::Ident((*rule).to_string()),
                    span: sp(),
                }),
                args: vec![value_to_expr(arg)],
            },
            span: sp(),
        };
        let actual = em.emit_expr(&call, &BTreeMap::new()).expect("emit smt");
        let eq = smt_val_eq(&program, &actual, &value_to_smt(&expected)).expect("smt eq");
        smt_queries.push((em.build_script(&format!("(not {eq})")), Vec::new()));
        labels.push(format!("{rule}_{idx}"));
        lean_theorems.push_str(&format!(
            "theorem diff_bday_s_{idx} : {rule} {} = {} := by decide\n",
            value_to_lean(arg),
            value_to_lean(&expected)
        ));
    }

    for (idx, (rule, a, b)) in pair_cases.iter().enumerate() {
        let out = eval_rule(
            &program,
            rule,
            vec![EvalVal::known(a.clone()), EvalVal::known(b.clone())],
            EvalOptions::default(),
        )
        .expect("eval pair");
        let EvalVal::Known {
            value: expected, ..
        } = out.result
        else {
            panic!("expected Known for {rule}");
        };
        let mut em = SmtEmitter::new(&program);
        let call = Expr {
            kind: ExprKind::Call {
                callee: Box::new(Expr {
                    kind: ExprKind::Ident((*rule).to_string()),
                    span: sp(),
                }),
                args: vec![value_to_expr(a), value_to_expr(b)],
            },
            span: sp(),
        };
        let actual = em
            .emit_expr(&call, &BTreeMap::new())
            .expect("emit smt pair");
        let eq = smt_val_eq(&program, &actual, &value_to_smt(&expected)).expect("smt eq pair");
        smt_queries.push((em.build_script(&format!("(not {eq})")), Vec::new()));
        labels.push(format!("{rule}_pair_{idx}"));
        lean_theorems.push_str(&format!(
            "theorem diff_bday_p_{idx} : {rule} {} {} = {} := by decide\n",
            value_to_lean(a),
            value_to_lean(b),
            value_to_lean(&expected)
        ));
    }

    let runs = run_smt2_batch(&smt_queries);
    for (label, run) in labels.iter().zip(runs.iter()) {
        assert!(
            matches!(run.status, SmtStatus::Unsat),
            "Z3 disagreed with juris-eval on {label}: {:?}",
            run.status
        );
    }

    let mut lean_src = export_lean4(&program);
    let end_marker = "end Juris.diff_bdays_law";
    lean_src = lean_src.replace(
        end_marker,
        &format!("\n-- Three-way business-day differential proofs\n{lean_theorems}\n{end_marker}"),
    );
    let lean_report = verify_lean4(&lean_src);
    let require_lean = std::env::var("JURIS_REQUIRE_LEAN")
        .map(|v| v == "1" || v.eq_ignore_ascii_case("true"))
        .unwrap_or(false);
    if lean_report.lean_available || require_lean {
        assert!(
            lean_report.lean_available,
            "lean required by JURIS_REQUIRE_LEAN"
        );
        assert!(
            lean_report.verified && lean_report.sorry_count == 0,
            "Lean 4.36 business-day differential verification failed:\nerrors={:?}",
            lean_report.errors
        );
    }
}
