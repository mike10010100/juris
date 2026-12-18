use crate::deontic_smt::{format_finding_detail, verify_deontic_smt};
use crate::emitter::{SmtEmitter, resolve_smt_type, smt_val_eq, ty_to_smt_sort};
use crate::solver::{SmtRunResult, SmtStatus, SolverEngine, run_smt2_batch};
use juris_core::bitemporal::{find_retroactive_items, find_static_rule_conflicts};
use juris_core::ir::{CheckedProgram, CheckedRule};
use juris_core::precedent::{find_appellate_split_candidates, find_zombie_precedents};
use juris_core::types::Ty;
use juris_eval::check_deontic_consistency;
use juris_syntax::ast::{BinaryOp, Expr, ExprKind, PreemptionMode, VerifyDecl, VerifyKind};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fmt::Write as _;

/// Verification verdict for a single `verify` property.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum VerifyOutcome {
    /// Universally proved (`unsat` on negated goal or 0 static violations).
    Proved,
    /// Disproved with a concrete solver counterexample.
    CounterexampleFound,
    /// Failed a deterministic static or bitemporal check.
    FailedStatic,
    /// Solver returned `unknown` or was unavailable.
    Inconclusive,
}

/// Detailed verification result for one `verify` declaration.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PropertyResult {
    /// Property description string.
    pub name: String,
    /// Final verification verdict.
    pub outcome: VerifyOutcome,
    /// Engine that produced the verdict.
    pub engine: String,
    /// Human-readable summary.
    pub summary: String,
    /// Concrete counterexample variable assignments or violation details, when failed.
    pub counterexample: Option<BTreeMap<String, String>>,
    /// Raw SMT-LIB2 script submitted (for `forall` properties).
    pub smt2_script: Option<String>,
}

/// Aggregate report across all `verify` declarations in a [`CheckedProgram`].
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VerificationReport {
    /// Source filename verified.
    pub source_name: String,
    /// Total number of `verify` blocks checked.
    pub total_properties: usize,
    /// Count of proved properties.
    pub proved: usize,
    /// Count of violated/failed properties.
    pub failed: usize,
    /// Count of inconclusive properties.
    pub inconclusive: usize,
    /// Individual property verdicts.
    pub results: Vec<PropertyResult>,
}

impl VerificationReport {
    /// Return `true` iff every property was proved with zero failures or inconclusives.
    pub const fn all_passed(&self) -> bool {
        self.failed == 0 && self.inconclusive == 0
    }

    /// Render a human-readable CLI verification report.
    pub fn render_pretty(&self) -> String {
        let mut out = String::new();
        let _ = writeln!(
            out,
            "=== JURIS FORMAL VERIFICATION: {} ===",
            self.source_name
        );
        let _ = writeln!(
            out,
            "Summary: {}/{} proved, {} failed/counterexample, {} inconclusive\n",
            self.proved, self.total_properties, self.failed, self.inconclusive
        );
        for r in &self.results {
            let badge = match r.outcome {
                VerifyOutcome::Proved => "[PROVED]",
                VerifyOutcome::CounterexampleFound => "[COUNTEREXAMPLE]",
                VerifyOutcome::FailedStatic => "[FAILED]",
                VerifyOutcome::Inconclusive => "[INCONCLUSIVE]",
            };
            let _ = writeln!(
                out,
                "  {badge} \"{}\" (via {})\n    {}",
                r.name, r.engine, r.summary
            );
            if let Some(ce) = &r.counterexample
                && !ce.is_empty()
            {
                out.push_str("    Counterexample:\n");
                for (k, v) in ce {
                    let _ = writeln!(out, "      {k} = {v}");
                }
            }
        }
        out
    }
}

struct PreparedForall {
    idx: usize,
    name: String,
    primary_script: String,
    bilinear_script: Option<String>,
    tracked: Vec<String>,
    date_vars: std::collections::BTreeSet<String>,
    list_caveat: Option<String>,
}

