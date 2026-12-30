use crate::oracle::{OracleMap, validate_ruling_bounds};
use crate::trace::{ProofTrace, TraceKind};
use crate::value::{AdjudicationRequest, EvalVal, Value};
use juris_core::bitemporal::resolve_rule_family;
use juris_core::calendar::{
    add_business_days, business_days_between, day_of_week_iso, is_business_day, is_weekend,
    next_business_day, prev_business_day,
};
use juris_core::date::{add_duration, days_between, default_today, duration_to_hours};
use juris_core::decimal::ExactDecimal;
use juris_core::ir::{CheckedHolding, CheckedInterpretation, CheckedProgram, CheckedRule};
use juris_core::precedent::resolve_binding_holding_for_court;
use juris_core::types::Ty;
use juris_syntax::ast::{
    BinaryOp, Block, DateValue, DiscretionaryExpr, DurationUnit, EvidenceStandard, Expr, ExprKind,
    FixpointSpec, Pattern, PhysicalUnit, Stmt, TypeExpr, UnaryOp,
};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use thiserror::Error;

/// Runtime evaluation error produced by `juris-eval`.
#[derive(Debug, Error, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum EvalError {
    /// No active rule matched `(rule, event_date, as_of)`.
    #[error("no active rule `{rule}` at event_date={event_date}, as_of={as_of}")]
    NoActiveRule {
        /// Rule name invoked.
        rule: String,
        /// Event/valid date queried.
        event_date: DateValue,
        /// Enactment/knowledge snapshot date queried.
        as_of: DateValue,
    },
    /// Multiple same-tier rules conflicted without an explicit override or priority.
    #[error("unresolved rule conflict for `{rule}`: competing rules {competing:?}")]
    RuleConflict {
        /// Target rule family name.
        rule: String,
        /// Names of the competing rules.
        competing: Vec<String>,
    },
    /// A supplied judicial/agency Oracle ruling violated the statutory return-type bounds.
    #[error("oracle ruling out of statutory bounds: {0}")]
    OracleBoundsViolation(String),
    /// An in-file `test` assertion failed.
    #[error("assertion failed: {0}")]
    AssertionFailed(String),
    /// Generic runtime evaluation failure.
    #[error("runtime error: {0}")]
    Runtime(String),
}

/// Bitemporal dates and optional judicial/agency Oracles controlling rule evaluation.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EvalOptions {
    /// Event/valid date of the facts being evaluated.
    pub event_date: DateValue,
    /// Enactment/knowledge date of the governing law snapshot.
    pub as_of: DateValue,
    /// Pluggable Oracle rulings for `discretionary` blocks.
    pub oracles: OracleMap,
    /// Optional forum court (e.g. `"SupremeCourt"`, `"CA2"`, `"CA9"`, `"SDNY"`) enabling
    /// automatic binding-precedent resolution of `discretionary` blocks via live `GoodLaw` holdings.
    #[serde(default)]
    pub court: Option<String>,
}

impl Default for EvalOptions {
    fn default() -> Self {
        let today = default_today();
        Self {
            event_date: today,
            as_of: today,
            oracles: OracleMap::new(),
            court: None,
        }
    }
}

/// Result of evaluating a rule together with its auditable [`ProofTrace`].
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EvalOutput {
    /// Final 3-valued, evidence-carrying, discretion-aware result.
    pub result: EvalVal,
    /// Auditable statutory citation and reasoning trace.
    pub trace: ProofTrace,
}

/// Execution report for a single in-file `test "..." { ... }` block.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TestReport {
    /// Test case name.
    pub name: String,
    /// `true` if all assertions succeeded.
    pub passed: bool,
    /// Failure message if `passed == false`.
    pub error: Option<String>,
    /// Execution trace captured during the test.
    pub trace: ProofTrace,
}

/// Evaluate a named rule with typed arguments under bitemporal `(event_date, as_of)` and optional Oracles.
pub fn eval_rule(
    program: &CheckedProgram,
    rule_name: &str,
    args: Vec<EvalVal>,
    options: EvalOptions,
) -> Result<EvalOutput, EvalError> {
    let mut evaluator = Evaluator::new(program, options);
    let result = evaluator.call_rule(rule_name, args)?;
    Ok(EvalOutput {
        result,
        trace: evaluator.trace,
    })
}

/// Evaluate a named rule from a JSON map of parameter name -> JSON value.
pub fn eval_rule_from_json(
    program: &CheckedProgram,
    rule_name: &str,
    inputs: &serde_json::Map<String, serde_json::Value>,
    options: EvalOptions,
) -> Result<EvalOutput, EvalError> {
    let resolved = resolve_rule_family(program, rule_name, options.event_date, options.as_of);
    let param_types: &[(String, Ty)] = if let Some(&idx) = resolved.winners.first() {
        &program.rules[idx].param_types
    } else if let Some(r) = program.rules.iter().find(|r| r.name == rule_name) {
        &r.param_types
    } else if let Some(h) = program
        .find_holding(rule_name)
        .filter(|h| h.decl.body.is_some())
    {
        &h.param_types
    } else if let Some(interp) = program.find_interpretation(rule_name) {
        &interp.param_types
    } else {
        return Err(EvalError::NoActiveRule {
            rule: rule_name.to_string(),
            event_date: options.event_date,
            as_of: options.as_of,
        });
    };

    let mut args = Vec::with_capacity(param_types.len());
    for (pname, pty) in param_types {
        let val = match inputs.get(pname) {
            Some(j) => {
                Value::from_json_with_program(program, j, pty, pname).map_err(EvalError::Runtime)?
            }
            None => EvalVal::unknown_fact(pname.clone()),
        };
        args.push(val);
    }
    eval_rule(program, rule_name, args, options)
}

/// Execute all in-file `test "..." { ... }` blocks.
pub fn run_tests(program: &CheckedProgram) -> Vec<TestReport> {
    let mut reports = Vec::new();
    for test in &program.tests {
        let mut evaluator = Evaluator::new(program, EvalOptions::default());
        let mut env = BTreeMap::new();
        for p in &program.parties {
            env.insert(p.clone(), EvalVal::known(Value::Party(p.clone())));
        }
        match evaluator.eval_block(&test.body, &env) {
            Ok(_) => reports.push(TestReport {
                name: test.name.clone(),
                passed: true,
                error: None,
                trace: evaluator.trace,
            }),
            Err(e) => reports.push(TestReport {
                name: test.name.clone(),
                passed: false,
                error: Some(e.to_string()),
                trace: evaluator.trace,
            }),
        }
    }
    reports
}

enum ControlFlow {
    Value(EvalVal),
    Return(EvalVal),
}

struct FixpointFrame {
    target_rule: String,
    prev_table: BTreeMap<String, EvalVal>,
    discovered: BTreeMap<String, Vec<EvalVal>>,
}

struct Evaluator<'a> {
    program: &'a CheckedProgram,
    options: EvalOptions,
    trace: ProofTrace,
    depth: usize,
    fixpoint: Option<FixpointFrame>,
    type_scopes: Vec<BTreeMap<String, Ty>>,
}

impl<'a> Evaluator<'a> {
    fn new(program: &'a CheckedProgram, options: EvalOptions) -> Self {
        Self {
            program,
            options,
            trace: ProofTrace::default(),
            depth: 0,
            fixpoint: None,
            type_scopes: Vec::new(),
        }
    }

    fn lookup_var_ty(&self, name: &str) -> Option<&Ty> {
        for scope in self.type_scopes.iter().rev() {
            if let Some(ty) = scope.get(name) {
                return Some(ty);
            }
        }
        None
    }

    fn infer_expr_ty(&self, expr: &Expr) -> Ty {
        match &expr.kind {
            ExprKind::BoolLit(_)
            | ExprKind::Unary {
                op: UnaryOp::Not, ..
            }
            | ExprKind::InList { .. } => Ty::Bool,
            ExprKind::IntLit(_) => Ty::Int,
            ExprKind::DecimalLit(_) => Ty::Decimal,
            ExprKind::PercentLit(_) => Ty::Percent,
            ExprKind::MoneyLit { currency, .. } => Ty::Money(currency.clone()),
            ExprKind::PhysicalLit { unit, .. } => Ty::Physical(*unit),
            ExprKind::DateLit(_) => Ty::Date,
            ExprKind::DurationLit { .. } => Ty::Duration,
            ExprKind::StringLit(_) => Ty::String,
            ExprKind::StructLit { name, .. } => Ty::Struct(name.clone()),
            ExprKind::Ident(n) => self.lookup_var_ty(n).cloned().unwrap_or(Ty::Any),
            ExprKind::Path(segs)
                if segs.len() == 2 && self.program.enums.contains_key(&segs[0]) =>
            {
                Ty::Enum(segs[0].clone())
            }
            ExprKind::FieldAccess { target, field } => {
                if let Ty::Struct(sname) = self.infer_expr_ty(target).base_type()
                    && let Some(sinfo) = self.program.structs.get(sname)
                    && let Some((_, fty)) = sinfo.fields.iter().find(|(f, _)| f == field)
                {
                    return fty.base_type().clone();
                }
                for sinfo in self.program.structs.values() {
                    if let Some((_, fty)) = sinfo.fields.iter().find(|(f, _)| f == field) {
                        return fty.base_type().clone();
                    }
                }
                Ty::Any
            }
            ExprKind::Index { target, .. } => match self.infer_expr_ty(target).base_type() {
                Ty::List(el) => (**el).clone(),
                Ty::Map(_, val) => (**val).clone(),
                _ => Ty::Any,
            },
            ExprKind::ListLit(elems) => Ty::List(Box::new(
                elems
                    .first()
                    .map_or(Ty::Any, |first| self.infer_expr_ty(first)),
            )),
            ExprKind::MapLit(entries) => {
                let (k, v) = entries.first().map_or((Ty::Any, Ty::Any), |(ke, ve)| {
                    (self.infer_expr_ty(ke), self.infer_expr_ty(ve))
                });
                Ty::Map(Box::new(k), Box::new(v))
            }
            ExprKind::Unary {
                op: UnaryOp::Neg,
                expr: inner,
            } => self.infer_expr_ty(inner),
            ExprKind::Binary { op, left, right } => match op {
                BinaryOp::Eq
                | BinaryOp::Ne
                | BinaryOp::Lt
                | BinaryOp::Le
                | BinaryOp::Gt
                | BinaryOp::Ge
                | BinaryOp::And
                | BinaryOp::Or => Ty::Bool,
                BinaryOp::Mul => {
                    let lt = self.infer_expr_ty(left);
                    let rt = self.infer_expr_ty(right);
                    if matches!(lt.base_type(), Ty::Money(_) | Ty::Physical(_)) {
                        lt
                    } else if matches!(rt.base_type(), Ty::Money(_) | Ty::Physical(_)) {
                        rt
                    } else if lt != Ty::Any {
                        lt
                    } else {
                        rt
                    }
                }
                _ => {
                    let lt = self.infer_expr_ty(left);
                    if lt == Ty::Any {
                        self.infer_expr_ty(right)
                    } else {
                        lt
                    }
                }
            },
            ExprKind::If {
                then_branch,
                else_branch,
                ..
            } => {
                let tt = then_branch
                    .tail
                    .as_deref()
                    .map_or(Ty::Any, |t| self.infer_expr_ty(t));
                if tt == Ty::Any {
                    else_branch
                        .as_deref()
                        .map_or(Ty::Any, |e| self.infer_expr_ty(e))
                } else {
                    tt
                }
            }
            ExprKind::Block(b) => b.tail.as_deref().map_or(Ty::Any, |t| self.infer_expr_ty(t)),
            ExprKind::Call { callee, args } => match &callee.kind {
                ExprKind::Path(segs)
                    if segs.len() == 2 && self.program.enums.contains_key(&segs[0]) =>
                {
                    Ty::Enum(segs[0].clone())
                }
                ExprKind::Ident(n) => match n.as_str() {
                    "len" | "days_between" | "day_of_week" | "business_days_between" => Ty::Int,
                    "contains_key" | "any" | "all" | "is_weekend" | "is_business_day" => Ty::Bool,
                    "next_business_day" | "prev_business_day" | "add_business_days" => Ty::Date,
                    "filter" | "min" | "max" | "clamp" | "abs" | "floor_dollars"
                    | "ceil_dollars" | "round_half_up" | "evidence" => {
                        args.first().map_or(Ty::Any, |a| self.infer_expr_ty(a))
                    }
                    "get_or" => args.get(2).map_or(Ty::Any, |a| self.infer_expr_ty(a)),
                    "fold" => args.get(1).map_or(Ty::Any, |a| self.infer_expr_ty(a)),
                    _ => self
                        .program
                        .rules
                        .iter()
                        .find(|r| r.name == *n)
                        .map(|r| r.return_type.base_type().clone())
                        .or_else(|| {
                            self.program
                                .find_holding(n)
                                .and_then(|h| h.return_type.as_ref())
                                .map(|t| t.base_type().clone())
                        })
                        .or_else(|| {
                            self.program
                                .find_interpretation(n)
                                .map(|i| i.return_type.base_type().clone())
                        })
                        .unwrap_or(Ty::Any),
                },
                _ => Ty::Any,
            },
            _ => Ty::Any,
        }
    }

