use crate::emitter::{SmtEmitter, SmtVal, smt_val_eq, ty_to_smt_sort};
use crate::solver::{SmtStatus, detect_solver, run_smt2_batch};
use crate::verify::{VerifyOutcome, verify_program};
use juris_core::audit_program;
use juris_core::bitemporal::resolve_rule_family;
use juris_core::ir::{CheckedProgram, CheckedRule, PrecedentStatus};
use juris_core::precedent::{find_appellate_split_candidates, find_zombie_precedents};
use juris_core::types::Ty;
use juris_syntax::ast::DateValue;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;

/// Configuration options for [`diff_programs`].
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct DiffOptions {
    /// Optional single rule name to focus semantic analysis on.
    pub rule_filter: Option<String>,
    /// Optional event date (valid time) for the `before` baseline.
    pub before_event_date: Option<DateValue>,
    /// Optional enactment snapshot date (law time) for the `before` baseline.
    pub before_as_of: Option<DateValue>,
    /// Optional event date (valid time) for the `after` proposed bill.
    pub after_event_date: Option<DateValue>,
    /// Optional enactment snapshot date (law time) for the `after` proposed bill.
    pub after_as_of: Option<DateValue>,
    /// Whether to retain raw SMT-LIB2 equivalence scripts in the report.
    pub include_smt: bool,
}

/// Structural inventory changes between two legal codebases or snapshots.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct StructuralDelta {
    /// Modules present in `after` but not `before`.
    pub added_modules: Vec<String>,
    /// Modules present in `before` but not `after`.
    pub removed_modules: Vec<String>,
    /// Rules present in `after` but not `before`.
    pub added_rules: Vec<String>,
    /// Rules present in `before` but not `after`.
    pub removed_rules: Vec<String>,
    /// Deontic contracts/floors present in `after` but not `before`.
    pub added_deontics: Vec<String>,
    /// Deontic contracts/floors present in `before` but not `after`.
    pub removed_deontics: Vec<String>,
    /// Struct or enum types added in `after`.
    pub added_types: Vec<String>,
    /// Struct or enum types removed in `after`.
    pub removed_types: Vec<String>,
}

/// Transparency, discretionary-surface, and bitemporal audit delta between `before` and `after`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AuditDelta {
    /// Deterministic pure-rule percentage before the change.
    pub before_pure_pct: f64,
    /// Deterministic pure-rule percentage after the change.
    pub after_pure_pct: f64,
    /// Total `discretionary` sites before the change.
    pub before_discretionary_sites: usize,
    /// Total `discretionary` sites after the change.
    pub after_discretionary_sites: usize,
    /// Total deterministic `safe_harbor` branches before the change.
    pub before_safe_harbors: usize,
    /// Total deterministic `safe_harbor` branches after the change.
    pub after_safe_harbors: usize,
    /// Discretionary sites newly introduced in `after`.
    pub added_discretionary_sites: Vec<String>,
    /// Discretionary sites eliminated in `after`.
    pub removed_discretionary_sites: Vec<String>,
    /// Newly introduced retroactive provisions (`effective_start < enacted`).
    pub newly_retroactive_rules: Vec<String>,
    /// Newly introduced temporal gaps in `after`.
    pub new_temporal_gaps: usize,
    /// Newly introduced static same-tier rule conflicts in `after`.
    pub new_static_conflicts: usize,
    /// Non-derogable statutory floors added in `after`.
    pub added_non_derogable: Vec<String>,
    /// Non-derogable statutory floors removed in `after`.
    pub removed_non_derogable: Vec<String>,
}

/// Single `verify` property regression detected when moving from `before` to `after`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VerifyRegression {
    /// Name of the failing `verify` property.
    pub name: String,
    /// `true` if this exact invariant was proved in `before` and broken by `after`.
    pub was_proved_before: bool,
    /// Failure summary from `after`.
    pub summary: String,
    /// Concrete counterexample when found by the solver.
    pub counterexample: Option<BTreeMap<String, String>>,
}

/// Summary of formal `verify` invariant changes between `before` and `after`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct VerifyDelta {
    /// Count of proved properties in `before`.
    pub before_proved: usize,
    /// Count of failed properties in `before`.
    pub before_failed: usize,
    /// Count of proved properties in `after`.
    pub after_proved: usize,
    /// Count of failed properties in `after`.
    pub after_failed: usize,
    /// Invariants that regressed or fail in `after`.
    pub regressions: Vec<VerifyRegression>,
    /// Invariants newly proved or fixed in `after`.
    pub newly_proved: Vec<String>,
}

/// Concrete Z3 witness input demonstrating a behavioral difference between `before` and `after`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DiffWitness {
    /// Concrete assignment to input variables/fields.
    pub inputs: BTreeMap<String, String>,
    /// Rule output under the `before` baseline.
    pub before_output: String,
    /// Rule output under the `after` proposed law.
    pub after_output: String,
}

/// Classification of directional behavioral change across all valid inputs.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum DirectionalImpact {
    /// Proved identical on every valid input.
    Equivalent,
    /// Numeric rule: `after(x) >= before(x)` everywhere, and strictly greater for at least one input.
    StrictlyNonDecreasing,
    /// Numeric rule: `after(x) <= before(x)` everywhere, and strictly smaller for at least one input.
    StrictlyNonIncreasing,
    /// Boolean rule: expands qualification (`false -> true`) with 0 previously qualifying cases lost.
    StrictlyExpanded,
    /// Boolean rule: restricts qualification (`true -> false`) with 0 previously ineligible cases added.
    StrictlyRestricted,
    /// Both winners and losers exist (both positive and negative witnesses found).
    Mixed,
    /// Non-ordered output type (e.g., enum) changed on at least one input.
    Changed,
}

impl std::fmt::Display for DirectionalImpact {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Equivalent => write!(f, "EQUIVALENT"),
            Self::StrictlyNonDecreasing => write!(f, "STRICTLY NON-DECREASING (never lowers)"),
            Self::StrictlyNonIncreasing => write!(f, "STRICTLY NON-INCREASING (never raises)"),
            Self::StrictlyExpanded => write!(f, "STRICTLY EXPANDED ELIGIBILITY"),
            Self::StrictlyRestricted => write!(f, "STRICTLY RESTRICTED ELIGIBILITY"),
            Self::Mixed => write!(f, "MIXED IMPACT (both winners and losers)"),
            Self::Changed => write!(f, "BEHAVIOR CHANGED"),
        }
    }
}

/// High-level semantic equivalence verdict for a single rule.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum SemanticDiffStatus {
    /// Universally proved identical across all valid inputs (`unsat` on `before != after`).
    ProvedEquivalent,
    /// Z3 found concrete inputs where `before(x) != after(x)`.
    BehaviorChanged,
    /// Parameter or return types changed between `before` and `after`.
    SignatureChanged,
    /// Rule was active in only one of the two bitemporal snapshots.
    ActivityChanged,
    /// Rule uses constructs outside the SMT diff subset (e.g., `fixpoint`, `List`, `String`).
    SkippedUnsupported,
    /// External SMT solver returned `unknown` or was unavailable.
    Inconclusive,
}

/// Path-sensitive discretionary exposure delta proving whether inputs shifted into or out of human adjudication.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct DiscretionaryExposureDelta {
    /// Concrete input that previously resolved deterministically (pure / `safe_harbor`),
    /// but now falls through to human adjudication (`NeedsAdjudication`) in `after`.
    pub newly_exposed_witness: Option<DiffWitness>,
    /// Concrete input that previously required human adjudication,
    /// but now resolves deterministically via `safe_harbor` / pure logic in `after`.
    pub newly_codified_witness: Option<DiffWitness>,
}

