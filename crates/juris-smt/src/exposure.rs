use crate::emitter::{SmtEmitter, smt_val_eq, ty_to_smt_sort};
use crate::optimize::{OptimizeOutcome, parse_range_assertion};
use crate::solver::{
    SmtOptimizeQuery, SmtOptimizeStatus, SmtStatus, run_smt2_batch, run_smt2_optimize_batch,
};
use juris_core::ir::{CheckedInterpretation, CheckedProgram, CheckedRule};
use juris_core::types::Ty;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;

const EXPOSURE_DELTA_VAR: &str = "__juris_exposure_delta";

/// Configuration options for [`analyze_exposure`].
#[derive(Debug, Clone, Default)]
pub struct ExposureOptions {
    /// Optional filter restricting analysis to one target rule name or statutory citation.
    pub target_filter: Option<String>,
    /// Optional explicit domain bounds (`var -> "lo..=hi"`) applied to unbounded parameters
    /// so Z3 `Optimize` can compute bounded worst-case exposure.
    pub bounds: BTreeMap<String, String>,
}

/// Summary metadata for one candidate reading (competing `interpretation` or baseline `rule`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InterpretationSummary {
    /// Declaration name.
    pub name: String,
    /// `true` when this candidate is the baseline statutory `rule` rather than an `interpretation`.
    pub is_baseline_rule: bool,
    /// Proponent, agency, party, or interpretive school (`by "..."`).
    pub proponent: Option<String>,
    /// Governing authority tier.
    pub authority: String,
    /// Optional statutory, regulatory, or case citation.
    pub citation: Option<String>,
    /// Judicial holdings relied upon (`follows`).
    pub follows: Vec<String>,
    /// Court tiers of followed holdings (e.g., `["Appellate(CA9)"]`).
    pub controlling_courts: Vec<String>,
    /// Any followed holdings that are currently overruled or abrogated ("zombie precedent").
    pub zombie_holdings: Vec<String>,
}

/// Semantic comparison outcome between two competing statutory readings.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ExposureStatus {
    /// Universally proved identical for every valid input (`unsat` on `A(x) != B(x)`).
    Equivalent,
    /// Concrete fact pattern exists where `A(x) != B(x)`.
    Divergent,
    /// Solver returned `unknown` or expressions could not be lowered.
    Inconclusive,
}

/// Worst-case directional exposure (`max(A(x) - B(x))`) solved via Z3 `Optimize`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DirectionalExposure {
    /// Human-readable label (e.g., `"agency_reading - textualist_reading"`).
    pub direction_label: String,
    /// Optimization status (`Optimal`, `SupremumOrInfimum`, `Unbounded`, `Infeasible`, `Inconclusive`).
    pub outcome: OptimizeOutcome,
    /// Formatted maximum delta value (e.g., `"$14998500.00"` or `"10000"`).
    pub max_delta: Option<String>,
    /// Raw limiting bound string when an infinitesimal `epsilon` term is present.
    pub raw_bound: Option<String>,
    /// Concrete worst-case fact witness attaining this maximum delta.
    pub witness: Option<BTreeMap<String, String>>,
}

/// Formal ambiguity & exposure analysis for one unordered pair of competing readings `(A, B)`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct InterpretationPairExposure {
    /// Shared target statutory rule name or citation.
    pub target: String,
    /// First reading metadata.
    pub interp_a: InterpretationSummary,
    /// Second reading metadata.
    pub interp_b: InterpretationSummary,
    /// Equivalence / divergence verdict.
    pub status: ExposureStatus,
    /// Solver engine used.
    pub engine: String,
    /// Human-readable summary of the divergence and exposure.
    pub summary: String,
    /// Concrete flip witness inputs plus `reading[A]` and `reading[B]`, when `Divergent`.
    pub divergence_witness: Option<BTreeMap<String, String>>,
    /// Worst-case exposure when reading `A` governs over reading `B` (numeric return types).
    pub max_a_over_b: Option<DirectionalExposure>,
    /// Worst-case exposure when reading `B` governs over reading `A` (numeric return types).
    pub max_b_over_a: Option<DirectionalExposure>,
}