    fn call_rule(&mut self, rule_name: &str, args: Vec<EvalVal>) -> Result<EvalVal, EvalError> {
        if let Some(frame) = &mut self.fixpoint
            && frame.target_rule == rule_name
        {
            let key = make_call_key(rule_name, &args);
            frame.discovered.entry(key.clone()).or_insert(args);
            if let Some(prev) = frame.prev_table.get(&key) {
                return Ok(prev.clone());
            }
            let zero = self
                .program
                .rules
                .iter()
                .find(|r| r.name == rule_name)
                .map_or(Value::Int(0), |r| Value::zero_for_ty(&r.return_type));
            return Ok(EvalVal::known(zero));
        }

        let resolution = resolve_rule_family(
            self.program,
            rule_name,
            self.options.event_date,
            self.options.as_of,
        );

        for sup in &resolution.superseded {
            self.trace.push(
                self.depth,
                TraceKind::RuleResolved,
                &sup.rule_name,
                self.program.rules[sup.rule_index].decl.cite.clone(),
                format!("superseded by `{}` ({})", sup.superseded_by, sup.reason),
            );
        }

        // Evaluate grandfather_if predicates before accepting amendments or repeals
        let mut selected_indices = resolution.winners.clone();
        for gf in &resolution.grandfather_candidates {
            let orig = &self.program.rules[gf.original_index];
            let pred_opt = if let Some(sup_idx) = gf.superseding_index {
                self.program.rules[sup_idx].decl.grandfather_if.as_ref()
            } else if let Some(rep_idx) = gf.repeal_index {
                self.program.repeals[rep_idx].decl.grandfather_if.as_ref()
            } else {
                None
            };

            if let Some(pred) = pred_opt {
                let mut gf_env = self.bind_params(orig, &args);
                let cond_val = self.eval_expr(pred, &mut gf_env)?;
                if matches!(
                    cond_val,
                    EvalVal::Known {
                        value: Value::Bool(true),
                        ..
                    }
                ) {
                    self.trace.push(
                        self.depth,
                        TraceKind::Grandfathered,
                        &orig.name,
                        orig.decl.cite.clone(),
                        "grandfather_if matched -> preserving original pre-amendment/pre-repeal rule",
                    );
                    if let Some(sup_idx) = gf.superseding_index {
                        selected_indices.retain(|&i| i != sup_idx);
                    }
                    if !selected_indices.contains(&gf.original_index) {
                        selected_indices.push(gf.original_index);
                    }
                }
            }
        }

        if selected_indices.is_empty() {
            if let Some(holding) = self
                .program
                .find_holding(rule_name)
                .filter(|h| h.decl.body.is_some())
            {
                return self.eval_holding(holding, &args);
            }
            if let Some(interp) = self.program.find_interpretation(rule_name) {
                return self.eval_interpretation(interp, &args);
            }
            return Err(EvalError::NoActiveRule {
                rule: rule_name.to_string(),
                event_date: self.options.event_date,
                as_of: self.options.as_of,
            });
        }
        if selected_indices.len() > 1 {
            let competing: Vec<String> = selected_indices
                .iter()
                .map(|&i| self.program.rules[i].name.clone())
                .collect();
            self.trace.push(
                self.depth,
                TraceKind::Conflict,
                rule_name,
                None,
                format!("unresolved same-tier rule conflict: {competing:?}"),
            );
            return Err(EvalError::RuleConflict {
                rule: rule_name.to_string(),
                competing,
            });
        }

        let rule = &self.program.rules[selected_indices[0]];

        // If this is a `fixpoint` rule, run bounded monotonic Jacobi fixed-point iteration!
        if rule.decl.is_fixpoint && self.fixpoint.is_none() {
            return self.eval_fixpoint(rule, args);
        }

        self.eval_single_rule(rule, &args)
    }

    fn eval_holding(
        &mut self,
        holding: &CheckedHolding,
        args: &[EvalVal],
    ) -> Result<EvalVal, EvalError> {
        let Some(body) = &holding.decl.body else {
            return Err(EvalError::Runtime(format!(
                "holding `{}` has no executable body",
                holding.name
            )));
        };
        let mut env = BTreeMap::new();
        for p in &self.program.parties {
            env.insert(p.clone(), EvalVal::known(Value::Party(p.clone())));
        }
        for ((pname, _), arg) in holding.param_types.iter().zip(args.iter()) {
            env.insert(pname.clone(), arg.clone());
        }
        let mut tscope = BTreeMap::new();
        for (pname, pty) in &holding.param_types {
            tscope.insert(pname.clone(), pty.base_type().clone());
        }
        self.type_scopes.push(tscope);
        self.depth += 1;
        let flow = self.eval_block(body, &env);
        self.depth = self.depth.saturating_sub(1);
        self.type_scopes.pop();
        let result = match flow? {
            ControlFlow::Value(v) | ControlFlow::Return(v) => v,
        };
        Ok(result)
    }

    fn eval_interpretation(
        &mut self,
        interp: &CheckedInterpretation,
        args: &[EvalVal],
    ) -> Result<EvalVal, EvalError> {
        let mut env = BTreeMap::new();
        for p in &self.program.parties {
            env.insert(p.clone(), EvalVal::known(Value::Party(p.clone())));
        }
        for ((pname, _), arg) in interp.param_types.iter().zip(args.iter()) {
            env.insert(pname.clone(), arg.clone());
        }
        let mut tscope = BTreeMap::new();
        for (pname, pty) in &interp.param_types {
            tscope.insert(pname.clone(), pty.base_type().clone());
        }
        self.type_scopes.push(tscope);
        self.depth += 1;
        let flow = self.eval_block(&interp.decl.body, &env);
        self.depth = self.depth.saturating_sub(1);
        self.type_scopes.pop();
        let result = match flow? {
            ControlFlow::Value(v) | ControlFlow::Return(v) => v,
        };
        Ok(result)
    }

    fn eval_single_rule(
        &mut self,
        rule: &CheckedRule,
        args: &[EvalVal],
    ) -> Result<EvalVal, EvalError> {
        self.trace.push(
            self.depth,
            TraceKind::RuleEntered,
            &rule.name,
            rule.decl.cite.clone(),
            format!(
                "authority: {}, domain: {}, event_date: {}, as_of: {}",
                rule.authority, rule.domain, self.options.event_date, self.options.as_of
            ),
        );

        let env = self.bind_params(rule, args);
        let mut tscope = BTreeMap::new();
        for (pname, pty) in &rule.param_types {
            tscope.insert(pname.clone(), pty.base_type().clone());
        }
        self.type_scopes.push(tscope);
        self.depth += 1;
        let flow = self.eval_block(&rule.decl.body, &env);
        self.depth = self.depth.saturating_sub(1);
        self.type_scopes.pop();
        let flow = flow?;

        let result = match flow {
            ControlFlow::Value(v) | ControlFlow::Return(v) => v,
        };
        if let EvalVal::Unknown { missing_facts } = &result {
            self.trace.push(
                self.depth,
                TraceKind::MissingFacts,
                &rule.name,
                rule.decl.cite.clone(),
                format!("indeterminate; missing facts: {missing_facts:?}"),
            );
        }
        Ok(result)
    }

    fn eval_fixpoint(
        &mut self,
        rule: &CheckedRule,
        root_args: Vec<EvalVal>,
    ) -> Result<EvalVal, EvalError> {
        let spec = rule.decl.fixpoint.clone().unwrap_or_else(|| FixpointSpec {
            max_iters: 100,
            tolerance: Some("0.0001".to_string()),
        });
        let tol = spec
            .tolerance
            .as_deref()
            .and_then(|s| ExactDecimal::parse(s).ok())
            .unwrap_or_else(|| ExactDecimal::from_raw(100)); // 0.0001
        let zero = EvalVal::known(Value::zero_for_ty(&rule.return_type));
        let root_key = make_call_key(&rule.name, &root_args);

        let mut prev_table: BTreeMap<String, EvalVal> = BTreeMap::new();
        let mut all_keys: BTreeMap<String, Vec<EvalVal>> = BTreeMap::new();
        prev_table.insert(root_key.clone(), zero.clone());
        all_keys.insert(root_key.clone(), root_args);

        let mut iters_used = 0usize;
        let mut converged = false;

        for iter in 1..=spec.max_iters {
            iters_used = iter;
            let mut next_table: BTreeMap<String, EvalVal> = BTreeMap::new();
            let mut discovered_this_pass: BTreeMap<String, Vec<EvalVal>> = BTreeMap::new();

            // Evaluate all currently known keys using `prev_table` for recursive lookups
            let keys_snapshot: Vec<(String, Vec<EvalVal>)> = all_keys
                .iter()
                .map(|(k, v)| (k.clone(), v.clone()))
                .collect();

            for (key, args) in keys_snapshot {
                self.fixpoint = Some(FixpointFrame {
                    target_rule: rule.name.clone(),
                    prev_table: prev_table.clone(),
                    discovered: BTreeMap::new(),
                });
                let env = self.bind_params(rule, &args);
                let mut tscope = BTreeMap::new();
                for (pname, pty) in &rule.param_types {
                    tscope.insert(pname.clone(), pty.base_type().clone());
                }
                self.type_scopes.push(tscope);
                let flow = self.eval_block(&rule.decl.body, &env);
                self.type_scopes.pop();
                if let Some(frame) = self.fixpoint.take() {
                    for (dk, dv) in frame.discovered {
                        discovered_this_pass.entry(dk).or_insert(dv);
                    }
                }
                let val = match flow? {
                    ControlFlow::Value(v) | ControlFlow::Return(v) => v,
                };
                next_table.insert(key, val);
            }

            let mut found_new_keys = false;
            for (dk, dv) in discovered_this_pass {
                if !all_keys.contains_key(&dk) {
                    all_keys.insert(dk.clone(), dv);
                    prev_table.entry(dk).or_insert_with(|| zero.clone());
                    found_new_keys = true;
                }
            }

            if !found_new_keys && iter > 1 {
                let all_within =
                    next_table
                        .iter()
                        .all(|(k, next_v)| match (prev_table.get(k), next_v) {
                            (
                                Some(EvalVal::Known { value: a, .. }),
                                EvalVal::Known { value: b, .. },
                            ) => a.diff_within(b, tol),
                            (Some(a), b) => a == b,
                            _ => false,
                        });
                prev_table = next_table;
                if all_within {
                    converged = true;
                    break;
                }
            } else {
                for (k, v) in next_table {
                    prev_table.insert(k, v);
                }
            }
        }

        let final_val = prev_table.get(&root_key).cloned().unwrap_or(zero);
        self.trace.push(
            self.depth,
            TraceKind::FixpointConverged,
            &rule.name,
            rule.decl.cite.clone(),
            format!(
                "{} in {iters_used} iteration(s) across {} reachable state(s) -> {final_val}",
                if converged {
                    "converged"
                } else {
                    "reached max_iters"
                },
                all_keys.len()
            ),
        );
        Ok(final_val)
    }

    fn bind_params(&self, rule: &CheckedRule, args: &[EvalVal]) -> BTreeMap<String, EvalVal> {
        let mut env = BTreeMap::new();
        for p in &self.program.parties {
            env.insert(p.clone(), EvalVal::known(Value::Party(p.clone())));
        }
        for ((pname, _), arg) in rule.param_types.iter().zip(args.iter()) {
            env.insert(pname.clone(), arg.clone());
        }
        env
    }

    fn eval_block(
        &mut self,
        block: &Block,
        env: &BTreeMap<String, EvalVal>,
    ) -> Result<ControlFlow, EvalError> {
        self.type_scopes.push(BTreeMap::new());
        let res = self.eval_block_inner(block, env);
        self.type_scopes.pop();
        res
    }