/// Semantic impact report for one logical rule compared between `before` and `after`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RuleDiffResult {
    /// Logical rule family name.
    pub rule_name: String,
    /// Active rule name in `before` (may differ when resolved via `amends`/`overrides`).
    pub before_active_rule: String,
    /// Active rule name in `after` (may differ when resolved via `amends`/`overrides`).
    pub after_active_rule: String,
    /// Source file of the active `before` rule.
    pub before_file: String,
    /// Source file of the active `after` rule.
    pub after_file: String,
    /// High-level semantic verdict.
    pub status: SemanticDiffStatus,
    /// Directional impact classification (winners vs. losers).
    pub direction: Option<DirectionalImpact>,
    /// Human-readable summary of the semantic diff.
    pub summary: String,
    /// Concrete witness where `after(x) > before(x)` or `false -> true`.
    pub positive_witness: Option<DiffWitness>,
    /// Concrete witness where `after(x) < before(x)` or `true -> false`.
    pub negative_witness: Option<DiffWitness>,
    /// General divergence witness for non-ordered types (e.g., enums).
    pub general_witness: Option<DiffWitness>,
    /// Path-sensitive discretionary safe-harbor exposure delta, when applicable.
    pub discretionary_exposure: Option<DiscretionaryExposureDelta>,
    /// Optional generated SMT-LIB2 equivalence script (when `include_smt = true`).
    pub smt2_script: Option<String>,
}

/// Judicial precedent, zombie-citation, and appellate circuit-split delta between `before` and `after`.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct PrecedentDelta {
    /// Judicial `holding` declarations added in `after`.
    pub added_holdings: Vec<String>,
    /// Judicial `holding` declarations removed from `before`.
    pub removed_holdings: Vec<String>,
    /// Holdings newly overruled in `after`.
    pub newly_overruled: Vec<String>,
    /// Holdings newly abrogated by statute in `after`.
    pub newly_abrogated: Vec<String>,
    /// Transitive zombie-precedent citations (`L012`) newly introduced in `after`.
    pub newly_introduced_zombies: Vec<String>,
    /// Transitive zombie-precedent citations resolved in `after`.
    pub resolved_zombies: Vec<String>,
    /// Live appellate circuit splits newly opened in `after`.
    pub new_circuit_splits: Vec<String>,
    /// Live appellate circuit splits resolved or harmonized in `after`.
    pub resolved_circuit_splits: Vec<String>,
}

impl PrecedentDelta {
    /// Return `true` if there are no precedent, zombie, or circuit-split changes.
    pub const fn is_empty(&self) -> bool {
        self.added_holdings.is_empty()
            && self.removed_holdings.is_empty()
            && self.newly_overruled.is_empty()
            && self.newly_abrogated.is_empty()
            && self.newly_introduced_zombies.is_empty()
            && self.resolved_zombies.is_empty()
            && self.new_circuit_splits.is_empty()
            && self.resolved_circuit_splits.is_empty()
    }
}

/// Complete legislative bill impact analysis report produced by [`diff_programs`].
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LegislativeDiffReport {
    /// Label of the baseline (`before`) statute or snapshot.
    pub before_label: String,
    /// Label of the proposed (`after`) statute or snapshot.
    pub after_label: String,
    /// SMT solver backend used for semantic analysis.
    pub engine: String,
    /// Structural additions and removals.
    pub structural: StructuralDelta,
    /// Transparency, discretionary-surface, and retroactivity audit delta.
    pub audit_delta: AuditDelta,
    /// Formal `verify` invariant delta and regressions.
    pub verify_delta: VerifyDelta,
    /// Per-rule Z3 semantic equivalence and impact results.
    pub rule_diffs: Vec<RuleDiffResult>,
    /// Judicial precedent, zombie-citation, and circuit-split changes.
    #[serde(default)]
    pub precedent_delta: PrecedentDelta,
}

impl LegislativeDiffReport {
    /// Return `true` if `after` introduces zero formal verification regressions.
    pub const fn has_no_verify_regressions(&self) -> bool {
        self.verify_delta.regressions.is_empty()
    }

    /// Count rules proved semantically identical across all valid inputs.
    pub fn proved_equivalent_count(&self) -> usize {
        self.rule_diffs
            .iter()
            .filter(|r| r.status == SemanticDiffStatus::ProvedEquivalent)
            .count()
    }

    /// Count rules with proved behavioral divergence.
    pub fn behavior_changed_count(&self) -> usize {
        self.rule_diffs
            .iter()
            .filter(|r| r.status == SemanticDiffStatus::BehaviorChanged)
            .count()
    }

