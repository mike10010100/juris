use crate::abduce::{collect_atoms, constrain_from_json};
use crate::emitter::{SmtEmitter, SmtVal, resolve_smt_type, ty_to_smt_sort};
use crate::solver::{
    SmtOptimizeQuery, SmtOptimizeRunResult, SmtOptimizeStatus, run_smt2_optimize,
    run_smt2_optimize_batch,
};
use juris_core::bitemporal::resolve_rule_family;
use juris_core::decimal::ExactDecimal;
use juris_core::ir::CheckedProgram;
use juris_core::types::Ty;
use juris_syntax::ast::{DateValue, OptimizeDecl, OptimizeDirection};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fmt::Write as _;

const OBJECTIVE_VAR: &str = "__juris_objective";

/// Optimization status for a single statutory objective.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum OptimizeOutcome {
    /// Exact global optimum attained at a concrete feasible point.
    Optimal,
    /// Exact limiting supremum or infimum approached across a strict inequality (`± ε`).
    SupremumOrInfimum,
    /// Objective is unbounded (`+oo` / `-oo`) on the given domain.
    Unbounded,
    /// Constraints are unsatisfiable (no feasible legal input exists).
    Infeasible,
    /// Solver returned `unknown`, timed out, or backend does not support optimization.
    Inconclusive,
}

/// Detailed optimization result for one declarative `optimize` block or ad-hoc rule query.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OptimizeItemResult {
    /// Human-readable objective description or rule name.
    pub name: String,
    /// Optimization direction (`Maximize` or `Minimize`).
    pub direction: OptimizeDirection,
    /// Final optimization status.
    pub outcome: OptimizeOutcome,
    /// Solver backend name.
    pub engine: String,
    /// Clean optimal or limiting objective value, when solved.
    pub optimal_value: Option<String>,
    /// Raw Z3 objective expression when an infinitesimal `epsilon` term is present.
    pub raw_bound: Option<String>,
    /// Concrete witness assignments attaining (or approaching) the optimum.
    pub witness: Option<BTreeMap<String, String>>,
    /// Human-readable summary.
    pub summary: String,
    /// Raw SMT-LIB2 optimization script submitted.
    pub smt2_script: Option<String>,
}

impl OptimizeItemResult {
    /// Render a single optimization result for CLI output.
    pub fn render_pretty(&self) -> String {
        let mut out = String::new();
        let badge = match self.outcome {
            OptimizeOutcome::Optimal => "[OPTIMAL]",
            OptimizeOutcome::SupremumOrInfimum => "[SUPREMUM/INFIMUM]",
            OptimizeOutcome::Unbounded => "[UNBOUNDED]",
            OptimizeOutcome::Infeasible => "[INFEASIBLE]",
            OptimizeOutcome::Inconclusive => "[INCONCLUSIVE]",
        };
        let _ = writeln!(
            out,
            "  {badge} \"{}\" ({} via {})\n    {}",
            self.name, self.direction, self.engine, self.summary
        );
        if let Some(val) = &self.optimal_value {
            let suffix = self
                .raw_bound
                .as_ref()
                .map_or_else(String::new, |rb| format!(" (limiting bound: {rb})"));
            let _ = writeln!(out, "    Optimal Value: {val}{suffix}");
        }
        if let Some(w) = &self.witness
            && !w.is_empty()
        {
            out.push_str("    Witness:\n");
            for (k, v) in w {
                let _ = writeln!(out, "      {k} = {v}");
            }
        }
        out
    }
}

/// Aggregate optimization report across all `optimize "..." { ... }` blocks in a [`CheckedProgram`].
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OptimizationReport {
    /// Source filename or package name.
    pub source_name: String,
    /// Total optimization objectives evaluated.
    pub total_objectives: usize,
    /// Count of solved (`Optimal` or `SupremumOrInfimum`) objectives.
    pub solved: usize,
    /// Count of unbounded objectives.
    pub unbounded: usize,
    /// Count of infeasible objectives.
    pub infeasible: usize,
    /// Count of inconclusive objectives.
    pub inconclusive: usize,
    /// Individual objective results.
    pub results: Vec<OptimizeItemResult>,
}