    fn eval_block_inner(
        &mut self,
        block: &Block,
        env: &BTreeMap<String, EvalVal>,
    ) -> Result<ControlFlow, EvalError> {
        let mut local = env.clone();
        let mut last = EvalVal::known(Value::Unit);

        for stmt in &block.stmts {
            match stmt {
                Stmt::Let { name, value, .. } => {
                    let inferred_ty = self.infer_expr_ty(value);
                    let v = match self.eval_expr_cf(value, &mut local)? {
                        ControlFlow::Return(rv) => return Ok(ControlFlow::Return(rv)),
                        ControlFlow::Value(v) => v,
                    };
                    if let EvalVal::NeedsAdjudication(_) = &v {
                        return Ok(ControlFlow::Return(v));
                    }
                    if let Some(top) = self.type_scopes.last_mut() {
                        top.insert(name.clone(), inferred_ty);
                    }
                    local.insert(name.clone(), v);
                }
                Stmt::Require {
                    cond, else_expr, ..
                } => {
                    let cv = self.eval_expr(cond, &mut local)?;
                    match cv {
                        EvalVal::Known {
                            value: Value::Bool(true),
                            ..
                        } => {}
                        EvalVal::Known {
                            value: Value::Bool(false),
                            ..
                        } => {
                            let ev = self.eval_expr(else_expr, &mut local)?;
                            return Ok(ControlFlow::Return(ev));
                        }
                        EvalVal::Unknown { missing_facts } => {
                            return Ok(ControlFlow::Return(EvalVal::Unknown { missing_facts }));
                        }
                        EvalVal::NeedsAdjudication(req) => {
                            return Ok(ControlFlow::Return(EvalVal::NeedsAdjudication(req)));
                        }
                        other @ EvalVal::Known { .. } => {
                            return Err(EvalError::Runtime(format!(
                                "`require` condition evaluated to non-Bool: {other}"
                            )));
                        }
                    }
                }
                Stmt::Return { value, .. } => {
                    let v = self.eval_expr(value, &mut local)?;
                    return Ok(ControlFlow::Return(v));
                }
                Stmt::Expr { expr, .. } => match self.eval_expr_cf(expr, &mut local)? {
                    ControlFlow::Return(rv) => return Ok(ControlFlow::Return(rv)),
                    ControlFlow::Value(v) => {
                        if let EvalVal::NeedsAdjudication(_) = &v {
                            return Ok(ControlFlow::Return(v));
                        }
                        last = v;
                    }
                },
            }
        }

        block
            .tail
            .as_ref()
            .map_or(Ok(ControlFlow::Value(last)), |tail| {
                self.eval_expr_cf(tail, &mut local)
            })
    }

    fn eval_expr_cf(
        &mut self,
        expr: &Expr,
        env: &mut BTreeMap<String, EvalVal>,
    ) -> Result<ControlFlow, EvalError> {
        match &expr.kind {
            ExprKind::If {
                cond,
                then_branch,
                else_branch,
            } => {
                let cv = self.eval_expr(cond, env)?;
                match cv {
                    EvalVal::Known {
                        value: Value::Bool(true),
                        evidence: cond_ev,
                    } => match self.eval_block(then_branch, env)? {
                        ControlFlow::Return(v) => {
                            Ok(ControlFlow::Return(weaken_evidence(v, cond_ev)))
                        }
                        ControlFlow::Value(v) => {
                            Ok(ControlFlow::Value(weaken_evidence(v, cond_ev)))
                        }
                    },
                    EvalVal::Known {
                        value: Value::Bool(false),
                        evidence: cond_ev,
                    } => {
                        if let Some(eb) = else_branch {
                            match self.eval_expr_cf(eb, env)? {
                                ControlFlow::Return(v) => {
                                    Ok(ControlFlow::Return(weaken_evidence(v, cond_ev)))
                                }
                                ControlFlow::Value(v) => {
                                    Ok(ControlFlow::Value(weaken_evidence(v, cond_ev)))
                                }
                            }
                        } else {
                            Ok(ControlFlow::Value(EvalVal::known(Value::Unit)))
                        }
                    }
                    EvalVal::Unknown { missing_facts } => {
                        // Kleene branch equivalence check: if both branches produce the exact same
                        // Known value regardless of the unknown condition, the condition is irrelevant.
                        if let Some(eb) = else_branch {
                            let saved_trace = self.trace.clone();
                            let t_res = self.eval_block(then_branch, env);
                            let e_res = self.eval_expr_cf(eb, env);
                            self.trace = saved_trace;
                            if let (Ok(t_cf), Ok(e_cf)) = (t_res, e_res) {
                                let (then_returned, tv) = match t_cf {
                                    ControlFlow::Return(v) => (true, v),
                                    ControlFlow::Value(v) => (false, v),
                                };
                                let (else_returned, ev) = match e_cf {
                                    ControlFlow::Return(v) => (true, v),
                                    ControlFlow::Value(v) => (false, v),
                                };
                                if tv.is_known() && tv == ev && then_returned == else_returned {
                                    return Ok(if then_returned {
                                        ControlFlow::Return(tv)
                                    } else {
                                        ControlFlow::Value(tv)
                                    });
                                }
                            }
                        }
                        if expr_has_return(expr) {
                            Ok(ControlFlow::Return(EvalVal::Unknown { missing_facts }))
                        } else {
                            Ok(ControlFlow::Value(EvalVal::Unknown { missing_facts }))
                        }
                    }
                    EvalVal::NeedsAdjudication(req) => {
                        Ok(ControlFlow::Return(EvalVal::NeedsAdjudication(req)))
                    }
                    other @ EvalVal::Known { .. } => Err(EvalError::Runtime(format!(
                        "`if` condition must be Bool, got {other}"
                    ))),
                }
            }
            ExprKind::Match { scrutinee, arms } => {
                let sv = self.eval_expr(scrutinee, env)?;
                match sv {
                    EvalVal::Unknown { missing_facts } => {
                        if expr_has_return(expr) {
                            Ok(ControlFlow::Return(EvalVal::Unknown { missing_facts }))
                        } else {
                            Ok(ControlFlow::Value(EvalVal::Unknown { missing_facts }))
                        }
                    }
                    EvalVal::NeedsAdjudication(req) => {
                        Ok(ControlFlow::Return(EvalVal::NeedsAdjudication(req)))
                    }
                    EvalVal::Known { value, evidence } => {
                        for arm in arms {
                            let mut arm_env = env.clone();
                            if pattern_matches(&arm.pattern, &value, evidence, &mut arm_env) {
                                return match self.eval_expr_cf(&arm.body, &mut arm_env)? {
                                    ControlFlow::Return(v) => {
                                        Ok(ControlFlow::Return(weaken_evidence(v, evidence)))
                                    }
                                    ControlFlow::Value(v) => {
                                        Ok(ControlFlow::Value(weaken_evidence(v, evidence)))
                                    }
                                };
                            }
                        }
                        Err(EvalError::Runtime(format!(
                            "non-exhaustive match for value {value}"
                        )))
                    }
                }
            }
            ExprKind::Block(b) => self.eval_block(b, env),
            _ => self.eval_expr(expr, env).map(ControlFlow::Value),
        }
    }

    fn eval_expr(
        &mut self,
        expr: &Expr,
        env: &mut BTreeMap<String, EvalVal>,
    ) -> Result<EvalVal, EvalError> {
        match &expr.kind {
            ExprKind::IntLit(v) => Ok(EvalVal::known(Value::Int(*v))),
            ExprKind::DecimalLit(s) => Ok(EvalVal::known(Value::Decimal(
                ExactDecimal::parse(s).map_err(EvalError::Runtime)?,
            ))),
            ExprKind::MoneyLit { currency, amount } => Ok(EvalVal::known(Value::Money {
                currency: currency.clone(),
                amount: ExactDecimal::parse(amount).map_err(EvalError::Runtime)?,
            })),
            ExprKind::PercentLit(s) => Ok(EvalVal::known(Value::Percent(
                ExactDecimal::parse_percent(s).map_err(EvalError::Runtime)?,
            ))),
            ExprKind::DateLit(d) => Ok(EvalVal::known(Value::Date(*d))),
            ExprKind::DurationLit { amount, unit } => Ok(EvalVal::known(Value::Duration {
                amount: *amount,
                unit: *unit,
            })),
            ExprKind::PhysicalLit { amount, unit } => Ok(EvalVal::known(Value::Physical {
                amount: ExactDecimal::parse(amount).map_err(EvalError::Runtime)?,
                unit: *unit,
            })),
            ExprKind::BoolLit(b) => Ok(EvalVal::known(Value::Bool(*b))),
            ExprKind::UnknownLit => Ok(EvalVal::unknown_fact("literal_unknown")),
            ExprKind::StringLit(s) => Ok(EvalVal::known(Value::String(s.clone()))),
            ExprKind::Ident(name) => {
                if let Some(v) = env.get(name) {
                    Ok(v.clone())
                } else if self.program.parties.contains(name) {
                    Ok(EvalVal::known(Value::Party(name.clone())))
                } else {
                    Err(EvalError::Runtime(format!("unbound variable `{name}`")))
                }
            }
            ExprKind::Path(segs) => {
                if segs.len() == 2 {
                    Ok(EvalVal::known(Value::Enum {
                        enum_name: segs[0].clone(),
                        variant: segs[1].clone(),
                        payload: None,
                    }))
                } else {
                    Err(EvalError::Runtime(format!(
                        "unsupported path `{}`",
                        segs.join("::")
                    )))
                }
            }
            ExprKind::ListLit(elems) => {
                let mut out = Vec::with_capacity(elems.len());
                for e in elems {
                    out.push(self.eval_expr(e, env)?);
                }
                Ok(EvalVal::known(Value::List(out)))
            }
            ExprKind::MapLit(entries) => {
                let mut out: Vec<(Value, EvalVal)> = Vec::with_capacity(entries.len());
                for (ke, ve) in entries {
                    let kv = self.eval_expr(ke, env)?;
                    let vv = self.eval_expr(ve, env)?;
                    match kv {
                        EvalVal::NeedsAdjudication(r) => return Ok(EvalVal::NeedsAdjudication(r)),
                        EvalVal::Unknown { missing_facts } => {
                            return Ok(EvalVal::Unknown { missing_facts });
                        }
                        EvalVal::Known { value: k, .. } => {
                            if let Some((_, existing)) =
                                out.iter_mut().find(|(ek, _)| values_equal(ek, &k))
                            {
                                *existing = vv;
                            } else {
                                out.push((k, vv));
                            }
                        }
                    }
                }
                Ok(EvalVal::known(Value::Map(out)))
            }
            ExprKind::StructLit { name, fields } => {
                let mut map = BTreeMap::new();
                for (fname, fexpr) in fields {
                    let v = self.eval_expr(fexpr, env)?;
                    map.insert(fname.clone(), v);
                }
                Ok(EvalVal::known(Value::Struct {
                    name: name.clone(),
                    fields: map,
                }))
            }
            ExprKind::FieldAccess { target, field } => {
                let tv = self.eval_expr(target, env)?;
                match tv {
                    EvalVal::Known {
                        value: Value::Struct { fields, .. },
                        ..
                    } => fields.get(field).cloned().ok_or_else(|| {
                        EvalError::Runtime(format!("missing struct field `{field}`"))
                    }),
                    EvalVal::Known {
                        value: Value::Date(d),
                        evidence,
                    } => {
                        let v = match field.as_str() {
                            "year" => i128::from(d.year),
                            "month" => i128::from(d.month),
                            "day" => i128::from(d.day),
                            _ => {
                                return Err(EvalError::Runtime(format!(
                                    "unknown Date field `{field}`"
                                )));
                            }
                        };
                        Ok(EvalVal::known_with_evidence(Value::Int(v), evidence))
                    }
                    EvalVal::Unknown { missing_facts } => {
                        let narrowed: BTreeSet<String> = missing_facts
                            .into_iter()
                            .map(|f| format!("{f}.{field}"))
                            .collect();
                        Ok(EvalVal::Unknown {
                            missing_facts: narrowed,
                        })
                    }
                    EvalVal::NeedsAdjudication(req) => Ok(EvalVal::NeedsAdjudication(req)),
                    other @ EvalVal::Known { .. } => Err(EvalError::Runtime(format!(
                        "cannot access field `{field}` on {other}"
                    ))),
                }
            }
            ExprKind::Index { target, index } => {
                let tv = self.eval_expr(target, env)?;
                let iv = self.eval_expr(index, env)?;
                match (tv, iv) {
                    (
                        EvalVal::Known {
                            value: Value::List(items),
                            ..
                        },
                        EvalVal::Known {
                            value: Value::Int(i),
                            ..
                        },
                    ) => {
                        let idx = usize::try_from(i).map_err(|_| {
                            EvalError::Runtime(format!("list index {i} out of bounds"))
                        })?;
                        items.get(idx).cloned().ok_or_else(|| {
                            EvalError::Runtime(format!("list index {i} out of bounds"))
                        })
                    }
                    (
                        EvalVal::Known {
                            value: Value::Map(entries),
                            evidence: map_ev,
                        },
                        EvalVal::Known {
                            value: key,
                            evidence: key_ev,
                        },
                    ) => entries
                        .iter()
                        .rev()
                        .find(|(ek, _)| values_equal(ek, &key))
                        .map(|(_, v)| weaken_evidence(v.clone(), map_ev.min(key_ev)))
                        .ok_or_else(|| EvalError::Runtime(format!("key {key} not found in map"))),
                    (EvalVal::Unknown { missing_facts }, _)
                    | (_, EvalVal::Unknown { missing_facts }) => {
                        Ok(EvalVal::Unknown { missing_facts })
                    }
                    (EvalVal::NeedsAdjudication(r), _) | (_, EvalVal::NeedsAdjudication(r)) => {
                        Ok(EvalVal::NeedsAdjudication(r))
                    }
                    (t, i) => Err(EvalError::Runtime(format!("cannot index {t} with {i}"))),
                }
            }
            ExprKind::Unary { op, expr: inner } => {
                let v = self.eval_expr(inner, env)?;
                match v {
                    EvalVal::Unknown { missing_facts } => Ok(EvalVal::Unknown { missing_facts }),
                    EvalVal::NeedsAdjudication(req) => Ok(EvalVal::NeedsAdjudication(req)),
                    EvalVal::Known { value, evidence } => match (op, value) {
                        (UnaryOp::Not, Value::Bool(b)) => {
                            Ok(EvalVal::known_with_evidence(Value::Bool(!b), evidence))
                        }
                        (UnaryOp::Neg, Value::Int(i)) => {
                            Ok(EvalVal::known_with_evidence(Value::Int(-i), evidence))
                        }
                        (UnaryOp::Neg, Value::Decimal(d)) => {
                            Ok(EvalVal::known_with_evidence(Value::Decimal(-d), evidence))
                        }
                        (UnaryOp::Neg, Value::Percent(d)) => {
                            Ok(EvalVal::known_with_evidence(Value::Percent(-d), evidence))
                        }
                        (UnaryOp::Neg, Value::Money { currency, amount }) => {
                            Ok(EvalVal::known_with_evidence(
                                Value::Money {
                                    currency,
                                    amount: -amount,
                                },
                                evidence,
                            ))
                        }
                        (UnaryOp::Neg, Value::Physical { amount, unit }) => {
                            Ok(EvalVal::known_with_evidence(
                                Value::Physical {
                                    amount: -amount,
                                    unit,
                                },
                                evidence,
                            ))
                        }
                        (UnaryOp::Neg, Value::Duration { amount, unit }) => {
                            Ok(EvalVal::known_with_evidence(
                                Value::Duration {
                                    amount: -amount,
                                    unit,
                                },
                                evidence,
                            ))
                        }
                        (op, val) => Err(EvalError::Runtime(format!(
                            "invalid unary op `{op:?}` on {val}"
                        ))),
                    },
                }
            }
            ExprKind::Binary { op, left, right } => self.eval_binary(*op, left, right, env),
            ExprKind::InList { item, list } => {
                let iv = self.eval_expr(item, env)?;
                let lv = self.eval_expr(list, env)?;
                match (iv, lv) {
                    (EvalVal::NeedsAdjudication(r), _) | (_, EvalVal::NeedsAdjudication(r)) => {
                        Ok(EvalVal::NeedsAdjudication(r))
                    }
                    (EvalVal::Unknown { missing_facts }, _)
                    | (_, EvalVal::Unknown { missing_facts }) => {
                        Ok(EvalVal::Unknown { missing_facts })
                    }
                    (
                        EvalVal::Known {
                            value: needle,
                            evidence: ev_n,
                        },
                        EvalVal::Known {
                            value: Value::List(haystack),
                            evidence: ev_h,
                        },
                    ) => {
                        let mut unknown_deps = BTreeSet::new();
                        for el in haystack {
                            match el {
                                EvalVal::Known { value, evidence } if value == needle => {
                                    return Ok(EvalVal::known_with_evidence(
                                        Value::Bool(true),
                                        ev_n.min(ev_h).min(evidence),
                                    ));
                                }
                                EvalVal::Unknown { missing_facts } => {
                                    unknown_deps.extend(missing_facts);
                                }
                                _ => {}
                            }
                        }
                        if unknown_deps.is_empty() {
                            Ok(EvalVal::known_with_evidence(
                                Value::Bool(false),
                                ev_n.min(ev_h),
                            ))
                        } else {
                            Ok(EvalVal::Unknown {
                                missing_facts: unknown_deps,
                            })
                        }
                    }
                    (
                        EvalVal::Known {
                            value: needle,
                            evidence: ev_n,
                        },
                        EvalVal::Known {
                            value: Value::Map(entries),
                            evidence: ev_m,
                        },
                    ) => {
                        let found = entries.iter().any(|(k, _)| values_equal(k, &needle));
                        Ok(EvalVal::known_with_evidence(
                            Value::Bool(found),
                            ev_n.min(ev_m),
                        ))
                    }
                    (a, b) => Err(EvalError::Runtime(format!("cannot evaluate `{a} in {b}`"))),
                }
            }
            ExprKind::If { .. } | ExprKind::Match { .. } | ExprKind::Block(_) => {
                match self.eval_expr_cf(expr, env)? {
                    ControlFlow::Value(v) | ControlFlow::Return(v) => Ok(v),
                }
            }
            ExprKind::Lambda { .. } => Err(EvalError::Runtime(
                "bare lambda expression can only be passed to higher-order combinators".to_string(),
            )),
            ExprKind::Discretionary(d) => self.eval_discretionary(d, env),
            ExprKind::Presumed {
                default_expr,
                rebuttable_by,
                standard,
                rebuttal,
            } => {
                let def_v = self.eval_expr(default_expr, env)?;
                let reb_v = self.eval_expr(rebuttal, env)?;
                match reb_v {
                    EvalVal::Known {
                        value: Value::Bool(true),
                        evidence,
                    } if evidence >= *standard => {
                        // Presumption successfully rebutted!
                        self.trace.push(
                            self.depth,
                            TraceKind::PresumptionRebutted,
                            rebuttable_by,
                            None,
                            format!(
                                "presumption rebutted by {rebuttable_by} at {evidence} (required {standard})"
                            ),
                        );
                        match def_v {
                            EvalVal::Known {
                                value: Value::Bool(b),
                                ..
                            } => Ok(EvalVal::known_with_evidence(Value::Bool(!b), evidence)),
                            other => Ok(other),
                        }
                    }
                    _ => {
                        self.trace.push(
                            self.depth,
                            TraceKind::PresumptionApplied,
                            rebuttable_by,
                            None,
                            format!(
                                "presumption holds (not rebutted by {rebuttable_by} at {standard})"
                            ),
                        );
                        Ok(def_v)
                    }
                }
            }
            ExprKind::Call { callee, args } => self.eval_call(callee, args, env),
        }
    }