    /// Render a detailed, policy-readable CLI legislative impact report.
    pub fn render_pretty(&self) -> String {
        let mut out = String::new();
        let _ = writeln!(out, "=== JURIS LEGISLATIVE IMPACT DIFF ===");
        let _ = writeln!(out, "Baseline (Before): {}", self.before_label);
        let _ = writeln!(out, "Proposed (After):  {}", self.after_label);
        let _ = writeln!(out, "SMT Engine:        {}\n", self.engine);

        // 1. Audit & Transparency Delta
        let ad = &self.audit_delta;
        out.push_str("1. Transparency & Statutory Audit Delta:\n");
        let _ = writeln!(
            out,
            "  - Pure Deterministic Coverage: {:.1}% -> {:.1}%",
            ad.before_pure_pct, ad.after_pure_pct
        );
        let _ = writeln!(
            out,
            "  - Discretionary Surfaces (`unsafe`): {} -> {} (safe harbors: {} -> {})",
            ad.before_discretionary_sites,
            ad.after_discretionary_sites,
            ad.before_safe_harbors,
            ad.after_safe_harbors
        );
        for s in &ad.added_discretionary_sites {
            let _ = writeln!(out, "      + [NEW DISCRETION] {s}");
        }
        for s in &ad.removed_discretionary_sites {
            let _ = writeln!(out, "      - [REMOVED DISCRETION] {s}");
        }
        if !ad.newly_retroactive_rules.is_empty() {
            let _ = writeln!(
                out,
                "  - [WARNING] Newly Retroactive Provisions: {}",
                ad.newly_retroactive_rules.join(", ")
            );
        }
        if ad.new_temporal_gaps > 0 {
            let _ = writeln!(
                out,
                "  - [WARNING] New Temporal Coverage Gaps: +{}",
                ad.new_temporal_gaps
            );
        }
        if ad.new_static_conflicts > 0 {
            let _ = writeln!(
                out,
                "  - [WARNING] New Static Same-Tier Conflicts: +{}",
                ad.new_static_conflicts
            );
        }
        for floor in &ad.added_non_derogable {
            let _ = writeln!(out, "  - + [NEW LOCKED FLOOR] {floor}");
        }
        for floor in &ad.removed_non_derogable {
            let _ = writeln!(out, "  - - [REMOVED LOCKED FLOOR] {floor}");
        }

        // 2. Structural Delta
        let st = &self.structural;
        if !st.added_rules.is_empty()
            || !st.removed_rules.is_empty()
            || !st.added_deontics.is_empty()
            || !st.removed_deontics.is_empty()
            || !st.added_modules.is_empty()
            || !st.removed_modules.is_empty()
        {
            out.push_str("\n2. Structural Changes:\n");
            if !st.added_modules.is_empty() {
                let _ = writeln!(out, "  + Modules:  {}", st.added_modules.join(", "));
            }
            if !st.removed_modules.is_empty() {
                let _ = writeln!(out, "  - Modules:  {}", st.removed_modules.join(", "));
            }
            if !st.added_rules.is_empty() {
                let _ = writeln!(out, "  + Rules:    {}", st.added_rules.join(", "));
            }
            if !st.removed_rules.is_empty() {
                let _ = writeln!(out, "  - Rules:    {}", st.removed_rules.join(", "));
            }
            if !st.added_deontics.is_empty() {
                let _ = writeln!(out, "  + Deontics: {}", st.added_deontics.join(", "));
            }
            if !st.removed_deontics.is_empty() {
                let _ = writeln!(out, "  - Deontics: {}", st.removed_deontics.join(", "));
            }
        }

        // 3. Verification Invariant Delta
        let vd = &self.verify_delta;
        out.push_str("\n3. Formal Verification Invariants:\n");
        let _ = writeln!(
            out,
            "  - Before: {} proved, {} failed | After: {} proved, {} failed",
            vd.before_proved, vd.before_failed, vd.after_proved, vd.after_failed
        );
        for reg in &vd.regressions {
            let tag = if reg.was_proved_before {
                "[REGRESSION — PREVIOUSLY PROVED]"
            } else {
                "[FAILING INVARIANT]"
            };
            let _ = writeln!(out, "  - {tag} \"{}\": {}", reg.name, reg.summary);
            if let Some(ce) = &reg.counterexample
                && !ce.is_empty()
            {
                for (k, v) in ce {
                    let _ = writeln!(out, "      counterexample: {k} = {v}");
                }
            }
        }
        for fixed in &vd.newly_proved {
            let _ = writeln!(out, "  - [NEWLY PROVED] \"{fixed}\"");
        }

        // 4. Per-Rule Semantic Behavioral Diff
        out.push_str("\n4. Semantic Behavioral Impact (Z3 Proofs & Witnesses):\n");
        if self.rule_diffs.is_empty() {
            out.push_str("  (no shared rules matched for semantic comparison)\n");
        }
        for rd in &self.rule_diffs {
            let badge = match rd.status {
                SemanticDiffStatus::ProvedEquivalent => "[PROVED EQUIVALENT]",
                SemanticDiffStatus::BehaviorChanged => "[BEHAVIOR CHANGED]",
                SemanticDiffStatus::SignatureChanged => "[SIGNATURE CHANGED]",
                SemanticDiffStatus::ActivityChanged => "[ACTIVITY CHANGED]",
                SemanticDiffStatus::SkippedUnsupported => "[SKIPPED]",
                SemanticDiffStatus::Inconclusive => "[INCONCLUSIVE]",
            };
            let dir_str = rd
                .direction
                .as_ref()
                .map_or_else(String::new, |d| format!(" — {d}"));
            let _ = writeln!(out, "  {badge} rule `{}`{dir_str}", rd.rule_name);
            let _ = writeln!(out, "    {}", rd.summary);

            if let Some(w) = &rd.positive_witness {
                let _ = writeln!(
                    out,
                    "    + Increase / Newly Qualifying Witness: {} -> {}",
                    w.before_output, w.after_output
                );
                render_witness_inputs(&mut out, &w.inputs);
            }
            if let Some(w) = &rd.negative_witness {
                let _ = writeln!(
                    out,
                    "    - Decrease / Newly Disqualified Witness: {} -> {}",
                    w.before_output, w.after_output
                );
                render_witness_inputs(&mut out, &w.inputs);
            }
            if let Some(w) = &rd.general_witness {
                let _ = writeln!(
                    out,
                    "    * Divergence Witness: {} -> {}",
                    w.before_output, w.after_output
                );
                render_witness_inputs(&mut out, &w.inputs);
            }
            if let Some(de) = &rd.discretionary_exposure {
                if let Some(w) = &de.newly_exposed_witness {
                    out.push_str(
                        "    ! [NEW DISCRETIONARY EXPOSURE] Previously deterministic (safe harbor), now requires human adjudication:\n",
                    );
                    render_witness_inputs(&mut out, &w.inputs);
                }
                if let Some(w) = &de.newly_codified_witness {
                    out.push_str(
                        "    * [NEWLY CODIFIED SAFE HARBOR] Previously required human adjudication, now deterministic:\n",
                    );
                    render_witness_inputs(&mut out, &w.inputs);
                }
            }
        }

        // 5. Judicial Precedent & Circuit-Split Delta
        let pd = &self.precedent_delta;
        if !pd.is_empty() {
            out.push_str("\n5. Judicial Precedent & Circuit-Split Delta:\n");
            if !pd.added_holdings.is_empty() {
                let _ = writeln!(out, "  + Holdings: {}", pd.added_holdings.join(", "));
            }
            if !pd.removed_holdings.is_empty() {
                let _ = writeln!(out, "  - Holdings: {}", pd.removed_holdings.join(", "));
            }
            for ov in &pd.newly_overruled {
                let _ = writeln!(out, "  - [NEWLY OVERRULED] {ov}");
            }
            for ab in &pd.newly_abrogated {
                let _ = writeln!(out, "  - [NEWLY ABROGATED] {ab}");
            }
            for z in &pd.newly_introduced_zombies {
                let _ = writeln!(out, "  - [NEW ZOMBIE PRECEDENT] {z}");
            }
            for z in &pd.resolved_zombies {
                let _ = writeln!(out, "  + [RESOLVED ZOMBIE PRECEDENT] {z}");
            }
            for sp in &pd.new_circuit_splits {
                let _ = writeln!(out, "  - [NEW CIRCUIT SPLIT] {sp}");
            }
            for sp in &pd.resolved_circuit_splits {
                let _ = writeln!(out, "  + [RESOLVED CIRCUIT SPLIT] {sp}");
            }
        }
        out
    }
}

fn render_witness_inputs(out: &mut String, inputs: &BTreeMap<String, String>) {
    let pairs: Vec<String> = inputs.iter().map(|(k, v)| format!("{k} = {v}")).collect();
    if pairs.is_empty() {
        out.push_str("        (holds across all valid inputs)\n");
    } else {
        let _ = writeln!(out, "        when {}", pairs.join(", "));
    }
}

/// Compare two checked `juris` programs (or two bitemporal snapshots of the same program)
/// for structural, audit, verification, and Z3 semantic behavioral impact.
pub fn diff_programs(
    before: &CheckedProgram,
    after: &CheckedProgram,
    opts: &DiffOptions,
) -> LegislativeDiffReport {
    let before_label = format_snapshot_label(
        &before.source_name,
        opts.before_event_date,
        opts.before_as_of,
    );
    let after_label =
        format_snapshot_label(&after.source_name, opts.after_event_date, opts.after_as_of);

    let structural = compute_structural_delta(before, after);
    let audit_delta = compute_audit_delta(before, after);
    let verify_delta = compute_verify_delta(before, after);

    let engine = detect_solver().to_string();
    let rule_diffs = compute_semantic_rule_diffs(before, after, opts);
    let precedent_delta = compute_precedent_delta(before, after);

    LegislativeDiffReport {
        before_label,
        after_label,
        engine,
        structural,
        audit_delta,
        verify_delta,
        rule_diffs,
        precedent_delta,
    }
}