/// Aggregate statutory ambiguity & worst-case exposure report returned by [`analyze_exposure`].
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExposureReport {
    /// Source filename or package analyzed.
    pub source_name: String,
    /// Number of distinct ambiguous targets analyzed.
    pub targets_analyzed: usize,
    /// Total competing reading pairs analyzed.
    pub pairs_analyzed: usize,
    /// Count of pairs where Z3 proved divergence with a concrete flip witness.
    pub divergent_pairs: usize,
    /// Count of pairs universally proved semantically equivalent.
    pub equivalent_pairs: usize,
    /// Count of pairs that were inconclusive.
    pub inconclusive_pairs: usize,
    /// Individual pair analysis results.
    pub pairs: Vec<InterpretationPairExposure>,
}

impl ExposureReport {
    /// Render a human-readable CLI exposure report.
    pub fn render_pretty(&self) -> String {
        let mut out = String::new();
        let _ = writeln!(
            out,
            "=== JURIS STATUTORY AMBIGUITY & EXPOSURE REPORT: {} ===",
            self.source_name
        );
        let _ = writeln!(
            out,
            "Targets: {} | Pairs: {} ({} divergent, {} equivalent, {} inconclusive)\n",
            self.targets_analyzed,
            self.pairs_analyzed,
            self.divergent_pairs,
            self.equivalent_pairs,
            self.inconclusive_pairs
        );
        if self.pairs.is_empty() {
            out.push_str("No competing `interpretation` pairs found to analyze.\n");
            return out;
        }
        for pair in &self.pairs {
            let badge = match pair.status {
                ExposureStatus::Divergent => "[DIVERGENT]",
                ExposureStatus::Equivalent => "[EQUIVALENT]",
                ExposureStatus::Inconclusive => "[INCONCLUSIVE]",
            };
            let prop_a = pair
                .interp_a
                .proponent
                .as_deref()
                .map_or_else(String::new, |p| format!(" [{p}]"));
            let prop_b = pair
                .interp_b
                .proponent
                .as_deref()
                .map_or_else(String::new, |p| format!(" [{p}]"));
            let _ = writeln!(
                out,
                "  {badge} Target `{}`: `{}`{prop_a} vs `{}`{prop_b} (via {})",
                pair.target, pair.interp_a.name, pair.interp_b.name, pair.engine
            );
            let _ = writeln!(out, "    {}", pair.summary);
            if !pair.interp_a.zombie_holdings.is_empty() {
                let _ = writeln!(
                    out,
                    "    WARNING: `{}` relies on dead precedent: {}",
                    pair.interp_a.name,
                    pair.interp_a.zombie_holdings.join(", ")
                );
            }
            if !pair.interp_b.zombie_holdings.is_empty() {
                let _ = writeln!(
                    out,
                    "    WARNING: `{}` relies on dead precedent: {}",
                    pair.interp_b.name,
                    pair.interp_b.zombie_holdings.join(", ")
                );
            }
            if let Some(w) = &pair.divergence_witness
                && !w.is_empty()
            {
                out.push_str("    Divergence Flip Witness:\n");
                for (k, v) in w {
                    let _ = writeln!(out, "      {k} = {v}");
                }
            }
            for dir in [&pair.max_a_over_b, &pair.max_b_over_a]
                .into_iter()
                .flatten()
            {
                let val_str = dir.max_delta.as_deref().unwrap_or(match dir.outcome {
                    OptimizeOutcome::Unbounded => "UNBOUNDED (+oo; supply --bound var=lo..=hi)",
                    OptimizeOutcome::Infeasible => "infeasible",
                    _ => "inconclusive",
                });
                let _ = writeln!(out, "    Max Exposure ({}): {val_str}", dir.direction_label);
                if let Some(w) = &dir.witness
                    && !w.is_empty()
                {
                    let kv: Vec<String> = w.iter().map(|(k, v)| format!("{k}={v}")).collect();
                    let _ = writeln!(out, "      worst-case witness: {}", kv.join(", "));
                }
            }
            out.push('\n');
        }
        out
    }
}