    fn eval_binary(
        &mut self,
        op: BinaryOp,
        left: &Expr,
        right: &Expr,
        env: &mut BTreeMap<String, EvalVal>,
    ) -> Result<EvalVal, EvalError> {
        // Strong Kleene 3-valued short-circuiting for && and ||!
        if op == BinaryOp::And {
            let lv = self.eval_expr(left, env)?;
            if matches!(
                lv,
                EvalVal::Known {
                    value: Value::Bool(false),
                    ..
                }
            ) {
                return Ok(lv);
            }
            let rv = self.eval_expr(right, env)?;
            if matches!(
                rv,
                EvalVal::Known {
                    value: Value::Bool(false),
                    ..
                }
            ) {
                return Ok(rv);
            }
            return match (lv, rv) {
                (EvalVal::NeedsAdjudication(r), _) | (_, EvalVal::NeedsAdjudication(r)) => {
                    Ok(EvalVal::NeedsAdjudication(r))
                }
                (
                    EvalVal::Known {
                        value: Value::Bool(true),
                        evidence: e1,
                    },
                    EvalVal::Known {
                        value: Value::Bool(true),
                        evidence: e2,
                    },
                ) => Ok(EvalVal::known_with_evidence(Value::Bool(true), e1.min(e2))),
                (
                    EvalVal::Unknown {
                        missing_facts: mut d1,
                    },
                    EvalVal::Unknown { missing_facts: d2 },
                ) => {
                    d1.extend(d2);
                    Ok(EvalVal::Unknown { missing_facts: d1 })
                }
                (EvalVal::Unknown { missing_facts }, _)
                | (_, EvalVal::Unknown { missing_facts }) => Ok(EvalVal::Unknown { missing_facts }),
                (a, b) => Err(EvalError::Runtime(format!("invalid `&&` on {a} and {b}"))),
            };
        }

        if op == BinaryOp::Or {
            let lv = self.eval_expr(left, env)?;
            if matches!(
                lv,
                EvalVal::Known {
                    value: Value::Bool(true),
                    ..
                }
            ) {
                return Ok(lv);
            }
            let rv = self.eval_expr(right, env)?;
            if matches!(
                rv,
                EvalVal::Known {
                    value: Value::Bool(true),
                    ..
                }
            ) {
                return Ok(rv);
            }
            return match (lv, rv) {
                (EvalVal::NeedsAdjudication(r), _) | (_, EvalVal::NeedsAdjudication(r)) => {
                    Ok(EvalVal::NeedsAdjudication(r))
                }
                (
                    EvalVal::Known {
                        value: Value::Bool(false),
                        evidence: e1,
                    },
                    EvalVal::Known {
                        value: Value::Bool(false),
                        evidence: e2,
                    },
                ) => Ok(EvalVal::known_with_evidence(Value::Bool(false), e1.min(e2))),
                (
                    EvalVal::Unknown {
                        missing_facts: mut d1,
                    },
                    EvalVal::Unknown { missing_facts: d2 },
                ) => {
                    d1.extend(d2);
                    Ok(EvalVal::Unknown { missing_facts: d1 })
                }
                (EvalVal::Unknown { missing_facts }, _)
                | (_, EvalVal::Unknown { missing_facts }) => Ok(EvalVal::Unknown { missing_facts }),
                (a, b) => Err(EvalError::Runtime(format!("invalid `||` on {a} and {b}"))),
            };
        }

        let lv = self.eval_expr(left, env)?;
        let rv = self.eval_expr(right, env)?;
        match (lv, rv) {
            (EvalVal::NeedsAdjudication(r), _) | (_, EvalVal::NeedsAdjudication(r)) => {
                Ok(EvalVal::NeedsAdjudication(r))
            }
            (
                EvalVal::Unknown {
                    missing_facts: mut d1,
                },
                EvalVal::Unknown { missing_facts: d2 },
            ) => {
                d1.extend(d2);
                Ok(EvalVal::Unknown { missing_facts: d1 })
            }
            (EvalVal::Unknown { missing_facts }, _) | (_, EvalVal::Unknown { missing_facts }) => {
                Ok(EvalVal::Unknown { missing_facts })
            }
            (
                EvalVal::Known {
                    value: a,
                    evidence: e1,
                },
                EvalVal::Known {
                    value: b,
                    evidence: e2,
                },
            ) => {
                let ev = e1.min(e2);
                let out = apply_binary_values(op, a, b)?;
                Ok(EvalVal::known_with_evidence(out, ev))
            }
        }
    }