fn compute_precedent_delta(before: &CheckedProgram, after: &CheckedProgram) -> PrecedentDelta {
    let b_holdings: BTreeSet<&str> = before.holdings.iter().map(|h| h.name.as_str()).collect();
    let a_holdings: BTreeSet<&str> = after.holdings.iter().map(|h| h.name.as_str()).collect();

    let added_holdings: Vec<String> = a_holdings
        .difference(&b_holdings)
        .map(|s| (*s).to_string())
        .collect();
    let removed_holdings: Vec<String> = b_holdings
        .difference(&a_holdings)
        .map(|s| (*s).to_string())
        .collect();

    let b_statuses: BTreeMap<&str, &PrecedentStatus> = before
        .holdings
        .iter()
        .map(|h| (h.name.as_str(), &h.status))
        .collect();
    let a_statuses: BTreeMap<&str, &PrecedentStatus> = after
        .holdings
        .iter()
        .map(|h| (h.name.as_str(), &h.status))
        .collect();

    let mut newly_overruled = Vec::new();
    let mut newly_abrogated = Vec::new();
    for (name, status) in &a_statuses {
        let prev = b_statuses.get(name).copied();
        match status {
            PrecedentStatus::Overruled { .. } => {
                if !matches!(prev, Some(PrecedentStatus::Overruled { .. })) {
                    newly_overruled.push(format!("{name} ({status})"));
                }
            }
            PrecedentStatus::AbrogatedByStatute { .. } => {
                if !matches!(prev, Some(PrecedentStatus::AbrogatedByStatute { .. })) {
                    newly_abrogated.push(format!("{name} ({status})"));
                }
            }
            PrecedentStatus::GoodLaw => {}
        }
    }

    let b_zombies: BTreeMap<(String, String), String> = find_zombie_precedents(before)
        .into_iter()
        .map(|z| {
            let key = (z.dependent_name.clone(), z.dead_holding.clone());
            let label = format!(
                "{} `{}` -> `{}` ({})",
                z.dependent_kind, z.dependent_name, z.dead_holding, z.dead_status
            );
            (key, label)
        })
        .collect();
    let a_zombies: BTreeMap<(String, String), String> = find_zombie_precedents(after)
        .into_iter()
        .map(|z| {
            let key = (z.dependent_name.clone(), z.dead_holding.clone());
            let label = format!(
                "{} `{}` -> `{}` ({})",
                z.dependent_kind, z.dependent_name, z.dead_holding, z.dead_status
            );
            (key, label)
        })
        .collect();

    let newly_introduced_zombies: Vec<String> = a_zombies
        .iter()
        .filter(|(k, _)| !b_zombies.contains_key(*k))
        .map(|(_, v)| v.clone())
        .collect();
    let resolved_zombies: Vec<String> = b_zombies
        .iter()
        .filter(|(k, _)| !a_zombies.contains_key(*k))
        .map(|(_, v)| v.clone())
        .collect();

    let b_splits = active_circuit_splits(before);
    let a_splits = active_circuit_splits(after);

    let new_circuit_splits: Vec<String> = a_splits
        .iter()
        .filter(|(k, _)| !b_splits.contains_key(*k))
        .map(|(_, v)| v.clone())
        .collect();
    let resolved_circuit_splits: Vec<String> = b_splits
        .iter()
        .filter(|(k, _)| !a_splits.contains_key(*k))
        .map(|(_, v)| v.clone())
        .collect();

    PrecedentDelta {
        added_holdings,
        removed_holdings,
        newly_overruled,
        newly_abrogated,
        newly_introduced_zombies,
        resolved_zombies,
        new_circuit_splits,
        resolved_circuit_splits,
    }
}

fn active_circuit_splits(program: &CheckedProgram) -> BTreeMap<(String, String, String), String> {
    let candidates = find_appellate_split_candidates(program, None);
    let mut active = BTreeMap::new();
    let mut smt_checks = Vec::new();

    for cand in candidates {
        let (c_lo, c_hi) = if cand.circuit_a <= cand.circuit_b {
            (cand.circuit_a.clone(), cand.circuit_b.clone())
        } else {
            (cand.circuit_b.clone(), cand.circuit_a.clone())
        };
        let key = (cand.target.clone(), c_lo, c_hi);

        let (Some(first_h), Some(second_h)) = (
            program.find_holding(&cand.holding_a),
            program.find_holding(&cand.holding_b),
        ) else {
            continue;
        };

        let same_sig = first_h.decl.body.is_some()
            && second_h.decl.body.is_some()
            && first_h.param_types.len() == second_h.param_types.len()
            && first_h
                .param_types
                .iter()
                .zip(second_h.param_types.iter())
                .all(|((_, ta), (_, tb))| ta.base_type() == tb.base_type())
            && first_h.return_type.as_ref().map(Ty::base_type)
                == second_h.return_type.as_ref().map(Ty::base_type);

        if !same_sig {
            active.insert(
                key,
                format!(
                    "{} (`{}`) vs {} (`{}`) on `{}` [doctrinal]",
                    cand.circuit_a, cand.holding_a, cand.circuit_b, cand.holding_b, cand.target
                ),
            );
            continue;
        }

        let mut emitter = SmtEmitter::new(program);
        let mut shared_vals = Vec::with_capacity(first_h.param_types.len());
        let mut lowered = true;
        for (pname, pty) in &first_h.param_types {
            if let Ok(v) = emitter.declare_var(pname, pty) {
                shared_vals.push((pname.clone(), v));
            } else {
                lowered = false;
                break;
            }
        }
        if !lowered {
            active.insert(
                key,
                format!(
                    "{} (`{}`) vs {} (`{}`) on `{}` [unlowered]",
                    cand.circuit_a, cand.holding_a, cand.circuit_b, cand.holding_b, cand.target
                ),
            );
            continue;
        }

        let pair_eq = emitter
            .inline_holding_with_vals(first_h, shared_vals.clone())
            .and_then(|va| {
                emitter
                    .inline_holding_with_vals(second_h, shared_vals)
                    .and_then(|vb| smt_val_eq(program, &va, &vb))
            });

        match pair_eq {
            Ok(eq_formula) => {
                let script = emitter.build_script(&format!("(not {eq_formula})"));
                let tracked: Vec<String> = emitter
                    .tracked_vars
                    .iter()
                    .map(|(n, _)| n.clone())
                    .collect();
                smt_checks.push((key, cand, script, tracked));
            }
            Err(_) => {
                active.insert(
                    key,
                    format!(
                        "{} (`{}`) vs {} (`{}`) on `{}` [unlowered]",
                        cand.circuit_a, cand.holding_a, cand.circuit_b, cand.holding_b, cand.target
                    ),
                );
            }
        }
    }

    if !smt_checks.is_empty() {
        let queries: Vec<(String, Vec<String>)> = smt_checks
            .iter()
            .map(|(_, _, script, tracked)| (script.clone(), tracked.clone()))
            .collect();
        let runs = run_smt2_batch(&queries);
        for ((key, cand, _, _), run) in smt_checks.into_iter().zip(runs) {
            match run.status {
                SmtStatus::Sat(model) => {
                    let witness = if model.is_empty() {
                        String::new()
                    } else {
                        let pairs: Vec<String> =
                            model.iter().map(|(k, v)| format!("{k}={v}")).collect();
                        format!(" (witness: {})", pairs.join(", "))
                    };
                    active.insert(
                        key,
                        format!(
                            "{} (`{}`) vs {} (`{}`) on `{}` [Z3-proved split]{witness}",
                            cand.circuit_a,
                            cand.holding_a,
                            cand.circuit_b,
                            cand.holding_b,
                            cand.target
                        ),
                    );
                }
                SmtStatus::Unknown(_) => {
                    active.insert(
                        key,
                        format!(
                            "{} (`{}`) vs {} (`{}`) on `{}` [inconclusive]",
                            cand.circuit_a,
                            cand.holding_a,
                            cand.circuit_b,
                            cand.holding_b,
                            cand.target
                        ),
                    );
                }
                SmtStatus::Unsat => {
                    // Proved semantically harmonized across all valid inputs — not an active split.
                }
            }
        }
    }

    active
}

