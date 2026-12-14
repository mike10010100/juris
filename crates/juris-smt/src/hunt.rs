//! Automated zero-config statutory loophole, cliff, arbitrage, and dead-law hunter (`juris hunt`).
//!
//! Sweeps all rules in a [`juris_core::ir::CheckedProgram`] without requiring hand-written `verify` or `optimize`
//! blocks, using batched Z3 SAT and `MaxSMT` (`Optimize`) queries to prove:
//!
//! - **`H001` (`DeadBranch`)**: Unreachable `if` branches, `match` arms, or post-`require` code (`unsat`).
//! - **`H002` (`VacuousCondition`)**: Redundant `require` guards or `if` conditions that can never fail (`unsat`).
//! - **`H003` (`ShadowedSafeHarbor`)**: `safe_harbor` clauses subsumed by earlier safe harbors or guards (`unsat`).
//! - **`H004` (`ShadowedDiscretionary`)**: `discretionary` blocks whose adjudication fallthrough is unreachable (`unsat`).
//! - **`H005` (`BenefitCliffOrNonMonotonicity`)**: Marginal drops exceeding the configured threshold (`f(x) - f(x + 1) > T`).
//! - **`H006` (`ExtremeMarginalRate`)**: Marginal tax/penalty spikes exceeding the configured threshold (`f(x + 1) - f(x) > T`).
//! - **`H007` (`SplittingArbitrage`)**: Entity- or income-splitting sub-/super-additivity loopholes (`f(a + b) != f(a) + f(b)`).

use crate::emitter::{ProbeKind, ReachabilityProbe, SmtEmitter, SmtVal, sanitize_ident};
use crate::solver::{
    SmtOptimizeQuery, SmtOptimizeStatus, SmtStatus, detect_solver, run_smt2_batch,
    run_smt2_optimize_batch,
};
use juris_core::decimal::ExactDecimal;
use juris_core::ir::{CheckedProgram, CheckedRule};
use juris_core::types::Ty;
use juris_syntax::ast::{Block, DateValue, Expr, ExprKind, Stmt};
use juris_syntax::span::Span;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;

const HUNT_OBJ_VAR: &str = "__juris_hunt_obj";
const MAX_SLOTS_PER_RULE: usize = 8;

/// Configuration options for [`hunt_program`].
#[derive(Debug, Clone, Serialize, Deserialize)]
#[allow(clippy::struct_excessive_bools)]
pub struct HuntOptions {
    /// Optional single rule name to analyze (`None` sweeps every rule in the program).
    pub rule_filter: Option<String>,
    /// Upper bound applied to unbounded numeric parameters during cliff and arbitrage probes
    /// (dead-code checks `H001`–`H004` never apply artificial bounds).
    pub max_domain: ExactDecimal,
    /// Marginal rate percentage threshold on a `+1` unit step for flagging `H005` / `H006` (default: `100.0`).
    pub emtr_threshold_pct: f64,
    /// Minimum dollar/unit splitting discrepancy `|f(a + b) - (f(a) + f(b))|` to flag `H007` (default: `1.00`).
    pub min_arbitrage_gain: ExactDecimal,
    /// Enable dead-branch, vacuous-condition, and shadowed-discretion checks (`H001`–`H004`).
    pub enable_dead_code: bool,
    /// Enable benefit-cliff and extreme-marginal-rate hunting (`H005`–`H006`).
    pub enable_cliffs: bool,
    /// Enable entity/income-splitting sub-/super-additivity arbitrage hunting (`H007`).
    pub enable_arbitrage: bool,
    /// Optional bitemporal `(event_date, as_of)` snapshot used when resolving rule calls.
    pub temporal_snapshot: Option<(DateValue, DateValue)>,
    /// Include raw SMT-LIB2 scripts on emitted findings.
    pub include_smt: bool,
}

impl Default for HuntOptions {
    fn default() -> Self {
        Self {
            rule_filter: None,
            max_domain: ExactDecimal::from_int(1_000_000),
            emtr_threshold_pct: 100.0,
            min_arbitrage_gain: ExactDecimal::from_int(1),
            enable_dead_code: true,
            enable_cliffs: true,
            enable_arbitrage: true,
            temporal_snapshot: None,
            include_smt: false,
        }
    }
}

/// Severity tier of a [`HuntFinding`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum HuntSeverity {
    /// Severe statutory cliff, >100% marginal spike, or high-impact loophole.
    High,
    /// Dead law, vacuous condition, shadowed safe harbor, or splitting arbitrage.
    Warning,
    /// Informational cleanup opportunity (e.g., unreachable discretionary fallthrough).
    Info,
}

impl std::fmt::Display for HuntSeverity {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::High => write!(f, "HIGH"),
            Self::Warning => write!(f, "WARNING"),
            Self::Info => write!(f, "INFO"),
        }
    }
}

/// Specific class of statutory pathology discovered by [`hunt_program`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum HuntFindingKind {
    /// `H001`: Unreachable `if` branch, `match` arm, or post-`require` continuation.
    DeadBranch,
    /// `H002`: Vacuous `require` guard or `if` condition that is tautologically always true.
    VacuousCondition,
    /// `H003`: `safe_harbor` clause completely subsumed by earlier safe harbors or path guards.
    ShadowedSafeHarbor,
    /// `H004`: `discretionary` block whose adjudication fallthrough (`ask`) is provably unreachable.
    ShadowedDiscretionary,
    /// `H005`: Benefit cliff / sharp negative marginal drop exceeding threshold on a `+1` step.
    BenefitCliffOrNonMonotonicity,
    /// `H006`: Extreme marginal tax/penalty jump exceeding threshold on a `+1` step.
    ExtremeMarginalRate,
    /// `H007`: Entity- or income-splitting sub-/super-additivity arbitrage (`f(a + b) != f(a) + f(b)`).
    SplittingArbitrage,
}

impl HuntFindingKind {
    /// Stable diagnostic code (`H001`–`H007`).
    pub const fn code(self) -> &'static str {
        match self {
            Self::DeadBranch => "H001",
            Self::VacuousCondition => "H002",
            Self::ShadowedSafeHarbor => "H003",
            Self::ShadowedDiscretionary => "H004",
            Self::BenefitCliffOrNonMonotonicity => "H005",
            Self::ExtremeMarginalRate => "H006",
            Self::SplittingArbitrage => "H007",
        }
    }
}

impl std::fmt::Display for HuntFindingKind {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::DeadBranch => write!(f, "DeadBranch"),
            Self::VacuousCondition => write!(f, "VacuousCondition"),
            Self::ShadowedSafeHarbor => write!(f, "ShadowedSafeHarbor"),
            Self::ShadowedDiscretionary => write!(f, "ShadowedDiscretionary"),
            Self::BenefitCliffOrNonMonotonicity => write!(f, "BenefitCliff"),
            Self::ExtremeMarginalRate => write!(f, "ExtremeMarginalRate"),
            Self::SplittingArbitrage => write!(f, "SplittingArbitrage"),
        }
    }
}

