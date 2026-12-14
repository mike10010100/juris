//! Z3 Minimal Boundary Attestation Engine (`juris attest`).
//!
//! Synthesizes a minimal covering set of concrete boundary scenarios (branches, safe harbors,
//! discretionary triggers, and both sides of every statutory numeric threshold cliff `x` vs `x ± ε`)
//! using batched Z3 SAT solving, evaluates every witness through `juris-eval` for authoritative
//! exact-decimal outcomes and statutory citations, and renders attorney-auditable Markdown,
//! interactive standalone HTML, JSON, or executable `.law` regression `test "..."` blocks.

use crate::emitter::{ProbeKind, SmtEmitter, SmtVal};
use crate::solver::{SmtStatus, detect_solver, run_smt2_batch};
use juris_core::date::default_today;
use juris_core::decimal::ExactDecimal;
use juris_core::ir::{CheckedProgram, CheckedRule};
use juris_core::types::Ty;
use juris_eval::{EvalOptions, EvalVal, Value, eval_rule_from_json};
use juris_syntax::ast::{BinaryOp, Block, DateValue, Expr, ExprKind, Stmt, UnaryOp};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;

/// Output format for rendered attestation worksheets.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum AttestFormat {
    /// Plain-English Markdown worksheet with `[ ] PASS / [ ] DISPUTED` sign-off checkboxes.
    Markdown,
    /// Standalone printable HTML worksheet with interactive Pass/Disputed toggles.
    Html,
    /// Executable `juris` `test "..." { assert_eq(...); }` regression blocks.
    Tests,
}

impl AttestFormat {
    /// Parse a CLI or MCP format string (`"markdown"`, `"md"`, `"html"`, `"tests"`).
    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "markdown" | "md" => Some(Self::Markdown),
            "html" => Some(Self::Html),
            "tests" | "test" | "law" => Some(Self::Tests),
            _ => None,
        }
    }
}

/// Configuration options for [`attest_program`].
#[derive(Debug, Clone)]
pub struct AttestOptions {
    /// Optional single rule name filter (`None` attests all non-helper top-level rules).
    pub rule_filter: Option<String>,
    /// Upper numeric bound for unbounded numeric parameters (default: `1_000_000`).
    pub max_domain: ExactDecimal,
    /// Maximum number of deduplicated concrete scenarios emitted per rule (default: `24`).
    pub max_scenarios_per_rule: usize,
    /// Event date (valid time) for authoritative `juris-eval` evaluation.
    pub event_date: DateValue,
    /// Enactment snapshot date (law time) for authoritative `juris-eval` evaluation.
    pub as_of: DateValue,
}

impl Default for AttestOptions {
    fn default() -> Self {
        let today = default_today();
        Self {
            rule_filter: None,
            max_domain: ExactDecimal::from_int(1_000_000),
            max_scenarios_per_rule: 24,
            event_date: today,
            as_of: today,
        }
    }
}

/// One concrete, attorney-auditable boundary scenario synthesized by Z3 and evaluated by `juris-eval`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AttestScenario {
    /// 1-based scenario number within its rule.
    pub id: usize,
    /// Target rule name.
    pub rule_name: String,
    /// Optional statutory citation from the rule declaration.
    pub citation: Option<String>,
    /// Primary classification (`"ThresholdCliff"`, `"SafeHarbor"`, `"DiscretionaryEscalation"`, `"Branch"`, `"Baseline"`).
    pub scenario_kind: String,
    /// Minimal set of branches, safe harbors, and threshold edges exercised by this witness.
    pub covered_reasons: Vec<String>,
    /// Exact JSON input map matching `juris eval --inputs`.
    pub inputs_json: serde_json::Map<String, serde_json::Value>,
    /// Flat human-readable parameter/field summary (`gross = $50000.00`).
    pub inputs_pretty: BTreeMap<String, String>,
    /// Authoritative evaluation outcome category (`"Resolved"`, `"NeedsAdjudication"`, `"Unknown"`).
    pub outcome_kind: String,
    /// Authoritative formatted outcome value from `juris-eval`.
    pub outcome_value: String,
    /// Valid `juris` literal expression for the outcome (when deterministic scalar/struct/enum), for `--format tests`.
    pub outcome_juris_expr: Option<String>,
    /// Controlling statutory citations emitted in `juris-eval`'s proof trace.
    pub controlling_citations: Vec<String>,
    /// Valid `juris` call expression (`rule(arg1, arg2)`) for `--format tests`.
    pub juris_test_call: Option<String>,
}

/// Attestation summary for one rule in [`AttestReport`].
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RuleAttestSummary {
    /// Rule name.
    pub rule_name: String,
    /// Optional statutory citation.
    pub citation: Option<String>,
    /// Total Z3 boundary & branch probes generated for this rule.
    pub probes_attempted: usize,
    /// Count of probes satisfied by the minimal scenario set.
    pub probes_covered: usize,
    /// Deduplicated minimal covering boundary scenarios.
    pub scenarios: Vec<AttestScenario>,
}

/// Complete Z3 Minimal Boundary Attestation report returned by [`attest_program`].
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AttestReport {
    /// Source filename or package attested.
    pub source_name: String,
    /// SMT solver engine used.
    pub engine: String,
    /// Number of rules attested.
    pub rules_attested: usize,
    /// Rules skipped due to unsupported symbolic parameter types, paired with reasons.
    pub rules_skipped: Vec<(String, String)>,
    /// Total minimal covering boundary scenarios synthesized across all rules.
    pub total_scenarios: usize,
    /// Per-rule attestation summaries.
    pub rules: Vec<RuleAttestSummary>,
}