fn format_snapshot_label(
    source_name: &str,
    event_date: Option<DateValue>,
    as_of: Option<DateValue>,
) -> String {
    match (event_date, as_of) {
        (Some(ed), Some(ao)) => format!("{source_name} [event={ed}, as_of={ao}]"),
        (Some(ed), None) => format!("{source_name} [event={ed}]"),
        (None, Some(ao)) => format!("{source_name} [as_of={ao}]"),
        (None, None) => source_name.to_string(),
    }
}

fn compute_structural_delta(before: &CheckedProgram, after: &CheckedProgram) -> StructuralDelta {
    let b_canon: BTreeSet<&str> = before
        .modules
        .iter()
        .filter_map(|m| m.canonical_path.as_deref())
        .collect();
    let a_canon: BTreeSet<&str> = after
        .modules
        .iter()
        .filter_map(|m| m.canonical_path.as_deref())
        .collect();
    let b_rel: BTreeSet<&str> = before
        .modules
        .iter()
        .map(|m| m.path.trim_start_matches("./"))
        .collect();
    let a_rel: BTreeSet<&str> = after
        .modules
        .iter()
        .map(|m| m.path.trim_start_matches("./"))
        .collect();

    let added_modules: Vec<String> = after
        .modules
        .iter()
        .filter(|m| {
            let rel = m.path.trim_start_matches("./");
            let same_canon = m
                .canonical_path
                .as_deref()
                .is_some_and(|c| b_canon.contains(c));
            !same_canon && !b_rel.contains(rel)
        })
        .map(|m| m.path.clone())
        .collect();
    let removed_modules: Vec<String> = before
        .modules
        .iter()
        .filter(|m| {
            let rel = m.path.trim_start_matches("./");
            let same_canon = m
                .canonical_path
                .as_deref()
                .is_some_and(|c| a_canon.contains(c));
            !same_canon && !a_rel.contains(rel)
        })
        .map(|m| m.path.clone())
        .collect();

    let b_rules: BTreeSet<&str> = before.rules.iter().map(|r| r.name.as_str()).collect();
    let a_rules: BTreeSet<&str> = after.rules.iter().map(|r| r.name.as_str()).collect();

    let b_deontics: BTreeSet<&str> = before.deontics.iter().map(|d| d.name.as_str()).collect();
    let a_deontics: BTreeSet<&str> = after.deontics.iter().map(|d| d.name.as_str()).collect();

    let b_types: BTreeSet<&str> = before
        .structs
        .keys()
        .chain(before.enums.keys())
        .map(String::as_str)
        .collect();
    let a_types: BTreeSet<&str> = after
        .structs
        .keys()
        .chain(after.enums.keys())
        .map(String::as_str)
        .collect();

    StructuralDelta {
        added_modules,
        removed_modules,
        added_rules: a_rules
            .difference(&b_rules)
            .map(|s| (*s).to_string())
            .collect(),
        removed_rules: b_rules
            .difference(&a_rules)
            .map(|s| (*s).to_string())
            .collect(),
        added_deontics: a_deontics
            .difference(&b_deontics)
            .map(|s| (*s).to_string())
            .collect(),
        removed_deontics: b_deontics
            .difference(&a_deontics)
            .map(|s| (*s).to_string())
            .collect(),
        added_types: a_types
            .difference(&b_types)
            .map(|s| (*s).to_string())
            .collect(),
        removed_types: b_types
            .difference(&a_types)
            .map(|s| (*s).to_string())
            .collect(),
    }
}

fn compute_audit_delta(before: &CheckedProgram, after: &CheckedProgram) -> AuditDelta {
    let ba = audit_program(before);
    let aa = audit_program(after);

    let b_disc: BTreeSet<String> = ba
        .discretionary_sites
        .iter()
        .map(|s| format!("{} @ {} ({})", s.rule_name, s.citation, s.adjudicator))
        .collect();
    let a_disc: BTreeSet<String> = aa
        .discretionary_sites
        .iter()
        .map(|s| format!("{} @ {} ({})", s.rule_name, s.citation, s.adjudicator))
        .collect();

    let b_retro: BTreeSet<String> = ba
        .retroactive_rules
        .iter()
        .map(|r| r.name.clone())
        .collect();
    let a_retro: BTreeSet<String> = aa
        .retroactive_rules
        .iter()
        .map(|r| r.name.clone())
        .collect();

    let b_floors: BTreeSet<String> = ba.non_derogable_items.iter().cloned().collect();
    let a_floors: BTreeSet<String> = aa.non_derogable_items.iter().cloned().collect();

    AuditDelta {
        before_pure_pct: ba.formally_verified_pct,
        after_pure_pct: aa.formally_verified_pct,
        before_discretionary_sites: ba.discretionary_sites.len(),
        after_discretionary_sites: aa.discretionary_sites.len(),
        before_safe_harbors: ba
            .discretionary_sites
            .iter()
            .map(|s| s.safe_harbor_count)
            .sum(),
        after_safe_harbors: aa
            .discretionary_sites
            .iter()
            .map(|s| s.safe_harbor_count)
            .sum(),
        added_discretionary_sites: a_disc.difference(&b_disc).cloned().collect(),
        removed_discretionary_sites: b_disc.difference(&a_disc).cloned().collect(),
        newly_retroactive_rules: a_retro.difference(&b_retro).cloned().collect(),
        new_temporal_gaps: aa
            .temporal_gaps
            .len()
            .saturating_sub(ba.temporal_gaps.len()),
        new_static_conflicts: aa
            .static_conflicts
            .len()
            .saturating_sub(ba.static_conflicts.len()),
        added_non_derogable: a_floors.difference(&b_floors).cloned().collect(),
        removed_non_derogable: b_floors.difference(&a_floors).cloned().collect(),
    }
}

fn compute_verify_delta(before: &CheckedProgram, after: &CheckedProgram) -> VerifyDelta {
    let bv = verify_program(before);
    let av = verify_program(after);

    let before_map: BTreeMap<&str, &VerifyOutcome> = bv
        .results
        .iter()
        .map(|r| (r.name.as_str(), &r.outcome))
        .collect();

    let mut regressions = Vec::new();
    let mut newly_proved = Vec::new();

    for ar in &av.results {
        let prev = before_map.get(ar.name.as_str()).copied();
        match ar.outcome {
            VerifyOutcome::CounterexampleFound | VerifyOutcome::FailedStatic => {
                regressions.push(VerifyRegression {
                    name: ar.name.clone(),
                    was_proved_before: prev == Some(&VerifyOutcome::Proved),
                    summary: ar.summary.clone(),
                    counterexample: ar.counterexample.clone(),
                });
            }
            VerifyOutcome::Proved => {
                if prev != Some(&VerifyOutcome::Proved) {
                    newly_proved.push(ar.name.clone());
                }
            }
            VerifyOutcome::Inconclusive => {}
        }
    }

    VerifyDelta {
        before_proved: bv.proved,
        before_failed: bv.failed,
        after_proved: av.proved,
        after_failed: av.failed,
        regressions,
        newly_proved,
    }
}

#[derive(Clone, Copy)]
enum QuerySlot {
    Divergence,
    Positive,
    Negative,
    NewlyExposedDisc,
    NewlyCodifiedDisc,
}