/// Verify all `verify "..." { ... }` blocks declared in a [`CheckedProgram`].
///
/// Batches all `forall` SMT-LIB2 queries through [`run_smt2_batch`] so solver startup
/// is amortized across every universal property in the program. For bilinear product
/// inequalities (`a1 * b1 >= a2 * b2`), attempts sound pure-`QF_LRA` factorwise
/// monotonicity first and falls back automatically to the exact nonlinear query if needed.
pub fn verify_program(program: &CheckedProgram) -> VerificationReport {
    let mut results: Vec<Option<PropertyResult>> = vec![None; program.verifies.len()];
    let mut pending_smt: Vec<PreparedForall> = Vec::new();

    for (idx, v) in program.verifies.iter().enumerate() {
        match &v.kind {
            VerifyKind::Forall { vars, guard, body } => {
                match prepare_forall_query(program, idx, v, vars, guard.as_deref(), body) {
                    Ok(prepared) => pending_smt.push(prepared),
                    Err(err_res) => {
                        results[idx] = Some(*err_res);
                    }
                }
            }
            _ => {
                results[idx] = Some(verify_non_forall(program, v));
            }
        }
    }

    if !pending_smt.is_empty() {
        let first_pass_input: Vec<(String, Vec<String>)> = pending_smt
            .iter()
            .map(|p| {
                let script = p
                    .bilinear_script
                    .as_ref()
                    .unwrap_or(&p.primary_script)
                    .clone();
                (script, p.tracked.clone())
            })
            .collect();
        let first_runs = run_smt2_batch(&first_pass_input);

        let mut fallback_queries: Vec<PreparedForall> = Vec::new();
        for (prep, run) in pending_smt.into_iter().zip(first_runs) {
            if prep.bilinear_script.is_some() {
                if matches!(run.status, SmtStatus::Unsat) {
                    results[prep.idx] = Some(smt_run_to_property_result(
                        prep.name,
                        run,
                        prep.list_caveat.as_deref(),
                        &prep.date_vars,
                        true,
                    ));
                } else {
                    // Bilinear sufficient check did not close the goal — fall back to the exact formula
                    fallback_queries.push(prep);
                }
            } else {
                results[prep.idx] = Some(smt_run_to_property_result(
                    prep.name,
                    run,
                    prep.list_caveat.as_deref(),
                    &prep.date_vars,
                    false,
                ));
            }
        }

        if !fallback_queries.is_empty() {
            let fb_input: Vec<(String, Vec<String>)> = fallback_queries
                .iter()
                .map(|p| (p.primary_script.clone(), p.tracked.clone()))
                .collect();
            let fb_runs = run_smt2_batch(&fb_input);
            for (prep, run) in fallback_queries.into_iter().zip(fb_runs) {
                results[prep.idx] = Some(smt_run_to_property_result(
                    prep.name,
                    run,
                    prep.list_caveat.as_deref(),
                    &prep.date_vars,
                    false,
                ));
            }
        }
    }

    let results: Vec<PropertyResult> = results.into_iter().flatten().collect();
    let proved = results
        .iter()
        .filter(|r| r.outcome == VerifyOutcome::Proved)
        .count();
    let failed = results
        .iter()
        .filter(|r| {
            matches!(
                r.outcome,
                VerifyOutcome::CounterexampleFound | VerifyOutcome::FailedStatic
            )
        })
        .count();
    let inconclusive = results
        .iter()
        .filter(|r| r.outcome == VerifyOutcome::Inconclusive)
        .count();

    VerificationReport {
        source_name: program.source_name.clone(),
        total_properties: results.len(),
        proved,
        failed,
        inconclusive,
        results,
    }
}

fn prepare_forall_query(
    program: &CheckedProgram,
    idx: usize,
    decl: &VerifyDecl,
    vars: &[juris_syntax::ast::QuantVar],
    guard: Option<&Expr>,
    body: &Expr,
) -> Result<PreparedForall, Box<PropertyResult>> {
    let mut emitter = SmtEmitter::new(program);
    emitter.infer_calendar_horizon_from_vars(vars);
    if let Some(g) = guard {
        emitter.infer_list_bounds_from_guard(g);
    }
    let mut env = BTreeMap::new();

    for qv in vars {
        let ty = resolve_smt_type(program, &qv.ty);
        match emitter.declare_var(&qv.name, &ty) {
            Ok(v) => {
                env.insert(qv.name.clone(), v);
            }
            Err(e) => {
                return Err(Box::new(PropertyResult {
                    name: decl.name.clone(),
                    outcome: VerifyOutcome::Inconclusive,
                    engine: "smt-emitter".to_string(),
                    summary: e,
                    counterexample: None,
                    smt2_script: None,
                }));
            }
        }
    }

    let guard_smt = match guard {
        Some(g) => match emitter.emit_expr(g, &env).and_then(|v| v.as_atom()) {
            Ok(s) => Some(s),
            Err(e) => {
                return Err(Box::new(PropertyResult {
                    name: decl.name.clone(),
                    outcome: VerifyOutcome::Inconclusive,
                    engine: "smt-emitter".to_string(),
                    summary: e,
                    counterexample: None,
                    smt2_script: None,
                }));
            }
        },
        None => None,
    };

    // Check if the body is a bilinear product comparison (`a1 * b1 >= a2 * b2` or `<=`)
    // that admits a sound pure-QF_LRA factorwise monotonicity proof before emitting nonlinear products.
    let bilinear_script = try_build_bilinear_script(program, vars, guard, body)
        .ok()
        .flatten();

    let body_smt = match emitter.emit_expr(body, &env).and_then(|v| v.as_atom()) {
        Ok(s) => s,
        Err(e) => {
            return Err(Box::new(PropertyResult {
                name: decl.name.clone(),
                outcome: VerifyOutcome::Inconclusive,
                engine: "smt-emitter".to_string(),
                summary: e,
                counterexample: None,
                smt2_script: None,
            }));
        }
    };

    let negated_goal = guard_smt.map_or_else(
        || format!("(not {body_smt})"),
        |g| format!("(and {g} (not {body_smt}))"),
    );
    let primary_script = emitter.build_script(&negated_goal);
    let tracked: Vec<String> = emitter
        .tracked_vars
        .iter()
        .map(|(n, _)| n.clone())
        .collect();
    let date_vars: std::collections::BTreeSet<String> = emitter
        .tracked_vars
        .iter()
        .filter(|(_, ty)| *ty.base_type() == juris_core::types::Ty::Date)
        .map(|(n, _)| n.clone())
        .collect();
    let list_caveat = emitter.bounded_list_caveat();
    Ok(PreparedForall {
        idx,
        name: decl.name.clone(),
        primary_script,
        bilinear_script,
        tracked,
        date_vars,
        list_caveat,
    })
}

