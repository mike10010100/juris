//! Kleene 3-Valued Minimal-Fact Adaptive Intake Solver (`next_questions`).
//!
//! Evaluates a legal rule under partial JSON facts using strong Kleene 3-valued logic:
//! - If the supplied facts already determine the outcome (`Resolved`) or reach a human
//!   adjudication boundary (`NeedsAdjudication`), returns `done = true` immediately so
//!   irrelevant questions are NEVER asked (formally proved short-circuiting).
//! - Otherwise, computes the exact minimal unresolved input field(s) that blocked evaluation
//!   along the active control-flow path, enriches each with its Juris type, valid choices,
//!   and plain-English prompt, and orders them to maximize early short-circuiting.

use crate::eval::{EvalError, EvalOptions, eval_rule};
use crate::trace::ProofTrace;
use crate::value::{AdjudicationRequest, EvalVal, Value};
use juris_core::bitemporal::resolve_rule_family;
use juris_core::ir::{CheckedProgram, CheckedRule};
use juris_core::types::Ty;
use juris_syntax::ast::{Block, Expr, ExprKind, Stmt};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

/// Overall state of an adaptive legal intake step.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum IntakeStatus {
    /// Deterministic legal outcome reached; no further questions needed.
    Resolved,
    /// Additional decisive factual input(s) are required to reach a determination.
    NeedsInput,
    /// Deterministic facts reached a `discretionary` statutory boundary requiring human adjudication.
    NeedsAdjudication,
}

/// Typed, UI-ready question describing one unresolved input field needed by a rule.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct IntakeQuestion {
    /// Dotted field path (e.g., `"investment_income"` or `"h.investment_income"`).
    pub field: String,
    /// Top-level rule parameter name.
    pub param: String,
    /// Nested struct field path beneath `param` (empty for top-level scalar parameters).
    pub subpath: Vec<String>,
    /// Formatted Juris type (`"Money<USD>"`, `"Bool"`, `"Enum(FilingStatus)"`, `"Int"`, etc.).
    pub ty: String,
    /// Normalized UI input kind (`"bool"`, `"enum"`, `"money"`, `"percent"`, `"int"`, `"decimal"`, `"date"`, `"duration"`, `"physical"`, `"string"`).
    pub input_kind: String,
    /// Valid discrete choices for `Enum` (`["FilingStatus::Single", ...]`) and `Bool` (`["true", "false"]`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub choices: Vec<String>,
    /// Plain-English intake prompt derived from the field name and type.
    pub prompt: String,
    /// `true` when Kleene 3-valued evaluation directly blocked on this field along the active path.
    pub decisive: bool,
}

/// Complete response from one adaptive intake evaluation step ([`next_questions`]).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct IntakeResult {
    /// Target rule evaluated.
    pub rule: String,
    /// `true` when intake is finished (`Resolved` or `NeedsAdjudication`).
    pub done: bool,
    /// Current intake status (`Resolved`, `NeedsInput`, or `NeedsAdjudication`).
    pub status: IntakeStatus,
    /// Final formatted determination value when `status == IntakeStatus::Resolved`.
    pub outcome: Option<String>,
    /// Structured human escalation request when `status == IntakeStatus::NeedsAdjudication`.
    pub adjudication: Option<AdjudicationRequest>,
    /// Minimal next question(s) needed to advance or resolve the rule (empty when `done == true`).
    pub next_questions: Vec<IntakeQuestion>,
    /// Number of leaf facts already provided in `partial_inputs`.
    pub known_inputs_count: usize,
    /// Total number of leaf input fields declared in the rule signature.
    pub total_fields_count: usize,
    /// Number of questions skipped (short-circuited) when `done == true`.
    pub skipped_questions_count: usize,
    /// Controlling statutory citations touched during evaluation.
    pub controlling_citations: Vec<String>,
    /// Full Kleene reasoning trace.
    pub trace: ProofTrace,
}

/// Inspect the complete flattened input schema for `rule_name` (used by `GET /schema` and UI builders).
pub fn rule_input_schema(
    program: &CheckedProgram,
    rule_name: &str,
) -> Result<Vec<IntakeQuestion>, EvalError> {
    let rule = program
        .rules
        .iter()
        .find(|r| r.name == rule_name)
        .ok_or_else(|| EvalError::Runtime(format!("unknown rule `{rule_name}`")))?;
    let mut fields = Vec::new();
    for (pname, pty) in &rule.param_types {
        collect_schema_fields(program, pname, pname, &[], pty, false, &mut fields);
    }
    Ok(fields)
}