    fn eval_discretionary(
        &mut self,
        d: &DiscretionaryExpr,
        env: &mut BTreeMap<String, EvalVal>,
    ) -> Result<EvalVal, EvalError> {
        let mut checked_names = Vec::new();
        let mut unknown_sh_deps = BTreeSet::new();

        // 1. Try deterministic `safe_harbor` fast paths in order
        for sh in &d.safe_harbors {
            checked_names.push(sh.name.clone());
            let cond_val = self.eval_expr(&sh.condition, env)?;
            match cond_val {
                EvalVal::Known {
                    value: Value::Bool(true),
                    ..
                } => {
                    let res = self.eval_expr(&sh.result, env)?;
                    self.trace.safe_harbors_used.push(sh.name.clone());
                    self.trace.push(
                        self.depth,
                        TraceKind::SafeHarborMatched,
                        &sh.name,
                        Some(d.citation.clone()),
                        format!(
                            "safe harbor `{}` matched -> bypassed adjudicator `{}` purely with {res}",
                            sh.name, d.adjudicator
                        ),
                    );
                    return Ok(res);
                }
                EvalVal::Unknown { missing_facts } => {
                    unknown_sh_deps.extend(missing_facts);
                }
                _ => {}
            }
        }

        // 2. No safe harbor matched — check pluggable Oracle provider
        if let Some(ruling) = self
            .options
            .oracles
            .lookup(&d.citation, &d.adjudicator)
            .cloned()
        {
            let expected_ty = resolve_simple_bound_type(&d.return_type, self.program);
            validate_ruling_bounds(&ruling.value, &expected_ty, &d.citation)
                .map_err(EvalError::OracleBoundsViolation)?;
            if let Value::Enum {
                enum_name, variant, ..
            } = &ruling.value
                && let Some(einfo) = self.program.enums.get(enum_name)
                && !einfo.variants.iter().any(|(v, _)| v == variant)
            {
                return Err(EvalError::OracleBoundsViolation(format!(
                    "oracle ruling for `{}` returned unknown variant `{enum_name}::{variant}`",
                    d.citation
                )));
            }

            self.trace.used_discretion = true;
            self.trace.push(
                self.depth,
                TraceKind::DiscretionaryOracleUsed,
                &d.adjudicator,
                Some(d.citation.clone()),
                format!(
                    "oracle ruling supplied: {}{}",
                    ruling.value,
                    ruling
                        .rationale
                        .as_ref()
                        .map_or_else(String::new, |r| format!(" (rationale: \"{r}\")"))
                ),
            );
            return Ok(EvalVal::known(ruling.value));
        }

        // 2.5. Binding case-law precedent resolution when evaluating in an explicit `--court` forum!
        // Only live (`GoodLaw` as of `as_of`), hierarchy-binding executable holdings apply;
        // overruled/abrogated zombie holdings and out-of-circuit persuasive holdings never bind.
        if let Some(forum_court) = self.options.court.clone()
            && let Some(holding) = resolve_binding_holding_for_court(
                self.program,
                &d.citation,
                &forum_court,
                self.options.as_of,
            )
            && holding
                .param_types
                .iter()
                .all(|(pname, _)| env.contains_key(pname))
        {
            let h_args: Vec<EvalVal> = holding
                .param_types
                .iter()
                .filter_map(|(pname, _)| env.get(pname).cloned())
                .collect();
            let ruling_val = self.eval_holding(holding, &h_args)?;
            if let EvalVal::Known { value, .. } = &ruling_val {
                let expected_ty = resolve_simple_bound_type(&d.return_type, self.program);
                validate_ruling_bounds(value, &expected_ty, &d.citation)
                    .map_err(EvalError::OracleBoundsViolation)?;
            }
            let cite_label = holding
                .decl
                .cite
                .clone()
                .unwrap_or_else(|| d.citation.clone());
            self.trace.push(
                self.depth,
                TraceKind::PrecedentApplied,
                &holding.name,
                Some(cite_label),
                format!(
                    "binding {} precedent `{}` (GoodLaw as of {}) resolved `{}` -> {ruling_val}",
                    holding.court, holding.name, self.options.as_of, d.citation
                ),
            );
            return Ok(ruling_val);
        }

        // 3. No safe harbor and no Oracle -> explicitly suspend with structured `NeedsAdjudication`!
        let ret_ty = resolve_simple_bound_type(&d.return_type, self.program);
        self.trace.used_discretion = true;
        self.trace.push(
            self.depth,
            TraceKind::DiscretionarySuspended,
            &d.adjudicator,
            Some(d.citation.clone()),
            format!(
                "no safe harbor matched ({} checked); requires {} ruling: \"{}\"",
                checked_names.len(),
                d.adjudicator,
                d.prompt
            ),
        );
        Ok(EvalVal::NeedsAdjudication(Box::new(AdjudicationRequest {
            citation: d.citation.clone(),
            adjudicator: d.adjudicator.clone(),
            prompt: d.prompt.clone(),
            return_type: ret_ty.to_string(),
            factors: d.factors.clone(),
            safe_harbors_checked: checked_names,
            unknown_safe_harbor_deps: unknown_sh_deps,
        })))
    }

    fn eval_call(
        &mut self,
        callee: &Expr,
        args: &[Expr],
        env: &mut BTreeMap<String, EvalVal>,
    ) -> Result<EvalVal, EvalError> {
        if let ExprKind::Path(segs) = &callee.kind
            && segs.len() == 2
        {
            if args.len() != 1 {
                return Err(EvalError::Runtime(format!(
                    "enum constructor `{}::{}` expects 1 payload argument, found {}",
                    segs[0],
                    segs[1],
                    args.len()
                )));
            }
            let payload_val = self.eval_expr(&args[0], env)?;
            return match payload_val {
                EvalVal::NeedsAdjudication(req) => Ok(EvalVal::NeedsAdjudication(req)),
                EvalVal::Unknown { missing_facts } => Ok(EvalVal::Unknown { missing_facts }),
                known @ EvalVal::Known { .. } => {
                    let ev = match &known {
                        EvalVal::Known { evidence, .. } => *evidence,
                        _ => EvidenceStandard::Stipulated,
                    };
                    Ok(EvalVal::known_with_evidence(
                        Value::Enum {
                            enum_name: segs[0].clone(),
                            variant: segs[1].clone(),
                            payload: Some(Box::new(known)),
                        },
                        ev,
                    ))
                }
            };
        }

        let name = match &callee.kind {
            ExprKind::Ident(n) => n.as_str(),
            _ => {
                return Err(EvalError::Runtime(
                    "callee must be a rule or function name".to_string(),
                ));
            }
        };

        // Special test & combinator builtins that take lazy expressions or lambdas
        match name {
            "with_oracle" => {
                if args.len() != 3 {
                    return Err(EvalError::Runtime(
                        "with_oracle expects (citation, value, || expr)".to_string(),
                    ));
                }
                let EvalVal::Known {
                    value: Value::String(cite),
                    ..
                } = self.eval_expr(&args[0], env)?
                else {
                    return Err(EvalError::Runtime(
                        "with_oracle first arg must be citation string".to_string(),
                    ));
                };
                let val = match self.eval_expr(&args[1], env)? {
                    EvalVal::Known { value, .. } => value,
                    other => {
                        return Err(EvalError::Runtime(format!(
                            "with_oracle value must be Known, got {other}"
                        )));
                    }
                };
                let prev = self.options.oracles.clone();
                self.options
                    .oracles
                    .insert(cite, val, Some("test oracle".to_string()));
                let res = match &args[2].kind {
                    ExprKind::Lambda { body, .. } => self.eval_expr(body, env),
                    _ => self.eval_expr(&args[2], env),
                };
                self.options.oracles = prev;
                return res;
            }
            "as_of" => {
                if args.len() != 3 {
                    return Err(EvalError::Runtime(
                        "as_of expects (event_date, law_date, || expr)".to_string(),
                    ));
                }
                let EvalVal::Known {
                    value: Value::Date(ev_date),
                    ..
                } = self.eval_expr(&args[0], env)?
                else {
                    return Err(EvalError::Runtime("as_of arg 1 must be Date".to_string()));
                };
                let EvalVal::Known {
                    value: Value::Date(law_date),
                    ..
                } = self.eval_expr(&args[1], env)?
                else {
                    return Err(EvalError::Runtime("as_of arg 2 must be Date".to_string()));
                };
                let prev_ev = self.options.event_date;
                let prev_as_of = self.options.as_of;
                self.options.event_date = ev_date;
                self.options.as_of = law_date;
                let res = match &args[2].kind {
                    ExprKind::Lambda { body, .. } => self.eval_expr(body, env),
                    _ => self.eval_expr(&args[2], env),
                };
                self.options.event_date = prev_ev;
                self.options.as_of = prev_as_of;
                return res;
            }
            "evidence" => {
                if args.len() != 2 {
                    return Err(EvalError::Runtime(
                        "evidence expects (value, Standard)".to_string(),
                    ));
                }
                let mut val = self.eval_expr(&args[0], env)?;
                let std_name = match &args[1].kind {
                    ExprKind::Ident(s) => s.as_str(),
                    _ => {
                        return Err(EvalError::Runtime(
                            "evidence standard must be an identifier".to_string(),
                        ));
                    }
                };
                let std = EvidenceStandard::from_name(std_name).ok_or_else(|| {
                    EvalError::Runtime(format!("unknown evidence standard `{std_name}`"))
                })?;
                if let EvalVal::Known { evidence, .. } = &mut val {
                    *evidence = std;
                }
                return Ok(val);
            }
            "meets_standard" => {
                if args.len() != 2 {
                    return Err(EvalError::Runtime(
                        "meets_standard expects (value, Standard)".to_string(),
                    ));
                }
                let val = self.eval_expr(&args[0], env)?;
                let std_name = match &args[1].kind {
                    ExprKind::Ident(s) => s.as_str(),
                    _ => {
                        return Err(EvalError::Runtime(
                            "meets_standard second arg must be Standard".to_string(),
                        ));
                    }
                };
                let req_std = EvidenceStandard::from_name(std_name).ok_or_else(|| {
                    EvalError::Runtime(format!("unknown evidence standard `{std_name}`"))
                })?;
                return match val {
                    EvalVal::Known { evidence, .. } => {
                        Ok(EvalVal::known(Value::Bool(evidence >= req_std)))
                    }
                    EvalVal::Unknown { missing_facts } => Ok(EvalVal::Unknown { missing_facts }),
                    EvalVal::NeedsAdjudication(r) => Ok(EvalVal::NeedsAdjudication(r)),
                };
            }
            "fold" | "sum" | "any" | "all" | "filter" => {
                return self.eval_collection_combinator(name, args, env);
            }
            "assert_pure" => {
                if args.len() != 1 {
                    return Err(EvalError::Runtime(
                        "assert_pure expects 1 argument".to_string(),
                    ));
                }
                // Isolate discretion tracking strictly to the evaluated sub-expression so earlier
                // discretionary calls in the same `test` block (e.g. `assert_needs_adjudication`)
                // cannot pollute subsequent `assert_pure(...)` assertions.
                let prev_discretion = self.trace.used_discretion;
                self.trace.used_discretion = false;
                let res = self.eval_expr(&args[0], env);
                let triggered_discretion = self.trace.used_discretion;
                self.trace.used_discretion = prev_discretion || triggered_discretion;
                let val = res?;
                if triggered_discretion {
                    return Err(EvalError::AssertionFailed(
                        "assert_pure failed: evaluation invoked human discretion".to_string(),
                    ));
                }
                if let EvalVal::NeedsAdjudication(req) = val {
                    return Err(EvalError::AssertionFailed(format!(
                        "assert_pure failed: result needs adjudication ({})",
                        req.citation
                    )));
                }
                return Ok(EvalVal::known(Value::Unit));
            }
            "day_of_week"
            | "is_weekend"
            | "is_business_day"
            | "next_business_day"
            | "prev_business_day"
            | "add_business_days"
            | "business_days_between" => {
                return self.eval_calendar_builtin(name, args, env);
            }
            _ => {}
        }

        // Evaluate arguments eagerly for remaining built-ins and rule calls
        let mut eval_args = Vec::with_capacity(args.len());
        for a in args {
            eval_args.push(self.eval_expr(a, env)?);
        }

        match name {
            "min" | "max" => {
                if eval_args.len() != 2 {
                    return Err(EvalError::Runtime(format!("{name} expects 2 arguments")));
                }
                match (&eval_args[0], &eval_args[1]) {
                    (EvalVal::NeedsAdjudication(r), _) | (_, EvalVal::NeedsAdjudication(r)) => {
                        return Ok(EvalVal::NeedsAdjudication(r.clone()));
                    }
                    (
                        EvalVal::Unknown { missing_facts: a },
                        EvalVal::Unknown { missing_facts: b },
                    ) => {
                        let mut deps = a.clone();
                        deps.extend(b.iter().cloned());
                        return Ok(EvalVal::Unknown {
                            missing_facts: deps,
                        });
                    }
                    (EvalVal::Unknown { missing_facts }, _)
                    | (_, EvalVal::Unknown { missing_facts }) => {
                        return Ok(EvalVal::Unknown {
                            missing_facts: missing_facts.clone(),
                        });
                    }
                    (
                        EvalVal::Known {
                            value: a,
                            evidence: e1,
                        },
                        EvalVal::Known {
                            value: b,
                            evidence: e2,
                        },
                    ) => {
                        let da = a.as_numeric_decimal().ok_or_else(|| {
                            EvalError::Runtime(format!("{name} requires numeric values"))
                        })?;
                        let db = b.as_numeric_decimal().ok_or_else(|| {
                            EvalError::Runtime(format!("{name} requires numeric values"))
                        })?;
                        let chosen = if (name == "min" && da <= db) || (name == "max" && da >= db) {
                            a.clone()
                        } else {
                            b.clone()
                        };
                        return Ok(EvalVal::known_with_evidence(chosen, (*e1).min(*e2)));
                    }
                }
            }
            "clamp" => {
                if eval_args.len() != 3 {
                    return Err(EvalError::Runtime("clamp expects 3 arguments".to_string()));
                }
                let lo = apply_min_max("max", &eval_args[0], &eval_args[1])?;
                return apply_min_max("min", &lo, &eval_args[2]);
            }
            "round_half_up" => {
                let digits = match eval_args.get(1) {
                    Some(EvalVal::Known {
                        value: Value::Int(d),
                        ..
                    }) => u32::try_from(*d).unwrap_or(0),
                    _ => 0,
                };
                return Ok(map_numeric(&eval_args[0], |d| d.round_half_up(digits)));
            }
            "floor_dollars" => {
                return Ok(map_numeric(&eval_args[0], ExactDecimal::floor_whole));
            }
            "ceil_dollars" => {
                return Ok(map_numeric(&eval_args[0], ExactDecimal::ceil_whole));
            }
            "abs" => {
                return Ok(map_numeric(&eval_args[0], ExactDecimal::abs));
            }
            "days_between" => {
                if eval_args.len() != 2 {
                    return Err(EvalError::Runtime(
                        "days_between expects 2 Date arguments".to_string(),
                    ));
                }
                return match (&eval_args[0], &eval_args[1]) {
                    (
                        EvalVal::Known {
                            value: Value::Date(a),
                            evidence: e1,
                        },
                        EvalVal::Known {
                            value: Value::Date(b),
                            evidence: e2,
                        },
                    ) => Ok(EvalVal::known_with_evidence(
                        Value::Int(i128::from(days_between(*a, *b))),
                        (*e1).min(*e2),
                    )),
                    (EvalVal::Unknown { missing_facts }, _)
                    | (_, EvalVal::Unknown { missing_facts }) => Ok(EvalVal::Unknown {
                        missing_facts: missing_facts.clone(),
                    }),
                    _ => Err(EvalError::Runtime(
                        "days_between expects two Dates".to_string(),
                    )),
                };
            }
            "len" => {
                return match eval_args.first() {
                    Some(EvalVal::Known {
                        value: Value::List(items),
                        evidence,
                    }) => Ok(EvalVal::known_with_evidence(
                        Value::Int(items.len() as i128),
                        *evidence,
                    )),
                    Some(EvalVal::Known {
                        value: Value::Map(entries),
                        evidence,
                    }) => Ok(EvalVal::known_with_evidence(
                        Value::Int(entries.len() as i128),
                        *evidence,
                    )),
                    Some(EvalVal::Known {
                        value: Value::String(s),
                        evidence,
                    }) => Ok(EvalVal::known_with_evidence(
                        Value::Int(s.len() as i128),
                        *evidence,
                    )),
                    Some(EvalVal::Unknown { missing_facts }) => Ok(EvalVal::Unknown {
                        missing_facts: missing_facts.clone(),
                    }),
                    Some(EvalVal::NeedsAdjudication(r)) => {
                        Ok(EvalVal::NeedsAdjudication(r.clone()))
                    }
                    _ => Err(EvalError::Runtime(
                        "len expects a List, Map, or String".to_string(),
                    )),
                };
            }
            "get_or" => {
                if eval_args.len() != 3 {
                    return Err(EvalError::Runtime("get_or expects 3 arguments".to_string()));
                }
                return match (&eval_args[0], &eval_args[1]) {
                    (EvalVal::NeedsAdjudication(r), _) | (_, EvalVal::NeedsAdjudication(r)) => {
                        Ok(EvalVal::NeedsAdjudication(r.clone()))
                    }
                    (EvalVal::Unknown { missing_facts }, _)
                    | (_, EvalVal::Unknown { missing_facts }) => Ok(EvalVal::Unknown {
                        missing_facts: missing_facts.clone(),
                    }),
                    (
                        EvalVal::Known {
                            value: Value::Map(entries),
                            evidence: e1,
                        },
                        EvalVal::Known {
                            value: key,
                            evidence: e2,
                        },
                    ) => {
                        if let Some((_, found)) =
                            entries.iter().rev().find(|(k, _)| values_equal(k, key))
                        {
                            Ok(weaken_evidence(found.clone(), (*e1).min(*e2)))
                        } else {
                            Ok(weaken_evidence(eval_args[2].clone(), (*e1).min(*e2)))
                        }
                    }
                    (other, _) => Err(EvalError::Runtime(format!(
                        "get_or first arg must be a Map, got {other}"
                    ))),
                };
            }
            "contains_key" => {
                if eval_args.len() != 2 {
                    return Err(EvalError::Runtime(
                        "contains_key expects 2 arguments".to_string(),
                    ));
                }
                return match (&eval_args[0], &eval_args[1]) {
                    (EvalVal::NeedsAdjudication(r), _) | (_, EvalVal::NeedsAdjudication(r)) => {
                        Ok(EvalVal::NeedsAdjudication(r.clone()))
                    }
                    (EvalVal::Unknown { missing_facts }, _)
                    | (_, EvalVal::Unknown { missing_facts }) => Ok(EvalVal::Unknown {
                        missing_facts: missing_facts.clone(),
                    }),
                    (
                        EvalVal::Known {
                            value: Value::Map(entries),
                            evidence: e1,
                        },
                        EvalVal::Known {
                            value: key,
                            evidence: e2,
                        },
                    ) => Ok(EvalVal::known_with_evidence(
                        Value::Bool(entries.iter().any(|(k, _)| values_equal(k, key))),
                        (*e1).min(*e2),
                    )),
                    (other, _) => Err(EvalError::Runtime(format!(
                        "contains_key first arg must be a Map, got {other}"
                    ))),
                };
            }
            "insert" => {
                if eval_args.len() != 3 {
                    return Err(EvalError::Runtime("insert expects 3 arguments".to_string()));
                }
                return match (&eval_args[0], &eval_args[1]) {
                    (EvalVal::NeedsAdjudication(r), _) | (_, EvalVal::NeedsAdjudication(r)) => {
                        Ok(EvalVal::NeedsAdjudication(r.clone()))
                    }
                    (EvalVal::Unknown { missing_facts }, _)
                    | (_, EvalVal::Unknown { missing_facts }) => Ok(EvalVal::Unknown {
                        missing_facts: missing_facts.clone(),
                    }),
                    (
                        EvalVal::Known {
                            value: Value::Map(entries),
                            evidence: e1,
                        },
                        EvalVal::Known {
                            value: key,
                            evidence: e2,
                        },
                    ) => {
                        let mut next = entries.clone();
                        let val = eval_args[2].clone();
                        if let Some((_, slot)) = next.iter_mut().find(|(k, _)| values_equal(k, key))
                        {
                            *slot = val;
                        } else {
                            next.push((key.clone(), val));
                        }
                        Ok(EvalVal::known_with_evidence(
                            Value::Map(next),
                            (*e1).min(*e2),
                        ))
                    }
                    (other, _) => Err(EvalError::Runtime(format!(
                        "insert first arg must be a Map, got {other}"
                    ))),
                };
            }
            "assert" => match eval_args.first() {
                Some(EvalVal::Known {
                    value: Value::Bool(true),
                    ..
                }) => return Ok(EvalVal::known(Value::Unit)),
                other => {
                    return Err(EvalError::AssertionFailed(format!(
                        "assert failed: got {other:?}"
                    )));
                }
            },
            "assert_eq" => {
                if eval_args.len() != 2 {
                    return Err(EvalError::Runtime(
                        "assert_eq expects 2 arguments".to_string(),
                    ));
                }
                match (&eval_args[0], &eval_args[1]) {
                    (EvalVal::Known { value: a, .. }, EvalVal::Known { value: b, .. })
                        if values_equal(a, b) =>
                    {
                        return Ok(EvalVal::known(Value::Unit));
                    }
                    (a, b) => {
                        return Err(EvalError::AssertionFailed(format!(
                            "assert_eq failed:\n  left:  {a}\n  right: {b}"
                        )));
                    }
                }
            }
            "assert_needs_adjudication" => {
                if matches!(eval_args.first(), Some(EvalVal::NeedsAdjudication(_))) {
                    return Ok(EvalVal::known(Value::Unit));
                }
                return Err(EvalError::AssertionFailed(format!(
                    "assert_needs_adjudication failed: got {:?}",
                    eval_args.first()
                )));
            }
            "assert_unknown" => {
                if matches!(eval_args.first(), Some(EvalVal::Unknown { .. })) {
                    return Ok(EvalVal::known(Value::Unit));
                }
                return Err(EvalError::AssertionFailed(format!(
                    "assert_unknown failed: got {:?}",
                    eval_args.first()
                )));
            }
            _ => {}
        }

        // User-defined rule invocation
        self.call_rule(name, eval_args)
    }

