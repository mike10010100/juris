use crate::emitter::{SmtEmitter, sanitize_ident};
use crate::solver::{SmtStatus, SolverEngine, detect_solver, run_smt2_batch};
use juris_core::ir::{CheckedDeontic, CheckedProgram};
use juris_core::types::Ty;
use juris_syntax::ast::{BreachHandler, DeonticClause, DurationUnit, Expr, ExprKind, NormKind};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fmt::Write as _;

/// Category of symbolic deontic model-checking violation discovered by Z3.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum DeonticViolationKind {
    /// A bearer can reach a Catch-22 state where `must A` and `must_not A` are simultaneously active.
    ReachableCatch22,
    /// A contract obligation or permission (including inside `on_breach` cascades) can become active
    /// while prohibited by a higher-authority `non_derogable` statutory floor.
    ReachableFloorViolation,
    /// Some valid contract parameter assignment yields a non-positive deadline (`<= 0` days)
    /// or negative required obligation amount (`< $0.00`).
    ImpossibleParameterBounds,
    /// No zero-breach execution trace exists that fulfills the contract's triggered obligations (deadlock).
    UnavoidableDeadlock,
}

impl std::fmt::Display for DeonticViolationKind {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::ReachableCatch22 => write!(f, "ReachableCatch22"),
            Self::ReachableFloorViolation => write!(f, "ReachableFloorViolation"),
            Self::ImpossibleParameterBounds => write!(f, "ImpossibleParameterBounds"),
            Self::UnavoidableDeadlock => write!(f, "UnavoidableDeadlock"),
        }
    }
}

/// One step in a concrete Z3 counterexample or compliance trace.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SymbolicTraceStep {
    /// Transition step index (`1..=horizon_steps`).
    pub step: usize,
    /// Symbolic calendar day offset (`t_k >= 0`).
    pub day: String,
    /// Human-readable event label (`MonthStart`, `tenant:Pay`, `AdvanceTime`, etc.).
    pub event: String,
}

/// Detailed symbolic deontic violation with concrete Z3 trace/parameter witness.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SymbolicDeonticFinding {
    /// Category of violation.
    pub kind: DeonticViolationKind,
    /// Human-readable summary of the bug.
    pub summary: String,
    /// Concrete parameter values triggering the violation, if any.
    pub parameters: BTreeMap<String, String>,
    /// Concrete event interleaving trace reaching the bad state, if applicable.
    pub trace: Vec<SymbolicTraceStep>,
}

/// Complete report produced by [`verify_deontic_smt`].
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DeonticModelCheckReport {
    /// Target deontic contract checked.
    pub contract: String,
    /// SMT solver backend name.
    pub engine: String,
    /// Bounded horizon depth `K` (steps explored across triggers and breach cascades).
    pub horizon_steps: usize,
    /// Number of flattened normative clauses modeled (contract + nested `on_breach` + statutory floors).
    pub clauses_modeled: usize,
    /// `true` iff all 4 symbolic checks passed (`0` violations and solver was conclusive).
    pub proved: bool,
    /// `true` iff the external SMT solver was unavailable or returned `unknown`.
    pub inconclusive: bool,
    /// List of violations found by symbolic model checking.
    pub findings: Vec<SymbolicDeonticFinding>,
    /// Concrete 0-breach compliant witness trace (proving liveness / deadlock freedom), if found.
    pub compliant_trace: Option<Vec<SymbolicTraceStep>>,
    /// Combined SMT-LIB2 model script (first check) for inspection via `--dump-smt`.
    pub smt2_script: Option<String>,
}

#[derive(Debug, Clone)]
struct DeonticNode {
    index: usize,
    clause_id: String,
    is_statutory_floor: bool,
    kind: NormKind,
    bearer_key: String,
    action_name: String,
    trigger_event: Option<String>,
    deadline_expr: Option<Expr>,
    amount_expr: Option<Expr>,
    parent_breach_of: Option<usize>,
    depth: usize,
}