/// Run one adaptive Kleene 3-valued minimal-fact intake step for `rule_name`.
///
/// Unlike naive form fillers that ask every parameter upfront, this function expands omitted
/// struct parameters into per-field `Unknown` leaves so Kleene short-circuiting immediately
/// resolves the rule whenever an early `require` or `if` branch already settles the outcome.
pub fn next_questions(
    program: &CheckedProgram,
    rule_name: &str,
    partial_inputs: &serde_json::Map<String, serde_json::Value>,
    options: EvalOptions,
) -> Result<IntakeResult, EvalError> {
    let resolved = resolve_rule_family(program, rule_name, options.event_date, options.as_of);
    let rule: &CheckedRule = if let Some(&idx) = resolved.winners.first() {
        &program.rules[idx]
    } else if let Some(r) = program.rules.iter().find(|r| r.name == rule_name) {
        r
    } else {
        return Err(EvalError::NoActiveRule {
            rule: rule_name.to_string(),
            event_date: options.event_date,
            as_of: options.as_of,
        });
    };

    // Build full schema lookup + AST appearance rank (earlier guard fields come first!)
    let mut all_fields = Vec::new();
    for (pname, pty) in &rule.param_types {
        collect_schema_fields(program, pname, pname, &[], pty, false, &mut all_fields);
    }
    let total_fields_count = all_fields.len();
    let schema_by_path: BTreeMap<String, IntakeQuestion> = all_fields
        .iter()
        .cloned()
        .map(|q| (q.field.clone(), q))
        .collect();
    let ast_order = collect_ast_field_order(&rule.decl.body);

    // Build arguments with per-field Unknown expansion for omitted struct parameters
    let mut args = Vec::with_capacity(rule.param_types.len());
    let mut known_inputs_count = 0usize;
    for (pname, pty) in &rule.param_types {
        let ev = match partial_inputs.get(pname) {
            Some(jv) => {
                known_inputs_count += count_known_leaves(program, jv, pty);
                build_partial_eval_val(program, jv, pty, pname)?
            }
            None => build_unknown_template(program, pty, pname),
        };
        args.push(ev);
    }

    let out = eval_rule(program, rule_name, args, options)?;
    let controlling_citations = out.trace.citations_touched.clone();

    match out.result {
        EvalVal::Known { value, .. } => {
            let skipped = total_fields_count.saturating_sub(known_inputs_count);
            Ok(IntakeResult {
                rule: rule.name.clone(),
                done: true,
                status: IntakeStatus::Resolved,
                outcome: Some(value.to_string()),
                adjudication: None,
                next_questions: Vec::new(),
                known_inputs_count,
                total_fields_count,
                skipped_questions_count: skipped,
                controlling_citations,
                trace: out.trace,
            })
        }
        EvalVal::NeedsAdjudication(req) if req.unknown_safe_harbor_deps.is_empty() => {
            let skipped = total_fields_count.saturating_sub(known_inputs_count);
            Ok(IntakeResult {
                rule: rule.name.clone(),
                done: true,
                status: IntakeStatus::NeedsAdjudication,
                outcome: None,
                adjudication: Some(*req),
                next_questions: Vec::new(),
                known_inputs_count,
                total_fields_count,
                skipped_questions_count: skipped,
                controlling_citations,
                trace: out.trace,
            })
        }
        EvalVal::NeedsAdjudication(req) => {
            // A deterministic `safe_harbor` could still match once these missing facts are supplied —
            // ask those decisive facts first instead of prematurely escalating to a human adjudicator!
            let questions = collect_decisive_questions(
                &req.unknown_safe_harbor_deps,
                &schema_by_path,
                &ast_order,
            );
            Ok(IntakeResult {
                rule: rule.name.clone(),
                done: false,
                status: IntakeStatus::NeedsInput,
                outcome: None,
                adjudication: Some(*req),
                next_questions: questions,
                known_inputs_count,
                total_fields_count,
                skipped_questions_count: 0,
                controlling_citations,
                trace: out.trace,
            })
        }
        EvalVal::Unknown { missing_facts } => {
            let questions = collect_decisive_questions(&missing_facts, &schema_by_path, &ast_order);
            Ok(IntakeResult {
                rule: rule.name.clone(),
                done: false,
                status: IntakeStatus::NeedsInput,
                outcome: None,
                adjudication: None,
                next_questions: questions,
                known_inputs_count,
                total_fields_count,
                skipped_questions_count: 0,
                controlling_citations,
                trace: out.trace,
            })
        }
    }
}