/// Single Z3-verified statutory loophole, cliff, or dead-law finding.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HuntFinding {
    /// Diagnostic code (`H001`–`H007`).
    pub code: String,
    /// Finding category.
    pub kind: HuntFindingKind,
    /// Severity tier.
    pub severity: HuntSeverity,
    /// Name of the rule containing the pathology.
    pub rule_name: String,
    /// Source file declaring the rule.
    pub source_file: String,
    /// Target clause, branch, or input parameter/field name.
    pub target: String,
    /// Exact proof status (`Proved (unsat)`, `Optimal (Z3 MaxSMT)`, `Supremum (Z3 MaxSMT)`, or `Witnessed (Z3 SAT)`).
    pub proof_status: String,
    /// Quantified worst-case drop, jump, or arbitrage gain, when applicable.
    pub magnitude: Option<String>,
    /// Human-readable explanation.
    pub summary: String,
    /// Source line/column span when localized to an AST node.
    pub span: Option<Span>,
    /// Concrete Z3-synthesized witness input assignments, when applicable.
    pub witness: Option<BTreeMap<String, String>>,
    /// Raw SMT-LIB2 script submitted (only populated when `HuntOptions::include_smt` is `true`).
    pub smt2_script: Option<String>,
}

/// Complete report returned by [`hunt_program`].
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct HuntReport {
    /// Root source filename or package name.
    pub source_name: String,
    /// SMT solver backend used.
    pub engine: String,
    /// Number of rules analyzed.
    pub rules_analyzed: usize,
    /// Rules skipped due to unsupported SMT constructs, paired with reasons.
    pub rules_skipped: Vec<(String, String)>,
    /// Explicit epistemic disclosure of bounded-domain assumptions.
    pub domain_caveat: String,
    /// Total findings discovered.
    pub total_findings: usize,
    /// Finding counts grouped by diagnostic code (`H001`–`H007`).
    pub counts_by_code: BTreeMap<String, usize>,
    /// Ordered list of verified findings.
    pub findings: Vec<HuntFinding>,
}

impl HuntReport {
    /// Return `true` iff zero findings were discovered.
    pub const fn is_clean(&self) -> bool {
        self.findings.is_empty()
    }

    /// Render a human-readable CLI report.
    pub fn render_pretty(&self) -> String {
        let mut out = String::new();
        let _ = writeln!(
            out,
            "=== JURIS AUTOMATED LOOPHOLE & DEAD-LAW HUNT: {} ===",
            self.source_name
        );
        let _ = writeln!(
            out,
            "Engine: {} | Rules analyzed: {} ({} skipped) | Findings: {}",
            self.engine,
            self.rules_analyzed,
            self.rules_skipped.len(),
            self.total_findings
        );
        let _ = writeln!(out, "Scope: {}\n", self.domain_caveat);

        if self.findings.is_empty() {
            out.push_str(
                "  [CLEAN] 0 dead clauses, 0 shadowed safe harbors, 0 severe cliffs, and 0 splitting loopholes found.\n",
            );
            return out;
        }

        for f in &self.findings {
            let loc = f
                .span
                .as_ref()
                .map_or_else(String::new, |s| format!(" ({}:{})", s.line, s.col));
            let mag = f
                .magnitude
                .as_ref()
                .map_or_else(String::new, |m| format!(" | Magnitude: {m}"));
            let _ = writeln!(
                out,
                "  [{} {}] {} `{}` -> {}{} [{}]{}",
                f.code, f.severity, f.kind, f.rule_name, f.target, loc, f.proof_status, mag
            );
            let _ = writeln!(out, "    {}", f.summary);
            if let Some(w) = &f.witness
                && !w.is_empty()
            {
                out.push_str("    Witness:\n");
                for (k, v) in w {
                    let _ = writeln!(out, "      {k} = {v}");
                }
            }
        }
        if !self.rules_skipped.is_empty() {
            out.push_str("\nSkipped rules:\n");
            for (r, reason) in &self.rules_skipped {
                let _ = writeln!(out, "  - `{r}`: {reason}");
            }
        }
        out
    }
}

#[derive(Debug, Clone)]
struct NumericSlot {
    /// Display name (`"gross"` or `"h.investment_income"`).
    label: String,
    /// Index of the owning parameter in `rule.param_types`.
    param_idx: usize,
    /// Optional struct field name if the slot lives inside a `Struct` parameter.
    field_name: Option<String>,
    /// Underlying `Ty` (may be `Ty::Bounded`).
    ty: Ty,
}

struct PendingProbeItem<'a> {
    rule: &'a CheckedRule,
    probe: ReachabilityProbe,
    parent_script: String,
    reach_script: String,
    tracked: Vec<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum NumericQueryKind {
    CliffDrop,
    MarginalSpike,
    SuperAdditiveSplit,
    SubAdditiveSplit,
}

struct PendingNumericItem<'a> {
    rule: &'a CheckedRule,
    slot: NumericSlot,
    kind: NumericQueryKind,
    opt_query: SmtOptimizeQuery,
    sat_fallback_script: String,
    tracked_meta: Vec<(String, Ty)>,
    list_caveat: Option<String>,
    unit_prefix: &'static str,
    is_nonlinear: bool,
}

/// Automatically hunt for dead clauses, vacuous guards, shadowed safe harbors, benefit cliffs,
/// extreme marginal rate spikes, and splitting arbitrage across a [`CheckedProgram`].
pub fn hunt_program(program: &CheckedProgram, opts: &HuntOptions) -> HuntReport {
    let engine = detect_solver().to_string();
    let target_rules: Vec<&CheckedRule> = program
        .rules
        .iter()
        .filter(|r| opts.rule_filter.as_ref().is_none_or(|f| r.name == *f))
        .collect();

    let mut findings: Vec<HuntFinding> = Vec::new();
    let mut skipped_map: BTreeMap<String, String> = BTreeMap::new();

    if opts.enable_dead_code {
        run_dead_code_pass(
            program,
            &target_rules,
            opts,
            &mut findings,
            &mut skipped_map,
        );
    }

    if opts.enable_cliffs || opts.enable_arbitrage {
        run_numeric_hunt_pass(
            program,
            &target_rules,
            opts,
            &mut findings,
            &mut skipped_map,
        );
    }

    findings.sort_by(|a, b| {
        a.severity
            .cmp(&b.severity)
            .then_with(|| a.code.cmp(&b.code))
            .then_with(|| a.rule_name.cmp(&b.rule_name))
            .then_with(|| a.target.cmp(&b.target))
    });

    let mut counts_by_code: BTreeMap<String, usize> = BTreeMap::new();
    for f in &findings {
        *counts_by_code.entry(f.code.clone()).or_insert(0) += 1;
    }

    let domain_caveat = format!(
        "Dead-code/shadowing proofs (H001-H004) hold universally over declared types; \
         cliff/EMTR (H005-H006, threshold > {:.1}%) and splitting-arbitrage (H007, min gain >= {}) \
         probes bound otherwise-unbounded numeric inputs to [0..={}]",
        opts.emtr_threshold_pct, opts.min_arbitrage_gain, opts.max_domain
    );

    let rules_skipped: Vec<(String, String)> = skipped_map.into_iter().collect();
    let rules_analyzed = target_rules.len().saturating_sub(rules_skipped.len());

    HuntReport {
        source_name: program.source_name.clone(),
        engine,
        rules_analyzed,
        rules_skipped,
        domain_caveat,
        total_findings: findings.len(),
        counts_by_code,
        findings,
    }
}