/// Run bounded symbolic SMT model checking on a deontic contract and its statutory floors.
///
/// Explores all valid event interleavings, timings, contrary-to-duty `on_breach` cascades,
/// and contract parameter values up to horizon depth `K` to detect reachable Catch-22 conflicts,
/// statutory floor violations, impossible parameter bounds, and unavoidable deadlocks.
pub fn verify_deontic_smt(
    program: &CheckedProgram,
    contract_name: &str,
) -> Result<DeonticModelCheckReport, String> {
    let contract = program
        .find_deontic(contract_name)
        .ok_or_else(|| format!("unknown deontic contract `{contract_name}`"))?;

    let engine = detect_solver();
    let nodes = flatten_contract_and_floors(program, contract);
    let max_depth = nodes.iter().map(|n| n.depth).max().unwrap_or(0);
    let distinct_triggers = nodes
        .iter()
        .filter_map(|n| n.trigger_event.as_ref())
        .collect::<std::collections::BTreeSet<_>>()
        .len();
    let horizon_steps = (max_depth + 4).max(distinct_triggers * 2 + 2).max(6);

    if engine == SolverEngine::PureRustFallback {
        return Ok(DeonticModelCheckReport {
            contract: contract_name.to_string(),
            engine: engine.to_string(),
            horizon_steps,
            clauses_modeled: nodes.len(),
            proved: false,
            inconclusive: true,
            findings: Vec::new(),
            compliant_trace: None,
            smt2_script: None,
        });
    }

    // Build shared symbolic parameter environment & numeric/duration formulas
    let mut param_em = SmtEmitter::new(program);
    let mut param_env = BTreeMap::new();
    let mut param_var_names = Vec::new();
    let mut param_decls = Vec::new();
    let mut param_asserts = Vec::new();

    for (pname, pty) in &contract.param_types {
        match pty.base_type() {
            Ty::Party | Ty::String => {
                // Parties are modeled via canonical role keys in the transition system
            }
            _ => {
                if let Ok(val) = param_em.declare_var(pname, pty) {
                    if let Ok(atom) = val.as_atom() {
                        param_var_names.push(atom.clone());
                        match pty.base_type() {
                            Ty::Money(_) | Ty::Physical(_) => {
                                param_asserts.push(format!("(assert (>= {atom} 0.0))"));
                            }
                            Ty::Percent => {
                                param_asserts.push(format!(
                                    "(assert (and (>= {atom} 0.0) (<= {atom} 1.0)))"
                                ));
                            }
                            _ => {}
                        }
                    }
                    param_env.insert(pname.clone(), val);
                }
            }
        }
    }
    param_decls.extend(param_em.declarations.clone());
    param_asserts.extend(param_em.extra_assertions.clone());

    // Emit deadline duration expressions (Int days) and numeric amount expressions (Real) for every node
    let mut node_dur_smt: Vec<Option<String>> = Vec::with_capacity(nodes.len());
    let mut node_amt_smt: Vec<Option<String>> = Vec::with_capacity(nodes.len());
    for node in &nodes {
        let dur_smt = node
            .deadline_expr
            .as_ref()
            .and_then(|e| emit_duration_days_smt(&mut param_em, e, &param_env));
        let amt_smt = node
            .amount_expr
            .as_ref()
            .filter(|e| is_real_amount_expr(e, &contract.param_types))
            .and_then(|e| param_em.emit_expr(e, &param_env).ok())
            .and_then(|v| v.as_atom().ok());
        node_dur_smt.push(dur_smt);
        node_amt_smt.push(amt_smt);
    }
    // Capture any auxiliary assertions added during expression lowering
    for d in &param_em.declarations {
        if !param_decls.contains(d) {
            param_decls.push(d.clone());
        }
    }
    for a in &param_em.extra_assertions {
        if !param_asserts.contains(a) {
            param_asserts.push(a.clone());
        }
    }

    // Build finite symbolic event alphabet:
    //   0 => AdvanceTime (no action; lets deadlines expire)
    //   1.. => top-level trigger events (e.g., MonthStart, RepairRequest)
    //   then => distinct `(bearer, action)` performable actions
    let mut event_labels: Vec<String> = vec!["AdvanceTime".to_string()];
    let mut trigger_event_ids: BTreeMap<String, usize> = BTreeMap::new();
    let mut action_event_ids: BTreeMap<(String, String), usize> = BTreeMap::new();

    for node in &nodes {
        if let Some(trig) = &node.trigger_event
            && !trigger_event_ids.contains_key(trig)
        {
            let id = event_labels.len();
            trigger_event_ids.insert(trig.clone(), id);
            event_labels.push(format!("Trigger({trig})"));
        }
    }
    for node in &nodes {
        if matches!(node.kind, NormKind::Obligation | NormKind::Prohibition) {
            let key = (node.bearer_key.clone(), node.action_name.clone());
            if let std::collections::btree_map::Entry::Vacant(e) = action_event_ids.entry(key) {
                let id = event_labels.len();
                e.insert(id);
                event_labels.push(format!("{}:{}", node.bearer_key, node.action_name));
            }
        }
    }

    // Assemble the base K-step transition system SMT-LIB2 script
    let mut base = String::from("(set-logic ALL)\n");
    for d in &param_decls {
        base.push_str(d);
        base.push('\n');
    }
    for a in &param_asserts {
        base.push_str(a);
        base.push('\n');
    }

    let mut tracked_vars: Vec<String> = param_var_names.clone();

    // Time and event variables
    for k in 0..=horizon_steps {
        let _ = writeln!(base, "(declare-const t_{k} Int)");
        tracked_vars.push(format!("t_{k}"));
        if k == 0 {
            base.push_str("(assert (= t_0 0))\n");
        } else {
            let prev = k - 1;
            let _ = writeln!(base, "(assert (>= t_{k} t_{prev}))");
            let _ = writeln!(base, "(declare-const ev_{k} Int)");
            let _ = writeln!(
                base,
                "(assert (and (>= ev_{k} 0) (< ev_{k} {})))",
                event_labels.len()
            );
            tracked_vars.push(format!("ev_{k}"));
        }
    }

    // Clause state variables
    for node in &nodes {
        let i = node.index;
        for k in 0..=horizon_steps {
            let _ = writeln!(base, "(declare-const act_{i}_{k} Bool)");
            if node.kind == NormKind::Obligation {
                let _ = writeln!(base, "(declare-const due_{i}_{k} Int)");
                let _ = writeln!(base, "(declare-const ful_{i}_{k} Bool)");
                let _ = writeln!(base, "(declare-const brk_{i}_{k} Bool)");
            } else if node.kind == NormKind::Prohibition {
                let _ = writeln!(base, "(declare-const brk_{i}_{k} Bool)");
            }
        }
    }

    // Initial state at k = 0
    for node in &nodes {
        let i = node.index;
        let initially_active = node.parent_breach_of.is_none() && node.trigger_event.is_none();
        let _ = writeln!(
            base,
            "(assert (= act_{i}_0 {}))",
            if initially_active { "true" } else { "false" }
        );
        if node.kind == NormKind::Obligation {
            let _ = writeln!(base, "(assert (= due_{i}_0 0))");
            let _ = writeln!(base, "(assert (= ful_{i}_0 false))");
            let _ = writeln!(base, "(assert (= brk_{i}_0 false))");
        } else if node.kind == NormKind::Prohibition {
            let _ = writeln!(base, "(assert (= brk_{i}_0 false))");
        }
    }

    // Transition relations for k = 1..=horizon_steps
    // Emit in ascending depth order so parent `just_brk` formulas exist before children reference them.
    let mut depth_order: Vec<usize> = (0..nodes.len()).collect();
    depth_order.sort_by_key(|&i| (nodes[i].depth, i));

    for k in 1..=horizon_steps {
        let prev = k - 1;
        let mut just_breached_expr: BTreeMap<usize, String> = BTreeMap::new();

        for &i in &depth_order {
            let node = &nodes[i];
            let just_triggered = node.parent_breach_of.map_or_else(
                || {
                    node.trigger_event
                        .as_ref()
                        .and_then(|trig| trigger_event_ids.get(trig))
                        .map_or_else(
                            || "false".to_string(),
                            |&ev_id| format!("(= ev_{k} {ev_id})"),
                        )
                },
                |parent_idx| {
                    just_breached_expr
                        .get(&parent_idx)
                        .cloned()
                        .unwrap_or_else(|| "false".to_string())
                },
            );

            match node.kind {
                NormKind::Obligation => {
                    let has_deadline = node_dur_smt[i].is_some();
                    let just_expired = if has_deadline {
                        format!("(and act_{i}_{prev} (> t_{k} due_{i}_{prev}))")
                    } else {
                        "false".to_string()
                    };
                    let act_match = action_event_ids
                        .get(&(node.bearer_key.clone(), node.action_name.clone()))
                        .map_or_else(
                            || "false".to_string(),
                            |&ev_id| format!("(= ev_{k} {ev_id})"),
                        );
                    let just_fulfilled =
                        format!("(and act_{i}_{prev} (not {just_expired}) {act_match})");

                    let _ = writeln!(base, "(declare-const jbrk_{i}_{k} Bool)");
                    let _ = writeln!(base, "(assert (= jbrk_{i}_{k} {just_expired}))");
                    just_breached_expr.insert(i, format!("jbrk_{i}_{k}"));

                    let _ = writeln!(
                        base,
                        "(assert (= act_{i}_{k} (or (and act_{i}_{prev} (not {just_fulfilled}) (not jbrk_{i}_{k})) {just_triggered})))"
                    );
                    if let Some(dur) = &node_dur_smt[i] {
                        let _ = writeln!(
                            base,
                            "(assert (= due_{i}_{k} (ite {just_triggered} (+ t_{k} {dur}) due_{i}_{prev})))"
                        );
                    } else {
                        let _ = writeln!(base, "(assert (= due_{i}_{k} due_{i}_{prev}))");
                    }
                    let _ = writeln!(
                        base,
                        "(assert (= ful_{i}_{k} (or ful_{i}_{prev} {just_fulfilled})))"
                    );
                    let _ = writeln!(
                        base,
                        "(assert (= brk_{i}_{k} (or brk_{i}_{prev} jbrk_{i}_{k})))"
                    );
                }
                NormKind::Prohibition => {
                    let match_ids = matching_prohibition_event_ids(node, &action_event_ids);
                    let match_terms: Vec<String> = match_ids
                        .into_iter()
                        .map(|ev_id| format!("(= ev_{k} {ev_id})"))
                        .collect();
                    let act_match = disjoin(&match_terms);
                    let _ = writeln!(base, "(declare-const jbrk_{i}_{k} Bool)");
                    let _ = writeln!(
                        base,
                        "(assert (= jbrk_{i}_{k} (and act_{i}_{prev} {act_match})))"
                    );
                    just_breached_expr.insert(i, format!("jbrk_{i}_{k}"));

                    let _ = writeln!(
                        base,
                        "(assert (= act_{i}_{k} (or act_{i}_{prev} {just_triggered})))"
                    );
                    let _ = writeln!(
                        base,
                        "(assert (= brk_{i}_{k} (or brk_{i}_{prev} jbrk_{i}_{k})))"
                    );
                }
                NormKind::Permission | NormKind::Power | NormKind::Immunity => {
                    let _ = writeln!(
                        base,
                        "(assert (= act_{i}_{k} (or act_{i}_{prev} {just_triggered})))"
                    );
                }
            }
        }
    }

    // Build the 4 symbolic model-checking queries in one Z3 batch:
    let mut batch: Vec<(String, Vec<String>)> = Vec::new();
    let make_query = |goal: &str| {
        let mut s = base.clone();
        let _ = writeln!(s, "(assert {goal})");
        s.push_str("(check-sat)\n(get-model)\n");
        s
    };

    // Query 0: Reachable Catch-22 (`active(must X) && active(must_not X)` for same bearer/action)
    let mut catch22_disjuncts = Vec::new();
    let mut catch22_pairs: Vec<(usize, usize)> = Vec::new();
    for o in nodes.iter().filter(|n| n.kind == NormKind::Obligation) {
        for p in nodes.iter().filter(|n| n.kind == NormKind::Prohibition) {
            if o.action_name == p.action_name && bearers_conflict(&o.bearer_key, &p.bearer_key) {
                catch22_pairs.push((o.index, p.index));
                for k in 0..=horizon_steps {
                    catch22_disjuncts
                        .push(format!("(and act_{}_{k} act_{}_{k})", o.index, p.index));
                }
            }
        }
    }
    let catch22_goal = disjoin(&catch22_disjuncts);
    let q_catch22 = make_query(&catch22_goal);
    let smt2_script = Some(q_catch22.clone());
    let catch22_idx = batch.len();
    batch.push((q_catch22, tracked_vars.clone()));

    // Query 1: Reachable Non-Derogable Statutory Floor / Hohfeldian Immunity Violation
    let mut floor_disjuncts = Vec::new();
    let mut floor_pairs: Vec<(usize, usize)> = Vec::new();
    for c in nodes.iter().filter(|n| {
        !n.is_statutory_floor
            && matches!(
                n.kind,
                NormKind::Obligation | NormKind::Permission | NormKind::Power
            )
    }) {
        for f in nodes.iter().filter(|n| {
            n.is_statutory_floor && matches!(n.kind, NormKind::Prohibition | NormKind::Immunity)
        }) {
            if c.action_name == f.action_name {
                floor_pairs.push((c.index, f.index));
                for k in 0..=horizon_steps {
                    floor_disjuncts.push(format!("(and act_{}_{k} act_{}_{k})", c.index, f.index));
                }
            }
        }
    }
    let floor_goal = disjoin(&floor_disjuncts);
    let floor_idx = batch.len();
    batch.push((make_query(&floor_goal), tracked_vars.clone()));

    // Query 2: Parametric impossible deadlines (`<= 0` days) or negative required payment amounts (`< 0.0`)
    let mut param_bad_disjuncts = Vec::new();
    for node in &nodes {
        if node.kind == NormKind::Obligation {
            if let Some(dur) = &node_dur_smt[node.index] {
                param_bad_disjuncts.push(format!("(<= {dur} 0)"));
            }
            if let Some(amt) = &node_amt_smt[node.index] {
                param_bad_disjuncts.push(format!("(< {amt} 0.0)"));
            }
        }
    }
    let param_bad_goal = disjoin(&param_bad_disjuncts);
    let param_bad_idx = batch.len();
    batch.push((make_query(&param_bad_goal), tracked_vars.clone()));

    // Query 3: Liveness / Zero-Breach Compliant Execution Existence
    // Assert: every top-level trigger fires at least once, every top-level obligation is fulfilled
    // by `horizon_steps`, AND zero breaches occur across the entire horizon.
    let mut liveness_conjuncts = Vec::new();
    for (&_, &ev_id) in &trigger_event_ids {
        let fires: Vec<String> = (1..=horizon_steps)
            .map(|k| format!("(= ev_{k} {ev_id})"))
            .collect();
        liveness_conjuncts.push(disjoin(&fires));
    }
    for node in &nodes {
        if node.parent_breach_of.is_none()
            && !node.is_statutory_floor
            && node.kind == NormKind::Obligation
        {
            liveness_conjuncts.push(format!("ful_{}_{horizon_steps}", node.index));
        }
        if matches!(node.kind, NormKind::Obligation | NormKind::Prohibition) {
            liveness_conjuncts.push(format!("(not brk_{}_{horizon_steps})", node.index));
        }
    }
    let liveness_goal = conjoin(&liveness_conjuncts);
    let liveness_idx = batch.len();
    batch.push((make_query(&liveness_goal), tracked_vars));

    // Execute all 4 symbolic model-checking queries in one batched Z3 run!
    let results = run_smt2_batch(&batch);

    let mut findings = Vec::new();
    let mut inconclusive = false;
    let mut compliant_trace = None;

    // Interpret Query 0: Catch-22
    if let Some(res) = results.get(catch22_idx) {
        match &res.status {
            SmtStatus::Sat(model) => {
                let pair_desc = catch22_pairs
                    .iter()
                    .map(|&(oi, pi)| {
                        format!(
                            "`{}` (`must {}`) vs `{}` (`must_not {}`)",
                            nodes[oi].clause_id,
                            nodes[oi].action_name,
                            nodes[pi].clause_id,
                            nodes[pi].action_name
                        )
                    })
                    .collect::<Vec<_>>()
                    .join("; ");
                findings.push(SymbolicDeonticFinding {
                    kind: DeonticViolationKind::ReachableCatch22,
                    summary: format!(
                        "reachable Catch-22 normative conflict across event interleaving: {pair_desc}"
                    ),
                    parameters: extract_params(model, &param_var_names),
                    trace: extract_trace(model, horizon_steps, &event_labels),
                });
            }
            SmtStatus::Unknown(_) => inconclusive = true,
            SmtStatus::Unsat => {}
        }
    }

    // Interpret Query 1: Statutory Floor Reachability
    if let Some(res) = results.get(floor_idx) {
        match &res.status {
            SmtStatus::Sat(model) => {
                let pair_desc = floor_pairs
                    .iter()
                    .map(|&(ci, fi)| {
                        format!(
                            "contract clause `{}` (depth {}, `{}`) conflicts with non-derogable floor `{}` (`must_not {}`)",
                            nodes[ci].clause_id,
                            nodes[ci].depth,
                            nodes[ci].action_name,
                            nodes[fi].clause_id,
                            nodes[fi].action_name
                        )
                    })
                    .collect::<Vec<_>>()
                    .join("; ");
                findings.push(SymbolicDeonticFinding {
                    kind: DeonticViolationKind::ReachableFloorViolation,
                    summary: format!(
                        "reachable contrary-to-duty or contract violation of non-derogable statutory floor: {pair_desc}"
                    ),
                    parameters: extract_params(model, &param_var_names),
                    trace: extract_trace(model, horizon_steps, &event_labels),
                });
            }
            SmtStatus::Unknown(_) => inconclusive = true,
            SmtStatus::Unsat => {}
        }
    }

    // Interpret Query 2: Parametric Impossible Deadlines / Negative Amounts
    if let Some(res) = results.get(param_bad_idx) {
        match &res.status {
            SmtStatus::Sat(model) => {
                findings.push(SymbolicDeonticFinding {
                    kind: DeonticViolationKind::ImpossibleParameterBounds,
                    summary: "valid contract parameter assignment produces a non-positive deadline (<= 0 days) or negative required payment amount".to_string(),
                    parameters: extract_params(model, &param_var_names),
                    trace: Vec::new(),
                });
            }
            SmtStatus::Unknown(_) => inconclusive = true,
            SmtStatus::Unsat => {}
        }
    }

    // Interpret Query 3: Liveness / Compliant Execution Existence
    if let Some(res) = results.get(liveness_idx) {
        match &res.status {
            SmtStatus::Sat(model) => {
                compliant_trace = Some(extract_trace(model, horizon_steps, &event_labels));
            }
            SmtStatus::Unsat => {
                findings.push(SymbolicDeonticFinding {
                    kind: DeonticViolationKind::UnavoidableDeadlock,
                    summary: format!(
                        "DEADLOCK: no 0-breach compliant execution trace exists within {horizon_steps} steps for `{contract_name}`"
                    ),
                    parameters: BTreeMap::new(),
                    trace: Vec::new(),
                });
            }
            SmtStatus::Unknown(_) => inconclusive = true,
        }
    }

    let proved = findings.is_empty() && !inconclusive;
    Ok(DeonticModelCheckReport {
        contract: contract_name.to_string(),
        engine: engine.to_string(),
        horizon_steps,
        clauses_modeled: nodes.len(),
        proved,
        inconclusive,
        findings,
        compliant_trace,
        smt2_script,
    })
}