fn collect_decisive_questions(
    missing_facts: &BTreeSet<String>,
    schema_by_path: &BTreeMap<String, IntakeQuestion>,
    ast_order: &BTreeMap<String, usize>,
) -> Vec<IntakeQuestion> {
    let mut questions: Vec<IntakeQuestion> = Vec::new();
    let mut seen: BTreeSet<String> = BTreeSet::new();

    for raw_fact in missing_facts {
        if let Some(q) = schema_by_path.get(raw_fact) {
            if seen.insert(q.field.clone()) {
                let mut decisive_q = q.clone();
                decisive_q.decisive = true;
                questions.push(decisive_q);
            }
        } else {
            // Check if `raw_fact` is a struct prefix whose leaves belong in schema_by_path
            let prefix = format!("{raw_fact}.");
            let mut matched_child = false;
            for (k, q) in schema_by_path {
                if k.starts_with(&prefix) && seen.insert(q.field.clone()) {
                    let mut decisive_q = q.clone();
                    decisive_q.decisive = true;
                    questions.push(decisive_q);
                    matched_child = true;
                }
            }
            if !matched_child && seen.insert(raw_fact.clone()) {
                questions.push(IntakeQuestion {
                    field: raw_fact.clone(),
                    param: raw_fact.split('.').next().unwrap_or(raw_fact).to_string(),
                    subpath: raw_fact
                        .split('.')
                        .skip(1)
                        .map(ToString::to_string)
                        .collect(),
                    ty: "Any".to_string(),
                    input_kind: "string".to_string(),
                    choices: Vec::new(),
                    prompt: format!("Provide value for {}", humanize_field_name(raw_fact)),
                    decisive: true,
                });
            }
        }
    }

    // Sort decisive missing questions by earliest AST evaluation order (so top `require` guards come first!)
    questions.sort_by(|a, b| {
        let ra = ast_order.get(&a.field).copied().unwrap_or(usize::MAX);
        let rb = ast_order.get(&b.field).copied().unwrap_or(usize::MAX);
        ra.cmp(&rb).then_with(|| a.field.cmp(&b.field))
    });

    questions
}

fn build_unknown_template(program: &CheckedProgram, ty: &Ty, fact_path: &str) -> EvalVal {
    if let Ty::Struct(sname) = ty.base_type()
        && let Some(sinfo) = program.structs.get(sname)
    {
        let mut fields = BTreeMap::new();
        for (fname, fty) in &sinfo.fields {
            let child_path = format!("{fact_path}.{fname}");
            fields.insert(
                fname.clone(),
                build_unknown_template(program, fty, &child_path),
            );
        }
        return EvalVal::Known {
            value: Value::Struct {
                name: sname.clone(),
                fields,
            },
            evidence: ty.evidence_standard(),
        };
    }
    EvalVal::unknown_fact(fact_path.to_string())
}

fn build_partial_eval_val(
    program: &CheckedProgram,
    json: &serde_json::Value,
    ty: &Ty,
    fact_path: &str,
) -> Result<EvalVal, EvalError> {
    if json.is_null()
        || json
            .as_str()
            .is_some_and(|s| s.trim().is_empty() || s.eq_ignore_ascii_case("unknown"))
    {
        return Ok(build_unknown_template(program, ty, fact_path));
    }
    if let Ty::Struct(sname) = ty.base_type()
        && let Some(obj) = json.as_object()
        && let Some(sinfo) = program.structs.get(sname)
    {
        let mut fields = BTreeMap::new();
        for (fname, fty) in &sinfo.fields {
            let child_path = format!("{fact_path}.{fname}");
            let fv = match obj.get(fname) {
                Some(child_jv) => build_partial_eval_val(program, child_jv, fty, &child_path)?,
                None => build_unknown_template(program, fty, &child_path),
            };
            fields.insert(fname.clone(), fv);
        }
        return Ok(EvalVal::Known {
            value: Value::Struct {
                name: sname.clone(),
                fields,
            },
            evidence: ty.evidence_standard(),
        });
    }
    Value::from_json_with_program(program, json, ty, fact_path).map_err(EvalError::Runtime)
}

fn count_known_leaves(program: &CheckedProgram, json: &serde_json::Value, ty: &Ty) -> usize {
    if json.is_null()
        || json
            .as_str()
            .is_some_and(|s| s.trim().is_empty() || s.eq_ignore_ascii_case("unknown"))
    {
        return 0;
    }
    if let Ty::Struct(sname) = ty.base_type()
        && let Some(obj) = json.as_object()
        && let Some(sinfo) = program.structs.get(sname)
    {
        return sinfo
            .fields
            .iter()
            .filter_map(|(fname, fty)| {
                obj.get(fname)
                    .map(|child| count_known_leaves(program, child, fty))
            })
            .sum();
    }
    1
}