impl OptimizationReport {
    /// Return `true` iff every objective achieved an exact optimum or supremum/infimum.
    pub const fn all_solved(&self) -> bool {
        self.total_objectives == self.solved
    }

    /// Render a human-readable CLI optimization report.
    pub fn render_pretty(&self) -> String {
        let mut out = String::new();
        let _ = writeln!(
            out,
            "=== JURIS STATUTORY OPTIMIZATION (Z3 MAXSMT): {} ===",
            self.source_name
        );
        let _ = writeln!(
            out,
            "Summary: {}/{} solved, {} unbounded, {} infeasible, {} inconclusive\n",
            self.solved, self.total_objectives, self.unbounded, self.infeasible, self.inconclusive
        );
        for r in &self.results {
            out.push_str(&r.render_pretty());
        }
        out
    }
}

/// Configuration options for ad-hoc rule optimization via [`optimize_rule`].
#[derive(Debug, Clone, Default)]
pub struct RuleOptimizeOptions {
    /// Optimization goal (`Maximize` or `Minimize`).
    pub direction: Option<OptimizeDirection>,
    /// Optional partial concrete JSON inputs (omitted or `"unknown"` fields remain decision vars).
    pub known_inputs: serde_json::Map<String, serde_json::Value>,
    /// Optional explicit domain bounds keyed by variable or flattened field name (`"a"`, `"h__earned_income"`),
    /// formatted as `"lo..=hi"` or `"lo..hi"` (e.g., `"$0.00..=$600_000.00"`).
    pub bounds: BTreeMap<String, String>,
    /// Optional event date (valid time) for bitemporal rule resolution.
    pub event_date: Option<DateValue>,
    /// Optional enactment snapshot date (law time) for bitemporal rule resolution.
    pub as_of: Option<DateValue>,
}

struct PendingOptimize<'a> {
    idx: usize,
    decl: &'a OptimizeDecl,
    query: SmtOptimizeQuery,
    tracked_meta: Vec<(String, Ty)>,
    list_caveat: Option<String>,
}

/// Run all declarative `optimize "..." { maximize|minimize ... }` blocks in a [`CheckedProgram`],
/// batching all Z3 `Optimize` calls into a single solver invocation when using `uv`.
pub fn optimize_program(program: &CheckedProgram) -> OptimizationReport {
    let mut results: Vec<Option<OptimizeItemResult>> = vec![None; program.optimizes.len()];
    let mut pending: Vec<PendingOptimize<'_>> = Vec::new();

    for (idx, decl) in program.optimizes.iter().enumerate() {
        match prepare_decl_query(program, decl) {
            Ok((query, tracked_meta, list_caveat)) => {
                pending.push(PendingOptimize {
                    idx,
                    decl,
                    query,
                    tracked_meta,
                    list_caveat,
                });
            }
            Err(err_res) => {
                results[idx] = Some(*err_res);
            }
        }
    }

    if !pending.is_empty() {
        let batch_queries: Vec<SmtOptimizeQuery> =
            pending.iter().map(|p| p.query.clone()).collect();
        let runs = run_smt2_optimize_batch(&batch_queries);
        for (item, run) in pending.into_iter().zip(runs) {
            results[item.idx] = Some(convert_run_result(
                program,
                item.decl.name.clone(),
                item.decl.direction,
                &item.tracked_meta,
                item.list_caveat.as_deref(),
                run,
            ));
        }
    }

    let results: Vec<OptimizeItemResult> = results.into_iter().flatten().collect();
    let solved = results
        .iter()
        .filter(|r| {
            matches!(
                r.outcome,
                OptimizeOutcome::Optimal | OptimizeOutcome::SupremumOrInfimum
            )
        })
        .count();
    let unbounded = results
        .iter()
        .filter(|r| r.outcome == OptimizeOutcome::Unbounded)
        .count();
    let infeasible = results
        .iter()
        .filter(|r| r.outcome == OptimizeOutcome::Infeasible)
        .count();
    let inconclusive = results
        .iter()
        .filter(|r| r.outcome == OptimizeOutcome::Inconclusive)
        .count();

    OptimizationReport {
        source_name: program.source_name.clone(),
        total_objectives: results.len(),
        solved,
        unbounded,
        infeasible,
        inconclusive,
        results,
    }
}