struct PreparedRuleDiff {
    rule_name: String,
    before_active_rule: String,
    after_active_rule: String,
    before_file: String,
    after_file: String,
    return_kind: ReturnOrderKind,
    has_discretion: bool,
    input_var_names: Vec<String>,
    divergence_smt: Option<String>,
    query_indices: Vec<(QuerySlot, usize)>,
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum ReturnOrderKind {
    Bool,
    OrderedNumeric,
    Unordered,
}

fn compute_semantic_rule_diffs(
    before: &CheckedProgram,
    after: &CheckedProgram,
    opts: &DiffOptions,
) -> Vec<RuleDiffResult> {
    let before_names: BTreeSet<String> = before.rules.iter().map(|r| r.name.clone()).collect();
    let after_names: BTreeSet<String> = after.rules.iter().map(|r| r.name.clone()).collect();

    let candidate_names: Vec<String> = opts.rule_filter.as_ref().map_or_else(
        || before_names.intersection(&after_names).cloned().collect(),
        |filter| vec![filter.clone()],
    );

    let before_snap = make_snapshot(opts.before_event_date, opts.before_as_of);
    let after_snap = make_snapshot(opts.after_event_date, opts.after_as_of);

    let mut immediate_results: Vec<(usize, RuleDiffResult)> = Vec::new();
    let mut prepared: Vec<(usize, PreparedRuleDiff)> = Vec::new();
    let mut batch_queries: Vec<(String, Vec<String>)> = Vec::new();

    for (order_idx, rname) in candidate_names.into_iter().enumerate() {
        let before_rule = select_active_rule(before, &rname, before_snap);
        let after_rule = select_active_rule(after, &rname, after_snap);

        let (b_rule, a_rule) = match (before_rule, after_rule) {
            (Some(b), Some(a)) => (b, a),
            (Some(b), None) => {
                immediate_results.push((
                    order_idx,
                    RuleDiffResult {
                        rule_name: rname,
                        before_active_rule: b.name.clone(),
                        after_active_rule: "<inactive>".to_string(),
                        before_file: b.source_file.clone(),
                        after_file: String::new(),
                        status: SemanticDiffStatus::ActivityChanged,
                        direction: None,
                        summary: "rule was active in baseline but inactive or repealed in proposed snapshot".to_string(),
                        positive_witness: None,
                        negative_witness: None,
                        general_witness: None,
                        discretionary_exposure: None,
                        smt2_script: None,
                    },
                ));
                continue;
            }
            (None, Some(a)) => {
                immediate_results.push((
                    order_idx,
                    RuleDiffResult {
                        rule_name: rname,
                        before_active_rule: "<inactive>".to_string(),
                        after_active_rule: a.name.clone(),
                        before_file: String::new(),
                        after_file: a.source_file.clone(),
                        status: SemanticDiffStatus::ActivityChanged,
                        direction: None,
                        summary:
                            "rule was inactive in baseline and becomes active in proposed snapshot"
                                .to_string(),
                        positive_witness: None,
                        negative_witness: None,
                        general_witness: None,
                        discretionary_exposure: None,
                        smt2_script: None,
                    },
                ));
                continue;
            }
            (None, None) => {
                if opts.rule_filter.is_some() {
                    immediate_results.push((
                        order_idx,
                        RuleDiffResult {
                            rule_name: rname,
                            before_active_rule: "<missing>".to_string(),
                            after_active_rule: "<missing>".to_string(),
                            before_file: String::new(),
                            after_file: String::new(),
                            status: SemanticDiffStatus::ActivityChanged,
                            direction: None,
                            summary:
                                "rule not found or inactive in both baseline and proposed snapshots"
                                    .to_string(),
                            positive_witness: None,
                            negative_witness: None,
                            general_witness: None,
                            discretionary_exposure: None,
                            smt2_script: None,
                        },
                    ));
                }
                continue;
            }
        };

        if b_rule.decl.is_fixpoint || a_rule.decl.is_fixpoint {
            immediate_results.push((
                order_idx,
                RuleDiffResult {
                    rule_name: rname,
                    before_active_rule: b_rule.name.clone(),
                    after_active_rule: a_rule.name.clone(),
                    before_file: b_rule.source_file.clone(),
                    after_file: a_rule.source_file.clone(),
                    status: SemanticDiffStatus::SkippedUnsupported,
                    direction: None,
                    summary: "bounded fixpoint rules are evaluated iteratively rather than lowered to SMT".to_string(),
                    positive_witness: None,
                    negative_witness: None,
                    general_witness: None,
                    discretionary_exposure: None,
                    smt2_script: None,
                },
            ));
            continue;
        }

        if let Err(sig_msg) = check_compatible_signatures(before, after, b_rule, a_rule) {
            immediate_results.push((
                order_idx,
                RuleDiffResult {
                    rule_name: rname,
                    before_active_rule: b_rule.name.clone(),
                    after_active_rule: a_rule.name.clone(),
                    before_file: b_rule.source_file.clone(),
                    after_file: a_rule.source_file.clone(),
                    status: SemanticDiffStatus::SignatureChanged,
                    direction: None,
                    summary: sig_msg,
                    positive_witness: None,
                    negative_witness: None,
                    general_witness: None,
                    discretionary_exposure: None,
                    smt2_script: None,
                },
            ));
            continue;
        }

        match build_rule_diff_queries(
            before,
            after,
            b_rule,
            a_rule,
            before_snap,
            after_snap,
            opts.include_smt,
            &mut batch_queries,
        ) {
            Ok(mut prep) => {
                prep.rule_name = rname;
                prepared.push((order_idx, prep));
            }
            Err(reason) => {
                immediate_results.push((
                    order_idx,
                    RuleDiffResult {
                        rule_name: rname,
                        before_active_rule: b_rule.name.clone(),
                        after_active_rule: a_rule.name.clone(),
                        before_file: b_rule.source_file.clone(),
                        after_file: a_rule.source_file.clone(),
                        status: SemanticDiffStatus::SkippedUnsupported,
                        direction: None,
                        summary: format!("skipped SMT diff: {reason}"),
                        positive_witness: None,
                        negative_witness: None,
                        general_witness: None,
                        discretionary_exposure: None,
                        smt2_script: None,
                    },
                ));
            }
        }
    }

    let solver_results = run_smt2_batch(&batch_queries);

    let mut combined: Vec<(usize, RuleDiffResult)> = immediate_results;
    for (order_idx, prep) in prepared {
        let mut div_status: Option<&SmtStatus> = None;
        let mut pos_status: Option<&SmtStatus> = None;
        let mut neg_status: Option<&SmtStatus> = None;
        let mut exp_status: Option<&SmtStatus> = None;
        let mut cod_status: Option<&SmtStatus> = None;

        for &(slot, q_idx) in &prep.query_indices {
            if let Some(res) = solver_results.get(q_idx) {
                match slot {
                    QuerySlot::Divergence => div_status = Some(&res.status),
                    QuerySlot::Positive => pos_status = Some(&res.status),
                    QuerySlot::Negative => neg_status = Some(&res.status),
                    QuerySlot::NewlyExposedDisc => exp_status = Some(&res.status),
                    QuerySlot::NewlyCodifiedDisc => cod_status = Some(&res.status),
                }
            }
        }

        let discretionary_exposure = if prep.has_discretion {
            let newly_exposed_witness = match exp_status {
                Some(SmtStatus::Sat(m)) => Some(extract_witness(m, &prep.input_var_names)),
                _ => None,
            };
            let newly_codified_witness = match cod_status {
                Some(SmtStatus::Sat(m)) => Some(extract_witness(m, &prep.input_var_names)),
                _ => None,
            };
            if newly_exposed_witness.is_some() || newly_codified_witness.is_some() {
                Some(DiscretionaryExposureDelta {
                    newly_exposed_witness,
                    newly_codified_witness,
                })
            } else {
                None
            }
        } else {
            None
        };

        let result = match div_status {
            Some(SmtStatus::Unsat) => RuleDiffResult {
                rule_name: prep.rule_name,
                before_active_rule: prep.before_active_rule,
                after_active_rule: prep.after_active_rule,
                before_file: prep.before_file,
                after_file: prep.after_file,
                status: SemanticDiffStatus::ProvedEquivalent,
                direction: Some(DirectionalImpact::Equivalent),
                summary:
                    "universally proved equivalent across all valid inputs (zero behavioral change)"
                        .to_string(),
                positive_witness: None,
                negative_witness: None,
                general_witness: None,
                discretionary_exposure,
                smt2_script: prep.divergence_smt,
            },
            Some(SmtStatus::Sat(div_model)) => {
                let pos_w = match pos_status {
                    Some(SmtStatus::Sat(m)) => Some(extract_witness(m, &prep.input_var_names)),
                    _ => None,
                };
                let neg_w = match neg_status {
                    Some(SmtStatus::Sat(m)) => Some(extract_witness(m, &prep.input_var_names)),
                    _ => None,
                };
                let (direction, general_witness, summary) = match prep.return_kind {
                    ReturnOrderKind::Bool => match (&pos_w, &neg_w) {
                        (Some(_), Some(_)) => (
                            DirectionalImpact::Mixed,
                            None,
                            "both newly qualifying and newly disqualified inputs exist".to_string(),
                        ),
                        (Some(_), None) => (
                            DirectionalImpact::StrictlyExpanded,
                            None,
                            "strictly expands qualification: proved 0 previously qualifying cases lose eligibility".to_string(),
                        ),
                        (None, Some(_)) => (
                            DirectionalImpact::StrictlyRestricted,
                            None,
                            "strictly restricts qualification: proved 0 previously ineligible cases gain eligibility".to_string(),
                        ),
                        (None, None) => (
                            DirectionalImpact::Changed,
                            Some(extract_witness(div_model, &prep.input_var_names)),
                            "boolean outcome diverged on concrete witness".to_string(),
                        ),
                    },
                    ReturnOrderKind::OrderedNumeric => match (&pos_w, &neg_w) {
                        (Some(_), Some(_)) => (
                            DirectionalImpact::Mixed,
                            None,
                            "mixed numeric impact: some inputs increase and other inputs decrease".to_string(),
                        ),
                        (Some(_), None) => (
                            DirectionalImpact::StrictlyNonDecreasing,
                            None,
                            "strictly non-decreasing: proved after(x) >= before(x) for every valid input".to_string(),
                        ),
                        (None, Some(_)) => (
                            DirectionalImpact::StrictlyNonIncreasing,
                            None,
                            "strictly non-increasing: proved after(x) <= before(x) for every valid input".to_string(),
                        ),
                        (None, None) => (
                            DirectionalImpact::Changed,
                            Some(extract_witness(div_model, &prep.input_var_names)),
                            "numeric outcome diverged on concrete witness".to_string(),
                        ),
                    },
                    ReturnOrderKind::Unordered => (
                        DirectionalImpact::Changed,
                        Some(extract_witness(div_model, &prep.input_var_names)),
                        "output diverged on concrete witness".to_string(),
                    ),
                };

                RuleDiffResult {
                    rule_name: prep.rule_name,
                    before_active_rule: prep.before_active_rule,
                    after_active_rule: prep.after_active_rule,
                    before_file: prep.before_file,
                    after_file: prep.after_file,
                    status: SemanticDiffStatus::BehaviorChanged,
                    direction: Some(direction),
                    summary,
                    positive_witness: pos_w,
                    negative_witness: neg_w,
                    general_witness,
                    discretionary_exposure,
                    smt2_script: prep.divergence_smt,
                }
            }
            Some(SmtStatus::Unknown(reason)) => RuleDiffResult {
                rule_name: prep.rule_name,
                before_active_rule: prep.before_active_rule,
                after_active_rule: prep.after_active_rule,
                before_file: prep.before_file,
                after_file: prep.after_file,
                status: SemanticDiffStatus::Inconclusive,
                direction: None,
                summary: format!("solver inconclusive: {reason}"),
                positive_witness: None,
                negative_witness: None,
                general_witness: None,
                discretionary_exposure,
                smt2_script: prep.divergence_smt,
            },
            None => RuleDiffResult {
                rule_name: prep.rule_name,
                before_active_rule: prep.before_active_rule,
                after_active_rule: prep.after_active_rule,
                before_file: prep.before_file,
                after_file: prep.after_file,
                status: SemanticDiffStatus::Inconclusive,
                direction: None,
                summary: "solver returned no verdict".to_string(),
                positive_witness: None,
                negative_witness: None,
                general_witness: None,
                discretionary_exposure,
                smt2_script: prep.divergence_smt,
            },
        };

        combined.push((order_idx, result));
    }

    combined.sort_by_key(|(idx, _)| *idx);
    combined.into_iter().map(|(_, r)| r).collect()
}

const fn make_snapshot(
    event_date: Option<DateValue>,
    as_of: Option<DateValue>,
) -> Option<(DateValue, DateValue)> {
    match (event_date, as_of) {
        (Some(ed), Some(ao)) => Some((ed, ao)),
        (Some(ed), None) => Some((ed, ed)),
        (None, Some(ao)) => Some((ao, ao)),
        (None, None) => None,
    }
}

fn select_active_rule<'a>(
    program: &'a CheckedProgram,
    name: &str,
    snapshot: Option<(DateValue, DateValue)>,
) -> Option<&'a CheckedRule> {
    if let Some((ed, ao)) = snapshot {
        let res = resolve_rule_family(program, name, ed, ao);
        return res.winners.first().and_then(|&idx| program.rules.get(idx));
    }
    program.rules.iter().find(|r| r.name == name)
}