fn flatten_contract_and_floors(
    program: &CheckedProgram,
    contract: &CheckedDeontic,
) -> Vec<DeonticNode> {
    let mut nodes = Vec::new();
    flatten_clauses(&contract.decl.clauses, false, None, 0, &mut nodes);

    // Include higher-authority non-derogable statutory prohibitions
    for other in &program.deontics {
        if other.name == contract.name || !other.non_derogable {
            continue;
        }
        if other.authority.rank() <= contract.authority.rank() {
            continue;
        }
        for c in &other.decl.clauses {
            if matches!(c.kind, NormKind::Prohibition | NormKind::Immunity) {
                let idx = nodes.len();
                nodes.push(DeonticNode {
                    index: idx,
                    clause_id: format!("{}.{}", other.name, c.id),
                    is_statutory_floor: true,
                    kind: c.kind,
                    bearer_key: normalize_bearer(&c.bearer),
                    action_name: c.action.name.clone(),
                    trigger_event: None,
                    deadline_expr: None,
                    amount_expr: None,
                    parent_breach_of: None,
                    depth: 0,
                });
            }
        }
    }

    nodes
}

fn flatten_clauses(
    clauses: &[DeonticClause],
    is_statutory_floor: bool,
    parent_breach_of: Option<usize>,
    depth: usize,
    out: &mut Vec<DeonticNode>,
) {
    for c in clauses {
        let idx = out.len();
        let trigger_event = if parent_breach_of.is_some() {
            None
        } else {
            c.deadline.as_ref().map(|dl| dl.trigger_event.clone())
        };
        let deadline_expr = c.deadline.as_ref().map(|dl| dl.duration.clone());
        let amount_expr = c.action.args.first().cloned();

        out.push(DeonticNode {
            index: idx,
            clause_id: c.id.clone(),
            is_statutory_floor,
            kind: c.kind,
            bearer_key: normalize_bearer(&c.bearer),
            action_name: c.action.name.clone(),
            trigger_event,
            deadline_expr,
            amount_expr,
            parent_breach_of,
            depth,
        });

        if let Some(bh) = &c.on_breach {
            match bh.as_ref() {
                BreachHandler::Clause(sub) => flatten_clauses(
                    std::slice::from_ref(sub.as_ref()),
                    is_statutory_floor,
                    Some(idx),
                    depth + 1,
                    out,
                ),
                BreachHandler::Block(subs) => {
                    flatten_clauses(subs, is_statutory_floor, Some(idx), depth + 1, out);
                }
                BreachHandler::Remedy(_) => {}
            }
        }
    }
}