fn try_build_bilinear_script(
    program: &CheckedProgram,
    vars: &[juris_syntax::ast::QuantVar],
    guard: Option<&Expr>,
    body: &Expr,
) -> Result<Option<String>, String> {
    let ExprKind::Binary { op, left, right } = &body.kind else {
        return Ok(None);
    };
    let (hi_expr, lo_expr) = match op {
        BinaryOp::Ge => (left.as_ref(), right.as_ref()),
        BinaryOp::Le => (right.as_ref(), left.as_ref()),
        _ => return Ok(None),
    };

    let mut emitter = SmtEmitter::new(program);
    emitter.infer_calendar_horizon_from_vars(vars);
    if let Some(g) = guard {
        emitter.infer_list_bounds_from_guard(g);
    }
    let mut env = BTreeMap::new();
    for qv in vars {
        let ty = resolve_smt_type(program, &qv.ty);
        let v = emitter.declare_var(&qv.name, &ty)?;
        env.insert(qv.name.clone(), v);
    }

    let Some((a1, b1)) = emitter.emit_bilinear_factors(hi_expr, &env)? else {
        return Ok(None);
    };
    let Some((a2, b2)) = emitter.emit_bilinear_factors(lo_expr, &env)? else {
        return Ok(None);
    };
    let guard_smt = match guard {
        Some(g) => Some(emitter.emit_expr(g, &env)?.as_atom()?),
        None => None,
    };

    // Sound sufficient linear condition: (a2 >= 0) ∧ (b2 >= 0) ∧ (a1 >= a2) ∧ (b1 >= b2) => a1*b1 >= a2*b2
    let sufficient = format!("(and (>= {a2} 0.0) (>= {b2} 0.0) (>= {a1} {a2}) (>= {b1} {b2}))");
    let negated = guard_smt.map_or_else(
        || format!("(not {sufficient})"),
        |g| format!("(and {g} (not {sufficient}))"),
    );
    Ok(Some(emitter.build_script(&negated)))
}

fn smt_run_to_property_result(
    name: String,
    run: SmtRunResult,
    list_caveat: Option<&str>,
    date_vars: &std::collections::BTreeSet<String>,
    via_bilinear: bool,
) -> PropertyResult {
    let caveat = list_caveat.map_or_else(String::new, |c| format!(" [{c}]"));
    match run.status {
        SmtStatus::Unsat => {
            let engine = if via_bilinear {
                format!("{} (bilinear factor decomposition)", run.engine)
            } else {
                run.engine.to_string()
            };
            let summary = if via_bilinear {
                format!(
                    "universally proved via sound factorwise product monotonicity (a1 >= a2 >= 0 ∧ b1 >= b2 >= 0 => a1*b1 >= a2*b2){caveat}"
                )
            } else {
                format!(
                    "universally proved (unsat on negated property across all valid inputs and bounded discretionary values){caveat}"
                )
            };
            PropertyResult {
                name,
                outcome: VerifyOutcome::Proved,
                engine,
                summary,
                counterexample: None,
                smt2_script: Some(run.smt2_script),
            }
        }
        SmtStatus::Sat(mut model) => {
            for (k, v) in &mut model {
                if date_vars.contains(k)
                    && let Ok(days) = v.trim().parse::<i64>()
                {
                    *v = juris_core::date::civil_from_days(days).to_string();
                }
            }
            PropertyResult {
                name,
                outcome: VerifyOutcome::CounterexampleFound,
                engine: run.engine.to_string(),
                summary: format!(
                    "property VIOLATED — solver found concrete counterexample!{caveat}"
                ),
                counterexample: Some(model),
                smt2_script: Some(run.smt2_script),
            }
        }
        SmtStatus::Unknown(reason) => {
            if run.engine == SolverEngine::PureRustFallback {
                PropertyResult {
                    name,
                    outcome: VerifyOutcome::Inconclusive,
                    engine: run.engine.to_string(),
                    summary: format!(
                        "SMT-LIB2 script emitted; install `z3` or `cvc5` for automated proof ({reason})"
                    ),
                    counterexample: None,
                    smt2_script: Some(run.smt2_script),
                }
            } else {
                PropertyResult {
                    name,
                    outcome: VerifyOutcome::Inconclusive,
                    engine: run.engine.to_string(),
                    summary: format!("solver returned unknown: {reason}"),
                    counterexample: None,
                    smt2_script: Some(run.smt2_script),
                }
            }
        }
    }
}