fn check_compatible_signatures(
    before: &CheckedProgram,
    after: &CheckedProgram,
    b: &CheckedRule,
    a: &CheckedRule,
) -> Result<(), String> {
    if b.param_types.len() != a.param_types.len() {
        return Err(format!(
            "parameter count changed from {} to {}",
            b.param_types.len(),
            a.param_types.len()
        ));
    }
    for ((bn, bt), (an, at)) in b.param_types.iter().zip(&a.param_types) {
        if !types_smt_compatible(before, after, bt.base_type(), at.base_type()) {
            return Err(format!(
                "parameter `{bn}`/`{an}` type changed from `{bt}` to `{at}`"
            ));
        }
    }
    if !types_smt_compatible(
        before,
        after,
        b.return_type.base_type(),
        a.return_type.base_type(),
    ) {
        return Err(format!(
            "return type changed from `{}` to `{}`",
            b.return_type, a.return_type
        ));
    }
    Ok(())
}

fn types_smt_compatible(before: &CheckedProgram, after: &CheckedProgram, bt: &Ty, at: &Ty) -> bool {
    match (bt, at) {
        (Ty::Struct(bs), Ty::Struct(as_)) => {
            if bs != as_ {
                return false;
            }
            match (before.structs.get(bs), after.structs.get(as_)) {
                (Some(bi), Some(ai)) => {
                    bi.fields.len() == ai.fields.len()
                        && bi
                            .fields
                            .iter()
                            .zip(&ai.fields)
                            .all(|((fn1, ft1), (fn2, ft2))| {
                                fn1 == fn2
                                    && types_smt_compatible(
                                        before,
                                        after,
                                        ft1.base_type(),
                                        ft2.base_type(),
                                    )
                            })
                }
                _ => false,
            }
        }
        (Ty::Enum(be), Ty::Enum(ae)) => {
            be == ae
                && match (before.enums.get(be), after.enums.get(ae)) {
                    (Some(bi), Some(ai)) => {
                        bi.variants.len() == ai.variants.len()
                            && bi
                                .variants
                                .iter()
                                .zip(&ai.variants)
                                .all(|((v1, _), (v2, _))| v1 == v2)
                    }
                    _ => false,
                }
        }
        _ => bt == at,
    }
}