    fn eval_collection_combinator(
        &mut self,
        name: &str,
        args: &[Expr],
        env: &mut BTreeMap<String, EvalVal>,
    ) -> Result<EvalVal, EvalError> {
        let list_val = self.eval_expr(&args[0], env)?;
        let items = match list_val {
            EvalVal::Known {
                value: Value::List(v),
                ..
            } => v,
            EvalVal::Unknown { missing_facts } => return Ok(EvalVal::Unknown { missing_facts }),
            EvalVal::NeedsAdjudication(r) => return Ok(EvalVal::NeedsAdjudication(r)),
            other @ EvalVal::Known { .. } => {
                return Err(EvalError::Runtime(format!(
                    "`{name}` first argument must be a List, got {other}"
                )));
            }
        };

        match name {
            "fold" => {
                let mut acc = self.eval_expr(&args[1], env)?;
                let ExprKind::Lambda { params, body } = &args[2].kind else {
                    return Err(EvalError::Runtime("fold expects a lambda".to_string()));
                };
                for item in items {
                    let mut lenv = env.clone();
                    if let Some(p0) = params.first() {
                        lenv.insert(p0.clone(), acc);
                    }
                    if let Some(p1) = params.get(1) {
                        lenv.insert(p1.clone(), item);
                    }
                    acc = self.eval_expr(body, &mut lenv)?;
                }
                Ok(acc)
            }
            "sum" => {
                let ExprKind::Lambda { params, body } = &args[1].kind else {
                    return Err(EvalError::Runtime("sum expects a lambda".to_string()));
                };
                let mut acc: Option<EvalVal> = None;
                for item in items {
                    let mut lenv = env.clone();
                    if let Some(p0) = params.first() {
                        lenv.insert(p0.clone(), item);
                    }
                    let v = self.eval_expr(body, &mut lenv)?;
                    acc = Some(match acc {
                        None => v,
                        Some(prev) => match (prev, v) {
                            (
                                EvalVal::Known {
                                    value: a,
                                    evidence: e1,
                                },
                                EvalVal::Known {
                                    value: b,
                                    evidence: e2,
                                },
                            ) => EvalVal::known_with_evidence(
                                apply_binary_values(BinaryOp::Add, a, b)?,
                                e1.min(e2),
                            ),
                            (EvalVal::Unknown { missing_facts }, _)
                            | (_, EvalVal::Unknown { missing_facts }) => {
                                EvalVal::Unknown { missing_facts }
                            }
                            (EvalVal::NeedsAdjudication(r), _)
                            | (_, EvalVal::NeedsAdjudication(r)) => EvalVal::NeedsAdjudication(r),
                        },
                    });
                }
                if let Some(res) = acc {
                    Ok(res)
                } else {
                    let elem_ty = match self.infer_expr_ty(&args[0]).base_type() {
                        Ty::List(inner) => (**inner).clone(),
                        _ => Ty::Any,
                    };
                    let mut lscope = BTreeMap::new();
                    if let Some(p0) = params.first() {
                        lscope.insert(p0.clone(), elem_ty);
                    }
                    self.type_scopes.push(lscope);
                    let body_ty = self.infer_expr_ty(body);
                    self.type_scopes.pop();
                    let zero_val = if body_ty == Ty::Any {
                        Value::Percent(ExactDecimal::ZERO)
                    } else {
                        Value::zero_for_ty(&body_ty)
                    };
                    Ok(EvalVal::known(zero_val))
                }
            }
            "filter" => {
                let ExprKind::Lambda { params, body } = &args[1].kind else {
                    return Err(EvalError::Runtime("filter expects a lambda".to_string()));
                };
                let mut out = Vec::new();
                for item in items {
                    let mut lenv = env.clone();
                    if let Some(p0) = params.first() {
                        lenv.insert(p0.clone(), item.clone());
                    }
                    if matches!(
                        self.eval_expr(body, &mut lenv)?,
                        EvalVal::Known {
                            value: Value::Bool(true),
                            ..
                        }
                    ) {
                        out.push(item);
                    }
                }
                Ok(EvalVal::known(Value::List(out)))
            }
            "any" | "all" => {
                let ExprKind::Lambda { params, body } = &args[1].kind else {
                    return Err(EvalError::Runtime(format!("{name} expects a lambda")));
                };
                let mut unknown_deps = BTreeSet::new();
                for item in items {
                    let mut lenv = env.clone();
                    if let Some(p0) = params.first() {
                        lenv.insert(p0.clone(), item);
                    }
                    match self.eval_expr(body, &mut lenv)? {
                        EvalVal::Known {
                            value: Value::Bool(true),
                            evidence,
                        } if name == "any" => {
                            return Ok(EvalVal::known_with_evidence(Value::Bool(true), evidence));
                        }
                        EvalVal::Known {
                            value: Value::Bool(false),
                            evidence,
                        } if name == "all" => {
                            return Ok(EvalVal::known_with_evidence(Value::Bool(false), evidence));
                        }
                        EvalVal::Unknown { missing_facts } => {
                            unknown_deps.extend(missing_facts);
                        }
                        EvalVal::NeedsAdjudication(r) => return Ok(EvalVal::NeedsAdjudication(r)),
                        EvalVal::Known { .. } => {}
                    }
                }
                if unknown_deps.is_empty() {
                    Ok(EvalVal::known(Value::Bool(name == "all")))
                } else {
                    Ok(EvalVal::Unknown {
                        missing_facts: unknown_deps,
                    })
                }
            }
            _ => Err(EvalError::Runtime(format!("unknown combinator `{name}`"))),
        }
    }