/// Optimize a single numeric rule (`maximize` or `minimize`) over its decision parameters,
/// optionally fixing partial JSON inputs and constraining decision variables with explicit bounds.
pub fn optimize_rule(
    program: &CheckedProgram,
    rule_name: &str,
    opts: &RuleOptimizeOptions,
) -> Result<OptimizeItemResult, String> {
    let direction = opts.direction.unwrap_or(OptimizeDirection::Maximize);
    let snapshot = match (opts.event_date, opts.as_of) {
        (Some(ed), Some(ao)) => Some((ed, ao)),
        (Some(ed), None) => Some((ed, ed)),
        (None, Some(ao)) => Some((ao, ao)),
        (None, None) => None,
    };

    let rule = if let Some((ed, ao)) = snapshot {
        let res = resolve_rule_family(program, rule_name, ed, ao);
        res.winners
            .first()
            .and_then(|&i| program.rules.get(i))
            .ok_or_else(|| format!("no active rule `{rule_name}` at event={ed}, as_of={ao}"))?
    } else {
        program
            .rules
            .iter()
            .find(|r| r.name == rule_name)
            .ok_or_else(|| format!("unknown rule `{rule_name}`"))?
    };

    let obj_sort = match rule.return_type.base_type() {
        Ty::Int | Ty::Duration => "Int",
        Ty::Decimal | Ty::Money(_) | Ty::Percent | Ty::Physical(_) => "Real",
        other => {
            return Err(format!(
                "rule `{rule_name}` returns `{other}`, which is not an ordered numeric type for optimization"
            ));
        }
    };

    let mut emitter = SmtEmitter::with_context(program, snapshot, BTreeMap::new(), 0);
    let mut param_vals: Vec<(String, SmtVal)> = Vec::new();
    let mut decision_vars: Vec<String> = Vec::new();

    for (pname, pty) in &rule.param_types {
        let smt_val = emitter.declare_var(pname, pty)?;
        if let Some(jval) = opts.known_inputs.get(pname) {
            constrain_from_json(
                program,
                &mut emitter,
                &smt_val,
                pty,
                jval,
                &mut decision_vars,
            )?;
        } else {
            collect_atoms(&smt_val, &mut decision_vars);
        }
        param_vals.push((pname.clone(), smt_val));
    }

    // Validate that every user-supplied `--bound` refers to an actual tracked variable
    let tracked_snapshot = emitter.tracked_vars.clone();
    for bkey in opts.bounds.keys() {
        if !tracked_snapshot.iter().any(|(vname, _)| vname == bkey) {
            let valid: Vec<&str> = tracked_snapshot.iter().map(|(n, _)| n.as_str()).collect();
            return Err(format!(
                "unknown bound variable `{bkey}` for rule `{rule_name}` (available variables: {})",
                valid.join(", ")
            ));
        }
    }

    // Apply explicit user-supplied bounds (and default non-negativity for unguarded Money/Physical/Percent)
    for (vname, vty) in &tracked_snapshot {
        if let Some(raw_range) = opts.bounds.get(vname) {
            let assertion = parse_range_assertion(vname, raw_range, vty.base_type())?;
            emitter.extra_assertions.push(assertion);
        } else if decision_vars.contains(vname) && !matches!(vty, Ty::Bounded { .. }) {
            match vty.base_type() {
                Ty::Money(_) | Ty::Physical(_) => {
                    emitter
                        .extra_assertions
                        .push(format!("(assert (>= {vname} 0.0))"));
                }
                Ty::Percent => {
                    emitter
                        .extra_assertions
                        .push(format!("(assert (and (>= {vname} 0.0) (<= {vname} 1.0)))"));
                }
                _ => {}
            }
        }
    }

    let obj_expr = emitter.inline_rule_with_vals(rule, param_vals)?.as_atom()?;
    let smt2_body = build_optimize_body(&emitter, obj_sort, &obj_expr, None);
    let query = SmtOptimizeQuery {
        smt2_body,
        objective_var: OBJECTIVE_VAR.to_string(),
        objective_sort: obj_sort.to_string(),
        maximize: direction == OptimizeDirection::Maximize,
        tracked_vars: decision_vars,
    };

    let list_caveat = emitter.bounded_list_caveat();
    let run = run_smt2_optimize(&query);
    Ok(convert_run_result(
        program,
        format!("{direction} {rule_name}"),
        direction,
        &emitter.tracked_vars,
        list_caveat.as_deref(),
        run,
    ))
}