fn normalize_bearer(expr: &Expr) -> String {
    match &expr.kind {
        ExprKind::Ident(s) | ExprKind::StringLit(s) => s.to_ascii_lowercase(),
        _ => "*".to_string(),
    }
}

fn bearers_conflict(a: &str, b: &str) -> bool {
    a == "*" || b == "*" || a.eq_ignore_ascii_case(b)
}

fn matching_prohibition_event_ids(
    prohib: &DeonticNode,
    action_events: &BTreeMap<(String, String), usize>,
) -> Vec<usize> {
    action_events
        .iter()
        .filter(|((bearer, action), _)| {
            action == &prohib.action_name && bearers_conflict(&prohib.bearer_key, bearer)
        })
        .map(|(_, &ev_id)| ev_id)
        .collect()
}

fn is_real_amount_expr(expr: &Expr, param_types: &[(String, Ty)]) -> bool {
    match &expr.kind {
        ExprKind::MoneyLit { .. }
        | ExprKind::DecimalLit(_)
        | ExprKind::PercentLit(_)
        | ExprKind::PhysicalLit { .. } => true,
        ExprKind::Ident(name) => param_types.iter().any(|(pn, ty)| {
            pn == name
                && matches!(
                    ty.base_type(),
                    Ty::Money(_) | Ty::Decimal | Ty::Percent | Ty::Physical(_)
                )
        }),
        ExprKind::Unary { expr: inner, .. } => is_real_amount_expr(inner, param_types),
        ExprKind::Binary { left, right, .. } => {
            is_real_amount_expr(left, param_types) || is_real_amount_expr(right, param_types)
        }
        ExprKind::Call { callee, args } => {
            matches!(&callee.kind, ExprKind::Ident(n) if matches!(n.as_str(), "min" | "max" | "clamp" | "abs" | "floor_dollars" | "ceil_dollars" | "round_half_up"))
                && args.iter().any(|a| is_real_amount_expr(a, param_types))
        }
        _ => false,
    }
}

