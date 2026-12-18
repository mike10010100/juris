use crate::eval::{EvalError, EvalOptions};
use crate::value::{EvalVal, Value};
use juris_core::bitemporal::is_active_at;
use juris_core::calendar::{add_business_days, next_business_day, prev_business_day};
use juris_core::date::{add_duration, default_today};
use juris_core::decimal::ExactDecimal;
use juris_core::ir::{CheckedDeontic, CheckedProgram};
use juris_syntax::ast::{
    BinaryOp, BreachHandler, DateValue, DeadlineRollover, DeadlineSpec, DeonticClause,
    DurationUnit, Expr, ExprKind, NormKind,
};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;

/// An event occurring on a contract or regulatory timeline.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TimelineEvent {
    /// Calendar date on which the event occurred.
    pub date: DateValue,
    /// Optional party performing the action.
    pub actor: Option<String>,
    /// Action identifier (e.g., `"MonthStart"`, `"Pay"`, `"WaiveHabitability"`).
    pub action: String,
    /// Optional exact monetary/numeric amount associated with the action.
    pub amount: Option<ExactDecimal>,
}

/// Active obligation currently pending fulfillment on the deontic state machine.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ActiveObligation {
    /// Clause identifier.
    pub id: String,
    /// Bound party.
    pub bearer: String,
    /// Optional beneficiary party.
    pub beneficiary: Option<String>,
    /// Required action identifier.
    pub action: String,
    /// Optional minimum required payment/quantity.
    pub required_amount: Option<ExactDecimal>,
    /// Date on which the obligation became active.
    pub triggered_on: DateValue,
    /// Optional statutory/contractual deadline.
    pub due_by: Option<DateValue>,
    /// Source contract or statute name.
    pub source_contract: String,
    /// Contrary-to-duty handler triggered upon deadline expiration.
    #[serde(skip)]
    pub on_breach: Option<BreachHandler>,
}

/// Active normative permission unlocked for a party.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ActivePermission {
    /// Clause identifier.
    pub id: String,
    /// Party holding the permission.
    pub bearer: String,
    /// Permitted action identifier.
    pub action: String,
    /// Date on which the permission became active.
    pub unlocked_on: DateValue,
    /// Source contract or statute name.
    pub source_contract: String,
}

/// Active prohibition binding a party (including higher-authority statutory floors).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ActiveProhibition {
    /// Clause identifier.
    pub id: String,
    /// Prohibited party.
    pub bearer: String,
    /// Prohibited action identifier.
    pub action: String,
    /// Governing authority tier string.
    pub authority: String,
    /// Whether this prohibition is a `non_derogable` statutory floor.
    pub non_derogable: bool,
    /// Source contract or statute name.
    pub source_contract: String,
    /// Remedy or secondary duty triggered upon violation.
    #[serde(skip)]
    pub on_breach: Option<BreachHandler>,
}

/// Single state-machine event recorded during deontic timeline simulation.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DeonticTransition {
    /// Date of transition.
    pub date: DateValue,
    /// Kind of deontic state transition.
    pub kind: TransitionKind,
    /// Governing clause or remedy identifier.
    pub clause_id: String,
    /// Actor or source contract involved.
    pub actor: String,
    /// Human-readable transition summary.
    pub detail: String,
}

/// Classification of state-machine transitions in [`DeonticSimulationResult`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum TransitionKind {
    /// Obligation became active.
    ObligationActivated,
    /// Obligation was fulfilled on time.
    ObligationFulfilled,
    /// Obligation missed its deadline and breached.
    ObligationBreached,
    /// Standing prohibition was violated.
    ProhibitionViolated,
    /// Permission became available to its bearer.
    PermissionUnlocked,
    /// Bearer exercised an unlocked permission.
    PermissionExercised,
    /// Contrary-to-duty remedy fired.
    RemedyTriggered,
}

/// Full outcome of simulating an event-driven deontic contract through a date horizon.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DeonticSimulationResult {
    /// Simulated contract name.
    pub contract: String,
    /// Final horizon date evaluated.
    pub horizon: DateValue,
    /// `true` iff zero breaches occurred through `horizon`.
    pub compliant: bool,
    /// Obligations still open and unexpired at `horizon`.
    pub active_obligations: Vec<ActiveObligation>,
    /// Clause IDs of obligations satisfied on time.
    pub fulfilled_obligations: Vec<String>,
    /// Descriptions of all breaches (missed deadlines and prohibition violations).
    pub breaches: Vec<String>,
    /// Permissions unlocked during the timeline.
    pub active_permissions: Vec<ActivePermission>,
    /// Remedies triggered by breach handlers.
    pub remedies_triggered: Vec<String>,
    /// Chronological state-machine audit log.
    pub transitions: Vec<DeonticTransition>,
}