impl AttestReport {
    /// Render this attestation report in the requested [`AttestFormat`].
    pub fn render(&self, format: AttestFormat) -> String {
        match format {
            AttestFormat::Markdown => self.render_markdown(),
            AttestFormat::Html => self.render_html(),
            AttestFormat::Tests => self.render_tests(),
        }
    }

    /// Render an attorney-auditable Markdown attestation checklist (`[ ] PASS / [ ] DISPUTED`).
    pub fn render_markdown(&self) -> String {
        let mut out = String::new();
        let _ = writeln!(out, "# Juris Legal Boundary Attestation Worksheet\n");
        let _ = writeln!(out, "- **Source:** `{}`", self.source_name);
        let _ = writeln!(
            out,
            "- **Synthesis Engine:** {} + `juris-eval` exact-decimal oracle",
            self.engine
        );
        let _ = writeln!(
            out,
            "- **Coverage:** {} rule(s) attested, {} minimal boundary scenario(s) synthesized\n",
            self.rules_attested, self.total_scenarios
        );
        out.push_str(
            "> **Attorney Review Protocol:** Z3 automatically synthesized these concrete inputs to hit both sides of every statutory threshold, every branch, every safe harbor, and every discretionary escalation. Confirm each computed result against the governing English statute and check **PASS** or **DISPUTED**.\n\n",
        );

        for rule in &self.rules {
            let cite_suffix = rule
                .citation
                .as_deref()
                .map_or_else(String::new, |c| format!(" — *{c}*"));
            let _ = writeln!(out, "## Rule `{}`{cite_suffix}\n", rule.rule_name);
            let _ = writeln!(
                out,
                "*Probes covered: {}/{} | Minimal scenarios: {}*\n",
                rule.probes_covered,
                rule.probes_attempted,
                rule.scenarios.len()
            );
            if rule.scenarios.is_empty() {
                out.push_str("*(No satisfiable boundary scenarios synthesized.)*\n\n");
                continue;
            }
            out.push_str("| # | Boundary / Branch Tested | Concrete Inputs | Computed Outcome | Controlling Citations | Counsel Sign-Off |\n");
            out.push_str("| --- | --- | --- | --- | --- | --- |\n");
            for sc in &rule.scenarios {
                let reasons = sc.covered_reasons.join("; ");
                let inputs = sc
                    .inputs_pretty
                    .iter()
                    .map(|(k, v)| format!("`{k} = {v}`"))
                    .collect::<Vec<_>>()
                    .join(", ");
                let cites = if sc.controlling_citations.is_empty() {
                    "—".to_string()
                } else {
                    sc.controlling_citations.join("; ")
                };
                let _ = writeln!(
                    out,
                    "| {} | **{}**: {} | {} | `{}` ({}) | {} | `[ ] PASS` / `[ ] DISPUTED` |",
                    sc.id,
                    md_esc(&sc.scenario_kind),
                    md_esc(&reasons),
                    md_esc(&inputs),
                    md_esc(&sc.outcome_value),
                    md_esc(&sc.outcome_kind),
                    md_esc(&cites),
                );
            }
            out.push('\n');
        }

        if !self.rules_skipped.is_empty() {
            out.push_str("## Skipped Rules\n\n");
            for (name, reason) in &self.rules_skipped {
                let _ = writeln!(out, "- `{name}`: {reason}");
            }
        }
        out
    }