#[allow(clippy::type_complexity)]
fn prepare_decl_query(
    program: &CheckedProgram,
    decl: &OptimizeDecl,
) -> Result<(SmtOptimizeQuery, Vec<(String, Ty)>, Option<String>), Box<OptimizeItemResult>> {
    let mut emitter = SmtEmitter::new(program);
    if let Some(g) = &decl.guard {
        emitter.infer_list_bounds_from_guard(g);
    }

    let mut env = BTreeMap::new();
    for qv in &decl.vars {
        let ty = resolve_smt_type(program, &qv.ty);
        match emitter.declare_var(&qv.name, &ty) {
            Ok(v) => {
                env.insert(qv.name.clone(), v);
            }
            Err(e) => {
                return Err(Box::new(OptimizeItemResult {
                    name: decl.name.clone(),
                    direction: decl.direction,
                    outcome: OptimizeOutcome::Inconclusive,
                    engine: "smt-emitter".to_string(),
                    optimal_value: None,
                    raw_bound: None,
                    witness: None,
                    summary: e,
                    smt2_script: None,
                }));
            }
        }
    }

    let guard_smt = match &decl.guard {
        Some(g) => match emitter.emit_expr(g, &env).and_then(|v| v.as_atom()) {
            Ok(s) => Some(s),
            Err(e) => {
                return Err(Box::new(OptimizeItemResult {
                    name: decl.name.clone(),
                    direction: decl.direction,
                    outcome: OptimizeOutcome::Inconclusive,
                    engine: "smt-emitter".to_string(),
                    optimal_value: None,
                    raw_bound: None,
                    witness: None,
                    summary: e,
                    smt2_script: None,
                }));
            }
        },
        None => None,
    };

    let obj_smt = match emitter
        .emit_expr(&decl.objective, &env)
        .and_then(|v| v.as_atom())
    {
        Ok(s) => s,
        Err(e) => {
            return Err(Box::new(OptimizeItemResult {
                name: decl.name.clone(),
                direction: decl.direction,
                outcome: OptimizeOutcome::Inconclusive,
                engine: "smt-emitter".to_string(),
                optimal_value: None,
                raw_bound: None,
                witness: None,
                summary: e,
                smt2_script: None,
            }));
        }
    };

    let obj_sort = if decl_objective_is_int(program, &decl.objective) {
        "Int"
    } else {
        "Real"
    };
    let smt2_body = build_optimize_body(&emitter, obj_sort, &obj_smt, guard_smt.as_deref());
    let tracked: Vec<String> = emitter
        .tracked_vars
        .iter()
        .map(|(n, _)| n.clone())
        .collect();
    let list_caveat = emitter.bounded_list_caveat();
    let query = SmtOptimizeQuery {
        smt2_body,
        objective_var: OBJECTIVE_VAR.to_string(),
        objective_sort: obj_sort.to_string(),
        maximize: decl.direction == OptimizeDirection::Maximize,
        tracked_vars: tracked,
    };
    Ok((query, emitter.tracked_vars, list_caveat))
}