impl DeonticSimulationResult {
    /// Render a human-readable deontic simulation report.
    pub fn render_pretty(&self) -> String {
        let mut out = String::new();
        let _ = writeln!(
            out,
            "=== JURIS DEONTIC SIMULATION: {} (through {}) ===",
            self.contract, self.horizon
        );
        let _ = writeln!(
            out,
            "Overall Compliance: {}",
            if self.compliant {
                "COMPLIANT (0 breaches)"
            } else {
                "BREACHED"
            }
        );
        let _ = writeln!(
            out,
            "Fulfilled: {} | Pending Obligations: {} | Breaches: {} | Remedies: {}",
            self.fulfilled_obligations.len(),
            self.active_obligations.len(),
            self.breaches.len(),
            self.remedies_triggered.len()
        );
        if !self.remedies_triggered.is_empty() {
            out.push_str("\nTriggered Remedies:\n");
            for r in &self.remedies_triggered {
                let _ = writeln!(out, "  * {r}");
            }
        }
        if !self.active_permissions.is_empty() {
            out.push_str("\nUnlocked Permissions:\n");
            for p in &self.active_permissions {
                let _ = writeln!(
                    out,
                    "  * [{}] {} may {} (since {})",
                    p.id, p.bearer, p.action, p.unlocked_on
                );
            }
        }
        out.push_str("\nTimeline Transitions:\n");
        for t in &self.transitions {
            let _ = writeln!(
                out,
                "  - [{}] ({:?}) `{}` ({}): {}",
                t.date, t.kind, t.clause_id, t.actor, t.detail
            );
        }
        out
    }
}

/// Static normative inconsistency detected by [`check_deontic_consistency`].
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DeonticConsistencyIssue {
    /// Issue category (`NormativeContradiction`, `ImpossibleDeadline`, `NonDerogableFloorConflict`).
    pub kind: String,
    /// Primary clause ID.
    pub clause_a: String,
    /// Optional conflicting counterparty clause ID.
    pub clause_b: Option<String>,
    /// Human-readable explanation.
    pub message: String,
}