    /// Render a standalone, zero-external-asset printable HTML attestation worksheet with interactive sign-off buttons.
    pub fn render_html(&self) -> String {
        let mut out = String::new();
        out.push_str("<!DOCTYPE html>\n<html lang=\"en\"><head><meta charset=\"utf-8\">\n");
        let _ = writeln!(
            out,
            "<title>Juris Attestation Worksheet — {}</title>",
            html_esc(&self.source_name)
        );
        out.push_str(
            "<style>\
            body{font-family:system-ui,-apple-system,sans-serif;max-width:1180px;margin:24px auto;padding:0 18px;color:#111827;line-height:1.5}\
            h1{font-size:1.6rem;margin-bottom:4px} .meta{color:#4b5563;font-size:.92rem;margin-bottom:16px}\
            .notice{background:#f8fafc;border-left:4px solid #2563eb;padding:10px 14px;margin-bottom:20px;font-size:.92rem}\
            table{width:100%;border-collapse:collapse;margin:12px 0 28px;font-size:.88rem}\
            th,td{border:1px solid #d1d5db;padding:8px 10px;text-align:left;vertical-align:top}\
            th{background:#f3f4f6;font-weight:600}\
            code{background:#f3f4f6;padding:1px 4px;border-radius:3px;font-size:.85em}\
            .badge{display:inline-block;padding:2px 7px;border-radius:999px;font-size:.76rem;font-weight:600;background:#e0e7ff;color:#1e3a8a}\
            .btn{border:1px solid #9ca3af;background:#fff;padding:3px 8px;border-radius:4px;cursor:pointer;font-size:.78rem;margin-right:4px}\
            .btn.pass-on{background:#16a34a;color:#fff;border-color:#15803d}\
            .btn.disp-on{background:#dc2626;color:#fff;border-color:#b91c1c}\
            @media print{.btn{border:1px solid #000}}\
            </style></head><body>\n",
        );
        out.push_str("<h1>Juris Legal Boundary Attestation Worksheet</h1>\n");
        let _ = writeln!(
            out,
            "<div class=\"meta\"><strong>Source:</strong> <code>{}</code> &middot; <strong>Engine:</strong> {} + <code>juris-eval</code> &middot; <strong>Coverage:</strong> {} rule(s), {} minimal boundary scenario(s) &middot; <span id=\"tally\">0 / {} signed off</span></div>",
            html_esc(&self.source_name),
            html_esc(&self.engine),
            self.rules_attested,
            self.total_scenarios,
            self.total_scenarios
        );
        out.push_str("<div class=\"notice\"><strong>Attorney Verification Protocol:</strong> Every row below is a concrete Z3-synthesized boundary test case (both sides of statutory thresholds, every branch, every safe harbor, and discretionary escalations) evaluated with exact decimal arithmetic. Verify each outcome against the governing English statute.</div>\n");

        for rule in &self.rules {
            let cite_html = rule.citation.as_deref().map_or_else(String::new, |c| {
                format!(" <small>({})</small>", html_esc(c))
            });
            let _ = writeln!(
                out,
                "<h2>Rule <code>{}</code>{cite_html}</h2>",
                html_esc(&rule.rule_name)
            );
            let _ = writeln!(
                out,
                "<p class=\"meta\">Probes covered: {}/{} &middot; Minimal covering scenarios: {}</p>",
                rule.probes_covered,
                rule.probes_attempted,
                rule.scenarios.len()
            );
            if rule.scenarios.is_empty() {
                out.push_str("<p><em>No satisfiable boundary scenarios synthesized.</em></p>");
                continue;
            }
            out.push_str("<table><thead><tr><th>#</th><th>Boundary / Branch</th><th>Concrete Inputs</th><th>Computed Outcome</th><th>Citations</th><th>Sign-Off</th></tr></thead><tbody>\n");
            for sc in &rule.scenarios {
                let inputs = sc
                    .inputs_pretty
                    .iter()
                    .map(|(k, v)| format!("<code>{} = {}</code>", html_esc(k), html_esc(v)))
                    .collect::<Vec<_>>()
                    .join("<br>");
                let cites = if sc.controlling_citations.is_empty() {
                    "&mdash;".to_string()
                } else {
                    html_esc(&sc.controlling_citations.join("; "))
                };
                let _ = writeln!(
                    out,
                    "<tr class=\"sc-row\"><td>{}</td><td><span class=\"badge\">{}</span><br>{}</td><td>{}</td><td><strong><code>{}</code></strong><br><small>{}</small></td><td>{}</td><td><button class=\"btn\" onclick=\"mark(this,'pass')\">PASS</button><button class=\"btn\" onclick=\"mark(this,'disp')\">DISPUTED</button></td></tr>",
                    sc.id,
                    html_esc(&sc.scenario_kind),
                    html_esc(&sc.covered_reasons.join("; ")),
                    inputs,
                    html_esc(&sc.outcome_value),
                    html_esc(&sc.outcome_kind),
                    cites,
                );
            }
            out.push_str("</tbody></table>\n");
        }

        out.push_str(
            "<script>\
            function mark(btn,kind){\
              const td=btn.parentElement;\
              const bs=td.querySelectorAll('button');\
              bs[0].classList.toggle('pass-on',kind==='pass'&&!bs[0].classList.contains('pass-on'));\
              bs[1].classList.toggle('disp-on',kind==='disp'&&!bs[1].classList.contains('disp-on'));\
              const rows=document.querySelectorAll('.sc-row').length;\
              const passed=document.querySelectorAll('.pass-on').length;\
              const disp=document.querySelectorAll('.disp-on').length;\
              document.getElementById('tally').textContent=`${passed} PASS, ${disp} DISPUTED / ${rows} total`;\
            }\
            </script></body></html>\n",
        );
        out
    }

    /// Render executable `juris` `test "..." { ... }` regression blocks for every deterministic scenario.
    pub fn render_tests(&self) -> String {
        let mut out = String::new();
        let _ = writeln!(
            out,
            "// Auto-synthesized by `juris attest` from `{}` ({} minimal boundary scenarios)",
            self.source_name, self.total_scenarios
        );
        for rule in &self.rules {
            let mut assertions = Vec::new();
            for sc in &rule.scenarios {
                let Some(call) = &sc.juris_test_call else {
                    continue;
                };
                let comment = sc
                    .covered_reasons
                    .first()
                    .map_or("boundary", String::as_str);
                if sc.outcome_kind == "Resolved"
                    && let Some(expected) = &sc.outcome_juris_expr
                {
                    assertions.push(format!(
                        "    // #{}: {comment}\n    assert_eq({call}, {expected});",
                        sc.id
                    ));
                } else if sc.outcome_kind == "NeedsAdjudication" {
                    assertions.push(format!(
                        "    // #{}: {comment}\n    assert_needs_adjudication({call});",
                        sc.id
                    ));
                }
            }
            if !assertions.is_empty() {
                let _ = writeln!(
                    out,
                    "\ntest \"Attested boundary scenarios for {}\" {{",
                    rule.rule_name
                );
                for a in assertions {
                    let _ = writeln!(out, "{a}");
                }
                out.push_str("}\n");
            }
        }
        out
    }
}

struct ThresholdSpec {
    label: String,
    kind: &'static str,
    smt_eq: String,
}

struct PendingAttestProbe {
    rule_idx: usize,
    kind: &'static str,
    reason: String,
    script: String,
    tracked: Vec<String>,
}

#[derive(Clone)]
struct DedupWitness {
    seq: usize,
    kind: &'static str,
    reasons: Vec<String>,
    inputs_json: serde_json::Map<String, serde_json::Value>,
    inputs_pretty: BTreeMap<String, String>,
}

struct RulePrep<'a> {
    rule: &'a CheckedRule,
    param_vals: Vec<(String, SmtVal)>,
    probes_attempted: usize,
}

