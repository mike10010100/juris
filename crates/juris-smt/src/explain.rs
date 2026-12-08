// Plain-language legal determination & counterfactual challenge engine (`juris explain`).
//
// Combines deterministic `juris-eval` proof traces (verbatim citations, safe harbors,
// discretionary adjudication boundaries, Kleene missing facts) with Z3 single-factor and
// multi-factor counterfactual abduction (`abduce_rule`) so legal outcomes include both
// *which rule applied* and *the minimal factual/evidentiary delta that would flip the result*.

use crate::abduce::abduce_rule;
use juris_core::ir::CheckedProgram;
use juris_eval::{EvalOptions, EvalVal, Value, eval_rule};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fmt::Write as _;

/// Structured summary when evaluation suspends at a `discretionary` adjudication boundary.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AdjudicationSummary {
    /// Statutory or contractual citation of the discretionary clause.
    pub citation: String,
    /// Designated adjudicator (e.g., `TaxCourt`, `DataProtectionAuthority`).
    pub adjudicator: String,
    /// Open-textured legal question posed to the adjudicator.
    pub prompt: String,
    /// Balancing factors enumerated in the statute/contract.
    pub factors: Vec<String>,
    /// Deterministic safe harbors checked before suspending.
    pub safe_harbors_checked: Vec<String>,
}

/// A minimal factual or evidentiary change that would flip the legal determination.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ChallengePath {
    /// Which input parameter/field was relaxed (`"all inputs"` if multi-factor).
    pub scope: String,
    /// Original supplied value for that field, if known.
    pub current_value: Option<String>,
    /// Concrete satisfying assignment(s) synthesized by Z3.
    pub required_values: BTreeMap<String, String>,
    /// Plain-English actionable description of how this path changes the outcome.
    pub summary: String,
}

/// Complete plain-language determination and challenge report produced by [`explain_rule`].
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExplainReport {
    /// Rule evaluated.
    pub rule: String,
    /// Governing authority tier (e.g., `Statute(Federal)`).
    pub authority: String,
    /// Legal domain (e.g., `SocialSecurity`, `Privacy`, `Tax`).
    pub domain: String,
    /// Effective date window of the active rule version.
    pub effective_window: String,
    /// Enactment date of the active rule version, if specified.
    pub enacted: Option<String>,
    /// Outcome category (`"Determined"`, `"NeedsAdjudication"`, or `"MissingFacts"`).
    pub outcome_kind: String,
    /// Formatted legal outcome value.
    pub outcome: String,
    /// `true` iff no `discretionary` judgment was needed to reach this determination.
    pub deterministic: bool,
    /// Verbatim citations touched during evaluation.
    pub controlling_citations: Vec<String>,
    /// Deterministic safe harbors matched during evaluation.
    pub safe_harbors_used: Vec<String>,
    /// Adjudication escalation details when `outcome_kind == "NeedsAdjudication"`.
    pub adjudication_required: Option<AdjudicationSummary>,
    /// Minimal missing facts when `outcome_kind == "MissingFacts"`.
    pub missing_facts: Vec<String>,
    /// Plain-English trace steps distilled from the proof trace.
    pub reasoning_steps: Vec<String>,
    /// Target outcome probed for counterfactual challenge paths, if any.
    pub flip_target: Option<String>,
    /// Synthesized minimal challenge/counterfactual paths that flip the determination.
    pub challenge_paths: Vec<ChallengePath>,
}