    #[inline(never)]
    fn eval_calendar_builtin(
        &mut self,
        name: &str,
        args: &[Expr],
        env: &mut BTreeMap<String, EvalVal>,
    ) -> Result<EvalVal, EvalError> {
        match name {
            "day_of_week" => {
                if args.len() != 1 {
                    return Err(EvalError::Runtime(
                        "day_of_week expects 1 Date argument".to_string(),
                    ));
                }
                match self.eval_expr(&args[0], env)? {
                    EvalVal::Known {
                        value: Value::Date(d),
                        evidence,
                    } => Ok(EvalVal::known_with_evidence(
                        Value::Int(i128::from(day_of_week_iso(d))),
                        evidence,
                    )),
                    EvalVal::Unknown { missing_facts } => Ok(EvalVal::Unknown { missing_facts }),
                    EvalVal::NeedsAdjudication(r) => Ok(EvalVal::NeedsAdjudication(r)),
                    EvalVal::Known { .. } => Err(EvalError::Runtime(
                        "day_of_week expects a Date argument".to_string(),
                    )),
                }
            }
            "is_weekend" => {
                if args.len() != 1 {
                    return Err(EvalError::Runtime(
                        "is_weekend expects 1 Date argument".to_string(),
                    ));
                }
                match self.eval_expr(&args[0], env)? {
                    EvalVal::Known {
                        value: Value::Date(d),
                        evidence,
                    } => Ok(EvalVal::known_with_evidence(
                        Value::Bool(is_weekend(d)),
                        evidence,
                    )),
                    EvalVal::Unknown { missing_facts } => Ok(EvalVal::Unknown { missing_facts }),
                    EvalVal::NeedsAdjudication(r) => Ok(EvalVal::NeedsAdjudication(r)),
                    EvalVal::Known { .. } => Err(EvalError::Runtime(
                        "is_weekend expects a Date argument".to_string(),
                    )),
                }
            }
            "is_business_day" | "next_business_day" | "prev_business_day" => {
                if !(1..=2).contains(&args.len()) {
                    return Err(EvalError::Runtime(format!(
                        "{name} expects 1 or 2 arguments (date [, calendar])"
                    )));
                }
                let cal_name = extract_calendar_name(args.get(1))?;
                let cal = self.program.resolve_calendar(cal_name).ok_or_else(|| {
                    EvalError::Runtime(format!("unknown business-day calendar `{cal_name}`"))
                })?;
                match self.eval_expr(&args[0], env)? {
                    EvalVal::Known {
                        value: Value::Date(d),
                        evidence,
                    } => {
                        let out = match name {
                            "is_business_day" => Value::Bool(is_business_day(d, &cal)),
                            "next_business_day" => Value::Date(next_business_day(d, &cal)),
                            _ => Value::Date(prev_business_day(d, &cal)),
                        };
                        Ok(EvalVal::known_with_evidence(out, evidence))
                    }
                    EvalVal::Unknown { missing_facts } => Ok(EvalVal::Unknown { missing_facts }),
                    EvalVal::NeedsAdjudication(r) => Ok(EvalVal::NeedsAdjudication(r)),
                    EvalVal::Known { .. } => Err(EvalError::Runtime(format!(
                        "{name} expects a Date as its first argument"
                    ))),
                }
            }
            "add_business_days" => {
                if !(2..=3).contains(&args.len()) {
                    return Err(EvalError::Runtime(
                        "add_business_days expects 2 or 3 arguments (date, days [, calendar])"
                            .to_string(),
                    ));
                }
                let cal_name = extract_calendar_name(args.get(2))?;
                let cal = self.program.resolve_calendar(cal_name).ok_or_else(|| {
                    EvalError::Runtime(format!("unknown business-day calendar `{cal_name}`"))
                })?;
                let dv = self.eval_expr(&args[0], env)?;
                let nv = self.eval_expr(&args[1], env)?;
                match (dv, nv) {
                    (EvalVal::NeedsAdjudication(r), _) | (_, EvalVal::NeedsAdjudication(r)) => {
                        Ok(EvalVal::NeedsAdjudication(r))
                    }
                    (
                        EvalVal::Unknown {
                            missing_facts: mut a,
                        },
                        EvalVal::Unknown { missing_facts: b },
                    ) => {
                        a.extend(b);
                        Ok(EvalVal::Unknown { missing_facts: a })
                    }
                    (EvalVal::Unknown { missing_facts }, _)
                    | (_, EvalVal::Unknown { missing_facts }) => {
                        Ok(EvalVal::Unknown { missing_facts })
                    }
                    (
                        EvalVal::Known {
                            value: Value::Date(d),
                            evidence: e1,
                        },
                        EvalVal::Known {
                            value: Value::Int(n),
                            evidence: e2,
                        },
                    ) => {
                        let shift = i64::try_from(n).map_err(|_| {
                            EvalError::Runtime(format!(
                                "add_business_days shift {n} out of i64 range"
                            ))
                        })?;
                        Ok(EvalVal::known_with_evidence(
                            Value::Date(add_business_days(d, shift, &cal)),
                            e1.min(e2),
                        ))
                    }
                    _ => Err(EvalError::Runtime(
                        "add_business_days expects (Date, Int [, Calendar])".to_string(),
                    )),
                }
            }
            "business_days_between" => {
                if !(2..=3).contains(&args.len()) {
                    return Err(EvalError::Runtime(
                        "business_days_between expects 2 or 3 arguments (start, end [, calendar])"
                            .to_string(),
                    ));
                }
                let cal_name = extract_calendar_name(args.get(2))?;
                let cal = self.program.resolve_calendar(cal_name).ok_or_else(|| {
                    EvalError::Runtime(format!("unknown business-day calendar `{cal_name}`"))
                })?;
                let av = self.eval_expr(&args[0], env)?;
                let bv = self.eval_expr(&args[1], env)?;
                match (av, bv) {
                    (EvalVal::NeedsAdjudication(r), _) | (_, EvalVal::NeedsAdjudication(r)) => {
                        Ok(EvalVal::NeedsAdjudication(r))
                    }
                    (
                        EvalVal::Unknown {
                            missing_facts: mut a,
                        },
                        EvalVal::Unknown { missing_facts: b },
                    ) => {
                        a.extend(b);
                        Ok(EvalVal::Unknown { missing_facts: a })
                    }
                    (EvalVal::Unknown { missing_facts }, _)
                    | (_, EvalVal::Unknown { missing_facts }) => {
                        Ok(EvalVal::Unknown { missing_facts })
                    }
                    (
                        EvalVal::Known {
                            value: Value::Date(a),
                            evidence: e1,
                        },
                        EvalVal::Known {
                            value: Value::Date(b),
                            evidence: e2,
                        },
                    ) => Ok(EvalVal::known_with_evidence(
                        Value::Int(i128::from(business_days_between(a, b, &cal))),
                        e1.min(e2),
                    )),
                    _ => Err(EvalError::Runtime(
                        "business_days_between expects (Date, Date [, Calendar])".to_string(),
                    )),
                }
            }
            _ => Err(EvalError::Runtime(format!(
                "unknown calendar builtin `{name}`"
            ))),
        }
    }
}

fn weaken_evidence(val: EvalVal, cond_ev: EvidenceStandard) -> EvalVal {
    match val {
        EvalVal::Known { value, evidence } => EvalVal::Known {
            value,
            evidence: evidence.min(cond_ev),
        },
        other => other,
    }
}

fn pattern_matches(
    pat: &Pattern,
    val: &Value,
    ev: EvidenceStandard,
    env: &mut BTreeMap<String, EvalVal>,
) -> bool {
    match pat {
        Pattern::Wildcard => true,
        Pattern::Ident(name) => {
            env.insert(name.clone(), EvalVal::known_with_evidence(val.clone(), ev));
            true
        }
        Pattern::Variant { path, binding } => {
            if let Value::Enum {
                enum_name,
                variant,
                payload,
            } = val
            {
                if path.len() == 2 && path[0] == *enum_name && path[1] == *variant {
                    if let (Some(bvar), Some(p)) = (binding, payload)
                        && bvar != "_"
                    {
                        env.insert(bvar.clone(), weaken_evidence((**p).clone(), ev));
                    }
                    true
                } else {
                    false
                }
            } else {
                false
            }
        }
        Pattern::BoolLit(b) => matches!(val, Value::Bool(v) if v == b),
        Pattern::IntLit(i) => matches!(val, Value::Int(v) if v == i),
        Pattern::StringLit(s) => matches!(val, Value::String(v) if v == s),
    }
}

fn values_equal(a: &Value, b: &Value) -> bool {
    if a == b {
        return true;
    }
    match (a, b) {
        (Value::Int(i), Value::Decimal(d)) | (Value::Decimal(d), Value::Int(i)) => {
            ExactDecimal::from_int(*i) == *d
        }
        (Value::Party(p), Value::String(s)) | (Value::String(s), Value::Party(p)) => p == s,
        (
            Value::Duration {
                amount: a1,
                unit: u1,
            },
            Value::Duration {
                amount: a2,
                unit: u2,
            },
        ) => duration_to_hours(*a1, *u1) == duration_to_hours(*a2, *u2),
        (
            Value::Enum {
                enum_name: e1,
                variant: v1,
                payload: p1,
            },
            Value::Enum {
                enum_name: e2,
                variant: v2,
                payload: p2,
            },
        ) => {
            e1 == e2
                && v1 == v2
                && match (p1.as_deref(), p2.as_deref()) {
                    (None, None) => true,
                    (
                        Some(EvalVal::Known { value: x, .. }),
                        Some(EvalVal::Known { value: y, .. }),
                    ) => values_equal(x, y),
                    (x, y) => x == y,
                }
        }
        (Value::Map(m1), Value::Map(m2)) => {
            m1.len() == m2.len()
                && m1.iter().all(|(k1, v1)| {
                    m2.iter().any(|(k2, v2)| {
                        values_equal(k1, k2)
                            && match (v1, v2) {
                                (
                                    EvalVal::Known { value: x, .. },
                                    EvalVal::Known { value: y, .. },
                                ) => values_equal(x, y),
                                _ => v1 == v2,
                            }
                    })
                })
        }
        _ => false,
    }
}