/// Synthesize a minimal covering set of concrete boundary attestation scenarios across a [`CheckedProgram`].
pub fn attest_program(program: &CheckedProgram, opts: &AttestOptions) -> AttestReport {
    let engine = detect_solver().to_string();
    let target_rules: Vec<&CheckedRule> = program
        .rules
        .iter()
        .filter(|r| opts.rule_filter.as_deref().is_none_or(|f| f == r.name))
        .collect();

    let mut rule_preps: Vec<RulePrep<'_>> = Vec::new();
    let mut rules_skipped: Vec<(String, String)> = Vec::new();
    let mut pending: Vec<PendingAttestProbe> = Vec::new();

    for rule in target_rules {
        let mut emitter = SmtEmitter::new(program);
        emitter.record_probes = true;
        emitter.temporal_snapshot = Some((opts.event_date, opts.as_of));

        let mut param_vals: Vec<(String, SmtVal)> = Vec::with_capacity(rule.param_types.len());
        let mut init_err: Option<String> = None;
        for (pname, pty) in &rule.param_types {
            match emitter.declare_var(pname, pty) {
                Ok(v) => param_vals.push((pname.clone(), v)),
                Err(e) => {
                    init_err = Some(e);
                    break;
                }
            }
        }
        if let Some(err) = init_err {
            rules_skipped.push((rule.name.clone(), err));
            continue;
        }

        // Constrain unbounded numeric parameters to sensible legal bounds so Z3 synthesizes readable numbers
        apply_default_domain_bounds(&mut emitter, &opts.max_domain);

        // Build lookup map of parameter/field expression paths -> (SMT atom, base Ty) for threshold extraction
        let mut path_atoms: BTreeMap<String, (String, Ty)> = BTreeMap::new();
        for ((pname, pty), (_, sval)) in rule.param_types.iter().zip(&param_vals) {
            collect_path_atoms(program, pname, sval, pty, &mut path_atoms);
        }

        if let Err(e) = emitter.inline_rule_with_vals(rule, param_vals.clone()) {
            rules_skipped.push((rule.name.clone(), e));
            continue;
        }

        let tracked: Vec<String> = emitter
            .tracked_vars
            .iter()
            .map(|(n, _)| n.clone())
            .collect();

        let rule_idx = rule_preps.len();
        let mut count_for_rule = 0usize;

        // 1. Threshold cliff boundary pairs (`x == C` and `x == C ± eps`)
        let thresholds = extract_threshold_probes(&rule.decl.body, &path_atoms);
        for th in thresholds {
            pending.push(PendingAttestProbe {
                rule_idx,
                kind: th.kind,
                reason: th.label,
                script: emitter.build_script(&th.smt_eq),
                tracked: tracked.clone(),
            });
            count_for_rule += 1;
        }

        // 2. Structural branch, guard, match-arm, safe-harbor, and discretionary probes
        let probes = emitter.probes.clone();
        for probe in probes {
            let (kind, reason) = match &probe.kind {
                ProbeKind::IfThen | ProbeKind::IfElse | ProbeKind::IfNoElseVacuous => {
                    ("Branch", probe.label.clone())
                }
                ProbeKind::RequireElse | ProbeKind::RequireContinue => {
                    ("Guard", probe.label.clone())
                }
                ProbeKind::MatchArm { pattern_label, .. } => {
                    ("MatchArm", format!("match arm `{pattern_label}`"))
                }
                ProbeKind::SafeHarbor {
                    citation,
                    harbor_name,
                } => (
                    "SafeHarbor",
                    format!("safe harbor `{harbor_name}` ({citation})"),
                ),
                ProbeKind::DiscretionaryFallthrough {
                    citation,
                    adjudicator,
                } => (
                    "DiscretionaryEscalation",
                    format!("discretionary escalation to `{adjudicator}` ({citation})"),
                ),
            };
            pending.push(PendingAttestProbe {
                rule_idx,
                kind,
                reason,
                script: emitter.build_script(&probe.reach_smt),
                tracked: tracked.clone(),
            });
            count_for_rule += 1;
        }

        // 3. Always include at least one baseline probe for straight-line rules with 0 branches/thresholds
        if count_for_rule == 0 {
            pending.push(PendingAttestProbe {
                rule_idx,
                kind: "Baseline",
                reason: "Representative valid input".to_string(),
                script: emitter.build_script("true"),
                tracked,
            });
            count_for_rule = 1;
        }

        rule_preps.push(RulePrep {
            rule,
            param_vals,
            probes_attempted: count_for_rule,
        });
    }

    // Solve ALL boundary & branch probes across all rules in ONE batched Z3 invocation!
    let batch_queries: Vec<(String, Vec<String>)> = pending
        .iter()
        .map(|p| (p.script.clone(), p.tracked.clone()))
        .collect();
    let batch_runs = if batch_queries.is_empty() {
        Vec::new()
    } else {
        run_smt2_batch(&batch_queries)
    };

    // Deduplicate identical concrete witnesses per rule while merging covered_reasons!
    let mut per_rule_dedup: Vec<BTreeMap<String, DedupWitness>> =
        vec![BTreeMap::new(); rule_preps.len()];
    let mut per_rule_covered = vec![0usize; rule_preps.len()];
    let mut insertion_seq = 0usize;

    for (probe, run) in pending.into_iter().zip(batch_runs) {
        let SmtStatus::Sat(model) = run.status else {
            continue;
        };
        per_rule_covered[probe.rule_idx] += 1;
        let prep = &rule_preps[probe.rule_idx];
        let mut inputs_json = serde_json::Map::new();
        let mut inputs_pretty = BTreeMap::new();
        for ((pname, pty), (_, sval)) in prep.rule.param_types.iter().zip(&prep.param_vals) {
            let jv = smt_val_to_json(program, sval, pty, &model);
            flatten_pretty_inputs(pname, &jv, &mut inputs_pretty);
            inputs_json.insert(pname.clone(), jv);
        }
        let key = serde_json::to_string(&inputs_json).unwrap_or_default();
        let map = &mut per_rule_dedup[probe.rule_idx];
        if let Some(existing) = map.get_mut(&key) {
            if !existing.reasons.contains(&probe.reason) {
                existing.reasons.push(probe.reason);
            }
            // Promote higher-signal primary kind if a threshold cliff or discretionary escalation shares the witness
            if kind_priority(probe.kind) > kind_priority(existing.kind) {
                existing.kind = probe.kind;
            }
        } else if map.len() < opts.max_scenarios_per_rule {
            insertion_seq += 1;
            map.insert(
                key,
                DedupWitness {
                    seq: insertion_seq,
                    kind: probe.kind,
                    reasons: vec![probe.reason],
                    inputs_json,
                    inputs_pretty,
                },
            );
        }
    }

    // Evaluate every deduplicated witness via authoritative `juris-eval`!
    let mut rule_summaries = Vec::with_capacity(rule_preps.len());
    let mut total_scenarios = 0usize;

    for (idx, prep) in rule_preps.into_iter().enumerate() {
        let mut ordered: Vec<DedupWitness> = per_rule_dedup[idx].values().cloned().collect();
        ordered.sort_by_key(|w| w.seq);

        let mut scenarios = Vec::with_capacity(ordered.len());
        for (sc_idx, w) in ordered.into_iter().enumerate() {
            let DedupWitness {
                kind,
                reasons,
                inputs_json,
                inputs_pretty,
                ..
            } = w;
            let eval_opts = EvalOptions {
                event_date: opts.event_date,
                as_of: opts.as_of,
                ..Default::default()
            };
            let (outcome_kind, outcome_value, outcome_juris_expr, citations) =
                match eval_rule_from_json(program, &prep.rule.name, &inputs_json, eval_opts) {
                    Ok(out) => {
                        let cites: Vec<String> = out.trace.citations_touched.clone();
                        match out.result {
                            EvalVal::Known { value, .. } => {
                                let formatted = match &value {
                                    Value::Money { currency, amount } => {
                                        amount.format_money_exact(currency)
                                    }
                                    _ => value.to_string(),
                                };
                                let juris_lit = value_to_juris_literal(&value);
                                ("Resolved".to_string(), formatted, juris_lit, cites)
                            }
                            EvalVal::NeedsAdjudication(req) => (
                                "NeedsAdjudication".to_string(),
                                format!("{}: \"{}\"", req.adjudicator, req.prompt),
                                None,
                                cites,
                            ),
                            EvalVal::Unknown { missing_facts } => {
                                let joined =
                                    missing_facts.iter().cloned().collect::<Vec<_>>().join(", ");
                                (
                                    "Unknown".to_string(),
                                    format!("missing facts: {joined}"),
                                    None,
                                    cites,
                                )
                            }
                        }
                    }
                    Err(err) => ("Error".to_string(), err.to_string(), None, Vec::new()),
                };

            let juris_test_call = build_juris_test_call(program, prep.rule, &inputs_json);

            scenarios.push(AttestScenario {
                id: sc_idx + 1,
                rule_name: prep.rule.name.clone(),
                citation: prep.rule.decl.cite.clone(),
                scenario_kind: kind.to_string(),
                covered_reasons: reasons,
                inputs_json,
                inputs_pretty,
                outcome_kind,
                outcome_value,
                outcome_juris_expr,
                controlling_citations: citations,
                juris_test_call,
            });
        }

        total_scenarios += scenarios.len();
        rule_summaries.push(RuleAttestSummary {
            rule_name: prep.rule.name.clone(),
            citation: prep.rule.decl.cite.clone(),
            probes_attempted: prep.probes_attempted,
            probes_covered: per_rule_covered[idx],
            scenarios,
        });
    }

    AttestReport {
        source_name: program.source_name.clone(),
        engine,
        rules_attested: rule_summaries.len(),
        rules_skipped,
        total_scenarios,
        rules: rule_summaries,
    }
}