/// Statically check a deontic contract (plus higher-authority `non_derogable` floors) for
/// normative contradictions (`must` vs `must_not`), impossible deadlines, and statutory conflicts.
pub fn check_deontic_consistency(
    program: &CheckedProgram,
    contract_name: &str,
) -> Result<Vec<DeonticConsistencyIssue>, EvalError> {
    let contract = program
        .find_deontic(contract_name)
        .ok_or_else(|| EvalError::Runtime(format!("unknown deontic contract `{contract_name}`")))?;

    let mut issues = Vec::new();
    let mut obligations: Vec<(String, String, String)> = Vec::new();
    let mut prohibitions: Vec<(String, String, String)> = Vec::new();
    let mut permissions: Vec<(String, String, String)> = Vec::new();
    let mut powers: Vec<(String, String, String)> = Vec::new();
    let mut immunities: Vec<(String, String, String)> = Vec::new();

    collect_clauses(
        &contract.decl.clauses,
        &mut obligations,
        &mut prohibitions,
        &mut permissions,
        &mut powers,
        &mut immunities,
        &mut issues,
    );

    // Check same-contract must vs must_not contradictions
    for (o_id, o_bearer, o_act) in &obligations {
        for (p_id, p_bearer, p_act) in &prohibitions {
            if o_bearer == p_bearer && o_act == p_act {
                issues.push(DeonticConsistencyIssue {
                    kind: "NormativeContradiction".to_string(),
                    clause_a: o_id.clone(),
                    clause_b: Some(p_id.clone()),
                    message: format!(
                        "bearer `{o_bearer}` is simultaneously required (`must {o_act}`) by `{o_id}` and prohibited (`must_not {p_act}`) by `{p_id}`"
                    ),
                });
            }
        }
    }

    // Check same-contract Hohfeldian power vs immunity contradictions
    for (pow_id, _, pow_act) in &powers {
        for (imm_id, imm_bearer, imm_act) in &immunities {
            if pow_act == imm_act {
                issues.push(DeonticConsistencyIssue {
                    kind: "HohfeldianContradiction".to_string(),
                    clause_a: pow_id.clone(),
                    clause_b: Some(imm_id.clone()),
                    message: format!(
                        "power `{pow_id}` (`delegates {pow_act}`) conflicts with immunity `{imm_id}` shielding `{imm_bearer}` (`immune_from {imm_act}`)"
                    ),
                });
            }
        }
    }

    // Check against higher-authority non-derogable statutory prohibitions and immunities
    for other in &program.deontics {
        if other.name == contract.name || !other.non_derogable {
            continue;
        }
        if other.authority.rank() <= contract.authority.rank() {
            continue;
        }
        for c in &other.decl.clauses {
            if c.kind == NormKind::Prohibition {
                for (id, _, act) in obligations
                    .iter()
                    .chain(permissions.iter())
                    .chain(powers.iter())
                {
                    if act == &c.action.name {
                        issues.push(DeonticConsistencyIssue {
                            kind: "NonDerogableFloorConflict".to_string(),
                            clause_a: id.clone(),
                            clause_b: Some(format!("{}.{}", other.name, c.id)),
                            message: format!(
                                "contract clause `{id}` conflicts with non-derogable statutory prohibition `{}` (`must_not {}`)",
                                c.id, c.action.name
                            ),
                        });
                    }
                }
            } else if c.kind == NormKind::Immunity {
                for (id, _, act) in powers
                    .iter()
                    .chain(obligations.iter())
                    .chain(permissions.iter())
                {
                    if act == &c.action.name {
                        issues.push(DeonticConsistencyIssue {
                            kind: "HohfeldianImmunityConflict".to_string(),
                            clause_a: id.clone(),
                            clause_b: Some(format!("{}.{}", other.name, c.id)),
                            message: format!(
                                "lower-authority clause `{id}` attempts `{act}`, violating higher-authority immunity `{}` (`immune_from {}`)",
                                c.id, c.action.name
                            ),
                        });
                    }
                }
            }
        }
    }

    Ok(issues)
}

fn collect_clauses(
    clauses: &[DeonticClause],
    obligations: &mut Vec<(String, String, String)>,
    prohibitions: &mut Vec<(String, String, String)>,
    permissions: &mut Vec<(String, String, String)>,
    powers: &mut Vec<(String, String, String)>,
    immunities: &mut Vec<(String, String, String)>,
    issues: &mut Vec<DeonticConsistencyIssue>,
) {
    for c in clauses {
        let bearer = expr_label(&c.bearer);
        let action = c.action.name.clone();
        if let Some(dl) = &c.deadline
            && let ExprKind::DurationLit { amount, .. } = dl.duration.kind
            && amount <= 0
        {
            issues.push(DeonticConsistencyIssue {
                kind: "ImpossibleDeadline".to_string(),
                clause_a: c.id.clone(),
                clause_b: None,
                message: format!(
                    "clause `{}` has non-positive deadline duration ({amount})",
                    c.id
                ),
            });
        }
        match c.kind {
            NormKind::Obligation => obligations.push((c.id.clone(), bearer, action)),
            NormKind::Prohibition => prohibitions.push((c.id.clone(), bearer, action)),
            NormKind::Permission => permissions.push((c.id.clone(), bearer, action)),
            NormKind::Power => powers.push((c.id.clone(), bearer, action)),
            NormKind::Immunity => immunities.push((c.id.clone(), bearer, action)),
        }
        if let Some(bh) = &c.on_breach {
            match bh.as_ref() {
                BreachHandler::Clause(sub) => collect_clauses(
                    std::slice::from_ref(sub.as_ref()),
                    obligations,
                    prohibitions,
                    permissions,
                    powers,
                    immunities,
                    issues,
                ),
                BreachHandler::Block(subs) => {
                    collect_clauses(
                        subs,
                        obligations,
                        prohibitions,
                        permissions,
                        powers,
                        immunities,
                        issues,
                    );
                }
                BreachHandler::Remedy(_) => {}
            }
        }
    }
}