fn collect_schema_fields(
    program: &CheckedProgram,
    param: &str,
    path: &str,
    subpath: &[String],
    ty: &Ty,
    decisive: bool,
    out: &mut Vec<IntakeQuestion>,
) {
    if let Ty::Struct(sname) = ty.base_type()
        && let Some(sinfo) = program.structs.get(sname)
    {
        for (fname, fty) in &sinfo.fields {
            let mut next_sub = subpath.to_vec();
            next_sub.push(fname.clone());
            collect_schema_fields(
                program,
                param,
                &format!("{path}.{fname}"),
                &next_sub,
                fty,
                decisive,
                out,
            );
        }
        return;
    }

    let (input_kind, choices) = match ty.base_type() {
        Ty::Bool => (
            "bool".to_string(),
            vec!["true".to_string(), "false".to_string()],
        ),
        Ty::Int => ("int".to_string(), Vec::new()),
        Ty::Decimal => ("decimal".to_string(), Vec::new()),
        Ty::Money(_) => ("money".to_string(), Vec::new()),
        Ty::Percent => ("percent".to_string(), Vec::new()),
        Ty::Date => ("date".to_string(), Vec::new()),
        Ty::Duration => ("duration".to_string(), Vec::new()),
        Ty::Physical(_) => ("physical".to_string(), Vec::new()),
        Ty::Enum(ename) => {
            let ch = program.enums.get(ename).map_or_default(|ei| {
                ei.variants
                    .iter()
                    .map(|(v, _)| format!("{ename}::{v}"))
                    .collect()
            });
            ("enum".to_string(), ch)
        }
        _ => ("string".to_string(), Vec::new()),
    };

    let leaf_label = subpath.last().map_or(path, String::as_str);
    let ty_str = ty.to_string();
    let prompt = format!("What is {} ({ty_str})?", humanize_field_name(leaf_label));

    out.push(IntakeQuestion {
        field: path.to_string(),
        param: param.to_string(),
        subpath: subpath.to_vec(),
        ty: ty_str,
        input_kind,
        choices,
        prompt,
        decisive,
    });
}

fn humanize_field_name(raw: &str) -> String {
    raw.replace(['_', '.'], " ")
}

fn collect_ast_field_order(block: &Block) -> BTreeMap<String, usize> {
    let mut order = BTreeMap::new();
    let mut seq = 0usize;
    scan_block_order(block, &mut order, &mut seq);
    order
}

fn scan_block_order(block: &Block, out: &mut BTreeMap<String, usize>, seq: &mut usize) {
    for stmt in &block.stmts {
        match stmt {
            Stmt::Let { value, .. }
            | Stmt::Return { value, .. }
            | Stmt::Expr { expr: value, .. } => {
                scan_expr_order(value, out, seq);
            }
            Stmt::Require {
                cond, else_expr, ..
            } => {
                scan_expr_order(cond, out, seq);
                scan_expr_order(else_expr, out, seq);
            }
        }
    }
    if let Some(tail) = &block.tail {
        scan_expr_order(tail, out, seq);
    }
}

fn scan_expr_order(expr: &Expr, out: &mut BTreeMap<String, usize>, seq: &mut usize) {
    if let Some(path) = extract_field_path(expr) {
        out.entry(path).or_insert_with(|| {
            let cur = *seq;
            *seq += 1;
            cur
        });
        return;
    }
    match &expr.kind {
        ExprKind::Binary { left, right, .. } => {
            scan_expr_order(left, out, seq);
            scan_expr_order(right, out, seq);
        }
        ExprKind::Unary { expr: inner, .. } => scan_expr_order(inner, out, seq),
        ExprKind::If {
            cond,
            then_branch,
            else_branch,
        } => {
            scan_expr_order(cond, out, seq);
            scan_block_order(then_branch, out, seq);
            if let Some(eb) = else_branch {
                scan_expr_order(eb, out, seq);
            }
        }
        ExprKind::Match { scrutinee, arms } => {
            scan_expr_order(scrutinee, out, seq);
            for arm in arms {
                scan_expr_order(&arm.body, out, seq);
            }
        }
        ExprKind::Block(b) => scan_block_order(b, out, seq),
        ExprKind::Call { callee, args } => {
            scan_expr_order(callee, out, seq);
            for a in args {
                scan_expr_order(a, out, seq);
            }
        }
        ExprKind::Discretionary(d) => {
            for sh in &d.safe_harbors {
                scan_expr_order(&sh.condition, out, seq);
                scan_expr_order(&sh.result, out, seq);
            }
        }
        _ => {}
    }
}

fn extract_field_path(expr: &Expr) -> Option<String> {
    match &expr.kind {
        ExprKind::Ident(n) => Some(n.clone()),
        ExprKind::FieldAccess { target, field } => {
            let b = extract_field_path(target)?;
            Some(format!("{b}.{field}"))
        }
        _ => None,
    }
}