#[derive(Clone, Copy)]
enum ReadingRef<'a> {
    Rule(&'a CheckedRule),
    Interpretation(&'a CheckedInterpretation),
}

impl<'a> ReadingRef<'a> {
    fn name(self) -> &'a str {
        match self {
            Self::Rule(r) => &r.name,
            Self::Interpretation(i) => &i.name,
        }
    }

    fn param_types(self) -> &'a [(String, Ty)] {
        match self {
            Self::Rule(r) => &r.param_types,
            Self::Interpretation(i) => &i.param_types,
        }
    }

    const fn return_type(self) -> &'a Ty {
        match self {
            Self::Rule(r) => &r.return_type,
            Self::Interpretation(i) => &i.return_type,
        }
    }

    fn summary(self, program: &CheckedProgram) -> InterpretationSummary {
        let (is_baseline_rule, proponent, authority, citation, follows) = match self {
            Self::Rule(r) => (
                true,
                Some("Statutory Baseline".to_string()),
                r.authority.to_string(),
                r.decl.cite.clone(),
                r.decl.follows.clone(),
            ),
            Self::Interpretation(i) => (
                false,
                i.proponent.clone(),
                i.authority.to_string(),
                i.decl.cite.clone(),
                i.follows.clone(),
            ),
        };
        let mut controlling_courts = Vec::new();
        let mut zombie_holdings = Vec::new();
        for fname in &follows {
            if let Some(h) = program.find_holding(fname) {
                controlling_courts.push(format!("{} ({})", h.name, h.court));
                if !h.status.is_good_law() {
                    zombie_holdings.push(format!("`{}` ({})", h.name, h.status));
                }
            }
        }
        InterpretationSummary {
            name: self.name().to_string(),
            is_baseline_rule,
            proponent,
            authority,
            citation,
            follows,
            controlling_courts,
            zombie_holdings,
        }
    }
}

fn is_numeric_exposure_ty(ty: &Ty) -> bool {
    matches!(
        ty.base_type(),
        Ty::Int | Ty::Decimal | Ty::Money(_) | Ty::Percent | Ty::Physical(_) | Ty::Duration
    )
}

fn format_exposure_scalar(raw: &str, ret_ty: &Ty) -> String {
    match ret_ty.base_type() {
        Ty::Money(cur) => {
            if cur == "USD" {
                format!("${raw}")
            } else {
                format!("{cur} {raw}")
            }
        }
        Ty::Percent => format!("{raw}%"),
        Ty::Physical(u) => format!("{raw}.{u}"),
        _ => raw.to_string(),
    }
}

struct PairJob<'a> {
    target: String,
    a: ReadingRef<'a>,
    b: ReadingRef<'a>,
    sat_script: String,
    tracked: Vec<String>,
    tracked_meta: Vec<(String, Ty)>,
    date_vars: BTreeSet<String>,
    opt_base_decls: String,
    atom_a: Option<String>,
    atom_b: Option<String>,
    ret_ty: Ty,
    is_numeric: bool,
}

struct OptSlot {
    result_idx: usize,
    is_a_over_b: bool,
    label: String,
    ret_ty: Ty,
    tracked_meta: Vec<(String, Ty)>,
    date_vars: BTreeSet<String>,
    query: SmtOptimizeQuery,
}