fn kind_priority(kind: &str) -> u8 {
    match kind {
        "ThresholdCliff" => 5,
        "DiscretionaryEscalation" => 4,
        "SafeHarbor" => 3,
        "MatchArm" | "Guard" => 2,
        "Branch" => 1,
        _ => 0,
    }
}

fn apply_default_domain_bounds(emitter: &mut SmtEmitter<'_>, max_domain: &ExactDecimal) {
    let max_real = max_domain.to_smt_real();
    let max_int = max_domain.raw() / 1_000_000;
    let tracked = emitter.tracked_vars.clone();
    for (vname, ty) in tracked {
        if matches!(ty, Ty::Bounded { .. }) {
            continue;
        }
        match ty.base_type() {
            Ty::Money(_) | Ty::Physical(_) | Ty::Decimal => {
                emitter.extra_assertions.push(format!(
                    "(assert (and (>= {vname} 0.0) (<= {vname} {max_real})))"
                ));
            }
            Ty::Percent => {
                emitter
                    .extra_assertions
                    .push(format!("(assert (and (>= {vname} 0.0) (<= {vname} 1.0)))"));
            }
            Ty::Int | Ty::Duration => {
                emitter.extra_assertions.push(format!(
                    "(assert (and (>= {vname} 0) (<= {vname} {max_int})))"
                ));
            }
            Ty::Date => {
                // Constrain unbounded dates to 2000-01-01..=2035-12-31 for readable witnesses
                emitter.extra_assertions.push(format!(
                    "(assert (and (>= {vname} 10957) (<= {vname} 24106)))"
                ));
            }
            _ => {}
        }
    }
}

fn collect_path_atoms(
    program: &CheckedProgram,
    prefix: &str,
    val: &SmtVal,
    ty: &Ty,
    out: &mut BTreeMap<String, (String, Ty)>,
) {
    match (val, ty.base_type()) {
        (SmtVal::Atom(sym), _) => {
            out.insert(prefix.to_string(), (sym.clone(), ty.base_type().clone()));
        }
        (SmtVal::Struct { fields, .. }, Ty::Struct(sname)) => {
            if let Some(sinfo) = program.structs.get(sname) {
                for (fname, fty) in &sinfo.fields {
                    if let Some(fval) = fields.get(fname) {
                        collect_path_atoms(program, &format!("{prefix}.{fname}"), fval, fty, out);
                    }
                }
            }
        }
        _ => {}
    }
}

