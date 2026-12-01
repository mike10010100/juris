use crate::emitter::{SmtEmitter, resolve_smt_type};
use crate::solver::{SmtStatus, SolverEngine, run_smt2};
use juris_core::bitemporal::{find_retroactive_items, find_static_rule_conflicts};
use juris_core::ir::CheckedProgram;
use juris_eval::check_deontic_consistency;
use juris_syntax::ast::{VerifyDecl, VerifyKind};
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

/// Verify all `verify "..." { ... }` blocks declared in a [`CheckedProgram`].
pub fn verify_program(program: &CheckedProgram) -> VerificationReport {
    let mut results = Vec::new();
    for v in &program.verifies {
        results.push(verify_single(program, v));
    }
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

fn verify_single(program: &CheckedProgram, decl: &VerifyDecl) -> PropertyResult {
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
            match check_deontic_consistency(program, target) {
                Ok(issues) if issues.is_empty() => PropertyResult {
                    name: decl.name.clone(),
                    outcome: VerifyOutcome::Proved,
                    engine: "deontic normative verifier".to_string(),
                    summary: format!(
                        "deontic contract `{target}` has 0 normative contradictions, impossible deadlines, or statutory floor violations"
                    ),
                    counterexample: None,
                    smt2_script: None,
                },
                Ok(issues) => {
                    let mut ce = BTreeMap::new();
                    for i in &issues {
                        ce.insert(i.clause_a.clone(), i.message.clone());
                    }
                    PropertyResult {
                        name: decl.name.clone(),
                        outcome: VerifyOutcome::FailedStatic,
                        engine: "deontic normative verifier".to_string(),
                        summary: format!(
                            "deontic contract `{target}` has {} normative inconsistency/inconsistencies",
                            issues.len()
                        ),
                        counterexample: Some(ce),
                        smt2_script: None,
                    }
                }
                Err(e) => PropertyResult {
                    name: decl.name.clone(),
                    outcome: VerifyOutcome::FailedStatic,
                    engine: "deontic normative verifier".to_string(),
                    summary: e.to_string(),
                    counterexample: None,
                    smt2_script: None,
                },
            }
        }
        VerifyKind::Forall { vars, guard, body } => {
            let mut emitter = SmtEmitter::new(program);
            let mut env = BTreeMap::new();

            for qv in vars {
                let ty = resolve_smt_type(program, &qv.ty);
                match emitter.declare_var(&qv.name, &ty) {
                    Ok(v) => {
                        env.insert(qv.name.clone(), v);
                    }
                    Err(e) => {
                        return PropertyResult {
                            name: decl.name.clone(),
                            outcome: VerifyOutcome::Inconclusive,
                            engine: "smt-emitter".to_string(),
                            summary: e,
                            counterexample: None,
                            smt2_script: None,
                        };
                    }
                }
            }

            let guard_smt = match guard {
                Some(g) => match emitter.emit_expr(g, &env).and_then(|v| v.as_atom()) {
                    Ok(s) => Some(s),
                    Err(e) => {
                        return PropertyResult {
                            name: decl.name.clone(),
                            outcome: VerifyOutcome::Inconclusive,
                            engine: "smt-emitter".to_string(),
                            summary: e,
                            counterexample: None,
                            smt2_script: None,
                        };
                    }
                },
                None => None,
            };

            let body_smt = match emitter.emit_expr(body, &env).and_then(|v| v.as_atom()) {
                Ok(s) => s,
                Err(e) => {
                    return PropertyResult {
                        name: decl.name.clone(),
                        outcome: VerifyOutcome::Inconclusive,
                        engine: "smt-emitter".to_string(),
                        summary: e,
                        counterexample: None,
                        smt2_script: None,
                    };
                }
            };

            let negated_goal = guard_smt.map_or_else(
                || format!("(not {body_smt})"),
                |g| format!("(and {g} (not {body_smt}))"),
            );
            let script = emitter.build_script(&negated_goal);
            let tracked: Vec<String> = emitter
                .tracked_vars
                .iter()
                .map(|(n, _)| n.clone())
                .collect();
            let run = run_smt2(&script, &tracked);

            match run.status {
                SmtStatus::Unsat => PropertyResult {
                    name: decl.name.clone(),
                    outcome: VerifyOutcome::Proved,
                    engine: run.engine.to_string(),
                    summary: "universally proved (unsat on negated property across all valid inputs and bounded discretionary values)".to_string(),
                    counterexample: None,
                    smt2_script: Some(run.smt2_script),
                },
                SmtStatus::Sat(model) => PropertyResult {
                    name: decl.name.clone(),
                    outcome: VerifyOutcome::CounterexampleFound,
                    engine: run.engine.to_string(),
                    summary: "property VIOLATED — solver found concrete counterexample!".to_string(),
                    counterexample: Some(model),
                    smt2_script: Some(run.smt2_script),
                },
                SmtStatus::Unknown(reason) => {
                    if run.engine == SolverEngine::PureRustFallback {
                        PropertyResult {
                            name: decl.name.clone(),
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
                            name: decl.name.clone(),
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
    }
}