fn run_dead_code_pass<'a>(
    program: &'a CheckedProgram,
    rules: &[&'a CheckedRule],
    opts: &HuntOptions,
    findings: &mut Vec<HuntFinding>,
    skipped: &mut BTreeMap<String, String>,
) {
    let mut pending: Vec<PendingProbeItem<'a>> = Vec::new();

    for &rule in rules {
        let mut emitter =
            SmtEmitter::with_context(program, opts.temporal_snapshot, BTreeMap::new(), 0);
        emitter.record_probes = true;

        let mut param_vals = Vec::with_capacity(rule.param_types.len());
        let mut failed_reason: Option<String> = None;
        for (pname, pty) in &rule.param_types {
            match emitter.declare_var(pname, pty) {
                Ok(v) => param_vals.push((pname.clone(), v)),
                Err(e) => {
                    failed_reason = Some(e);
                    break;
                }
            }
        }
        if let Some(reason) = failed_reason {
            skipped.entry(rule.name.clone()).or_insert(reason);
            continue;
        }
        if let Err(reason) = emitter.inline_rule_with_vals(rule, param_vals) {
            skipped.entry(rule.name.clone()).or_insert(reason);
            continue;
        }

        let tracked: Vec<String> = emitter
            .tracked_vars
            .iter()
            .map(|(n, _)| n.clone())
            .collect();
        let probes = std::mem::take(&mut emitter.probes);
        for probe in probes {
            let reach_script = emitter.build_script(&probe.reach_smt);
            let parent_script = if probe.parent_path_smt == "true" {
                String::new()
            } else {
                emitter.build_script(&probe.parent_path_smt)
            };
            pending.push(PendingProbeItem {
                rule,
                probe,
                parent_script,
                reach_script,
                tracked: tracked.clone(),
            });
        }
    }

    if pending.is_empty() {
        return;
    }

    // Batch 1: check reachability of every recorded branch/guard/safe-harbor probe.
    let batch1_queries: Vec<(String, Vec<String>)> = pending
        .iter()
        .map(|p| (p.reach_script.clone(), Vec::new()))
        .collect();
    let batch1_runs = run_smt2_batch(&batch1_queries);

    // Collect indices that returned UNSAT so we only verify parent reachability on actual dead candidates.
    let mut unsat_indices: Vec<usize> = Vec::new();
    let mut parent_queries: Vec<(String, Vec<String>)> = Vec::new();
    let mut parent_query_map: Vec<usize> = Vec::new();

    for (idx, run) in batch1_runs.iter().enumerate() {
        if matches!(run.status, SmtStatus::Unsat) {
            unsat_indices.push(idx);
            if !pending[idx].parent_script.is_empty() {
                parent_queries.push((
                    pending[idx].parent_script.clone(),
                    pending[idx].tracked.clone(),
                ));
                parent_query_map.push(idx);
            }
        }
    }

    if unsat_indices.is_empty() {
        return;
    }

    // Batch 2: confirm parent path is reachable (suppress cascading dead-code noise inside dead branches).
    let mut unreachable_parents: BTreeSet<usize> = BTreeSet::new();
    if !parent_queries.is_empty() {
        let parent_runs = run_smt2_batch(&parent_queries);
        for (orig_idx, prun) in parent_query_map.into_iter().zip(parent_runs) {
            if matches!(prun.status, SmtStatus::Unsat) {
                unreachable_parents.insert(orig_idx);
            }
        }
    }

    for idx in unsat_indices {
        if unreachable_parents.contains(&idx) {
            continue;
        }
        let item = &pending[idx];
        let (kind, severity, summary) = match &item.probe.kind {
            ProbeKind::IfThen => (
                HuntFindingKind::DeadBranch,
                HuntSeverity::Warning,
                "The `if` then-branch is provably unreachable (`unsat`): its condition can never hold along this path."
                    .to_string(),
            ),
            ProbeKind::IfElse => (
                HuntFindingKind::DeadBranch,
                HuntSeverity::Warning,
                "The `if` else-branch is provably unreachable (`unsat`): its condition is tautologically true along this path."
                    .to_string(),
            ),
            ProbeKind::IfNoElseVacuous => (
                HuntFindingKind::VacuousCondition,
                HuntSeverity::Warning,
                "The `if` condition is vacuously always true (`unsat` on negation) along this path."
                    .to_string(),
            ),
            ProbeKind::RequireElse => (
                HuntFindingKind::VacuousCondition,
                HuntSeverity::Warning,
                "This `require` guard is vacuously always satisfied (`unsat` on negation); its `else` early-return can never execute."
                    .to_string(),
            ),
            ProbeKind::RequireContinue => (
                HuntFindingKind::DeadBranch,
                HuntSeverity::High,
                "This `require` guard can NEVER be satisfied (`unsat`); every subsequent clause in the rule is dead law."
                    .to_string(),
            ),
            ProbeKind::MatchArm {
                arm_index,
                pattern_label,
            } => (
                HuntFindingKind::DeadBranch,
                HuntSeverity::Warning,
                format!(
                    "Match arm #{arm_index} (`{pattern_label}`) is provably unreachable (`unsat`) — shadowed by earlier arms or path guards."
                ),
            ),
            ProbeKind::SafeHarbor {
                citation,
                harbor_name,
            } => (
                HuntFindingKind::ShadowedSafeHarbor,
                HuntSeverity::Warning,
                format!(
                    "`safe_harbor \"{harbor_name}\"` in `discretionary(\"{citation}\")` can never match (`unsat`) — subsumed by earlier safe harbors or guards."
                ),
            ),
            ProbeKind::DiscretionaryFallthrough {
                citation,
                adjudicator,
            } => (
                HuntFindingKind::ShadowedDiscretionary,
                HuntSeverity::Info,
                format!(
                    "`discretionary(\"{citation}\")` (`adjudicator {adjudicator}`) can never fall through to adjudication (`unsat`) — 100% covered by safe harbors/guards; consider refactoring to `pure`."
                ),
            ),
        };

        findings.push(HuntFinding {
            code: kind.code().to_string(),
            kind,
            severity,
            rule_name: item.rule.name.clone(),
            source_file: item.rule.source_file.clone(),
            target: item.probe.label.clone(),
            proof_status: "Proved (unsat)".to_string(),
            magnitude: None,
            summary,
            span: Some(item.probe.span.clone()),
            witness: None,
            smt2_script: opts.include_smt.then(|| item.reach_script.clone()),
        });
    }
}