impl ExplainReport {
    /// Render a clear, human-readable determination and challenge memo.
    pub fn render_plain_language(&self) -> String {
        let mut out = String::new();
        let _ = writeln!(
            out,
            "=== JURIS PLAIN-LANGUAGE DETERMINATION: `{}` ===",
            self.rule
        );
        let _ = writeln!(
            out,
            "Authority: {} | Domain: {} | Effective: {}{}",
            self.authority,
            self.domain,
            self.effective_window,
            self.enacted
                .as_deref()
                .map_or_else(String::new, |e| format!(" | Enacted: {e}"))
        );
        let _ = writeln!(
            out,
            "Outcome [{}]: {} ({})",
            self.outcome_kind,
            self.outcome,
            if self.deterministic {
                "deterministic — no human discretion required"
            } else {
                "involves discretionary judgment"
            }
        );

        if !self.controlling_citations.is_empty() {
            out.push_str("\nControlling Law & Citations:\n");
            for cite in &self.controlling_citations {
                let _ = writeln!(out, "  - {cite}");
            }
        }

        if !self.safe_harbors_used.is_empty() {
            out.push_str("\nSafe Harbors Applied:\n");
            for sh in &self.safe_harbors_used {
                let _ = writeln!(out, "  - {sh}");
            }
        }

        if let Some(adj) = &self.adjudication_required {
            out.push_str("\nHuman Adjudication Required:\n");
            let _ = writeln!(out, "  Adjudicator: {} [{}]", adj.adjudicator, adj.citation);
            let _ = writeln!(out, "  Question: \"{}\"", adj.prompt);
            if !adj.factors.is_empty() {
                let _ = writeln!(out, "  Statutory factors: {}", adj.factors.join("; "));
            }
            if !adj.safe_harbors_checked.is_empty() {
                let _ = writeln!(
                    out,
                    "  Safe harbors checked (did not match): {}",
                    adj.safe_harbors_checked.join(", ")
                );
            }
        }

        if !self.missing_facts.is_empty() {
            out.push_str("\nMissing Controlling Facts (supply these to resolve):\n");
            for mf in &self.missing_facts {
                let _ = writeln!(out, "  - {mf}");
            }
        }

        if !self.reasoning_steps.is_empty() {
            out.push_str("\nHow This Result Was Reached:\n");
            for (idx, step) in self.reasoning_steps.iter().enumerate() {
                let _ = writeln!(out, "  {}. {step}", idx + 1);
            }
        }

        if let Some(target) = &self.flip_target {
            let _ = writeln!(
                out,
                "\nHow to Challenge or Change This Outcome (target: `{target}`):"
            );
            if self.challenge_paths.is_empty() {
                out.push_str(
                    "  No factual change within the modeled rule parameters flips this outcome (statutory bar or unsatisfiable target).\n",
                );
            } else {
                for (idx, cp) in self.challenge_paths.iter().enumerate() {
                    let _ = writeln!(out, "  {}. {}", idx + 1, cp.summary);
                }
            }
        }

        out
    }
}