fn extract_threshold_probes(
    block: &Block,
    path_atoms: &BTreeMap<String, (String, Ty)>,
) -> Vec<ThresholdSpec> {
    let mut specs = Vec::new();
    let mut seen: BTreeSet<String> = BTreeSet::new();
    scan_block_thresholds(block, path_atoms, &mut seen, &mut specs);
    specs
}

fn scan_block_thresholds(
    block: &Block,
    path_atoms: &BTreeMap<String, (String, Ty)>,
    seen: &mut BTreeSet<String>,
    out: &mut Vec<ThresholdSpec>,
) {
    for stmt in &block.stmts {
        match stmt {
            Stmt::Let { value, .. }
            | Stmt::Return { value, .. }
            | Stmt::Expr { expr: value, .. } => {
                scan_expr_thresholds(value, path_atoms, seen, out);
            }
            Stmt::Require {
                cond, else_expr, ..
            } => {
                scan_expr_thresholds(cond, path_atoms, seen, out);
                scan_expr_thresholds(else_expr, path_atoms, seen, out);
            }
        }
    }
    if let Some(tail) = &block.tail {
        scan_expr_thresholds(tail, path_atoms, seen, out);
    }
}

fn scan_expr_thresholds(
    expr: &Expr,
    path_atoms: &BTreeMap<String, (String, Ty)>,
    seen: &mut BTreeSet<String>,
    out: &mut Vec<ThresholdSpec>,
) {
    match &expr.kind {
        ExprKind::Binary { op, left, right } => {
            if matches!(
                op,
                BinaryOp::Lt
                    | BinaryOp::Le
                    | BinaryOp::Gt
                    | BinaryOp::Ge
                    | BinaryOp::Eq
                    | BinaryOp::Ne
            ) {
                try_record_threshold(left, right, *op, path_atoms, seen, out);
                try_record_threshold(right, left, flip_cmp(*op), path_atoms, seen, out);
            }
            scan_expr_thresholds(left, path_atoms, seen, out);
            scan_expr_thresholds(right, path_atoms, seen, out);
        }
        ExprKind::Unary { expr: inner, .. } => scan_expr_thresholds(inner, path_atoms, seen, out),
        ExprKind::If {
            cond,
            then_branch,
            else_branch,
        } => {
            scan_expr_thresholds(cond, path_atoms, seen, out);
            scan_block_thresholds(then_branch, path_atoms, seen, out);
            if let Some(eb) = else_branch {
                scan_expr_thresholds(eb, path_atoms, seen, out);
            }
        }
        ExprKind::Match { scrutinee, arms } => {
            scan_expr_thresholds(scrutinee, path_atoms, seen, out);
            for arm in arms {
                scan_expr_thresholds(&arm.body, path_atoms, seen, out);
            }
        }
        ExprKind::Block(b) => scan_block_thresholds(b, path_atoms, seen, out),
        ExprKind::Discretionary(d) => {
            for sh in &d.safe_harbors {
                scan_expr_thresholds(&sh.condition, path_atoms, seen, out);
                scan_expr_thresholds(&sh.result, path_atoms, seen, out);
            }
        }
        ExprKind::Call { args, .. } => {
            for a in args {
                scan_expr_thresholds(a, path_atoms, seen, out);
            }
        }
        _ => {}
    }
}

const fn flip_cmp(op: BinaryOp) -> BinaryOp {
    match op {
        BinaryOp::Lt => BinaryOp::Gt,
        BinaryOp::Le => BinaryOp::Ge,
        BinaryOp::Gt => BinaryOp::Lt,
        BinaryOp::Ge => BinaryOp::Le,
        other => other,
    }
}

fn expr_to_path(expr: &Expr) -> Option<String> {
    match &expr.kind {
        ExprKind::Ident(n) => Some(n.clone()),
        ExprKind::FieldAccess { target, field } => {
            let b = expr_to_path(target)?;
            Some(format!("{b}.{field}"))
        }
        _ => None,
    }
}