fn run_numeric_hunt_pass<'a>(
    program: &'a CheckedProgram,
    rules: &[&'a CheckedRule],
    opts: &HuntOptions,
    findings: &mut Vec<HuntFinding>,
    skipped: &mut BTreeMap<String, String>,
) {
    let mut pending: Vec<PendingNumericItem<'a>> = Vec::new();

    for &rule in rules {
        let ret_base = rule.return_type.base_type();
        if !matches!(ret_base, Ty::Money(_) | Ty::Decimal | Ty::Int) {
            continue;
        }
        let slots = collect_commensurate_numeric_slots(program, rule, ret_base);
        if slots.is_empty() {
            continue;
        }

        let unit_prefix = match ret_base {
            Ty::Money(_) => "$",
            _ => "",
        };
        let is_nonlinear = rule_is_nonlinear(program, &rule.name, &mut BTreeSet::new());

        for slot in slots {
            if opts.enable_cliffs {
                match prepare_cliff_queries(
                    program,
                    rule,
                    &slot,
                    ret_base,
                    opts,
                    unit_prefix,
                    is_nonlinear,
                ) {
                    Ok((drop_item, spike_item)) => {
                        pending.push(drop_item);
                        pending.push(spike_item);
                    }
                    Err(reason) => {
                        skipped.entry(rule.name.clone()).or_insert(reason);
                        break;
                    }
                }
            }
            if opts.enable_arbitrage && matches!(ret_base, Ty::Money(_) | Ty::Decimal) {
                match prepare_split_queries(program, rule, &slot, opts, unit_prefix, is_nonlinear) {
                    Ok((super_item, sub_item)) => {
                        pending.push(super_item);
                        pending.push(sub_item);
                    }
                    Err(reason) => {
                        skipped.entry(rule.name.clone()).or_insert(reason);
                        break;
                    }
                }
            }
        }
    }

    if pending.is_empty() {
        return;
    }

    // Phase 1 (SAT-first): Fast batched Z3 SAT sweep eliminates all clean (`unsat`) slots immediately
    // and synthesizes concrete witnesses even for nonlinear (`QF_NRA`) statutes.
    let sat_queries: Vec<(String, Vec<String>)> = pending
        .iter()
        .map(|p| {
            (
                p.sat_fallback_script.clone(),
                p.opt_query.tracked_vars.clone(),
            )
        })
        .collect();
    let sat_runs = run_smt2_batch(&sat_queries);

    // Phase 2 (Linear MaxSMT upgrade): Only piecewise-linear rules with a confirmed SAT hit
    // are upgraded via Z3 Optimize to obtain the exact worst-case global magnitude.
    let mut opt_indices: Vec<usize> = Vec::new();
    let mut opt_queries: Vec<SmtOptimizeQuery> = Vec::new();
    for (idx, (item, srun)) in pending.iter().zip(sat_runs.iter()).enumerate() {
        if matches!(srun.status, SmtStatus::Sat(_)) && !item.is_nonlinear {
            opt_indices.push(idx);
            opt_queries.push(item.opt_query.clone());
        }
    }

    let opt_runs = if opt_queries.is_empty() {
        Vec::new()
    } else {
        run_smt2_optimize_batch(&opt_queries)
    };
    let mut opt_by_idx: BTreeMap<usize, crate::solver::SmtOptimizeRunResult> = BTreeMap::new();
    for (idx, orun) in opt_indices.into_iter().zip(opt_runs) {
        opt_by_idx.insert(idx, orun);
    }

    for (idx, (item, srun)) in pending.into_iter().zip(sat_runs).enumerate() {
        let SmtStatus::Sat(sat_model) = srun.status else {
            continue;
        };
        let caveat_suffix = item
            .list_caveat
            .as_deref()
            .map_or_else(String::new, |c| format!(" [{c}]"));

        if let Some(orun) = opt_by_idx.remove(&idx) {
            match orun.status {
                SmtOptimizeStatus::Optimal { value, model } => {
                    findings.push(build_numeric_finding(
                        program,
                        &item,
                        "Optimal (Z3 MaxSMT)",
                        Some(value.as_str()),
                        model,
                        &caveat_suffix,
                        opts,
                        &orun.smt2_script,
                    ));
                    continue;
                }
                SmtOptimizeStatus::SupremumOrInfimum {
                    bound,
                    raw_bound,
                    model,
                } => {
                    let proof_status = format!("Supremum (Z3 MaxSMT, {raw_bound})");
                    findings.push(build_numeric_finding(
                        program,
                        &item,
                        &proof_status,
                        Some(bound.as_str()),
                        model,
                        &caveat_suffix,
                        opts,
                        &orun.smt2_script,
                    ));
                    continue;
                }
                SmtOptimizeStatus::Unbounded { bound } => {
                    findings.push(build_numeric_finding(
                        program,
                        &item,
                        "Unbounded (Z3 MaxSMT)",
                        Some(bound.as_str()),
                        sat_model,
                        &caveat_suffix,
                        opts,
                        &orun.smt2_script,
                    ));
                    continue;
                }
                SmtOptimizeStatus::Unsat | SmtOptimizeStatus::Unknown(_) => {}
            }
        }

        let mag = sat_model.get(HUNT_OBJ_VAR).cloned();
        let status_label = if item.is_nonlinear {
            "Witnessed (Z3 SAT — nonlinear rule)"
        } else {
            "Witnessed (Z3 SAT)"
        };
        findings.push(build_numeric_finding(
            program,
            &item,
            status_label,
            mag.as_deref(),
            sat_model,
            &caveat_suffix,
            opts,
            &item.sat_fallback_script,
        ));
    }
}

#[allow(clippy::too_many_arguments)]
fn build_numeric_finding(
    program: &CheckedProgram,
    item: &PendingNumericItem<'_>,
    proof_status: &str,
    magnitude_raw: Option<&str>,
    mut model: BTreeMap<String, String>,
    caveat_suffix: &str,
    opts: &HuntOptions,
    script: &str,
) -> HuntFinding {
    let formatted_mag = magnitude_raw.map(|m| format_magnitude(m, item.unit_prefix));

    // Clean internal helper keys into readable witness entries
    format_witness_model(program, &item.tracked_meta, &mut model);

    let (kind, severity, summary) = match item.kind {
        NumericQueryKind::CliffDrop => {
            let mag_str = formatted_mag.as_deref().unwrap_or("unknown");
            (
                HuntFindingKind::BenefitCliffOrNonMonotonicity,
                HuntSeverity::High,
                format!(
                    "Increasing `{}` by +{}1 causes `{}` to DROP by {} (marginal loss exceeds {:.1}% threshold).{caveat_suffix}",
                    item.slot.label,
                    item.unit_prefix,
                    item.rule.name,
                    mag_str,
                    opts.emtr_threshold_pct
                ),
            )
        }
        NumericQueryKind::MarginalSpike => {
            let mag_str = formatted_mag.as_deref().unwrap_or("unknown");
            (
                HuntFindingKind::ExtremeMarginalRate,
                HuntSeverity::High,
                format!(
                    "Increasing `{}` by +{}1 causes `{}` to JUMP by +{} (marginal rate exceeds {:.1}% threshold).{caveat_suffix}",
                    item.slot.label,
                    item.unit_prefix,
                    item.rule.name,
                    mag_str,
                    opts.emtr_threshold_pct
                ),
            )
        }
        NumericQueryKind::SuperAdditiveSplit => {
            let mag_str = formatted_mag.as_deref().unwrap_or("unknown");
            (
                HuntFindingKind::SplittingArbitrage,
                HuntSeverity::Warning,
                format!(
                    "Super-additive splitting discrepancy on `{}`: f(a + b) + f(0) exceeds f(a) + f(b) by up to {} — splitting into two entities reduces `{}` net of baseline f(0) (tax/penalty avoidance if liability, or zero-shell bundling arbitrage when f(0) > 0).{caveat_suffix}",
                    item.slot.label, mag_str, item.rule.name
                ),
            )
        }
        NumericQueryKind::SubAdditiveSplit => {
            let mag_str = formatted_mag.as_deref().unwrap_or("unknown");
            (
                HuntFindingKind::SplittingArbitrage,
                HuntSeverity::Warning,
                format!(
                    "Sub-additive splitting loophole on `{}`: f(a) + f(b) exceeds f(a + b) + f(0) by up to {} — splitting into two active entities increases `{}` net of baseline f(0) (double-dipping loophole if credit/deduction/benefit).{caveat_suffix}",
                    item.slot.label, mag_str, item.rule.name
                ),
            )
        }
    };

    HuntFinding {
        code: kind.code().to_string(),
        kind,
        severity,
        rule_name: item.rule.name.clone(),
        source_file: item.rule.source_file.clone(),
        target: item.slot.label.clone(),
        proof_status: proof_status.to_string(),
        magnitude: formatted_mag,
        summary,
        span: Some(item.rule.decl.span.clone()),
        witness: (!model.is_empty()).then_some(model),
        smt2_script: opts.include_smt.then(|| script.to_string()),
    }
}