/// Evaluate `rule_name` and generate a plain-language determination and challenge report.
///
/// Distills controlling citations and safe harbors from the proof trace and synthesizes
/// minimal single-factor (or multi-factor fallback) Z3 counterfactual paths to `flip_to`.
pub fn explain_rule(
    program: &CheckedProgram,
    rule_name: &str,
    inputs: &serde_json::Map<String, serde_json::Value>,
    eval_opts: EvalOptions,
    flip_to: Option<&str>,
) -> Result<ExplainReport, String> {
    let rule = program
        .rules
        .iter()
        .find(|r| r.name == rule_name)
        .ok_or_else(|| format!("unknown rule `{rule_name}`"))?;

    let mut args = Vec::with_capacity(rule.param_types.len());
    for (pname, pty) in &rule.param_types {
        if let Some(jv) = inputs.get(pname) {
            args.push(Value::from_json_with_program(program, jv, pty, pname)?);
        } else {
            args.push(EvalVal::unknown_fact(pname.clone()));
        }
    }

    let output = eval_rule(program, rule_name, args, eval_opts).map_err(|e| e.to_string())?;

    let (outcome_kind, outcome, adjudication_required, missing_facts, auto_flip) =
        match &output.result {
            EvalVal::Known { value, evidence } => {
                let flip = match value {
                    Value::Bool(b) => Some((!b).to_string()),
                    _ => None,
                };
                (
                    "Determined".to_string(),
                    format!("{value} [evidence: {evidence}]"),
                    None,
                    Vec::new(),
                    flip,
                )
            }
            EvalVal::NeedsAdjudication(req) => (
                "NeedsAdjudication".to_string(),
                format!("Suspended for {} [{}]", req.adjudicator, req.citation),
                Some(AdjudicationSummary {
                    citation: req.citation.clone(),
                    adjudicator: req.adjudicator.clone(),
                    prompt: req.prompt.clone(),
                    factors: req.factors.clone(),
                    safe_harbors_checked: req.safe_harbors_checked.clone(),
                }),
                Vec::new(),
                None,
            ),
            EvalVal::Unknown { missing_facts } => (
                "MissingFacts".to_string(),
                format!(
                    "Unknown (missing {} controlling fact(s))",
                    missing_facts.len()
                ),
                None,
                missing_facts.iter().cloned().collect(),
                None,
            ),
        };

    let reasoning_steps: Vec<String> = output
        .trace
        .entries
        .iter()
        .map(|entry| {
            let cite_part = entry
                .citation
                .as_deref()
                .map_or_else(String::new, |c| format!(" [{c}]"));
            format!(
                "[{:?}] `{}`{cite_part}: {}",
                entry.kind, entry.rule, entry.detail
            )
        })
        .collect();

    let effective_window = match (
        rule.decl.temporal.effective_start,
        rule.decl.temporal.effective_end,
    ) {
        (Some(s), Some(e)) => format!("{s}..{e}"),
        (Some(s), None) => format!("{s}.."),
        (None, Some(e)) => format!("..{e}"),
        (None, None) => "unbounded".to_string(),
    };
    let enacted = rule.decl.temporal.enacted.map(|d| d.to_string());

    let flip_target = flip_to.map(ToString::to_string).or(auto_flip);
    let mut challenge_paths = Vec::new();

    if let Some(target) = &flip_target {
        // 1. Single-factor counterfactual ablation: release one leaf input field at a time
        let leaf_paths = collect_leaf_paths(inputs);
        for (path_label, current_val) in leaf_paths.iter().take(12) {
            let mut relaxed = inputs.clone();
            remove_leaf_path(&mut relaxed, path_label);
            if let Ok(res) = abduce_rule(program, rule_name, &relaxed, target)
                && res.satisfiable
                && let Some(sol) = res.solution
                && !sol.is_empty()
            {
                let assignments: Vec<String> =
                    sol.iter().map(|(k, v)| format!("`{k} = {v}`")).collect();
                let cur_note = format!(" (currently `{current_val}`)");
                challenge_paths.push(ChallengePath {
                    scope: path_label.clone(),
                    current_value: Some(current_val.clone()),
                    required_values: sol,
                    summary: format!(
                        "Change `{path_label}`{cur_note} -> {} to reach `{target}`.",
                        assignments.join(", ")
                    ),
                });
            }
        }

        // 2. If no single-factor change suffices, try multi-factor abduction releasing all inputs
        if challenge_paths.is_empty() {
            let empty_map = serde_json::Map::new();
            if let Ok(res) = abduce_rule(program, rule_name, &empty_map, target)
                && res.satisfiable
                && let Some(sol) = res.solution
                && !sol.is_empty()
            {
                let assignments: Vec<String> =
                    sol.iter().map(|(k, v)| format!("`{k} = {v}`")).collect();
                challenge_paths.push(ChallengePath {
                    scope: "multiple inputs".to_string(),
                    current_value: None,
                    required_values: sol,
                    summary: format!(
                        "No single-fact change flips this result; a combined change such as {} reaches `{target}`.",
                        assignments.join(", ")
                    ),
                });
            }
        }
    }

    Ok(ExplainReport {
        rule: rule.name.clone(),
        authority: rule.authority.to_string(),
        domain: rule.domain.clone(),
        effective_window,
        enacted,
        outcome_kind,
        outcome,
        deterministic: !output.trace.used_discretion,
        controlling_citations: output.trace.citations_touched,
        safe_harbors_used: output.trace.safe_harbors_used,
        adjudication_required,
        missing_facts,
        reasoning_steps,
        flip_target,
        challenge_paths,
    })
}

fn collect_leaf_paths(map: &serde_json::Map<String, serde_json::Value>) -> Vec<(String, String)> {
    let mut out = Vec::new();
    for (k, v) in map {
        if let Some(obj) = v.as_object() {
            for (fk, fv) in obj {
                if !fv.is_object() && !fv.is_array() {
                    out.push((format!("{k}.{fk}"), format_json_scalar(fv)));
                }
            }
        } else if !v.is_array() {
            out.push((k.clone(), format_json_scalar(v)));
        }
    }
    out
}

fn remove_leaf_path(map: &mut serde_json::Map<String, serde_json::Value>, path: &str) {
    if let Some((top, field)) = path.split_once('.') {
        if let Some(serde_json::Value::Object(obj)) = map.get_mut(top) {
            obj.remove(field);
        }
    } else {
        map.remove(path);
    }
}

fn format_json_scalar(v: &serde_json::Value) -> String {
    match v {
        serde_json::Value::String(s) => s.clone(),
        other => other.to_string(),
    }
}