fn verify_non_forall(program: &CheckedProgram, decl: &VerifyDecl) -> PropertyResult {
    match &decl.kind {
        VerifyKind::ForbidRetroactive { domain } => {
            let (retro_rules, retro_repeals) = find_retroactive_items(program, domain.as_deref());
            if retro_rules.is_empty() && retro_repeals.is_empty() {
                PropertyResult {
                    name: decl.name.clone(),
                    outcome: VerifyOutcome::Proved,
                    engine: "bitemporal static verifier".to_string(),
                    summary: format!(
                        "no retroactive rules (effective_start < enacted) found{}",
                        domain
                            .as_ref()
                            .map_or_else(String::new, |d| format!(" in domain `{d}`"))
                    ),
                    counterexample: None,
                    smt2_script: None,
                }
            } else {
                let mut ce = BTreeMap::new();
                for r in &retro_rules {
                    ce.insert(
                        r.name.clone(),
                        format!(
                            "domain={}, effective={}, enacted={}",
                            r.domain,
                            r.temporal
                                .effective_start
                                .map_or_else(String::new, |d| d.to_string()),
                            r.temporal
                                .enacted
                                .map_or_else(String::new, |d| d.to_string())
                        ),
                    );
                }
                PropertyResult {
                    name: decl.name.clone(),
                    outcome: VerifyOutcome::FailedStatic,
                    engine: "bitemporal static verifier".to_string(),
                    summary: format!(
                        "EX POST FACTO VIOLATION: found {} retroactive rule(s)",
                        retro_rules.len()
                    ),
                    counterexample: Some(ce),
                    smt2_script: None,
                }
            }
        }
        VerifyKind::NoConflicts => {
            let conflicts = find_static_rule_conflicts(program);
            if conflicts.is_empty() {
                PropertyResult {
                    name: decl.name.clone(),
                    outcome: VerifyOutcome::Proved,
                    engine: "defeasible authority analyzer".to_string(),
                    summary: "0 unresolved same-tier overlapping rules".to_string(),
                    counterexample: None,
                    smt2_script: None,
                }
            } else {
                let mut ce = BTreeMap::new();
                for c in &conflicts {
                    ce.insert(
                        c.target.clone(),
                        format!(
                            "{} vs {} at {} ({})",
                            c.rule_a, c.rule_b, c.authority, c.overlap_description
                        ),
                    );
                }
                PropertyResult {
                    name: decl.name.clone(),
                    outcome: VerifyOutcome::FailedStatic,
                    engine: "defeasible authority analyzer".to_string(),
                    summary: format!(
                        "found {} unresolved same-tier rule conflict(s)",
                        conflicts.len()
                    ),
                    counterexample: Some(ce),
                    smt2_script: None,
                }
            }
        }
        VerifyKind::DeonticConsistent { target } => {
            let static_res = check_deontic_consistency(program, target);
            let smt_res = verify_deontic_smt(program, target);

            match (static_res, smt_res) {
                (Err(e), _) => PropertyResult {
                    name: decl.name.clone(),
                    outcome: VerifyOutcome::FailedStatic,
                    engine: "deontic normative verifier".to_string(),
                    summary: e.to_string(),
                    counterexample: None,
                    smt2_script: None,
                },
                (Ok(static_issues), Ok(smt_report)) if !smt_report.findings.is_empty() => {
                    let mut ce = BTreeMap::new();
                    for (idx, f) in smt_report.findings.iter().enumerate() {
                        ce.insert(format!("{}_{}", f.kind, idx + 1), format_finding_detail(f));
                    }
                    for issue in &static_issues {
                        ce.entry(issue.clause_a.clone())
                            .or_insert_with(|| issue.message.clone());
                    }
                    PropertyResult {
                        name: decl.name.clone(),
                        outcome: VerifyOutcome::CounterexampleFound,
                        engine: format!(
                            "deontic symbolic SMT model checker ({}, K={} steps)",
                            smt_report.engine, smt_report.horizon_steps
                        ),
                        summary: format!(
                            "deontic contract `{target}` failed symbolic model checking ({} violation(s) found across {} modeled clauses)",
                            smt_report.findings.len(),
                            smt_report.clauses_modeled
                        ),
                        counterexample: Some(ce),
                        smt2_script: smt_report.smt2_script,
                    }
                }
                (Ok(static_issues), Ok(smt_report)) if !static_issues.is_empty() => {
                    let mut ce = BTreeMap::new();
                    for i in &static_issues {
                        ce.insert(i.clause_a.clone(), i.message.clone());
                    }
                    PropertyResult {
                        name: decl.name.clone(),
                        outcome: VerifyOutcome::FailedStatic,
                        engine: "deontic normative verifier".to_string(),
                        summary: format!(
                            "deontic contract `{target}` has {} normative inconsistency/inconsistencies",
                            static_issues.len()
                        ),
                        counterexample: Some(ce),
                        smt2_script: smt_report.smt2_script,
                    }
                }
                (Ok(_), Ok(smt_report)) if smt_report.proved => PropertyResult {
                    name: decl.name.clone(),
                    outcome: VerifyOutcome::Proved,
                    engine: format!(
                        "deontic symbolic SMT model checker ({}, K={} steps)",
                        smt_report.engine, smt_report.horizon_steps
                    ),
                    summary: format!(
                        "deontic contract `{target}` proved consistent across {} clauses (0 reachable Catch-22 conflicts, 0 statutory floor violations across all event interleavings, valid parameter bounds, compliant execution trace proved)",
                        smt_report.clauses_modeled
                    ),
                    counterexample: None,
                    smt2_script: smt_report.smt2_script,
                },
                (Ok(_), Ok(smt_report)) => PropertyResult {
                    name: decl.name.clone(),
                    outcome: VerifyOutcome::Inconclusive,
                    engine: format!("deontic symbolic SMT model checker ({})", smt_report.engine),
                    summary: format!(
                        "deontic contract `{target}` passed static checks, but K-step symbolic interleaving proof is inconclusive (solver unavailable, timed out, or returned unknown: {})",
                        smt_report.engine
                    ),
                    counterexample: None,
                    smt2_script: smt_report.smt2_script,
                },
                (Ok(static_issues), Err(smt_err)) => {
                    if static_issues.is_empty() {
                        PropertyResult {
                            name: decl.name.clone(),
                            outcome: VerifyOutcome::Inconclusive,
                            engine: "deontic symbolic SMT model checker".to_string(),
                            summary: format!("symbolic deontic check error: {smt_err}"),
                            counterexample: None,
                            smt2_script: None,
                        }
                    } else {
                        let mut ce = BTreeMap::new();
                        for i in &static_issues {
                            ce.insert(i.clause_a.clone(), i.message.clone());
                        }
                        PropertyResult {
                            name: decl.name.clone(),
                            outcome: VerifyOutcome::FailedStatic,
                            engine: "deontic normative verifier".to_string(),
                            summary: format!(
                                "deontic contract `{target}` has {} static inconsistency/inconsistencies",
                                static_issues.len()
                            ),
                            counterexample: Some(ce),
                            smt2_script: None,
                        }
                    }
                }
            }
        }
        VerifyKind::NoZombiePrecedent => {
            let zombies = find_zombie_precedents(program);
            if zombies.is_empty() {
                PropertyResult {
                    name: decl.name.clone(),
                    outcome: VerifyOutcome::Proved,
                    engine: "precedent taint analyzer".to_string(),
                    summary: format!(
                        "0 zombie precedent citations across {} holding(s) and {} rule(s)",
                        program.holdings.len(),
                        program.rules.len()
                    ),
                    counterexample: None,
                    smt2_script: None,
                }
            } else {
                let mut ce = BTreeMap::new();
                for z in &zombies {
                    ce.insert(
                        format!("{}::{}", z.dependent_kind, z.dependent_name),
                        format!(
                            "follows dead `{}` ({}) via {}",
                            z.dead_holding,
                            z.dead_status,
                            z.taint_chain.join(" -> ")
                        ),
                    );
                }
                PropertyResult {
                    name: decl.name.clone(),
                    outcome: VerifyOutcome::FailedStatic,
                    engine: "precedent taint analyzer".to_string(),
                    summary: format!(
                        "ZOMBIE PRECEDENT VIOLATION: found {} live holding/rule reliance(s) on overruled or abrogated precedent",
                        zombies.len()
                    ),
                    counterexample: Some(ce),
                    smt2_script: None,
                }
            }
        }
        VerifyKind::NoCircuitSplit { target } => {
            verify_circuit_split(program, &decl.name, target.as_deref())
        }
        VerifyKind::PreemptionSound { target } => {
            verify_preemption_sound(program, &decl.name, target.as_deref())
        }
        VerifyKind::Forall { .. } => PropertyResult {
            name: decl.name.clone(),
            outcome: VerifyOutcome::Inconclusive,
            engine: "smt-emitter".to_string(),
            summary: "internal: forall query routed via batch verifier".to_string(),
            counterexample: None,
            smt2_script: None,
        },
    }
}