fn prepare_cliff_queries<'a>(
    program: &'a CheckedProgram,
    rule: &'a CheckedRule,
    slot: &NumericSlot,
    ret_base: &Ty,
    opts: &HuntOptions,
    unit_prefix: &'static str,
    is_nonlinear: bool,
) -> Result<(PendingNumericItem<'a>, PendingNumericItem<'a>), String> {
    let is_int = matches!(ret_base, Ty::Int);
    let obj_sort = if is_int { "Int" } else { "Real" };
    let step_smt = if is_int { "1" } else { "1.0" };
    let threshold_smt = if is_int {
        #[allow(clippy::cast_possible_truncation)]
        let t = (opts.emtr_threshold_pct / 100.0).floor() as i64;
        t.max(1).to_string()
    } else {
        format!("{:.6}", (opts.emtr_threshold_pct / 100.0).max(0.0))
    };

    let mut emitter = SmtEmitter::with_context(program, opts.temporal_snapshot, BTreeMap::new(), 0);
    let mut args_a: Vec<(String, SmtVal)> = Vec::with_capacity(rule.param_types.len());
    for (pname, pty) in &rule.param_types {
        let v = emitter.declare_var(pname, pty)?;
        args_a.push((pname.clone(), v));
    }

    // Apply bounded domain constraints to unbounded variables
    apply_hunt_domain_bounds(&mut emitter, opts);

    // Clone args_a -> args_b, replacing only the probed slot with `slot + 1`
    let (args_b, slot_atom) = shift_slot_by_step(&args_a, slot, step_smt)?;
    let slot_upper_smt = slot_upper_bound_smt(&slot.ty, is_int, opts);
    emitter.extra_assertions.push(format!(
        "(assert (<= (+ {slot_atom} {step_smt}) {slot_upper_smt}))"
    ));

    let fa = emitter.inline_rule_with_vals(rule, args_a)?.as_atom()?;
    let fb = emitter.inline_rule_with_vals(rule, args_b)?.as_atom()?;

    let mut tracked_meta = emitter.tracked_vars.clone();
    tracked_meta.push(("__juris_f_x".to_string(), rule.return_type.clone()));
    tracked_meta.push(("__juris_f_x_plus_1".to_string(), rule.return_type.clone()));
    tracked_meta.push((HUNT_OBJ_VAR.to_string(), rule.return_type.clone()));

    let tracked_vars: Vec<String> = tracked_meta.iter().map(|(n, _)| n.clone()).collect();
    let list_caveat = emitter.bounded_list_caveat();

    let drop_item = build_pair_query_item(
        rule,
        slot.clone(),
        NumericQueryKind::CliffDrop,
        &emitter,
        obj_sort,
        &fa,
        &fb,
        "(- __juris_f_x __juris_f_x_plus_1)",
        &threshold_smt,
        tracked_vars.clone(),
        tracked_meta.clone(),
        list_caveat.clone(),
        unit_prefix,
        is_nonlinear,
    );

    let spike_item = build_pair_query_item(
        rule,
        slot.clone(),
        NumericQueryKind::MarginalSpike,
        &emitter,
        obj_sort,
        &fa,
        &fb,
        "(- __juris_f_x_plus_1 __juris_f_x)",
        &threshold_smt,
        tracked_vars,
        tracked_meta,
        list_caveat,
        unit_prefix,
        is_nonlinear,
    );

    Ok((drop_item, spike_item))
}

#[allow(clippy::too_many_arguments)]
fn build_pair_query_item<'a>(
    rule: &'a CheckedRule,
    slot: NumericSlot,
    kind: NumericQueryKind,
    emitter: &SmtEmitter<'_>,
    obj_sort: &str,
    fa: &str,
    fb: &str,
    diff_expr: &str,
    threshold_smt: &str,
    tracked_vars: Vec<String>,
    tracked_meta: Vec<(String, Ty)>,
    list_caveat: Option<String>,
    unit_prefix: &'static str,
    is_nonlinear: bool,
) -> PendingNumericItem<'a> {
    let mut base = String::new();
    for d in &emitter.declarations {
        base.push_str(d);
        base.push('\n');
    }
    for a in &emitter.extra_assertions {
        base.push_str(a);
        base.push('\n');
    }
    let _ = writeln!(base, "(declare-const __juris_f_x {obj_sort})");
    let _ = writeln!(base, "(declare-const __juris_f_x_plus_1 {obj_sort})");
    let _ = writeln!(base, "(declare-const {HUNT_OBJ_VAR} {obj_sort})");
    let _ = writeln!(base, "(assert (= __juris_f_x {fa}))");
    let _ = writeln!(base, "(assert (= __juris_f_x_plus_1 {fb}))");
    let _ = writeln!(base, "(assert (= {HUNT_OBJ_VAR} {diff_expr}))");
    let _ = writeln!(base, "(assert (> {HUNT_OBJ_VAR} {threshold_smt}))");

    let sat_fallback_script = format!("(set-logic ALL)\n{base}(check-sat)\n(get-model)\n");

    PendingNumericItem {
        rule,
        slot,
        kind,
        opt_query: SmtOptimizeQuery {
            smt2_body: base,
            objective_var: HUNT_OBJ_VAR.to_string(),
            objective_sort: obj_sort.to_string(),
            maximize: true,
            tracked_vars,
        },
        sat_fallback_script,
        tracked_meta,
        list_caveat,
        unit_prefix,
        is_nonlinear,
    }
}