fn emit_duration_days_smt(
    emitter: &mut SmtEmitter<'_>,
    expr: &Expr,
    env: &BTreeMap<String, crate::emitter::SmtVal>,
) -> Option<String> {
    match &expr.kind {
        ExprKind::DurationLit { amount, unit } => {
            let days = match unit {
                DurationUnit::Hours => {
                    amount.div_euclid(24) + i128::from(amount.rem_euclid(24) > 0)
                }
                DurationUnit::Days => *amount,
                DurationUnit::Months => amount.saturating_mul(30),
                DurationUnit::Years => amount.saturating_mul(365),
            };
            Some(if days < 0 {
                format!("(- {})", -days)
            } else {
                days.to_string()
            })
        }
        ExprKind::IntLit(d) => Some(if *d < 0 {
            format!("(- {})", -d)
        } else {
            d.to_string()
        }),
        ExprKind::Ident(n) => env.get(n).and_then(|v| v.as_atom().ok()),
        _ => emitter
            .emit_expr(expr, env)
            .ok()
            .and_then(|v| v.as_atom().ok()),
    }
}

fn disjoin(parts: &[String]) -> String {
    match parts.len() {
        0 => "false".to_string(),
        1 => parts[0].clone(),
        _ => format!("(or {})", parts.join(" ")),
    }
}