fn verify_circuit_split(
    program: &CheckedProgram,
    prop_name: &str,
    target_filter: Option<&str>,
) -> PropertyResult {
    let candidates = find_appellate_split_candidates(program, target_filter);
    if candidates.is_empty() {
        return PropertyResult {
            name: prop_name.to_string(),
            outcome: VerifyOutcome::Proved,
            engine: "precedent circuit-split analyzer".to_string(),
            summary: format!(
                "0 live appellate circuit pairs interpreting the same target{}",
                target_filter.map_or_else(String::new, |t| format!(" (`{t}`)"))
            ),
            counterexample: None,
            smt2_script: None,
        };
    }

    let mut smt_pairs = Vec::new();
    let mut non_exec_pairs = Vec::new();

    for cand in &candidates {
        if !cand.executable_compatible {
            non_exec_pairs.push(cand.clone());
            continue;
        }
        let (Some(ha), Some(hb)) = (
            program.find_holding(&cand.holding_a),
            program.find_holding(&cand.holding_b),
        ) else {
            continue;
        };
        let mut emitter = SmtEmitter::new(program);
        let mut shared_vals = Vec::with_capacity(ha.param_types.len());
        let mut emit_err: Option<String> = None;
        for (pname, pty) in &ha.param_types {
            match emitter.declare_var(pname, pty) {
                Ok(v) => shared_vals.push((pname.clone(), v)),
                Err(e) => {
                    emit_err = Some(e);
                    break;
                }
            }
        }
        if let Some(e) = emit_err {
            return PropertyResult {
                name: prop_name.to_string(),
                outcome: VerifyOutcome::Inconclusive,
                engine: "smt-emitter".to_string(),
                summary: format!(
                    "failed to lower circuit-split pair `{}` vs `{}`: {e}",
                    cand.holding_a, cand.holding_b
                ),
                counterexample: None,
                smt2_script: None,
            };
        }
        let va = match emitter.inline_holding_with_vals(ha, shared_vals.clone()) {
            Ok(v) => v,
            Err(e) => {
                return PropertyResult {
                    name: prop_name.to_string(),
                    outcome: VerifyOutcome::Inconclusive,
                    engine: "smt-emitter".to_string(),
                    summary: e,
                    counterexample: None,
                    smt2_script: None,
                };
            }
        };
        let vb = match emitter.inline_holding_with_vals(hb, shared_vals) {
            Ok(v) => v,
            Err(e) => {
                return PropertyResult {
                    name: prop_name.to_string(),
                    outcome: VerifyOutcome::Inconclusive,
                    engine: "smt-emitter".to_string(),
                    summary: e,
                    counterexample: None,
                    smt2_script: None,
                };
            }
        };
        let eq_formula = match smt_val_eq(program, &va, &vb) {
            Ok(eq) => eq,
            Err(e) => {
                return PropertyResult {
                    name: prop_name.to_string(),
                    outcome: VerifyOutcome::Inconclusive,
                    engine: "smt-emitter".to_string(),
                    summary: e,
                    counterexample: None,
                    smt2_script: None,
                };
            }
        };

        // Track both circuits' rulings in the witness model when scalar!
        let mut tracked: Vec<String> = emitter
            .tracked_vars
            .iter()
            .map(|(n, _)| n.clone())
            .collect();
        let ret_sort = ha
            .return_type
            .as_ref()
            .and_then(|rt| ty_to_smt_sort(rt).ok());
        if let (Some(sort), Ok(atom_a), Ok(atom_b)) = (ret_sort, va.as_atom(), vb.as_atom()) {
            let sym_a = format!("__ruling_{}", cand.circuit_a);
            let sym_b = format!("__ruling_{}", cand.circuit_b);
            emitter
                .declarations
                .push(format!("(declare-const {sym_a} {sort})"));
            emitter
                .declarations
                .push(format!("(declare-const {sym_b} {sort})"));
            emitter
                .extra_assertions
                .push(format!("(assert (= {sym_a} {atom_a}))"));
            emitter
                .extra_assertions
                .push(format!("(assert (= {sym_b} {atom_b}))"));
            tracked.push(sym_a);
            tracked.push(sym_b);
        }

        let script = emitter.build_script(&format!("(not {eq_formula})"));
        let date_vars: std::collections::BTreeSet<String> = emitter
            .tracked_vars
            .iter()
            .filter(|(_, ty)| *ty.base_type() == juris_core::types::Ty::Date)
            .map(|(n, _)| n.clone())
            .collect();
        smt_pairs.push((cand.clone(), script, tracked, date_vars));
    }

    let queries: Vec<(String, Vec<String>)> = smt_pairs
        .iter()
        .map(|(_, script, tracked, _)| (script.clone(), tracked.clone()))
        .collect();
    let runs = run_smt2_batch(&queries);

    let mut last_engine = "precedent circuit-split analyzer".to_string();
    let mut last_script = None;

    for ((cand, script, _, date_vars), run) in smt_pairs.into_iter().zip(runs) {
        last_engine = run.engine.to_string();
        last_script = Some(script);
        match run.status {
            SmtStatus::Sat(mut model) => {
                for (k, v) in &mut model {
                    if date_vars.contains(k)
                        && let Ok(days) = v.trim().parse::<i64>()
                    {
                        *v = juris_core::date::civil_from_days(days).to_string();
                    }
                }
                let mut ce = BTreeMap::new();
                ce.insert(
                    "split_circuits".to_string(),
                    format!(
                        "{} (`{}`) vs {} (`{}`) on `{}`",
                        cand.circuit_a, cand.holding_a, cand.circuit_b, cand.holding_b, cand.target
                    ),
                );
                for (k, v) in model {
                    let clean_key = k
                        .strip_prefix("__ruling_")
                        .map_or_else(|| k.clone(), |c| format!("ruling[{c}]"));
                    ce.insert(clean_key, v);
                }
                return PropertyResult {
                    name: prop_name.to_string(),
                    outcome: VerifyOutcome::CounterexampleFound,
                    engine: format!("{last_engine} (circuit-split synthesis)"),
                    summary: format!(
                        "CIRCUIT SPLIT PROVED: `{}` ({}) and `{}` ({}) reach opposite rulings on `{}` under a concrete fact pattern!",
                        cand.holding_a, cand.circuit_a, cand.holding_b, cand.circuit_b, cand.target
                    ),
                    counterexample: Some(ce),
                    smt2_script: last_script,
                };
            }
            SmtStatus::Unknown(reason) => {
                return PropertyResult {
                    name: prop_name.to_string(),
                    outcome: VerifyOutcome::Inconclusive,
                    engine: last_engine,
                    summary: format!(
                        "solver returned unknown checking circuit split `{}` vs `{}`: {reason}",
                        cand.holding_a, cand.holding_b
                    ),
                    counterexample: None,
                    smt2_script: last_script,
                };
            }
            SmtStatus::Unsat => {}
        }
    }

    if !non_exec_pairs.is_empty() {
        let mut ce = BTreeMap::new();
        for c in &non_exec_pairs {
            ce.insert(
                c.target.clone(),
                format!(
                    "{} (`{}`) vs {} (`{}`) — non-executable or mismatched signatures",
                    c.circuit_a, c.holding_a, c.circuit_b, c.holding_b
                ),
            );
        }
        return PropertyResult {
            name: prop_name.to_string(),
            outcome: VerifyOutcome::FailedStatic,
            engine: "precedent circuit-split analyzer".to_string(),
            summary: format!(
                "found {} doctrinal appellate circuit-split candidate(s) without compatible executable bodies",
                non_exec_pairs.len()
            ),
            counterexample: Some(ce),
            smt2_script: last_script,
        };
    }

    PropertyResult {
        name: prop_name.to_string(),
        outcome: VerifyOutcome::Proved,
        engine: format!("{last_engine} (circuit-split harmonization)"),
        summary: format!(
            "universally proved: all {} live appellate circuit pair(s) are semantically harmonized across every valid input",
            candidates.len()
        ),
        counterexample: None,
        smt2_script: last_script,
    }
}