/// Simulate an event-driven deontic contract over a dated event timeline through `horizon`.
pub fn simulate_deontic(
    program: &CheckedProgram,
    contract_name: &str,
    params: BTreeMap<String, EvalVal>,
    mut events: Vec<TimelineEvent>,
    horizon: DateValue,
    options: &EvalOptions,
) -> Result<DeonticSimulationResult, EvalError> {
    let contract = program
        .find_deontic(contract_name)
        .ok_or_else(|| EvalError::Runtime(format!("unknown deontic contract `{contract_name}`")))?;

    let mut env = BTreeMap::new();
    for p in &program.parties {
        env.insert(p.clone(), EvalVal::known(Value::Party(p.clone())));
    }
    for (k, v) in params {
        env.insert(k, v);
    }

    events.sort_by_key(|e| e.date);
    let start_date = events.first().map_or_else(default_today, |e| e.date);

    let mut active_obligations: Vec<ActiveObligation> = Vec::new();
    let mut active_prohibitions: Vec<ActiveProhibition> = Vec::new();
    let mut active_permissions: Vec<ActivePermission> = Vec::new();
    let mut triggered_clause_templates: Vec<(DeonticClause, String)> = Vec::new();
    let mut transitions: Vec<DeonticTransition> = Vec::new();
    let mut fulfilled_obligations: Vec<String> = Vec::new();
    let mut breaches: Vec<String> = Vec::new();
    let mut remedies_triggered: Vec<String> = Vec::new();

    // Load contract clauses
    load_deontic_clauses(
        contract,
        &env,
        start_date,
        &mut active_obligations,
        &mut active_prohibitions,
        &mut active_permissions,
        &mut triggered_clause_templates,
        &mut transitions,
    );

    // Automatically enforce active higher-authority non-derogable statutory prohibitions!
    for other in &program.deontics {
        if other.name == contract.name || !other.non_derogable {
            continue;
        }
        if other.authority.rank() <= contract.authority.rank() {
            continue;
        }
        if !is_active_at(&other.temporal, options.event_date, options.as_of) {
            continue;
        }
        for c in &other.decl.clauses {
            if c.kind == NormKind::Prohibition {
                let bearer = eval_party_expr(&c.bearer, &env);
                active_prohibitions.push(ActiveProhibition {
                    id: format!("{}.{}", other.name, c.id),
                    bearer,
                    action: c.action.name.clone(),
                    authority: other.authority.to_string(),
                    non_derogable: true,
                    source_contract: other.name.clone(),
                    on_breach: c.on_breach.as_deref().cloned(),
                });
            }
        }
    }

    // Process each chronological event
    for ev in &events {
        // First expire any deadlines strictly prior to `ev.date`
        expire_deadlines_up_to(
            program,
            ev.date,
            &env,
            &mut active_obligations,
            &mut active_prohibitions,
            &mut active_permissions,
            &mut breaches,
            &mut remedies_triggered,
            &mut transitions,
        );

        let actor_str = ev.actor.clone().unwrap_or_else(|| "*".to_string());

        // 1. Check triggered obligation templates (e.g., `MonthStart` triggers `pay_rent`)
        let mut newly_activated = Vec::new();
        for (clause, src_name) in &triggered_clause_templates {
            if let Some(dl) = &clause.deadline
                && dl.trigger_event == ev.action
            {
                let bearer = eval_party_expr(&clause.bearer, &env);
                let beneficiary = clause
                    .beneficiary
                    .as_ref()
                    .map(|b| eval_party_expr(b, &env));
                let due_by = compute_deadline(ev.date, dl, program);
                let required_amount = eval_first_amount(&clause.action.args, &env);
                transitions.push(DeonticTransition {
                    date: ev.date,
                    kind: TransitionKind::ObligationActivated,
                    clause_id: clause.id.clone(),
                    actor: bearer.clone(),
                    detail: format!(
                        "must {}{} by {} (triggered by {})",
                        clause.action.name,
                        required_amount
                            .map_or_else(String::new, |a| format!("({})", a.format_money("USD"))),
                        due_by,
                        ev.action
                    ),
                });
                newly_activated.push(ActiveObligation {
                    id: clause.id.clone(),
                    bearer,
                    beneficiary,
                    action: clause.action.name.clone(),
                    required_amount,
                    triggered_on: ev.date,
                    due_by: Some(due_by),
                    source_contract: src_name.clone(),
                    on_breach: clause.on_breach.as_deref().cloned(),
                });
            }
        }
        active_obligations.extend(newly_activated);

        // 2. Check prohibitions (including non-derogable statutory floors!)
        let mut violated_prohibs = Vec::new();
        for p in &active_prohibitions {
            let actor_matches =
                p.bearer == "*" || actor_str == "*" || p.bearer.eq_ignore_ascii_case(&actor_str);
            if actor_matches && p.action == ev.action {
                violated_prohibs.push(p.clone());
            }
        }
        for p in violated_prohibs {
            let breach_msg = format!(
                "{} violated {} prohibition `{}` (`must_not {}`) on {}",
                actor_str,
                if p.non_derogable {
                    format!("non-derogable {}", p.authority)
                } else {
                    p.authority.clone()
                },
                p.id,
                p.action,
                ev.date
            );
            breaches.push(breach_msg.clone());
            transitions.push(DeonticTransition {
                date: ev.date,
                kind: TransitionKind::ProhibitionViolated,
                clause_id: p.id.clone(),
                actor: actor_str.clone(),
                detail: breach_msg,
            });
            if let Some(handler) = &p.on_breach {
                fire_breach_handler(
                    program,
                    handler,
                    ev.date,
                    &p.source_contract,
                    &env,
                    &mut active_obligations,
                    &mut active_prohibitions,
                    &mut active_permissions,
                    &mut remedies_triggered,
                    &mut transitions,
                );
            }
        }

        // 3. Check fulfillment of active obligations
        let mut fulfilled_idx = None;
        for (idx, ob) in active_obligations.iter().enumerate() {
            let actor_matches = actor_str == "*" || ob.bearer.eq_ignore_ascii_case(&actor_str);
            let action_matches = ob.action == ev.action;
            let amount_ok = match (ob.required_amount, ev.amount) {
                (Some(req), Some(paid)) => paid >= req,
                (Some(_), None) => false,
                (None, _) => true,
            };
            let on_time = ob.due_by.is_none_or(|d| ev.date <= d);
            if actor_matches && action_matches && amount_ok && on_time {
                fulfilled_idx = Some(idx);
                break;
            }
        }
        if let Some(idx) = fulfilled_idx {
            let ob = active_obligations.remove(idx);
            fulfilled_obligations.push(ob.id.clone());
            transitions.push(DeonticTransition {
                date: ev.date,
                kind: TransitionKind::ObligationFulfilled,
                clause_id: ob.id,
                actor: ob.bearer,
                detail: format!("fulfilled `{}` on {}", ob.action, ev.date),
            });
        }

        // 4. Record exercised permissions
        for perm in &active_permissions {
            let actor_matches = actor_str == "*" || perm.bearer.eq_ignore_ascii_case(&actor_str);
            if actor_matches && perm.action == ev.action {
                transitions.push(DeonticTransition {
                    date: ev.date,
                    kind: TransitionKind::PermissionExercised,
                    clause_id: perm.id.clone(),
                    actor: perm.bearer.clone(),
                    detail: format!("exercised permission `{}` on {}", perm.action, ev.date),
                });
            }
        }
    }

    // Finally expire any remaining obligations whose deadline passed by `horizon`
    // (including cascading contrary-to-duty deadlines that also expire before `horizon`!)
    loop {
        let before = breaches.len();
        expire_deadlines_up_to(
            program,
            horizon,
            &env,
            &mut active_obligations,
            &mut active_prohibitions,
            &mut active_permissions,
            &mut breaches,
            &mut remedies_triggered,
            &mut transitions,
        );
        if breaches.len() == before {
            break;
        }
    }

    Ok(DeonticSimulationResult {
        contract: contract_name.to_string(),
        horizon,
        compliant: breaches.is_empty(),
        active_obligations,
        fulfilled_obligations,
        breaches,
        active_permissions,
        remedies_triggered,
        transitions,
    })
}