fn prepare_split_queries<'a>(
    program: &'a CheckedProgram,
    rule: &'a CheckedRule,
    slot: &NumericSlot,
    opts: &HuntOptions,
    unit_prefix: &'static str,
    is_nonlinear: bool,
) -> Result<(PendingNumericItem<'a>, PendingNumericItem<'a>), String> {
    let mut emitter = SmtEmitter::with_context(program, opts.temporal_snapshot, BTreeMap::new(), 0);
    let mut shared_args: Vec<(String, SmtVal)> = Vec::with_capacity(rule.param_types.len());
    for (pname, pty) in &rule.param_types {
        let v = emitter.declare_var(pname, pty)?;
        shared_args.push((pname.clone(), v));
    }

    // Declare split inputs `a` and `b`
    let base_slot = sanitize_ident(&slot.label.replace('.', "__"));
    let sym_a = format!("__split_a_{base_slot}");
    let sym_b = format!("__split_b_{base_slot}");
    emitter
        .declarations
        .push(format!("(declare-const {sym_a} Real)"));
    emitter
        .declarations
        .push(format!("(declare-const {sym_b} Real)"));
    emitter.tracked_vars.push((sym_a.clone(), slot.ty.clone()));
    emitter.tracked_vars.push((sym_b.clone(), slot.ty.clone()));

    apply_hunt_domain_bounds(&mut emitter, opts);

    let (lo_smt, hi_smt) = slot_bounds_real_smt(&slot.ty, opts);
    // Require meaningful non-trivial split: a >= max(lo, 1.0), b >= max(lo, 1.0), a + b <= hi
    emitter.extra_assertions.push(format!(
        "(assert (and (>= {sym_a} {lo_smt}) (>= {sym_a} 1.0) (>= {sym_b} {lo_smt}) (>= {sym_b} 1.0) (<= (+ {sym_a} {sym_b}) {hi_smt})))"
    ));
    // Symmetry breaking (`a <= b`) halves Z3's search space without losing any solutions!
    emitter
        .extra_assertions
        .push(format!("(assert (<= {sym_a} {sym_b}))"));

    let args_zero = replace_slot_with_expr(&shared_args, slot, "0.0")?;
    let args_a = replace_slot_with_expr(&shared_args, slot, &sym_a)?;
    let args_b = replace_slot_with_expr(&shared_args, slot, &sym_b)?;
    let args_ab = replace_slot_with_expr(&shared_args, slot, &format!("(+ {sym_a} {sym_b})"))?;

    let f_0 = emitter.inline_rule_with_vals(rule, args_zero)?.as_atom()?;
    let f_a = emitter.inline_rule_with_vals(rule, args_a)?.as_atom()?;
    let f_b = emitter.inline_rule_with_vals(rule, args_b)?.as_atom()?;
    let f_sum = emitter.inline_rule_with_vals(rule, args_ab)?.as_atom()?;

    let mut tracked_meta = emitter.tracked_vars.clone();
    // Filter out the unused original slot atom so the witness shows split_a and split_b cleanly
    tracked_meta.retain(|(n, _)| n != &base_slot);
    tracked_meta.push(("__juris_f_0".to_string(), rule.return_type.clone()));
    tracked_meta.push(("__juris_f_a".to_string(), rule.return_type.clone()));
    tracked_meta.push(("__juris_f_b".to_string(), rule.return_type.clone()));
    tracked_meta.push(("__juris_f_a_plus_b".to_string(), rule.return_type.clone()));
    tracked_meta.push((HUNT_OBJ_VAR.to_string(), rule.return_type.clone()));

    let tracked_vars: Vec<String> = tracked_meta.iter().map(|(n, _)| n.clone()).collect();
    let list_caveat = emitter.bounded_list_caveat();
    let min_gain_smt = opts.min_arbitrage_gain.to_smt_real();

    // Exact 4-point Cauchy/Jensen non-additivity eliminates false positives from constant baselines
    // of unrelated parameters: `(f(a + b) + f(0)) - (f(a) + f(b)) == 0` for any affine `c*x + h(other)`.
    let super_item = build_split_query_item(
        rule,
        slot.clone(),
        NumericQueryKind::SuperAdditiveSplit,
        &emitter,
        &f_0,
        &f_a,
        &f_b,
        &f_sum,
        "(- (+ __juris_f_a_plus_b __juris_f_0) (+ __juris_f_a __juris_f_b))",
        &min_gain_smt,
        tracked_vars.clone(),
        tracked_meta.clone(),
        list_caveat.clone(),
        unit_prefix,
        is_nonlinear,
    );

    let sub_item = build_split_query_item(
        rule,
        slot.clone(),
        NumericQueryKind::SubAdditiveSplit,
        &emitter,
        &f_0,
        &f_a,
        &f_b,
        &f_sum,
        "(- (+ __juris_f_a __juris_f_b) (+ __juris_f_a_plus_b __juris_f_0))",
        &min_gain_smt,
        tracked_vars,
        tracked_meta,
        list_caveat,
        unit_prefix,
        is_nonlinear,
    );

    Ok((super_item, sub_item))
}

#[allow(clippy::too_many_arguments)]
fn build_split_query_item<'a>(
    rule: &'a CheckedRule,
    slot: NumericSlot,
    kind: NumericQueryKind,
    emitter: &SmtEmitter<'_>,
    f_0: &str,
    f_a: &str,
    f_b: &str,
    f_sum: &str,
    diff_expr: &str,
    min_gain_smt: &str,
    tracked_vars: Vec<String>,
    tracked_meta: Vec<(String, Ty)>,
    list_caveat: Option<String>,
    unit_prefix: &'static str,
    is_nonlinear: bool,
) -> PendingNumericItem<'a> {
    let mut base = String::new();
    for d in &emitter.declarations {
        base.push_str(d);
        base.push('\n');
    }
    for a in &emitter.extra_assertions {
        base.push_str(a);
        base.push('\n');
    }
    base.push_str("(declare-const __juris_f_0 Real)\n");
    base.push_str("(declare-const __juris_f_a Real)\n");
    base.push_str("(declare-const __juris_f_b Real)\n");
    base.push_str("(declare-const __juris_f_a_plus_b Real)\n");
    let _ = writeln!(base, "(declare-const {HUNT_OBJ_VAR} Real)");
    let _ = writeln!(base, "(assert (= __juris_f_0 {f_0}))");
    let _ = writeln!(base, "(assert (= __juris_f_a {f_a}))");
    let _ = writeln!(base, "(assert (= __juris_f_b {f_b}))");
    let _ = writeln!(base, "(assert (= __juris_f_a_plus_b {f_sum}))");
    let _ = writeln!(base, "(assert (= {HUNT_OBJ_VAR} {diff_expr}))");
    let _ = writeln!(base, "(assert (>= {HUNT_OBJ_VAR} {min_gain_smt}))");

    let sat_fallback_script = format!("(set-logic ALL)\n{base}(check-sat)\n(get-model)\n");

    PendingNumericItem {
        rule,
        slot,
        kind,
        opt_query: SmtOptimizeQuery {
            smt2_body: base,
            objective_var: HUNT_OBJ_VAR.to_string(),
            objective_sort: "Real".to_string(),
            maximize: true,
            tracked_vars,
        },
        sat_fallback_script,
        tracked_meta,
        list_caveat,
        unit_prefix,
        is_nonlinear,
    }
}

fn rule_is_nonlinear(
    program: &CheckedProgram,
    rule_name: &str,
    visited: &mut BTreeSet<String>,
) -> bool {
    if !visited.insert(rule_name.to_string()) {
        return false;
    }
    let Some(rule) = program.rules.iter().find(|r| r.name == rule_name) else {
        return false;
    };
    block_is_nonlinear(program, &rule.decl.body, visited)
}

fn block_is_nonlinear(
    program: &CheckedProgram,
    block: &Block,
    visited: &mut BTreeSet<String>,
) -> bool {
    for s in &block.stmts {
        let hit = match s {
            Stmt::Let { value, .. } | Stmt::Return { value, .. } => {
                expr_is_nonlinear(program, value, visited)
            }
            Stmt::Require {
                cond, else_expr, ..
            } => {
                expr_is_nonlinear(program, cond, visited)
                    || expr_is_nonlinear(program, else_expr, visited)
            }
            Stmt::Expr { expr, .. } => expr_is_nonlinear(program, expr, visited),
        };
        if hit {
            return true;
        }
    }
    block
        .tail
        .as_deref()
        .is_some_and(|t| expr_is_nonlinear(program, t, visited))
}