fn try_record_threshold(
    var_expr: &Expr,
    const_expr: &Expr,
    op: BinaryOp,
    path_atoms: &BTreeMap<String, (String, Ty)>,
    seen: &mut BTreeSet<String>,
    out: &mut Vec<ThresholdSpec>,
) {
    let Some(path) = expr_to_path(var_expr) else {
        return;
    };
    let Some((sym, base_ty)) = path_atoms.get(&path) else {
        return;
    };
    let Some((const_dec, pretty_const)) = extract_const_numeric(const_expr) else {
        return;
    };

    let (is_int, step, unit_prefix, unit_suffix) = match base_ty {
        Ty::Int => (true, ExactDecimal::from_int(1), "", ""),
        Ty::Money(cur) => (
            false,
            ExactDecimal::from_raw(10_000), // $0.01
            if cur == "USD" { "$" } else { "" },
            "",
        ),
        Ty::Percent => (false, ExactDecimal::from_raw(100), "", "%"), // 0.01%
        Ty::Decimal => (false, ExactDecimal::from_raw(10_000), "", ""),
        Ty::Physical(_) => (false, ExactDecimal::from_int(1), "", ""),
        _ => return,
    };

    let fmt_val = |d: ExactDecimal| -> (String, String) {
        if is_int {
            let iv = d.raw() / 1_000_000;
            let smt = if iv < 0 {
                format!("(- {})", -iv)
            } else {
                iv.to_string()
            };
            (smt, iv.to_string())
        } else {
            let smt = d.to_smt_real();
            let pretty = if unit_prefix == "$" {
                d.format_money("USD")
            } else if unit_suffix == "%" {
                format!("{d}%")
            } else {
                d.to_string()
            };
            (smt, pretty)
        }
    };

    let (eq_smt, _) = fmt_val(const_dec);
    let key_at = format!("{sym}=={eq_smt}");
    if seen.insert(key_at) {
        out.push(ThresholdSpec {
            label: format!("Threshold boundary: `{path} == {pretty_const}`"),
            kind: "ThresholdCliff",
            smt_eq: format!("(= {sym} {eq_smt})"),
        });
    }

    // Also probe the immediately adjacent cliff side (`C + eps` for `<=`/`>`, `C - eps` for `<`/`>=`)
    let adjacent = match op {
        BinaryOp::Le | BinaryOp::Gt | BinaryOp::Eq | BinaryOp::Ne => Some(const_dec + step),
        BinaryOp::Lt | BinaryOp::Ge => {
            if const_dec.raw() >= step.raw() {
                Some(const_dec - step)
            } else {
                Some(const_dec + step)
            }
        }
        _ => None,
    };
    if let Some(adj) = adjacent {
        let (adj_smt, adj_pretty) = fmt_val(adj);
        let key_adj = format!("{sym}=={adj_smt}");
        if seen.insert(key_adj) {
            out.push(ThresholdSpec {
                label: format!(
                    "Threshold cliff neighbor: `{path} == {adj_pretty}` (next to `{pretty_const}`)"
                ),
                kind: "ThresholdCliff",
                smt_eq: format!("(= {sym} {adj_smt})"),
            });
        }
    }
}

fn extract_const_numeric(expr: &Expr) -> Option<(ExactDecimal, String)> {
    match &expr.kind {
        ExprKind::IntLit(v) => Some((ExactDecimal::from_int(*v), v.to_string())),
        ExprKind::DecimalLit(s) => ExactDecimal::parse(s).ok().map(|d| (d, s.clone())),
        ExprKind::MoneyLit { currency, amount } => ExactDecimal::parse(amount).ok().map(|d| {
            let p = if currency == "USD" {
                format!("${amount}")
            } else {
                format!("{currency} {amount}")
            };
            (d, p)
        }),
        ExprKind::PercentLit(s) => ExactDecimal::parse_percent(s)
            .ok()
            .map(|d| (d, format!("{s}%"))),
        ExprKind::PhysicalLit { amount, unit } => ExactDecimal::parse(amount)
            .ok()
            .map(|d| (d, format!("{amount}.{unit}"))),
        ExprKind::Unary {
            op: UnaryOp::Neg,
            expr: inner,
        } => extract_const_numeric(inner).map(|(d, p)| (-d, format!("-{p}"))),
        _ => None,
    }
}

fn smt_val_to_json(
    program: &CheckedProgram,
    val: &SmtVal,
    ty: &Ty,
    model: &BTreeMap<String, String>,
) -> serde_json::Value {
    match (val, ty.base_type()) {
        (SmtVal::Atom(sym), base) => {
            let raw = model.get(sym).map_or("", String::as_str).trim();
            scalar_model_to_json(program, raw, base)
        }
        (SmtVal::Struct { fields, .. }, Ty::Struct(sname)) => {
            let mut map = serde_json::Map::new();
            if let Some(sinfo) = program.structs.get(sname) {
                for (fname, fty) in &sinfo.fields {
                    if let Some(fval) = fields.get(fname) {
                        map.insert(fname.clone(), smt_val_to_json(program, fval, fty, model));
                    }
                }
            }
            serde_json::Value::Object(map)
        }
        (
            SmtVal::TaggedEnum {
                enum_name,
                tag,
                payloads,
            },
            Ty::Enum(_),
        ) => {
            let tag_idx = model
                .get(tag)
                .and_then(|s| s.trim().parse::<usize>().ok())
                .unwrap_or(0);
            if let Some(einfo) = program.enums.get(enum_name)
                && let Some((vname, payload_ty)) = einfo.variants.get(tag_idx)
            {
                if let (Some(pty), Some(pval)) = (payload_ty, payloads.get(vname)) {
                    let mut m = serde_json::Map::new();
                    m.insert(
                        format!("{enum_name}::{vname}"),
                        smt_val_to_json(program, pval, pty, model),
                    );
                    return serde_json::Value::Object(m);
                }
                return serde_json::Value::String(format!("{enum_name}::{vname}"));
            }
            serde_json::Value::String(format!("{enum_name}::Unknown"))
        }
        (SmtVal::List { elem_ty, slots }, Ty::List(_)) => {
            let mut arr = Vec::new();
            let len_opt = slots
                .first()
                .and_then(|(g, _)| g.strip_prefix("(< 0 ").and_then(|s| s.strip_suffix(')')))
                .and_then(|sym| model.get(sym))
                .and_then(|v| v.trim().parse::<usize>().ok());
            let take_n = len_opt.unwrap_or(0).min(slots.len());
            for (_, elem_val) in slots.iter().take(take_n) {
                arr.push(smt_val_to_json(program, elem_val, elem_ty, model));
            }
            serde_json::Value::Array(arr)
        }
        _ => serde_json::Value::Null,
    }
}