#[allow(clippy::too_many_arguments)]
fn load_deontic_clauses(
    contract: &CheckedDeontic,
    env: &BTreeMap<String, EvalVal>,
    start_date: DateValue,
    active_obligations: &mut Vec<ActiveObligation>,
    active_prohibitions: &mut Vec<ActiveProhibition>,
    active_permissions: &mut Vec<ActivePermission>,
    triggered_templates: &mut Vec<(DeonticClause, String)>,
    transitions: &mut Vec<DeonticTransition>,
) {
    for c in &contract.decl.clauses {
        let bearer = eval_party_expr(&c.bearer, env);
        let beneficiary = c.beneficiary.as_ref().map(|b| eval_party_expr(b, env));
        match c.kind {
            NormKind::Obligation => {
                if c.deadline.is_some() {
                    triggered_templates.push((c.clone(), contract.name.clone()));
                } else {
                    let required_amount = eval_first_amount(&c.action.args, env);
                    active_obligations.push(ActiveObligation {
                        id: c.id.clone(),
                        bearer: bearer.clone(),
                        beneficiary,
                        action: c.action.name.clone(),
                        required_amount,
                        triggered_on: start_date,
                        due_by: None,
                        source_contract: contract.name.clone(),
                        on_breach: c.on_breach.as_deref().cloned(),
                    });
                    transitions.push(DeonticTransition {
                        date: start_date,
                        kind: TransitionKind::ObligationActivated,
                        clause_id: c.id.clone(),
                        actor: bearer,
                        detail: format!("standing obligation `{}` active", c.action.name),
                    });
                }
            }
            NormKind::Prohibition | NormKind::Immunity => {
                active_prohibitions.push(ActiveProhibition {
                    id: c.id.clone(),
                    bearer,
                    action: c.action.name.clone(),
                    authority: contract.authority.to_string(),
                    non_derogable: contract.non_derogable,
                    source_contract: contract.name.clone(),
                    on_breach: c.on_breach.as_deref().cloned(),
                });
            }
            NormKind::Permission | NormKind::Power => {
                let kind_label = if c.kind == NormKind::Power {
                    "Hohfeldian power"
                } else {
                    "permission"
                };
                active_permissions.push(ActivePermission {
                    id: c.id.clone(),
                    bearer: bearer.clone(),
                    action: c.action.name.clone(),
                    unlocked_on: start_date,
                    source_contract: contract.name.clone(),
                });
                transitions.push(DeonticTransition {
                    date: start_date,
                    kind: TransitionKind::PermissionUnlocked,
                    clause_id: c.id.clone(),
                    actor: bearer,
                    detail: format!("{kind_label} `{}` active", c.action.name),
                });
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn expire_deadlines_up_to(
    program: &CheckedProgram,
    current_date: DateValue,
    env: &BTreeMap<String, EvalVal>,
    active_obligations: &mut Vec<ActiveObligation>,
    active_prohibitions: &mut Vec<ActiveProhibition>,
    active_permissions: &mut Vec<ActivePermission>,
    breaches: &mut Vec<String>,
    remedies_triggered: &mut Vec<String>,
    transitions: &mut Vec<DeonticTransition>,
) {
    let mut still_active = Vec::new();
    let mut expired = Vec::new();
    for ob in active_obligations.drain(..) {
        if ob.due_by.is_some_and(|due| current_date > due) {
            expired.push(ob);
        } else {
            still_active.push(ob);
        }
    }
    *active_obligations = still_active;
    expired.sort_by_key(|ob| ob.due_by);

    for ob in expired {
        let breach_date = ob.due_by.unwrap_or(current_date);
        let msg = format!(
            "{} breached obligation `{}` (failed `{}` by {})",
            ob.bearer, ob.id, ob.action, breach_date
        );
        breaches.push(msg.clone());
        transitions.push(DeonticTransition {
            date: breach_date,
            kind: TransitionKind::ObligationBreached,
            clause_id: ob.id.clone(),
            actor: ob.bearer.clone(),
            detail: msg,
        });
        if let Some(handler) = &ob.on_breach {
            fire_breach_handler(
                program,
                handler,
                breach_date,
                &ob.source_contract,
                env,
                active_obligations,
                active_prohibitions,
                active_permissions,
                remedies_triggered,
                transitions,
            );
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn fire_breach_handler(
    program: &CheckedProgram,
    handler: &BreachHandler,
    breach_date: DateValue,
    source_contract: &str,
    env: &BTreeMap<String, EvalVal>,
    active_obligations: &mut Vec<ActiveObligation>,
    active_prohibitions: &mut Vec<ActiveProhibition>,
    active_permissions: &mut Vec<ActivePermission>,
    remedies_triggered: &mut Vec<String>,
    transitions: &mut Vec<DeonticTransition>,
) {
    match handler {
        BreachHandler::Remedy(remedies) => {
            for r in remedies {
                let amount_str = eval_first_amount(&r.args, env)
                    .map_or_else(String::new, |a| format!("({})", a.format_money("USD")));
                let desc = format!("{}{}", r.name, amount_str);
                remedies_triggered.push(desc.clone());
                transitions.push(DeonticTransition {
                    date: breach_date,
                    kind: TransitionKind::RemedyTriggered,
                    clause_id: r.name.clone(),
                    actor: source_contract.to_string(),
                    detail: format!("contrary-to-duty remedy triggered: {desc}"),
                });
            }
        }
        BreachHandler::Clause(sub) => {
            activate_breach_clause(
                program,
                sub,
                breach_date,
                source_contract,
                env,
                active_obligations,
                active_prohibitions,
                active_permissions,
                transitions,
            );
        }
        BreachHandler::Block(subs) => {
            for sub in subs {
                activate_breach_clause(
                    program,
                    sub,
                    breach_date,
                    source_contract,
                    env,
                    active_obligations,
                    active_prohibitions,
                    active_permissions,
                    transitions,
                );
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn activate_breach_clause(
    program: &CheckedProgram,
    clause: &DeonticClause,
    breach_date: DateValue,
    source_contract: &str,
    env: &BTreeMap<String, EvalVal>,
    active_obligations: &mut Vec<ActiveObligation>,
    active_prohibitions: &mut Vec<ActiveProhibition>,
    active_permissions: &mut Vec<ActivePermission>,
    transitions: &mut Vec<DeonticTransition>,
) {
    let bearer = eval_party_expr(&clause.bearer, env);
    let beneficiary = clause.beneficiary.as_ref().map(|b| eval_party_expr(b, env));
    match clause.kind {
        NormKind::Obligation => {
            let due_by = clause
                .deadline
                .as_ref()
                .map(|dl| compute_deadline(breach_date, dl, program));
            let required_amount = eval_first_amount(&clause.action.args, env);
            transitions.push(DeonticTransition {
                date: breach_date,
                kind: TransitionKind::ObligationActivated,
                clause_id: clause.id.clone(),
                actor: bearer.clone(),
                detail: format!(
                    "contrary-to-duty obligation `{}` activated: must {}{}{}",
                    clause.id,
                    clause.action.name,
                    required_amount
                        .map_or_else(String::new, |a| format!("({})", a.format_money("USD"))),
                    due_by.map_or_else(String::new, |d| format!(" by {d}"))
                ),
            });
            active_obligations.push(ActiveObligation {
                id: clause.id.clone(),
                bearer,
                beneficiary,
                action: clause.action.name.clone(),
                required_amount,
                triggered_on: breach_date,
                due_by,
                source_contract: source_contract.to_string(),
                on_breach: clause.on_breach.as_deref().cloned(),
            });
        }
        NormKind::Permission | NormKind::Power => {
            let label = if clause.kind == NormKind::Power {
                "contrary-to-duty power"
            } else {
                "contrary-to-duty permission"
            };
            transitions.push(DeonticTransition {
                date: breach_date,
                kind: TransitionKind::PermissionUnlocked,
                clause_id: clause.id.clone(),
                actor: bearer.clone(),
                detail: format!(
                    "{label} `{}` unlocked: {} may {}",
                    clause.id, bearer, clause.action.name
                ),
            });
            active_permissions.push(ActivePermission {
                id: clause.id.clone(),
                bearer,
                action: clause.action.name.clone(),
                unlocked_on: breach_date,
                source_contract: source_contract.to_string(),
            });
        }
        NormKind::Prohibition | NormKind::Immunity => {
            active_prohibitions.push(ActiveProhibition {
                id: clause.id.clone(),
                bearer,
                action: clause.action.name.clone(),
                authority: "Contract".to_string(),
                non_derogable: false,
                source_contract: source_contract.to_string(),
                on_breach: clause.on_breach.as_deref().cloned(),
            });
        }
    }
}

fn eval_party_expr(expr: &Expr, env: &BTreeMap<String, EvalVal>) -> String {
    match &expr.kind {
        ExprKind::Ident(name) => match env.get(name) {
            Some(EvalVal::Known {
                value: Value::Party(p) | Value::String(p),
                ..
            }) => p.clone(),
            _ => name.clone(),
        },
        ExprKind::StringLit(s) => s.clone(),
        _ => "*".to_string(),
    }
}

fn expr_label(expr: &Expr) -> String {
    match &expr.kind {
        ExprKind::Ident(s) | ExprKind::StringLit(s) => s.clone(),
        _ => "*".to_string(),
    }
}

fn compute_deadline(trigger: DateValue, dl: &DeadlineSpec, program: &CheckedProgram) -> DateValue {
    if let Some(cal_name) = &dl.business_days_calendar {
        let n = match &dl.duration.kind {
            ExprKind::IntLit(v) => i64::try_from(*v).unwrap_or(i64::MAX),
            _ => 0,
        };
        if let Some(cal) = program.resolve_calendar(cal_name) {
            return add_business_days(trigger, n, &cal);
        }
        return add_duration(trigger, n, DurationUnit::Days);
    }
    let raw = match &dl.duration.kind {
        ExprKind::DurationLit { amount, unit } => {
            let days = i64::try_from(*amount).unwrap_or(i64::MAX);
            add_duration(trigger, days, *unit)
        }
        ExprKind::IntLit(days) => {
            let d = i64::try_from(*days).unwrap_or(i64::MAX);
            add_duration(trigger, d, DurationUnit::Days)
        }
        _ => trigger,
    };
    if let Some((dir, cal_name)) = &dl.rollover
        && let Some(cal) = program.resolve_calendar(cal_name)
    {
        return match dir {
            DeadlineRollover::NextBusinessDay => next_business_day(raw, &cal),
            DeadlineRollover::PrevBusinessDay => prev_business_day(raw, &cal),
        };
    }
    raw
}

fn eval_first_amount(args: &[Expr], env: &BTreeMap<String, EvalVal>) -> Option<ExactDecimal> {
    let first = args.first()?;
    eval_simple_amount(first, env)
}

fn eval_simple_amount(expr: &Expr, env: &BTreeMap<String, EvalVal>) -> Option<ExactDecimal> {
    match &expr.kind {
        ExprKind::MoneyLit { amount, .. } | ExprKind::DecimalLit(amount) => {
            ExactDecimal::parse(amount).ok()
        }
        ExprKind::PercentLit(s) => ExactDecimal::parse_percent(s).ok(),
        ExprKind::IntLit(i) => Some(ExactDecimal::from_int(*i)),
        ExprKind::Ident(name) => env.get(name).and_then(|v| match v {
            EvalVal::Known { value, .. } => value.as_numeric_decimal(),
            _ => None,
        }),
        ExprKind::Binary { op, left, right } => {
            let a = eval_simple_amount(left, env)?;
            let b = eval_simple_amount(right, env)?;
            match op {
                BinaryOp::Add => Some(a + b),
                BinaryOp::Sub => Some(a - b),
                BinaryOp::Mul => Some(a * b),
                BinaryOp::Div if b != ExactDecimal::ZERO => Some(a / b),
                _ => None,
            }
        }
        ExprKind::Call { callee, args } => {
            if let ExprKind::Ident(n) = &callee.kind
                && args.len() == 2
                && (n == "min" || n == "max")
            {
                let a = eval_simple_amount(&args[0], env)?;
                let b = eval_simple_amount(&args[1], env)?;
                return Some(if n == "min" { a.min(b) } else { a.max(b) });
            }
            None
        }
        _ => None,
    }
}

/// Helper to collect all unique action names referenced in a contract (used by SMT / audit).
pub fn collect_contract_actions(contract: &CheckedDeontic) -> BTreeSet<String> {
    fn visit(clauses: &[DeonticClause], out: &mut BTreeSet<String>) {
        for c in clauses {
            out.insert(c.action.name.clone());
            if let Some(bh) = &c.on_breach {
                match bh.as_ref() {
                    BreachHandler::Clause(s) => visit(std::slice::from_ref(s.as_ref()), out),
                    BreachHandler::Block(v) => visit(v, out),
                    BreachHandler::Remedy(rems) => {
                        for r in rems {
                            out.insert(r.name.clone());
                        }
                    }
                }
            }
        }
    }
    let mut set = BTreeSet::new();
    visit(&contract.decl.clauses, &mut set);
    set
}