fn expr_is_const_literal(expr: &Expr) -> bool {
    match &expr.kind {
        ExprKind::IntLit(_)
        | ExprKind::DecimalLit(_)
        | ExprKind::MoneyLit { .. }
        | ExprKind::PercentLit(_)
        | ExprKind::PhysicalLit { .. } => true,
        ExprKind::Unary { expr: inner, .. } => expr_is_const_literal(inner),
        ExprKind::Binary { left, right, .. } => {
            expr_is_const_literal(left) && expr_is_const_literal(right)
        }
        _ => false,
    }
}

fn expr_is_nonlinear(
    program: &CheckedProgram,
    expr: &Expr,
    visited: &mut BTreeSet<String>,
) -> bool {
    use juris_syntax::ast::BinaryOp;
    match &expr.kind {
        ExprKind::Binary {
            op: BinaryOp::Mul,
            left,
            right,
        } => {
            (!expr_is_const_literal(left) && !expr_is_const_literal(right))
                || expr_is_nonlinear(program, left, visited)
                || expr_is_nonlinear(program, right, visited)
        }
        ExprKind::Binary {
            op: BinaryOp::Div,
            left,
            right,
        } => {
            !expr_is_const_literal(right)
                || expr_is_nonlinear(program, left, visited)
                || expr_is_nonlinear(program, right, visited)
        }
        ExprKind::Binary { left, right, .. } => {
            expr_is_nonlinear(program, left, visited) || expr_is_nonlinear(program, right, visited)
        }
        ExprKind::Unary { expr: e, .. } => expr_is_nonlinear(program, e, visited),
        ExprKind::If {
            cond,
            then_branch,
            else_branch,
        } => {
            expr_is_nonlinear(program, cond, visited)
                || block_is_nonlinear(program, then_branch, visited)
                || else_branch
                    .as_deref()
                    .is_some_and(|e| expr_is_nonlinear(program, e, visited))
        }
        ExprKind::Match { scrutinee, arms } => {
            expr_is_nonlinear(program, scrutinee, visited)
                || arms
                    .iter()
                    .any(|a| expr_is_nonlinear(program, &a.body, visited))
        }
        ExprKind::Block(b) => block_is_nonlinear(program, b, visited),
        ExprKind::Call { callee, args } => {
            let called_nl = matches!(&callee.kind, ExprKind::Ident(n) if rule_is_nonlinear(program, n, visited));
            called_nl || args.iter().any(|a| expr_is_nonlinear(program, a, visited))
        }
        ExprKind::Discretionary(d) => d.safe_harbors.iter().any(|sh| {
            expr_is_nonlinear(program, &sh.condition, visited)
                || expr_is_nonlinear(program, &sh.result, visited)
        }),
        _ => false,
    }
}

fn apply_hunt_domain_bounds(emitter: &mut SmtEmitter<'_>, opts: &HuntOptions) {
    let max_real = opts.max_domain.to_smt_real();
    let max_int: i64 = opts
        .max_domain
        .to_string()
        .split('.')
        .next()
        .and_then(|s| s.parse::<i64>().ok())
        .unwrap_or(1_000_000)
        .clamp(10, 1_000_000);

    let snapshot = emitter.tracked_vars.clone();
    for (vname, vty) in snapshot {
        if matches!(vty, Ty::Bounded { .. }) || vname.starts_with("__split_") {
            continue;
        }
        match vty.base_type() {
            Ty::Money(_) | Ty::Decimal | Ty::Physical(_) => {
                emitter.extra_assertions.push(format!(
                    "(assert (and (>= {vname} 0.0) (<= {vname} {max_real})))"
                ));
            }
            Ty::Percent => {
                emitter
                    .extra_assertions
                    .push(format!("(assert (and (>= {vname} 0.0) (<= {vname} 1.0)))"));
            }
            Ty::Int if !vname.ends_with("__len") && !vname.ends_with("__tag") => {
                emitter.extra_assertions.push(format!(
                    "(assert (and (>= {vname} 0) (<= {vname} {max_int})))"
                ));
            }
            _ => {}
        }
    }
}

fn slot_upper_bound_smt(ty: &Ty, is_int: bool, opts: &HuntOptions) -> String {
    if let Ty::Bounded { max, .. } = ty {
        if is_int {
            return max.replace('_', "");
        }
        let cleaned = max.trim().trim_start_matches('$').replace('_', "");
        if let Ok(d) = ExactDecimal::parse(&cleaned) {
            return d.to_smt_real();
        }
    }
    if is_int {
        opts.max_domain
            .to_string()
            .split('.')
            .next()
            .unwrap_or("1000000")
            .to_string()
    } else {
        opts.max_domain.to_smt_real()
    }
}

fn slot_bounds_real_smt(ty: &Ty, opts: &HuntOptions) -> (String, String) {
    if let Ty::Bounded { min, max, .. } = ty {
        let lo = min.trim().trim_start_matches('$').replace('_', "");
        let hi = max.trim().trim_start_matches('$').replace('_', "");
        if let (Ok(d_lo), Ok(d_hi)) = (ExactDecimal::parse(&lo), ExactDecimal::parse(&hi)) {
            return (d_lo.to_smt_real(), d_hi.to_smt_real());
        }
    }
    ("0.0".to_string(), opts.max_domain.to_smt_real())
}

fn shift_slot_by_step(
    args: &[(String, SmtVal)],
    slot: &NumericSlot,
    step_smt: &str,
) -> Result<(Vec<(String, SmtVal)>, String), String> {
    let mut out = args.to_vec();
    let (_, target_val) = out
        .get_mut(slot.param_idx)
        .ok_or_else(|| "slot parameter index out of bounds".to_string())?;
    match (&slot.field_name, target_val) {
        (None, SmtVal::Atom(atom)) => {
            let orig = atom.clone();
            *atom = format!("(+ {orig} {step_smt})");
            Ok((out, orig))
        }
        (Some(fname), SmtVal::Struct { fields, .. }) => {
            let fval = fields
                .get_mut(fname)
                .ok_or_else(|| format!("missing struct field `{fname}`"))?;
            let SmtVal::Atom(atom) = fval else {
                return Err(format!("struct field `{fname}` is not a scalar atom"));
            };
            let orig = atom.clone();
            *atom = format!("(+ {orig} {step_smt})");
            Ok((out, orig))
        }
        _ => Err(format!("cannot shift non-scalar slot `{}`", slot.label)),
    }
}

fn replace_slot_with_expr(
    args: &[(String, SmtVal)],
    slot: &NumericSlot,
    expr_smt: &str,
) -> Result<Vec<(String, SmtVal)>, String> {
    let mut out = args.to_vec();
    let (_, target_val) = out
        .get_mut(slot.param_idx)
        .ok_or_else(|| "slot parameter index out of bounds".to_string())?;
    match (&slot.field_name, target_val) {
        (None, SmtVal::Atom(atom)) => {
            *atom = expr_smt.to_string();
            Ok(out)
        }
        (Some(fname), SmtVal::Struct { fields, .. }) => {
            let fval = fields
                .get_mut(fname)
                .ok_or_else(|| format!("missing struct field `{fname}`"))?;
            let SmtVal::Atom(atom) = fval else {
                return Err(format!("struct field `{fname}` is not a scalar atom"));
            };
            *atom = expr_smt.to_string();
            Ok(out)
        }
        _ => Err(format!(
            "cannot substitute non-scalar slot `{}`",
            slot.label
        )),
    }
}