fn scalar_model_to_json(program: &CheckedProgram, raw: &str, base: &Ty) -> serde_json::Value {
    match base {
        Ty::Bool => serde_json::Value::Bool(raw.eq_ignore_ascii_case("true")),
        Ty::Int => {
            let i = raw.parse::<i64>().unwrap_or(0);
            serde_json::Value::Number(i.into())
        }
        Ty::Money(cur) => {
            let dec = parse_smt_num_to_decimal(raw);
            if cur == "USD" {
                serde_json::Value::String(dec.format_money("USD"))
            } else {
                serde_json::Value::String(format!("{cur} {dec}"))
            }
        }
        Ty::Percent => {
            let dec = parse_smt_num_to_decimal(raw);
            let pct = ExactDecimal::from_raw(dec.raw().saturating_mul(100));
            serde_json::Value::String(format!("{pct}%"))
        }
        Ty::Decimal => {
            let dec = parse_smt_num_to_decimal(raw);
            serde_json::Value::String(dec.to_string())
        }
        Ty::Physical(u) => {
            let dec = parse_smt_num_to_decimal(raw);
            serde_json::Value::String(format!("{dec}.{u}"))
        }
        Ty::Duration => {
            let hrs = raw.parse::<i64>().unwrap_or(0);
            serde_json::Value::String(format!("{hrs}.hours"))
        }
        Ty::Date => {
            let days = raw.parse::<i64>().unwrap_or(20454); // 2026-01-01
            serde_json::Value::String(juris_core::date::civil_from_days(days).to_string())
        }
        Ty::Enum(ename) => {
            let idx = raw.parse::<usize>().unwrap_or(0);
            let vname = program
                .enums
                .get(ename)
                .and_then(|e| e.variants.get(idx))
                .map_or("Unknown", |(v, _)| v.as_str());
            serde_json::Value::String(format!("{ename}::{vname}"))
        }
        Ty::Party | Ty::String => {
            let s = if raw.is_empty() { "PartyA" } else { raw };
            serde_json::Value::String(s.to_string())
        }
        _ => serde_json::Value::String(raw.to_string()),
    }
}

fn parse_smt_num_to_decimal(raw: &str) -> ExactDecimal {
    let trimmed = raw.trim();
    if trimmed.is_empty() {
        return ExactDecimal::ZERO;
    }
    if let Some((n_str, d_str)) = trimmed.split_once('/')
        && let (Ok(n), Ok(d)) = (
            ExactDecimal::parse(n_str.trim()),
            ExactDecimal::parse(d_str.trim()),
        )
        && d.raw() != 0
    {
        return n / d;
    }
    ExactDecimal::parse(trimmed).unwrap_or(ExactDecimal::ZERO)
}

fn flatten_pretty_inputs(prefix: &str, jv: &serde_json::Value, out: &mut BTreeMap<String, String>) {
    match jv {
        serde_json::Value::Object(map) => {
            for (k, v) in map {
                flatten_pretty_inputs(&format!("{prefix}.{k}"), v, out);
            }
        }
        serde_json::Value::String(s) => {
            out.insert(prefix.to_string(), s.clone());
        }
        other => {
            out.insert(prefix.to_string(), other.to_string());
        }
    }
}

fn build_juris_test_call(
    program: &CheckedProgram,
    rule: &CheckedRule,
    inputs_json: &serde_json::Map<String, serde_json::Value>,
) -> Option<String> {
    let mut args = Vec::with_capacity(rule.param_types.len());
    for (pname, pty) in &rule.param_types {
        let jv = inputs_json.get(pname)?;
        args.push(json_to_juris_literal(program, jv, pty)?);
    }
    Some(format!("{}({})", rule.name, args.join(", ")))
}

fn json_to_juris_literal(
    program: &CheckedProgram,
    jv: &serde_json::Value,
    ty: &Ty,
) -> Option<String> {
    match ty.base_type() {
        Ty::Bool => Some(jv.as_bool()?.to_string()),
        Ty::Int => Some(jv.as_i64()?.to_string()),
        Ty::Money(cur) => {
            let s = jv.as_str()?;
            if cur == "USD" && s.starts_with('$') {
                Some(s.to_string())
            } else {
                None
            }
        }
        Ty::Percent | Ty::Decimal | Ty::Physical(_) | Ty::Duration | Ty::Date => {
            Some(jv.as_str()?.to_string())
        }
        Ty::String => Some(format!("{:?}", jv.as_str()?)),
        Ty::Enum(_) => jv.as_str().map(ToString::to_string),
        Ty::Struct(sname) => {
            let obj = jv.as_object()?;
            let sinfo = program.structs.get(sname)?;
            let mut fields = Vec::with_capacity(sinfo.fields.len());
            for (fname, fty) in &sinfo.fields {
                let fv = obj.get(fname)?;
                let lit = json_to_juris_literal(program, fv, fty)?;
                fields.push(format!("{fname}: {lit}"));
            }
            Some(format!("{sname} {{ {} }}", fields.join(", ")))
        }
        Ty::List(elem_ty) => {
            let arr = jv.as_array()?;
            let mut elems = Vec::with_capacity(arr.len());
            for el in arr {
                elems.push(json_to_juris_literal(program, el, elem_ty)?);
            }
            Some(format!("[{}]", elems.join(", ")))
        }
        _ => None,
    }
}

fn value_to_juris_literal(val: &Value) -> Option<String> {
    match val {
        Value::Bool(b) => Some(b.to_string()),
        Value::Int(i) => Some(i.to_string()),
        Value::Decimal(d) => Some(d.to_string()),
        Value::Money { currency, amount } => {
            if currency == "USD" {
                Some(amount.format_money_exact("USD"))
            } else {
                None
            }
        }
        Value::Percent(d) => {
            let pct = ExactDecimal::from_raw(d.raw().saturating_mul(100));
            Some(format!("{pct}%"))
        }
        Value::Date(d) => Some(d.to_string()),
        Value::Physical { amount, unit } => Some(format!("{amount}.{unit}")),
        Value::String(s) => Some(format!("{s:?}")),
        Value::Enum {
            enum_name,
            variant,
            payload: None,
        } => Some(format!("{enum_name}::{variant}")),
        _ => None,
    }
}

fn md_esc(s: &str) -> String {
    s.replace('|', "\\|").replace('\n', " ")
}

fn html_esc(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}