fn decl_objective_is_int(program: &CheckedProgram, expr: &juris_syntax::ast::Expr) -> bool {
    use juris_syntax::ast::ExprKind;
    match &expr.kind {
        ExprKind::IntLit(_) | ExprKind::DurationLit { .. } => true,
        ExprKind::Call { callee, .. } => match &callee.kind {
            ExprKind::Ident(n)
                if matches!(
                    n.as_str(),
                    "len" | "days_between" | "day_of_week" | "business_days_between"
                ) =>
            {
                true
            }
            ExprKind::Ident(n) => program
                .rules
                .iter()
                .find(|r| r.name == *n)
                .is_some_and(|r| matches!(r.return_type.base_type(), Ty::Int | Ty::Duration)),
            _ => false,
        },
        ExprKind::Block(b) => b
            .tail
            .as_deref()
            .is_some_and(|t| decl_objective_is_int(program, t)),
        _ => false,
    }
}

fn build_optimize_body(
    emitter: &SmtEmitter<'_>,
    obj_sort: &str,
    obj_expr: &str,
    guard_smt: Option<&str>,
) -> String {
    let mut s = String::new();
    for d in &emitter.declarations {
        s.push_str(d);
        s.push('\n');
    }
    let _ = writeln!(s, "(declare-const {OBJECTIVE_VAR} {obj_sort})");
    for a in &emitter.extra_assertions {
        s.push_str(a);
        s.push('\n');
    }
    if let Some(g) = guard_smt {
        let _ = writeln!(s, "(assert {g})");
    }
    let _ = writeln!(s, "(assert (= {OBJECTIVE_VAR} {obj_expr}))");
    s
}

fn decode_enum_witness(
    program: &CheckedProgram,
    tracked_meta: &[(String, Ty)],
    raw_model: BTreeMap<String, String>,
) -> BTreeMap<String, String> {
    let ty_map: BTreeMap<&str, &Ty> = tracked_meta.iter().map(|(n, t)| (n.as_str(), t)).collect();
    let mut out = BTreeMap::new();
    for (k, v) in raw_model {
        let decoded = if let Some(ty) = ty_map.get(k.as_str())
            && let Ty::Enum(ename) = ty.base_type()
            && let Ok(idx) = v.parse::<usize>()
            && let Some(einfo) = program.enums.get(ename)
            && let Some((vname, _)) = einfo.variants.get(idx)
        {
            format!("{ename}::{vname}")
        } else {
            v
        };
        out.insert(k, decoded);
    }
    out
}