fn collect_commensurate_numeric_slots(
    program: &CheckedProgram,
    rule: &CheckedRule,
    ret_base: &Ty,
) -> Vec<NumericSlot> {
    let used_idents = collect_block_idents(&rule.decl.body);
    let mut slots = Vec::new();
    for (param_idx, (pname, pty)) in rule.param_types.iter().enumerate() {
        if !used_idents.contains(pname) {
            continue;
        }
        if types_commensurate(pty.base_type(), ret_base) {
            slots.push(NumericSlot {
                label: pname.clone(),
                param_idx,
                field_name: None,
                ty: pty.clone(),
            });
        } else if let Ty::Struct(sname) = pty.base_type()
            && let Some(sinfo) = program.structs.get(sname)
        {
            for (fname, fty) in &sinfo.fields {
                if types_commensurate(fty.base_type(), ret_base) {
                    slots.push(NumericSlot {
                        label: format!("{pname}.{fname}"),
                        param_idx,
                        field_name: Some(fname.clone()),
                        ty: fty.clone(),
                    });
                }
            }
        }
        if slots.len() >= MAX_SLOTS_PER_RULE {
            break;
        }
    }
    slots.truncate(MAX_SLOTS_PER_RULE);
    slots
}

fn types_commensurate(input_base: &Ty, output_base: &Ty) -> bool {
    match (input_base, output_base) {
        (Ty::Money(c1), Ty::Money(c2)) => c1 == c2,
        (Ty::Decimal, Ty::Decimal) | (Ty::Int, Ty::Int) => true,
        _ => false,
    }
}

fn collect_block_idents(block: &Block) -> BTreeSet<String> {
    let mut set = BTreeSet::new();
    for s in &block.stmts {
        match s {
            Stmt::Let { value, .. } | Stmt::Return { value, .. } => {
                collect_expr_idents(value, &mut set);
            }
            Stmt::Require {
                cond, else_expr, ..
            } => {
                collect_expr_idents(cond, &mut set);
                collect_expr_idents(else_expr, &mut set);
            }
            Stmt::Expr { expr, .. } => collect_expr_idents(expr, &mut set),
        }
    }
    if let Some(t) = &block.tail {
        collect_expr_idents(t, &mut set);
    }
    set
}

fn collect_expr_idents(expr: &Expr, set: &mut BTreeSet<String>) {
    match &expr.kind {
        ExprKind::Ident(n) => {
            set.insert(n.clone());
        }
        ExprKind::Unary { expr: e, .. } => collect_expr_idents(e, set),
        ExprKind::Binary { left, right, .. } => {
            collect_expr_idents(left, set);
            collect_expr_idents(right, set);
        }
        ExprKind::InList { item, list } => {
            collect_expr_idents(item, set);
            collect_expr_idents(list, set);
        }
        ExprKind::FieldAccess { target, .. } => collect_expr_idents(target, set),
        ExprKind::Call { callee, args } => {
            collect_expr_idents(callee, set);
            for a in args {
                collect_expr_idents(a, set);
            }
        }
        ExprKind::If {
            cond,
            then_branch,
            else_branch,
        } => {
            collect_expr_idents(cond, set);
            set.extend(collect_block_idents(then_branch));
            if let Some(eb) = else_branch {
                collect_expr_idents(eb, set);
            }
        }
        ExprKind::Match { scrutinee, arms } => {
            collect_expr_idents(scrutinee, set);
            for arm in arms {
                collect_expr_idents(&arm.body, set);
            }
        }
        ExprKind::Block(b) => set.extend(collect_block_idents(b)),
        ExprKind::StructLit { fields, .. } => {
            for (_, v) in fields {
                collect_expr_idents(v, set);
            }
        }
        ExprKind::ListLit(xs) => {
            for x in xs {
                collect_expr_idents(x, set);
            }
        }
        ExprKind::MapLit(entries) => {
            for (k, v) in entries {
                collect_expr_idents(k, set);
                collect_expr_idents(v, set);
            }
        }
        ExprKind::Lambda { body, .. } => collect_expr_idents(body, set),
        ExprKind::Presumed {
            default_expr,
            rebuttal,
            ..
        } => {
            collect_expr_idents(default_expr, set);
            collect_expr_idents(rebuttal, set);
        }
        ExprKind::Discretionary(d) => {
            for sh in &d.safe_harbors {
                collect_expr_idents(&sh.condition, set);
                collect_expr_idents(&sh.result, set);
            }
        }
        _ => {}
    }
}

fn format_magnitude(raw: &str, unit_prefix: &str) -> String {
    let trimmed = raw.trim();
    if trimmed == "+oo" || trimmed == "-oo" {
        return trimmed.to_string();
    }
    if unit_prefix.is_empty() {
        trimmed.to_string()
    } else if let Some(rest) = trimmed.strip_prefix('-') {
        format!("-{unit_prefix}{rest}")
    } else {
        format!("{unit_prefix}{trimmed}")
    }
}

fn format_witness_model(
    program: &CheckedProgram,
    tracked_meta: &[(String, Ty)],
    model: &mut BTreeMap<String, String>,
) {
    let meta_map: BTreeMap<&str, &Ty> = tracked_meta.iter().map(|(n, t)| (n.as_str(), t)).collect();

    let mut formatted: BTreeMap<String, String> = BTreeMap::new();
    for (k, v) in std::mem::take(model) {
        let display_val = match meta_map.get(k.as_str()).map(|t| t.base_type()) {
            Some(Ty::Date) => v.trim().parse::<i64>().map_or_else(
                |_| v.clone(),
                |d| juris_core::date::civil_from_days(d).to_string(),
            ),
            Some(Ty::Enum(ename)) => v
                .trim()
                .parse::<usize>()
                .ok()
                .and_then(|idx| program.enums.get(ename)?.variants.get(idx))
                .map_or_else(|| v.clone(), |(vname, _)| format!("{ename}::{vname}")),
            Some(Ty::Money(_)) => format_magnitude(&v, "$"),
            _ => v,
        };
        let display_key = match k.as_str() {
            "__juris_f_x" => "f(x)".to_string(),
            "__juris_f_x_plus_1" => "f(x + 1)".to_string(),
            "__juris_f_0" => "f(0)".to_string(),
            "__juris_f_a" => "f(a)".to_string(),
            "__juris_f_b" => "f(b)".to_string(),
            "__juris_f_a_plus_b" => "f(a + b)".to_string(),
            HUNT_OBJ_VAR => "magnitude".to_string(),
            other => other.strip_prefix("__split_a_").map_or_else(
                || {
                    other
                        .strip_prefix("__split_b_")
                        .map_or_else(|| other.to_string(), |s| format!("{s} (split b)"))
                },
                |s| format!("{s} (split a)"),
            ),
        };
        formatted.insert(display_key, display_val);
    }
    *model = formatted;
}