fn conjoin(parts: &[String]) -> String {
    match parts.len() {
        0 => "true".to_string(),
        1 => parts[0].clone(),
        _ => format!("(and {})", parts.join(" ")),
    }
}

fn extract_params(
    model: &BTreeMap<String, String>,
    param_vars: &[String],
) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    for pv in param_vars {
        let sym = sanitize_ident(pv);
        if let Some(v) = model.get(&sym) {
            out.insert(pv.clone(), v.clone());
        }
    }
    out
}

fn extract_trace(
    model: &BTreeMap<String, String>,
    horizon_steps: usize,
    event_labels: &[String],
) -> Vec<SymbolicTraceStep> {
    let mut steps = Vec::new();
    for k in 1..=horizon_steps {
        let day = model
            .get(&format!("t_{k}"))
            .cloned()
            .unwrap_or_else(|| "0".to_string());
        let ev_idx = model
            .get(&format!("ev_{k}"))
            .and_then(|s| s.parse::<usize>().ok())
            .unwrap_or(0);
        let event = event_labels
            .get(ev_idx)
            .cloned()
            .unwrap_or_else(|| format!("Event({ev_idx})"));
        steps.push(SymbolicTraceStep {
            step: k,
            day,
            event,
        });
    }
    steps
}

/// Format a [`SymbolicDeonticFinding`] concisely for CLI/verify counterexample maps.
pub fn format_finding_detail(f: &SymbolicDeonticFinding) -> String {
    let mut out = f.summary.clone();
    if !f.parameters.is_empty() {
        let params: Vec<String> = f
            .parameters
            .iter()
            .map(|(k, v)| format!("{k}={v}"))
            .collect();
        let _ = write!(out, " [params: {}]", params.join(", "));
    }
    if !f.trace.is_empty() {
        let trace_str: Vec<String> = f
            .trace
            .iter()
            .map(|s| format!("day {}:{}", s.day, s.event))
            .collect();
        let _ = write!(out, " [trace: {}]", trace_str.join(" -> "));
    }
    out
}