fn apply_binary_values(op: BinaryOp, a: Value, b: Value) -> Result<Value, EvalError> {
    match op {
        BinaryOp::Eq => Ok(Value::Bool(values_equal(&a, &b))),
        BinaryOp::Ne => Ok(Value::Bool(!values_equal(&a, &b))),
        BinaryOp::Lt | BinaryOp::Le | BinaryOp::Gt | BinaryOp::Ge => {
            let ord = if let (Value::Date(d1), Value::Date(d2)) = (&a, &b) {
                d1.cmp(d2)
            } else if let (
                Value::Duration {
                    amount: a1,
                    unit: u1,
                },
                Value::Duration {
                    amount: a2,
                    unit: u2,
                },
            ) = (&a, &b)
            {
                duration_to_hours(*a1, *u1).cmp(&duration_to_hours(*a2, *u2))
            } else {
                let da = a
                    .as_numeric_decimal()
                    .ok_or_else(|| EvalError::Runtime(format!("cannot order {a} and {b}")))?;
                let db = b
                    .as_numeric_decimal()
                    .ok_or_else(|| EvalError::Runtime(format!("cannot order {a} and {b}")))?;
                da.cmp(&db)
            };
            let res = match op {
                BinaryOp::Lt => ord.is_lt(),
                BinaryOp::Le => ord.is_le(),
                BinaryOp::Gt => ord.is_gt(),
                BinaryOp::Ge => ord.is_ge(),
                _ => false,
            };
            Ok(Value::Bool(res))
        }
        BinaryOp::Add => match (a, b) {
            (Value::Int(x), Value::Int(y)) => Ok(Value::Int(x + y)),
            (Value::Decimal(x), Value::Decimal(y)) => Ok(Value::Decimal(x + y)),
            (Value::Int(x), Value::Decimal(y)) | (Value::Decimal(y), Value::Int(x)) => {
                Ok(Value::Decimal(ExactDecimal::from_int(x) + y))
            }
            (Value::Percent(x), Value::Percent(y)) => Ok(Value::Percent(x + y)),
            (
                Value::Money {
                    currency: c1,
                    amount: a1,
                },
                Value::Money {
                    currency: c2,
                    amount: a2,
                },
            ) if c1 == c2 => Ok(Value::Money {
                currency: c1,
                amount: a1 + a2,
            }),
            (
                Value::Physical {
                    amount: a1,
                    unit: u1,
                },
                Value::Physical {
                    amount: a2,
                    unit: u2,
                },
            ) if u1 == u2 => Ok(Value::Physical {
                amount: a1 + a2,
                unit: u1,
            }),
            (Value::Date(d), Value::Duration { amount, unit }) => {
                let delta = i64::try_from(amount).unwrap_or(i64::MAX);
                Ok(Value::Date(add_duration(d, delta, unit)))
            }
            (
                Value::Duration {
                    amount: a1,
                    unit: u1,
                },
                Value::Duration {
                    amount: a2,
                    unit: u2,
                },
            ) => {
                if u1 == u2 {
                    Ok(Value::Duration {
                        amount: a1.saturating_add(a2),
                        unit: u1,
                    })
                } else {
                    Ok(Value::Duration {
                        amount: duration_to_hours(a1, u1).saturating_add(duration_to_hours(a2, u2)),
                        unit: DurationUnit::Hours,
                    })
                }
            }
            (x, y) => Err(EvalError::Runtime(format!("cannot add {x} and {y}"))),
        },
        BinaryOp::Sub => match (a, b) {
            (Value::Int(x), Value::Int(y)) => Ok(Value::Int(x - y)),
            (Value::Decimal(x), Value::Decimal(y)) => Ok(Value::Decimal(x - y)),
            (Value::Int(x), Value::Decimal(y)) => Ok(Value::Decimal(ExactDecimal::from_int(x) - y)),
            (Value::Decimal(x), Value::Int(y)) => Ok(Value::Decimal(x - ExactDecimal::from_int(y))),
            (Value::Percent(x), Value::Percent(y)) => Ok(Value::Percent(x - y)),
            (
                Value::Money {
                    currency: c1,
                    amount: a1,
                },
                Value::Money {
                    currency: c2,
                    amount: a2,
                },
            ) if c1 == c2 => Ok(Value::Money {
                currency: c1,
                amount: a1 - a2,
            }),
            (
                Value::Physical {
                    amount: a1,
                    unit: u1,
                },
                Value::Physical {
                    amount: a2,
                    unit: u2,
                },
            ) if u1 == u2 => Ok(Value::Physical {
                amount: a1 - a2,
                unit: u1,
            }),
            (Value::Date(d), Value::Duration { amount, unit }) => {
                let delta = i64::try_from(amount).unwrap_or(i64::MAX);
                Ok(Value::Date(add_duration(d, delta.saturating_neg(), unit)))
            }
            (Value::Date(d1), Value::Date(d2)) => Ok(Value::Duration {
                amount: i128::from(days_between(d2, d1)),
                unit: DurationUnit::Days,
            }),
            (
                Value::Duration {
                    amount: a1,
                    unit: u1,
                },
                Value::Duration {
                    amount: a2,
                    unit: u2,
                },
            ) => {
                if u1 == u2 {
                    Ok(Value::Duration {
                        amount: a1.saturating_sub(a2),
                        unit: u1,
                    })
                } else {
                    Ok(Value::Duration {
                        amount: duration_to_hours(a1, u1).saturating_sub(duration_to_hours(a2, u2)),
                        unit: DurationUnit::Hours,
                    })
                }
            }
            (x, y) => Err(EvalError::Runtime(format!("cannot subtract {y} from {x}"))),
        },
        BinaryOp::Mul => match (a, b) {
            (Value::Int(x), Value::Int(y)) => Ok(Value::Int(x * y)),
            (Value::Decimal(x), Value::Decimal(y)) => Ok(Value::Decimal(x * y)),
            (Value::Int(x), Value::Decimal(y)) | (Value::Decimal(y), Value::Int(x)) => {
                Ok(Value::Decimal(ExactDecimal::from_int(x) * y))
            }
            (Value::Money { currency, amount }, Value::Percent(p) | Value::Decimal(p))
            | (Value::Percent(p) | Value::Decimal(p), Value::Money { currency, amount }) => {
                Ok(Value::Money {
                    currency,
                    amount: amount * p,
                })
            }
            (Value::Money { currency, amount }, Value::Int(k))
            | (Value::Int(k), Value::Money { currency, amount }) => Ok(Value::Money {
                currency,
                amount: amount * ExactDecimal::from_int(k),
            }),
            (Value::Percent(x), Value::Percent(y)) => Ok(Value::Percent(x * y)),
            (Value::Percent(x), Value::Decimal(y)) | (Value::Decimal(y), Value::Percent(x)) => {
                Ok(Value::Decimal(x * y))
            }
            (Value::Percent(x), Value::Int(k)) | (Value::Int(k), Value::Percent(x)) => {
                Ok(Value::Decimal(x * ExactDecimal::from_int(k)))
            }
            (
                Value::Physical {
                    amount: a1,
                    unit: PhysicalUnit::Feet,
                },
                Value::Physical {
                    amount: a2,
                    unit: PhysicalUnit::Feet,
                },
            ) => Ok(Value::Physical {
                amount: a1 * a2,
                unit: PhysicalUnit::SqFt,
            }),
            (Value::Physical { amount, unit }, other)
            | (other, Value::Physical { amount, unit }) => {
                let f = other.as_numeric_decimal().ok_or_else(|| {
                    EvalError::Runtime(format!("cannot multiply physical unit by {other}"))
                })?;
                Ok(Value::Physical {
                    amount: amount * f,
                    unit,
                })
            }
            (x, y) => Err(EvalError::Runtime(format!("cannot multiply {x} and {y}"))),
        },
        BinaryOp::Div => match (a, b) {
            (_, Value::Int(0)) => Err(EvalError::Runtime("division by zero".to_string())),
            (Value::Int(x), Value::Int(y)) => Ok(Value::Decimal(
                ExactDecimal::from_int(x) / ExactDecimal::from_int(y),
            )),
            (Value::Money { currency, amount }, other) => {
                let d = other
                    .as_numeric_decimal()
                    .ok_or_else(|| EvalError::Runtime(format!("cannot divide money by {other}")))?;
                if d == ExactDecimal::ZERO {
                    return Err(EvalError::Runtime("division by zero".to_string()));
                }
                if matches!(other, Value::Money { .. }) {
                    Ok(Value::Decimal(amount / d))
                } else {
                    Ok(Value::Money {
                        currency,
                        amount: amount / d,
                    })
                }
            }
            (
                Value::Physical {
                    amount: a1,
                    unit: u1,
                },
                Value::Physical {
                    amount: a2,
                    unit: u2,
                },
            ) if u1 == u2 => {
                if a2 == ExactDecimal::ZERO {
                    return Err(EvalError::Runtime("division by zero".to_string()));
                }
                Ok(Value::Decimal(a1 / a2))
            }
            (x, y) => {
                let dx = x
                    .as_numeric_decimal()
                    .ok_or_else(|| EvalError::Runtime(format!("cannot divide {x} by {y}")))?;
                let dy = y
                    .as_numeric_decimal()
                    .ok_or_else(|| EvalError::Runtime(format!("cannot divide {x} by {y}")))?;
                if dy == ExactDecimal::ZERO {
                    return Err(EvalError::Runtime("division by zero".to_string()));
                }
                Ok(Value::Decimal(dx / dy))
            }
        },
        BinaryOp::And | BinaryOp::Or => Err(EvalError::Runtime(
            "logical operators handled via Kleene short-circuit path".to_string(),
        )),
    }
}

fn apply_min_max(op: &str, a: &EvalVal, b: &EvalVal) -> Result<EvalVal, EvalError> {
    match (a, b) {
        (
            EvalVal::Known {
                value: va,
                evidence: e1,
            },
            EvalVal::Known {
                value: vb,
                evidence: e2,
            },
        ) => {
            let da = va
                .as_numeric_decimal()
                .ok_or_else(|| EvalError::Runtime(format!("{op} requires numeric values")))?;
            let db = vb
                .as_numeric_decimal()
                .ok_or_else(|| EvalError::Runtime(format!("{op} requires numeric values")))?;
            let chosen = if (op == "min" && da <= db) || (op == "max" && da >= db) {
                va.clone()
            } else {
                vb.clone()
            };
            Ok(EvalVal::known_with_evidence(chosen, (*e1).min(*e2)))
        }
        (EvalVal::Unknown { missing_facts }, _) | (_, EvalVal::Unknown { missing_facts }) => {
            Ok(EvalVal::Unknown {
                missing_facts: missing_facts.clone(),
            })
        }
        (EvalVal::NeedsAdjudication(r), _) | (_, EvalVal::NeedsAdjudication(r)) => {
            Ok(EvalVal::NeedsAdjudication(r.clone()))
        }
    }
}

fn map_numeric(v: &EvalVal, f: impl FnOnce(ExactDecimal) -> ExactDecimal) -> EvalVal {
    match v {
        EvalVal::Known { value, evidence } => {
            let mapped = match value {
                Value::Decimal(d) => Value::Decimal(f(*d)),
                Value::Percent(d) => Value::Percent(f(*d)),
                Value::Money { currency, amount } => Value::Money {
                    currency: currency.clone(),
                    amount: f(*amount),
                },
                Value::Physical { amount, unit } => Value::Physical {
                    amount: f(*amount),
                    unit: *unit,
                },
                Value::Int(i) => Value::Int(f(ExactDecimal::from_int(*i)).to_int_trunc()),
                other => other.clone(),
            };
            EvalVal::Known {
                value: mapped,
                evidence: *evidence,
            }
        }
        other => other.clone(),
    }
}

fn resolve_simple_bound_type(te: &TypeExpr, program: &CheckedProgram) -> Ty {
    match te {
        TypeExpr::Named(n, _) => match n.as_str() {
            "Bool" => Ty::Bool,
            "Int" => Ty::Int,
            "Decimal" => Ty::Decimal,
            "Percent" => Ty::Percent,
            "Date" => Ty::Date,
            "Duration" => Ty::Duration,
            "String" => Ty::String,
            "Party" => Ty::Party,
            "Feet" => Ty::Physical(PhysicalUnit::Feet),
            "SqFt" => Ty::Physical(PhysicalUnit::SqFt),
            "Mph" => Ty::Physical(PhysicalUnit::Mph),
            "Acres" => Ty::Physical(PhysicalUnit::Acres),
            other if program.structs.contains_key(other) => Ty::Struct(other.to_string()),
            other => Ty::Enum(other.to_string()),
        },
        TypeExpr::Money { currency, .. } => Ty::Money(currency.clone()),
        TypeExpr::Proven {
            inner, standard, ..
        } => Ty::Proven(
            Box::new(resolve_simple_bound_type(inner, program)),
            *standard,
        ),
        TypeExpr::Bounded {
            inner,
            min,
            max,
            inclusive,
            ..
        } => Ty::Bounded {
            inner: Box::new(resolve_simple_bound_type(inner, program)),
            min: expr_to_bound_str(min),
            max: expr_to_bound_str(max),
            inclusive: *inclusive,
        },
        _ => Ty::Any,
    }
}

fn expr_to_bound_str(e: &Expr) -> String {
    match &e.kind {
        ExprKind::IntLit(v) => v.to_string(),
        ExprKind::DecimalLit(s) => s.clone(),
        ExprKind::MoneyLit { amount, .. } => format!("${amount}"),
        ExprKind::PercentLit(s) => format!("{s}%"),
        ExprKind::DateLit(d) => d.to_string(),
        ExprKind::PhysicalLit { amount, unit } => format!("{amount}.{unit}"),
        ExprKind::Unary {
            op: UnaryOp::Neg,
            expr,
        } => format!("-{}", expr_to_bound_str(expr)),
        _ => "0".to_string(),
    }
}

fn make_call_key(rule_name: &str, args: &[EvalVal]) -> String {
    let mut s = format!("{rule_name}(");
    for (i, a) in args.iter().enumerate() {
        if i > 0 {
            s.push(',');
        }
        s.push_str(&a.to_string());
    }
    s.push(')');
    s
}

fn block_has_return(block: &Block) -> bool {
    block.stmts.iter().any(|s| match s {
        Stmt::Return { .. } | Stmt::Require { .. } => true,
        Stmt::Let { value, .. } => expr_has_return(value),
        Stmt::Expr { expr, .. } => expr_has_return(expr),
    }) || block.tail.as_deref().is_some_and(expr_has_return)
}

fn expr_has_return(expr: &Expr) -> bool {
    match &expr.kind {
        ExprKind::Block(b) => block_has_return(b),
        ExprKind::If {
            then_branch,
            else_branch,
            ..
        } => block_has_return(then_branch) || else_branch.as_deref().is_some_and(expr_has_return),
        ExprKind::Match { arms, .. } => arms.iter().any(|a| expr_has_return(&a.body)),
        _ => false,
    }
}

fn extract_calendar_name(arg: Option<&Expr>) -> Result<&str, EvalError> {
    arg.map_or(Ok("USFederal"), |expr| match &expr.kind {
        ExprKind::Ident(name) | ExprKind::StringLit(name) => Ok(name.as_str()),
        _ => Err(EvalError::Runtime(
            "calendar argument must be a calendar identifier or string literal".to_string(),
        )),
    })
}