#[allow(clippy::too_many_arguments)]
fn build_rule_diff_queries(
    before: &CheckedProgram,
    after: &CheckedProgram,
    b_rule: &CheckedRule,
    a_rule: &CheckedRule,
    before_snap: Option<(DateValue, DateValue)>,
    after_snap: Option<(DateValue, DateValue)>,
    include_smt: bool,
    batch: &mut Vec<(String, Vec<String>)>,
) -> Result<PreparedRuleDiff, String> {
    let ret_sort = ty_to_smt_sort(&b_rule.return_type)?;
    let return_kind = match b_rule.return_type.base_type() {
        Ty::Bool => ReturnOrderKind::Bool,
        Ty::Int | Ty::Decimal | Ty::Percent | Ty::Money(_) | Ty::Physical(_) => {
            ReturnOrderKind::OrderedNumeric
        }
        _ => ReturnOrderKind::Unordered,
    };

    let mut before_em = SmtEmitter::with_context(before, before_snap, BTreeMap::new(), 0);
    let mut before_param_vals: Vec<(String, SmtVal)> = Vec::new();
    let mut after_param_vals: Vec<(String, SmtVal)> = Vec::new();

    for ((b_pname, b_pty), (a_pname, _)) in b_rule.param_types.iter().zip(&a_rule.param_types) {
        let smt_val = before_em.declare_var(b_pname, b_pty)?;
        before_param_vals.push((b_pname.clone(), smt_val.clone()));
        after_param_vals.push((a_pname.clone(), smt_val));
    }

    // Add realistic domain constraints for legal quantities (non-negative money/dimensions, 0..=1 percents)
    let input_var_names: Vec<String> = before_em
        .tracked_vars
        .iter()
        .map(|(n, _)| n.clone())
        .collect();
    let tracked_snapshot = before_em.tracked_vars.clone();
    for (vname, vty) in &tracked_snapshot {
        match vty.base_type() {
            Ty::Money(_) | Ty::Physical(_) => {
                before_em
                    .extra_assertions
                    .push(format!("(assert (>= {vname} 0.0))"));
            }
            Ty::Percent => {
                before_em
                    .extra_assertions
                    .push(format!("(assert (and (>= {vname} 0.0) (<= {vname} 1.0)))"));
            }
            _ => {}
        }
    }

    let before_out = before_em
        .inline_rule_with_vals(b_rule, before_param_vals)?
        .as_atom()?;
    let before_disc = before_em.entered_discretion_formula();

    // Emit `after` reusing shared discretionary symbols for identical (citation, adjudicator, ret_ty)
    let mut after_em = SmtEmitter::with_context(
        after,
        after_snap,
        before_em.shared_discretionary.clone(),
        before_em.disc_counter,
    );
    let after_out = after_em
        .inline_rule_with_vals(a_rule, after_param_vals)?
        .as_atom()?;
    let after_disc = after_em.entered_discretion_formula();

    // Build shared SMT header combining declarations and assertions cleanly
    let mut seen_decls: BTreeSet<String> = BTreeSet::new();
    let mut header = String::from("(set-logic ALL)\n");
    for d in before_em.declarations.iter().chain(&after_em.declarations) {
        if seen_decls.insert(d.clone()) {
            header.push_str(d);
            header.push('\n');
        }
    }
    let _ = writeln!(header, "(declare-const __juris_before_out {ret_sort})");
    let _ = writeln!(header, "(declare-const __juris_after_out {ret_sort})");

    for a in before_em
        .extra_assertions
        .iter()
        .chain(&after_em.extra_assertions)
    {
        header.push_str(a);
        header.push('\n');
    }
    let _ = writeln!(header, "(assert (= __juris_before_out {before_out}))");
    let _ = writeln!(header, "(assert (= __juris_after_out {after_out}))");

    let mut tracked_with_outs = input_var_names.clone();
    tracked_with_outs.push("__juris_before_out".to_string());
    tracked_with_outs.push("__juris_after_out".to_string());

    let mut query_indices = Vec::new();
    let make_script = |goal: &str| {
        let mut s = header.clone();
        let _ = writeln!(s, "(assert {goal})");
        s.push_str("(check-sat)\n(get-model)\n");
        s
    };

    let div_script = make_script("(not (= __juris_before_out __juris_after_out))");
    let divergence_smt = include_smt.then(|| div_script.clone());
    query_indices.push((QuerySlot::Divergence, batch.len()));
    batch.push((div_script, tracked_with_outs.clone()));

    match return_kind {
        ReturnOrderKind::Bool => {
            query_indices.push((QuerySlot::Positive, batch.len()));
            batch.push((
                make_script("(and (not __juris_before_out) __juris_after_out)"),
                tracked_with_outs.clone(),
            ));
            query_indices.push((QuerySlot::Negative, batch.len()));
            batch.push((
                make_script("(and __juris_before_out (not __juris_after_out))"),
                tracked_with_outs.clone(),
            ));
        }
        ReturnOrderKind::OrderedNumeric => {
            query_indices.push((QuerySlot::Positive, batch.len()));
            batch.push((
                make_script("(> __juris_after_out __juris_before_out)"),
                tracked_with_outs.clone(),
            ));
            query_indices.push((QuerySlot::Negative, batch.len()));
            batch.push((
                make_script("(< __juris_after_out __juris_before_out)"),
                tracked_with_outs.clone(),
            ));
        }
        ReturnOrderKind::Unordered => {}
    }

    let has_discretion = before_disc != "false" || after_disc != "false";
    if has_discretion {
        query_indices.push((QuerySlot::NewlyExposedDisc, batch.len()));
        batch.push((
            make_script(&format!("(and (not {before_disc}) {after_disc})")),
            tracked_with_outs.clone(),
        ));
        query_indices.push((QuerySlot::NewlyCodifiedDisc, batch.len()));
        batch.push((
            make_script(&format!("(and {before_disc} (not {after_disc}))")),
            tracked_with_outs,
        ));
    }

    Ok(PreparedRuleDiff {
        rule_name: b_rule.name.clone(),
        before_active_rule: b_rule.name.clone(),
        after_active_rule: a_rule.name.clone(),
        before_file: b_rule.source_file.clone(),
        after_file: a_rule.source_file.clone(),
        return_kind,
        has_discretion,
        input_var_names,
        divergence_smt,
        query_indices,
    })
}

fn extract_witness(model: &BTreeMap<String, String>, input_vars: &[String]) -> DiffWitness {
    let mut inputs = BTreeMap::new();
    for var in input_vars {
        if let Some(val) = model.get(var) {
            inputs.insert(var.clone(), val.clone());
        }
    }
    let before_output = model
        .get("__juris_before_out")
        .cloned()
        .unwrap_or_else(|| "?".to_string());
    let after_output = model
        .get("__juris_after_out")
        .cloned()
        .unwrap_or_else(|| "?".to_string());
    DiffWitness {
        inputs,
        before_output,
        after_output,
    }
}