/// Analyze all competing statutory `interpretation` blocks (and any matching baseline rules)
/// via Z3 SAT (for exact flip witnesses) and Z3 `Optimize` (for worst-case numeric exposure).
pub fn analyze_exposure(program: &CheckedProgram, opts: &ExposureOptions) -> ExposureReport {
    let mut by_target: BTreeMap<String, Vec<ReadingRef<'_>>> = BTreeMap::new();
    for interp in &program.interpretations {
        if opts
            .target_filter
            .as_deref()
            .is_some_and(|f| f != interp.target)
        {
            continue;
        }
        by_target
            .entry(interp.target.clone())
            .or_default()
            .push(ReadingRef::Interpretation(interp));
    }

    // If a declared statutory rule matches a target and has compatible signature, include it as baseline
    for (target, list) in &mut by_target {
        if let Some(base_rule) = program.rules.iter().find(|r| &r.name == target) {
            let compatible = list.first().is_some_and(|first| {
                first.param_types().len() == base_rule.param_types.len()
                    && first
                        .param_types()
                        .iter()
                        .zip(&base_rule.param_types)
                        .all(|((_, ta), (_, tb))| ta.base_type() == tb.base_type())
                    && first.return_type().base_type() == base_rule.return_type.base_type()
            });
            if compatible {
                list.insert(0, ReadingRef::Rule(base_rule));
            }
        }
    }

    let targets_analyzed = by_target.values().filter(|v| v.len() >= 2).count();

    let mut jobs: Vec<PairJob<'_>> = Vec::new();
    let mut pre_failed: Vec<InterpretationPairExposure> = Vec::new();

    for (target, readings) in &by_target {
        let mut rest = readings.as_slice();
        while let Some((&a, tail)) = rest.split_first() {
            rest = tail;
            for &b in tail {
                let mut emitter = SmtEmitter::new(program);
                let mut shared_vals = Vec::with_capacity(a.param_types().len());
                let mut emit_err: Option<String> = None;

                for (pname, pty) in a.param_types() {
                    match emitter.declare_var(pname, pty) {
                        Ok(v) => shared_vals.push((pname.clone(), v)),
                        Err(e) => {
                            emit_err = Some(e);
                            break;
                        }
                    }
                }

                if emit_err.is_none() {
                    for (var_name, bound_str) in &opts.bounds {
                        if let Some((_, ty)) = emitter
                            .tracked_vars
                            .iter()
                            .find(|(n, _)| n == var_name)
                            .cloned()
                        {
                            match parse_range_assertion(var_name, bound_str, ty.base_type()) {
                                Ok(assertion) => emitter.extra_assertions.push(assertion),
                                Err(e) => {
                                    emit_err = Some(e);
                                    break;
                                }
                            }
                        }
                    }
                }

                if let Some(err) = emit_err {
                    pre_failed.push(InterpretationPairExposure {
                        target: target.clone(),
                        interp_a: a.summary(program),
                        interp_b: b.summary(program),
                        status: ExposureStatus::Inconclusive,
                        engine: "smt-emitter".to_string(),
                        summary: format!("failed to lower parameters: {err}"),
                        divergence_witness: None,
                        max_a_over_b: None,
                        max_b_over_a: None,
                    });
                    continue;
                }

                let a_vals = shared_vals.clone();
                let b_vals: Vec<(String, _)> = b
                    .param_types()
                    .iter()
                    .zip(&shared_vals)
                    .map(|((bname, _), (_, v))| (bname.clone(), v.clone()))
                    .collect();

                let va = match a {
                    ReadingRef::Rule(r) => emitter.inline_rule_with_vals(r, a_vals),
                    ReadingRef::Interpretation(i) => {
                        emitter.inline_interpretation_with_vals(i, a_vals)
                    }
                };
                let vb = match b {
                    ReadingRef::Rule(r) => emitter.inline_rule_with_vals(r, b_vals),
                    ReadingRef::Interpretation(i) => {
                        emitter.inline_interpretation_with_vals(i, b_vals)
                    }
                };

                let (va, vb) = match (va, vb) {
                    (Ok(x), Ok(y)) => (x, y),
                    (Err(e), _) | (_, Err(e)) => {
                        pre_failed.push(InterpretationPairExposure {
                            target: target.clone(),
                            interp_a: a.summary(program),
                            interp_b: b.summary(program),
                            status: ExposureStatus::Inconclusive,
                            engine: "smt-emitter".to_string(),
                            summary: format!("failed to lower interpretation body: {e}"),
                            divergence_witness: None,
                            max_a_over_b: None,
                            max_b_over_a: None,
                        });
                        continue;
                    }
                };

                let eq_formula = match smt_val_eq(program, &va, &vb) {
                    Ok(eq) => eq,
                    Err(e) => {
                        pre_failed.push(InterpretationPairExposure {
                            target: target.clone(),
                            interp_a: a.summary(program),
                            interp_b: b.summary(program),
                            status: ExposureStatus::Inconclusive,
                            engine: "smt-emitter".to_string(),
                            summary: e,
                            divergence_witness: None,
                            max_a_over_b: None,
                            max_b_over_a: None,
                        });
                        continue;
                    }
                };

                // Capture clean declaration/assertion snapshot before adding SAT tracking symbols
                let mut opt_base_decls = String::new();
                for d in &emitter.declarations {
                    opt_base_decls.push_str(d);
                    opt_base_decls.push('\n');
                }
                for ea in &emitter.extra_assertions {
                    opt_base_decls.push_str(ea);
                    opt_base_decls.push('\n');
                }

                let tracked_meta = emitter.tracked_vars.clone();
                let mut tracked: Vec<String> =
                    tracked_meta.iter().map(|(n, _)| n.clone()).collect();
                let atom_a = va.as_atom().ok();
                let atom_b = vb.as_atom().ok();
                let ret_ty = a.return_type().clone();

                if let (Ok(sort), Some(aa), Some(ab)) = (
                    ty_to_smt_sort(&ret_ty),
                    atom_a.as_deref(),
                    atom_b.as_deref(),
                ) {
                    let sym_a = format!("__reading_{}", a.name());
                    let sym_b = format!("__reading_{}", b.name());
                    emitter
                        .declarations
                        .push(format!("(declare-const {sym_a} {sort})"));
                    emitter
                        .declarations
                        .push(format!("(declare-const {sym_b} {sort})"));
                    emitter
                        .extra_assertions
                        .push(format!("(assert (= {sym_a} {aa}))"));
                    emitter
                        .extra_assertions
                        .push(format!("(assert (= {sym_b} {ab}))"));
                    tracked.push(sym_a);
                    tracked.push(sym_b);
                }

                let sat_script = emitter.build_script(&format!("(not {eq_formula})"));
                let date_vars: BTreeSet<String> = tracked_meta
                    .iter()
                    .filter(|(_, ty)| *ty.base_type() == Ty::Date)
                    .map(|(n, _)| n.clone())
                    .collect();

                jobs.push(PairJob {
                    target: target.clone(),
                    a,
                    b,
                    sat_script,
                    tracked,
                    tracked_meta,
                    date_vars,
                    opt_base_decls,
                    atom_a,
                    atom_b,
                    is_numeric: is_numeric_exposure_ty(&ret_ty),
                    ret_ty,
                });
            }
        }
    }

    // Batch 1: Run all SAT divergence checks together
    let sat_inputs: Vec<(String, Vec<String>)> = jobs
        .iter()
        .map(|j| (j.sat_script.clone(), j.tracked.clone()))
        .collect();
    let sat_runs = if sat_inputs.is_empty() {
        Vec::new()
    } else {
        run_smt2_batch(&sat_inputs)
    };

    // Prepare Batch 2: Z3 Optimize worst-case directional exposure for every numeric divergent pair
    let mut pairs: Vec<InterpretationPairExposure> = pre_failed;
    let mut opt_slots: Vec<OptSlot> = Vec::new();

    for (job, sat_run) in jobs.into_iter().zip(sat_runs) {
        let engine = sat_run.engine.to_string();
        match sat_run.status {
            SmtStatus::Unsat => {
                pairs.push(InterpretationPairExposure {
                    target: job.target,
                    interp_a: job.a.summary(program),
                    interp_b: job.b.summary(program),
                    status: ExposureStatus::Equivalent,
                    engine,
                    summary: format!(
                        "universally proved equivalent: `{}` and `{}` agree on every valid input",
                        job.a.name(),
                        job.b.name()
                    ),
                    divergence_witness: None,
                    max_a_over_b: None,
                    max_b_over_a: None,
                });
            }
            SmtStatus::Sat(raw_model) => {
                let mut witness = BTreeMap::new();
                for (k, v) in
                    decode_witness_map(program, &job.tracked_meta, &job.date_vars, raw_model)
                {
                    let clean_key = k
                        .strip_prefix("__reading_")
                        .map_or_else(|| k.clone(), |name| format!("reading[{name}]"));
                    let clean_val = if k.starts_with("__reading_") {
                        format_exposure_scalar(&v, &job.ret_ty)
                    } else {
                        v
                    };
                    witness.insert(clean_key, clean_val);
                }

                let res_idx = pairs.len();
                pairs.push(InterpretationPairExposure {
                    target: job.target,
                    interp_a: job.a.summary(program),
                    interp_b: job.b.summary(program),
                    status: ExposureStatus::Divergent,
                    engine,
                    summary: format!(
                        "AMBIGUITY EXPOSURE: `{}` and `{}` diverge on a concrete fact pattern!",
                        job.a.name(),
                        job.b.name()
                    ),
                    divergence_witness: Some(witness),
                    max_a_over_b: None,
                    max_b_over_a: None,
                });

                if job.is_numeric
                    && let (Some(aa), Some(ab), Ok(obj_sort)) = (
                        job.atom_a.as_deref(),
                        job.atom_b.as_deref(),
                        ty_to_smt_sort(&job.ret_ty),
                    )
                {
                    let base_tracked: Vec<String> =
                        job.tracked_meta.iter().map(|(n, _)| n.clone()).collect();
                    for (is_a_over_b, lhs, rhs, label) in [
                        (true, aa, ab, format!("{} - {}", job.a.name(), job.b.name())),
                        (
                            false,
                            ab,
                            aa,
                            format!("{} - {}", job.b.name(), job.a.name()),
                        ),
                    ] {
                        let mut body = job.opt_base_decls.clone();
                        let _ = writeln!(body, "(declare-const {EXPOSURE_DELTA_VAR} {obj_sort})");
                        let _ = writeln!(body, "(assert (= {EXPOSURE_DELTA_VAR} (- {lhs} {rhs})))");
                        opt_slots.push(OptSlot {
                            result_idx: res_idx,
                            is_a_over_b,
                            label,
                            ret_ty: job.ret_ty.clone(),
                            tracked_meta: job.tracked_meta.clone(),
                            date_vars: job.date_vars.clone(),
                            query: SmtOptimizeQuery {
                                smt2_body: body,
                                objective_var: EXPOSURE_DELTA_VAR.to_string(),
                                objective_sort: obj_sort.to_string(),
                                maximize: true,
                                tracked_vars: base_tracked.clone(),
                            },
                        });
                    }
                }
            }
            SmtStatus::Unknown(reason) => {
                pairs.push(InterpretationPairExposure {
                    target: job.target,
                    interp_a: job.a.summary(program),
                    interp_b: job.b.summary(program),
                    status: ExposureStatus::Inconclusive,
                    engine,
                    summary: format!("solver returned unknown: {reason}"),
                    divergence_witness: None,
                    max_a_over_b: None,
                    max_b_over_a: None,
                });
            }
        }
    }

    if !opt_slots.is_empty() {
        let opt_queries: Vec<SmtOptimizeQuery> =
            opt_slots.iter().map(|s| s.query.clone()).collect();
        let opt_runs = run_smt2_optimize_batch(&opt_queries);
        for (slot, run) in opt_slots.into_iter().zip(opt_runs) {
            let dir = match run.status {
                SmtOptimizeStatus::Optimal { value, model } => DirectionalExposure {
                    direction_label: slot.label,
                    outcome: OptimizeOutcome::Optimal,
                    max_delta: Some(format_exposure_scalar(&value, &slot.ret_ty)),
                    raw_bound: None,
                    witness: Some(decode_witness_map(
                        program,
                        &slot.tracked_meta,
                        &slot.date_vars,
                        model,
                    )),
                },
                SmtOptimizeStatus::SupremumOrInfimum {
                    bound,
                    raw_bound,
                    model,
                } => DirectionalExposure {
                    direction_label: slot.label,
                    outcome: OptimizeOutcome::SupremumOrInfimum,
                    max_delta: Some(format_exposure_scalar(&bound, &slot.ret_ty)),
                    raw_bound: Some(raw_bound),
                    witness: Some(decode_witness_map(
                        program,
                        &slot.tracked_meta,
                        &slot.date_vars,
                        model,
                    )),
                },
                SmtOptimizeStatus::Unbounded { bound } => DirectionalExposure {
                    direction_label: slot.label,
                    outcome: OptimizeOutcome::Unbounded,
                    max_delta: None,
                    raw_bound: Some(bound),
                    witness: None,
                },
                SmtOptimizeStatus::Unsat => DirectionalExposure {
                    direction_label: slot.label,
                    outcome: OptimizeOutcome::Infeasible,
                    max_delta: None,
                    raw_bound: None,
                    witness: None,
                },
                SmtOptimizeStatus::Unknown(_) => DirectionalExposure {
                    direction_label: slot.label,
                    outcome: OptimizeOutcome::Inconclusive,
                    max_delta: None,
                    raw_bound: None,
                    witness: None,
                },
            };
            if let Some(entry) = pairs.get_mut(slot.result_idx) {
                if slot.is_a_over_b {
                    entry.max_a_over_b = Some(dir);
                } else {
                    entry.max_b_over_a = Some(dir);
                }
            }
        }
    }

    let divergent_pairs = pairs
        .iter()
        .filter(|p| p.status == ExposureStatus::Divergent)
        .count();
    let equivalent_pairs = pairs
        .iter()
        .filter(|p| p.status == ExposureStatus::Equivalent)
        .count();
    let inconclusive_pairs = pairs
        .iter()
        .filter(|p| p.status == ExposureStatus::Inconclusive)
        .count();

    ExposureReport {
        source_name: program.source_name.clone(),
        targets_analyzed,
        pairs_analyzed: pairs.len(),
        divergent_pairs,
        equivalent_pairs,
        inconclusive_pairs,
        pairs,
    }
}

fn decode_witness_map(
    program: &CheckedProgram,
    tracked_meta: &[(String, Ty)],
    date_vars: &BTreeSet<String>,
    raw_model: BTreeMap<String, String>,
) -> BTreeMap<String, String> {
    let ty_map: BTreeMap<&str, &Ty> = tracked_meta.iter().map(|(n, t)| (n.as_str(), t)).collect();
    let mut out = BTreeMap::new();
    for (k, v) in raw_model {
        let decoded = if date_vars.contains(&k)
            && let Ok(days) = v.trim().parse::<i64>()
        {
            juris_core::date::civil_from_days(days).to_string()
        } else if let Some(ty) = ty_map.get(k.as_str())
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