struct PreparedPreemption<'a> {
    lower: &'a CheckedRule,
    higher: &'a CheckedRule,
    mode: PreemptionMode,
    script: String,
    tracked: Vec<String>,
    date_vars: std::collections::BTreeSet<String>,
}

fn verify_preemption_sound(
    program: &CheckedProgram,
    prop_name: &str,
    target_filter: Option<&str>,
) -> PropertyResult {
    let mut pairs: Vec<(&CheckedRule, &CheckedRule, PreemptionMode)> = Vec::new();
    for lower in &program.rules {
        for base_name in lower.decl.overrides.iter().chain(lower.decl.amends.iter()) {
            if target_filter.is_some_and(|t| t != base_name) {
                continue;
            }
            for higher in &program.rules {
                if &higher.name != base_name {
                    continue;
                }
                if lower.authority.rank() >= higher.authority.rank() {
                    continue;
                }
                let mode = higher.preemption.normalize(higher.non_derogable);
                if matches!(mode, PreemptionMode::Floor | PreemptionMode::Ceiling) {
                    pairs.push((lower, higher, mode));
                }
            }
        }
    }

    if pairs.is_empty() {
        return PropertyResult {
            name: prop_name.to_string(),
            outcome: VerifyOutcome::Proved,
            engine: "3D preemption SMT verifier".to_string(),
            summary: format!(
                "0 lower-authority overrides/amendments of `floor`/`ceiling` rules{}",
                target_filter.map_or_else(String::new, |t| format!(" (`{t}`)"))
            ),
            counterexample: None,
            smt2_script: None,
        };
    }

    let mut prepared: Vec<PreparedPreemption<'_>> = Vec::new();

    for (lower, higher, mode) in &pairs {
        let params_compatible = lower.param_types.len() == higher.param_types.len()
            && lower
                .param_types
                .iter()
                .zip(&higher.param_types)
                .all(|((_, ta), (_, tb))| ta.base_type() == tb.base_type());
        let ret_compatible = lower.return_type.base_type() == higher.return_type.base_type();
        if !params_compatible || !ret_compatible {
            let mut ce = BTreeMap::new();
            ce.insert(
                lower.name.clone(),
                format!("signature mismatch against {} rule `{}`", mode, higher.name),
            );
            return PropertyResult {
                name: prop_name.to_string(),
                outcome: VerifyOutcome::FailedStatic,
                engine: "3D preemption SMT verifier".to_string(),
                summary: format!(
                    "lower-authority rule `{}` has incompatible signature with {mode} rule `{}`",
                    lower.name, higher.name
                ),
                counterexample: Some(ce),
                smt2_script: None,
            };
        }

        let mut emitter = SmtEmitter::new(program);
        let mut shared_vals = Vec::with_capacity(higher.param_types.len());
        for ((pname, hty), (_, lty)) in higher.param_types.iter().zip(&lower.param_types) {
            let widened = widen_preemption_param_type(hty, lty);
            match emitter.declare_var(pname, &widened) {
                Ok(v) => shared_vals.push((pname.clone(), v)),
                Err(e) => {
                    return PropertyResult {
                        name: prop_name.to_string(),
                        outcome: VerifyOutcome::Inconclusive,
                        engine: "smt-emitter".to_string(),
                        summary: format!(
                            "failed to declare symbolic parameter `{pname}` for `{}` vs `{}`: {e}",
                            lower.name, higher.name
                        ),
                        counterexample: None,
                        smt2_script: None,
                    };
                }
            }
        }
        let lower_vals: Vec<(String, _)> = lower
            .param_types
            .iter()
            .zip(&shared_vals)
            .map(|((lname, _), (_, v))| (lname.clone(), v.clone()))
            .collect();

        let vh = match emitter.inline_rule_with_vals(higher, shared_vals) {
            Ok(v) => v,
            Err(e) => {
                return PropertyResult {
                    name: prop_name.to_string(),
                    outcome: VerifyOutcome::Inconclusive,
                    engine: "smt-emitter".to_string(),
                    summary: e,
                    counterexample: None,
                    smt2_script: None,
                };
            }
        };
        let vl = match emitter.inline_rule_with_vals(lower, lower_vals) {
            Ok(v) => v,
            Err(e) => {
                return PropertyResult {
                    name: prop_name.to_string(),
                    outcome: VerifyOutcome::Inconclusive,
                    engine: "smt-emitter".to_string(),
                    summary: e,
                    counterexample: None,
                    smt2_script: None,
                };
            }
        };
        let (Ok(ah), Ok(al)) = (vh.as_atom(), vl.as_atom()) else {
            return PropertyResult {
                name: prop_name.to_string(),
                outcome: VerifyOutcome::Inconclusive,
                engine: "smt-emitter".to_string(),
                summary: format!(
                    "non-scalar return type `{}` in preemption pair `{}` vs `{}`",
                    higher.return_type, lower.name, higher.name
                ),
                counterexample: None,
                smt2_script: None,
            };
        };

        let mut tracked: Vec<String> = emitter
            .tracked_vars
            .iter()
            .map(|(n, _)| n.clone())
            .collect();
        if let Ok(sort) = ty_to_smt_sort(&higher.return_type) {
            let sym_h = format!("__preempt_higher_{}", higher.name);
            let sym_l = format!("__preempt_lower_{}", lower.name);
            emitter
                .declarations
                .push(format!("(declare-const {sym_h} {sort})"));
            emitter
                .declarations
                .push(format!("(declare-const {sym_l} {sort})"));
            emitter
                .extra_assertions
                .push(format!("(assert (= {sym_h} {ah}))"));
            emitter
                .extra_assertions
                .push(format!("(assert (= {sym_l} {al}))"));
            tracked.push(sym_h);
            tracked.push(sym_l);
        }

        let is_bool = *higher.return_type.base_type() == Ty::Bool;
        let holds_formula = match (mode, is_bool) {
            (PreemptionMode::Floor, true) => format!("(=> {ah} {al})"),
            (PreemptionMode::Floor, false) => format!("(>= {al} {ah})"),
            (PreemptionMode::Ceiling, true) => format!("(=> {al} {ah})"),
            (PreemptionMode::Ceiling, false) => format!("(<= {al} {ah})"),
            _ => "true".to_string(),
        };
        let script = emitter.build_script(&format!("(not {holds_formula})"));
        let date_vars: std::collections::BTreeSet<String> = emitter
            .tracked_vars
            .iter()
            .filter(|(_, ty)| *ty.base_type() == Ty::Date)
            .map(|(n, _)| n.clone())
            .collect();
        prepared.push(PreparedPreemption {
            lower,
            higher,
            mode: *mode,
            script,
            tracked,
            date_vars,
        });
    }

    let queries: Vec<(String, Vec<String>)> = prepared
        .iter()
        .map(|p| (p.script.clone(), p.tracked.clone()))
        .collect();
    let runs = run_smt2_batch(&queries);

    let mut last_engine = "3D preemption SMT verifier".to_string();
    let mut last_script = None;

    for (prep, run) in prepared.into_iter().zip(runs) {
        let lower = prep.lower;
        let higher = prep.higher;
        let mode = prep.mode;
        let date_vars = prep.date_vars;
        last_engine = run.engine.to_string();
        last_script = Some(prep.script);
        match run.status {
            SmtStatus::Sat(mut model) => {
                for (k, v) in &mut model {
                    if date_vars.contains(k)
                        && let Ok(days) = v.trim().parse::<i64>()
                    {
                        *v = juris_core::date::civil_from_days(days).to_string();
                    }
                }
                let mut ce = BTreeMap::new();
                ce.insert(
                    "preemption_violation".to_string(),
                    format!(
                        "`{}` ({}) violates `{}` ({} {mode})",
                        lower.name, lower.authority, higher.name, higher.authority
                    ),
                );
                for (k, v) in model {
                    let clean_key = k
                        .strip_prefix("__preempt_higher_")
                        .map(|n| format!("{mode}[{n}]"))
                        .or_else(|| {
                            k.strip_prefix("__preempt_lower_")
                                .map(|n| format!("lower[{n}]"))
                        })
                        .unwrap_or(k);
                    ce.insert(clean_key, v);
                }
                return PropertyResult {
                    name: prop_name.to_string(),
                    outcome: VerifyOutcome::CounterexampleFound,
                    engine: format!("{last_engine} (3D preemption verifier)"),
                    summary: format!(
                        "PREEMPTION VIOLATION: `{}` ({}) violates `{}` ({} {mode}) under a concrete input!",
                        lower.name, lower.authority, higher.name, higher.authority
                    ),
                    counterexample: Some(ce),
                    smt2_script: last_script,
                };
            }
            SmtStatus::Unknown(reason) => {
                return PropertyResult {
                    name: prop_name.to_string(),
                    outcome: VerifyOutcome::Inconclusive,
                    engine: last_engine,
                    summary: format!(
                        "solver returned unknown verifying preemption `{}` vs `{}`: {reason}",
                        lower.name, higher.name
                    ),
                    counterexample: None,
                    smt2_script: last_script,
                };
            }
            SmtStatus::Unsat => {}
        }
    }

    PropertyResult {
        name: prop_name.to_string(),
        outcome: VerifyOutcome::Proved,
        engine: format!("{last_engine} (3D preemption verifier)"),
        summary: format!(
            "universally proved: all {} lower-authority override/amendment(s) respect higher-authority floor/ceiling preemption bounds across every valid input",
            pairs.len()
        ),
        counterexample: None,
        smt2_script: last_script,
    }
}