fn convert_run_result(
    program: &CheckedProgram,
    name: String,
    direction: OptimizeDirection,
    tracked_meta: &[(String, Ty)],
    list_caveat: Option<&str>,
    run: SmtOptimizeRunResult,
) -> OptimizeItemResult {
    let caveat = list_caveat.map_or_else(String::new, |c| format!(" [{c}]"));
    match run.status {
        SmtOptimizeStatus::Optimal { value, model } => {
            let witness = decode_enum_witness(program, tracked_meta, model);
            OptimizeItemResult {
                name,
                direction,
                outcome: OptimizeOutcome::Optimal,
                engine: run.engine.to_string(),
                optimal_value: Some(value.clone()),
                raw_bound: None,
                witness: Some(witness),
                summary: format!("exact global {direction} optimum = {value}{caveat}"),
                smt2_script: Some(run.smt2_script),
            }
        }
        SmtOptimizeStatus::SupremumOrInfimum {
            bound,
            raw_bound,
            model,
        } => {
            let witness = decode_enum_witness(program, tracked_meta, model);
            let kind = if direction == OptimizeDirection::Maximize {
                "supremum"
            } else {
                "infimum"
            };
            OptimizeItemResult {
                name,
                direction,
                outcome: OptimizeOutcome::SupremumOrInfimum,
                engine: run.engine.to_string(),
                optimal_value: Some(bound.clone()),
                raw_bound: Some(raw_bound),
                witness: Some(witness),
                summary: format!(
                    "exact {kind} across strict boundary = {bound} (approached as ε -> 0+){caveat}"
                ),
                smt2_script: Some(run.smt2_script),
            }
        }
        SmtOptimizeStatus::Unbounded { bound } => OptimizeItemResult {
            name,
            direction,
            outcome: OptimizeOutcome::Unbounded,
            engine: run.engine.to_string(),
            optimal_value: Some(bound.clone()),
            raw_bound: None,
            witness: None,
            summary: format!(
                "objective is UNBOUNDED ({bound}) — supply finite domain bounds via `--bounds` or `in lo..=hi`"
            ),
            smt2_script: Some(run.smt2_script),
        },
        SmtOptimizeStatus::Unsat => OptimizeItemResult {
            name,
            direction,
            outcome: OptimizeOutcome::Infeasible,
            engine: run.engine.to_string(),
            optimal_value: None,
            raw_bound: None,
            witness: None,
            summary: "INFEASIBLE — no input satisfies the domain constraints".to_string(),
            smt2_script: Some(run.smt2_script),
        },
        SmtOptimizeStatus::Unknown(reason) => OptimizeItemResult {
            name,
            direction,
            outcome: OptimizeOutcome::Inconclusive,
            engine: run.engine.to_string(),
            optimal_value: None,
            raw_bound: None,
            witness: None,
            summary: format!("solver returned unknown: {reason}"),
            smt2_script: Some(run.smt2_script),
        },
    }
}

pub(crate) fn parse_range_assertion(
    var: &str,
    raw_range: &str,
    base_ty: &Ty,
) -> Result<String, String> {
    let (lo_str, hi_str, inclusive) = if let Some((l, h)) = raw_range.split_once("..=") {
        (l.trim(), h.trim(), true)
    } else if let Some((l, h)) = raw_range.split_once("..") {
        (l.trim(), h.trim(), false)
    } else {
        return Err(format!(
            "invalid bound `{raw_range}` for `{var}`: expected `lo..=hi` or `lo..hi`"
        ));
    };

    let lo = scalar_bound_to_smt(lo_str, base_ty)?;
    let hi = scalar_bound_to_smt(hi_str, base_ty)?;
    let hi_op = if inclusive { "<=" } else { "<" };
    Ok(format!(
        "(assert (and (>= {var} {lo}) ({hi_op} {var} {hi})))"
    ))
}

fn scalar_bound_to_smt(raw: &str, base_ty: &Ty) -> Result<String, String> {
    let sort = ty_to_smt_sort(base_ty)?;
    if sort == "Int" {
        let i: i128 = raw
            .replace('_', "")
            .parse()
            .map_err(|_| format!("invalid Int bound `{raw}`"))?;
        return Ok(if i < 0 {
            format!("(- {})", -i)
        } else {
            i.to_string()
        });
    }
    let clean = raw
        .replace(['$', ',', '_'], "")
        .trim_end_matches(".ft")
        .trim_end_matches(".sqft")
        .trim_end_matches(".mph")
        .trim_end_matches(".acres")
        .to_string();
    let d = if let Some(p) = clean.strip_suffix('%') {
        ExactDecimal::parse_percent(p)?
    } else {
        ExactDecimal::parse(&clean)?
    };
    Ok(d.to_smt_real())
}