/// Compute the union (wider) domain of two compatible parameter types so `verify_preemption_sound`
/// never ignores inputs accepted by a lower-authority rule whose bounds are wider than the higher rule's.
fn widen_preemption_param_type(higher: &Ty, lower: &Ty) -> Ty {
    match (higher, lower) {
        (
            Ty::Bounded {
                inner: h_inner,
                min: h_min,
                max: h_max,
                inclusive: h_inc,
            },
            Ty::Bounded {
                min: l_min,
                max: l_max,
                inclusive: l_inc,
                ..
            },
        ) => {
            let base = h_inner.base_type();
            let (Some(hv_lo), Some(lv_lo), Some(hv_hi), Some(lv_hi)) = (
                parse_bound_numeric(h_min, base),
                parse_bound_numeric(l_min, base),
                parse_bound_numeric(h_max, base),
                parse_bound_numeric(l_max, base),
            ) else {
                return (**h_inner).clone();
            };
            let min = if lv_lo < hv_lo {
                l_min.clone()
            } else {
                h_min.clone()
            };
            let (max, inclusive) = match lv_hi.cmp(&hv_hi) {
                std::cmp::Ordering::Greater => (l_max.clone(), *l_inc),
                std::cmp::Ordering::Less => (h_max.clone(), *h_inc),
                std::cmp::Ordering::Equal => (h_max.clone(), *h_inc || *l_inc),
            };
            Ty::Bounded {
                inner: h_inner.clone(),
                min,
                max,
                inclusive,
            }
        }
        (Ty::Bounded { inner, .. }, _) | (_, Ty::Bounded { inner, .. }) => (**inner).clone(),
        _ => higher.clone(),
    }
}

fn parse_bound_numeric(raw: &str, base: &Ty) -> Option<i128> {
    let s = raw.trim().replace('_', "");
    if *base == Ty::Int {
        return s.parse::<i128>().ok();
    }
    if *base == Ty::Date {
        return juris_core::date::parse_iso_date(&s)
            .ok()
            .map(|d| i128::from(juris_core::date::days_from_civil(d)));
    }
    if *base == Ty::Percent {
        return juris_core::decimal::ExactDecimal::parse_percent(&s)
            .ok()
            .map(juris_core::decimal::ExactDecimal::raw);
    }
    let stripped = s
        .trim_start_matches('$')
        .split_whitespace()
        .last()
        .unwrap_or(&s);
    let num_part = stripped.split('.').next().map_or(stripped, |_| {
        stripped.trim_end_matches(|c: char| c.is_ascii_alphabetic() || c == '.')
    });
    juris_core::decimal::ExactDecimal::parse(num_part)
        .ok()
        .map(juris_core::decimal::ExactDecimal::raw)
}
