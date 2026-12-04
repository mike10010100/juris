use juris_core::bitemporal::resolve_rule_family;
use juris_core::decimal::ExactDecimal;
use juris_core::ir::{CheckedProgram, CheckedRule};
use juris_core::types::Ty;
use juris_syntax::ast::{
    BinaryOp, Block, DateValue, DurationUnit, Expr, ExprKind, MatchArm, Pattern, PhysicalUnit,
    Stmt, TypeExpr, UnaryOp,
};
use std::collections::BTreeMap;
use std::fmt::Write as _;

/// Default maximum length for quantified symbolic `List<T>` variables in SMT lowering.
pub const DEFAULT_SMT_LIST_BOUND: usize = 4;
/// Hard ceiling on bounded symbolic `List<T>` capacity in SMT lowering.
pub const MAX_SMT_LIST_BOUND: usize = 16;

/// Emits clean SMT-LIB2 formulas from `juris` Core IR expressions and rules,
/// including bounded symbolic variables for `discretionary` blocks and `List<T>` collections.
pub struct SmtEmitter<'a> {
    program: &'a CheckedProgram,
    /// Generated `(declare-const ...)` lines.
    pub declarations: Vec<String>,
    /// Generated auxiliary `(assert ...)` lines (bounds, enum tag domains, known facts).
    pub extra_assertions: Vec<String>,
    /// Symbolic variable names and their original `juris` types.
    pub tracked_vars: Vec<(String, Ty)>,
    /// Optional per-variable maximum list lengths inferred from `where len(xs) <= K` guards.
    pub list_bounds: BTreeMap<String, usize>,
    /// Bounded list assumptions introduced during lowering: `(var_name, capacity, exact_from_guard)`.
    pub bounded_list_assumptions: Vec<(String, usize, bool)>,
    /// Optional bitemporal `(event_date, as_of)` snapshot used to resolve rule calls.
    pub temporal_snapshot: Option<(DateValue, DateValue)>,
    /// Shared symbolic discretionary variables keyed by `(citation|adjudicator|return_type)`.
    pub shared_discretionary: BTreeMap<String, String>,
    /// Path-guarded SMT boolean formulas indicating when a `discretionary` block falls through past all safe harbors.
    pub discretionary_triggers: Vec<String>,
    path_cond: Vec<String>,
    /// Active SMT `(let ...)` stack so top-level `discretionary_triggers` remain self-contained.
    let_stack: Vec<(String, String)>,
    /// Counter for unique SSA `(let ...)` symbol naming.
    let_counter: usize,
    /// Counter for unique discretionary symbol naming.
    pub disc_counter: usize,
}

impl<'a> SmtEmitter<'a> {
    /// Construct a new [`SmtEmitter`] bound to `program`.
    pub const fn new(program: &'a CheckedProgram) -> Self {
        Self {
            program,
            declarations: Vec::new(),
            extra_assertions: Vec::new(),
            tracked_vars: Vec::new(),
            list_bounds: BTreeMap::new(),
            bounded_list_assumptions: Vec::new(),
            temporal_snapshot: None,
            shared_discretionary: BTreeMap::new(),
            discretionary_triggers: Vec::new(),
            path_cond: Vec::new(),
            let_stack: Vec::new(),
            let_counter: 0,
            disc_counter: 0,
        }
    }

    /// Construct an [`SmtEmitter`] pinned to a specific bitemporal `(event_date, as_of)` snapshot
    /// and optionally reusing shared discretionary symbols from another emitter.
    pub const fn with_context(
        program: &'a CheckedProgram,
        temporal_snapshot: Option<(DateValue, DateValue)>,
        shared_discretionary: BTreeMap<String, String>,
        disc_counter: usize,
    ) -> Self {
        Self {
            program,
            declarations: Vec::new(),
            extra_assertions: Vec::new(),
            tracked_vars: Vec::new(),
            list_bounds: BTreeMap::new(),
            bounded_list_assumptions: Vec::new(),
            temporal_snapshot,
            shared_discretionary,
            discretionary_triggers: Vec::new(),
            path_cond: Vec::new(),
            let_stack: Vec::new(),
            let_counter: 0,
            disc_counter,
        }
    }

    /// Inspect a `where` guard expression for explicit `len(xs) <= K`, `len(xs) < K`,
    /// or `len(xs) == K` constraints so symbolic lists are sized exactly to the guarded domain.
    pub fn infer_list_bounds_from_guard(&mut self, guard: &Expr) {
        match &guard.kind {
            ExprKind::Binary {
                op: BinaryOp::And,
                left,
                right,
            } => {
                self.infer_list_bounds_from_guard(left);
                self.infer_list_bounds_from_guard(right);
            }
            ExprKind::Binary { op, left, right } => {
                let candidate = match (extract_len_target(left), &right.kind) {
                    (Some(var), ExprKind::IntLit(n)) => match op {
                        BinaryOp::Le | BinaryOp::Eq if *n >= 0 => {
                            usize::try_from(*n).ok().map(|k| (var, k))
                        }
                        BinaryOp::Lt if *n > 0 => usize::try_from(*n - 1).ok().map(|k| (var, k)),
                        _ => None,
                    },
                    _ => match (&left.kind, extract_len_target(right)) {
                        (ExprKind::IntLit(n), Some(var)) => match op {
                            BinaryOp::Ge | BinaryOp::Eq if *n >= 0 => {
                                usize::try_from(*n).ok().map(|k| (var, k))
                            }
                            BinaryOp::Gt if *n > 0 => {
                                usize::try_from(*n - 1).ok().map(|k| (var, k))
                            }
                            _ => None,
                        },
                        _ => None,
                    },
                };
                if let Some((var, k)) = candidate {
                    let capped = k.min(MAX_SMT_LIST_BOUND);
                    self.list_bounds
                        .entry(var)
                        .and_modify(|prev| *prev = (*prev).min(capped))
                        .or_insert(capped);
                }
            }
            _ => {}
        }
    }

    /// Describe any unguarded bounded list assumptions used during SMT lowering.
    pub fn bounded_list_caveat(&self) -> Option<String> {
        let unguarded: Vec<String> = self
            .bounded_list_assumptions
            .iter()
            .filter(|(_, _, exact)| !*exact)
            .map(|(name, cap, _)| format!("`{name}` <= {cap} items"))
            .collect();
        if unguarded.is_empty() {
            None
        } else {
            Some(format!(
                "bounded list verification ({})",
                unguarded.join(", ")
            ))
        }
    }

    fn fresh_let(&mut self, prefix: &str) -> String {
        self.let_counter += 1;
        format!("__{prefix}_{}", self.let_counter)
    }

    fn wrap_active_lets(&self, mut expr: String) -> String {
        for (sym, rhs) in self.let_stack.iter().rev() {
            if expr.contains(sym.as_str()) {
                expr = format!("(let (({sym} {rhs})) {expr})");
            }
        }
        expr
    }

    /// Return an SMT boolean formula that holds iff execution falls through into at least one
    /// `discretionary` block (past all of its `safe_harbor` guards) along a reachable path.
    pub fn entered_discretion_formula(&self) -> String {
        match self.discretionary_triggers.len() {
            0 => "false".to_string(),
            1 => self.discretionary_triggers[0].clone(),
            _ => format!("(or {})", self.discretionary_triggers.join(" ")),
        }
    }

    /// Declare a top-level symbolic variable (flattening structs to scalar SMT fields)
    /// and attach any `Bounded` constraints automatically.
    pub fn declare_var(&mut self, name: &str, ty: &Ty) -> Result<SmtVal, String> {
        match ty {
            Ty::Bounded {
                inner,
                min,
                max,
                inclusive,
            } => {
                let val = self.declare_var(name, inner)?;
                if let SmtVal::Atom(sym) = &val {
                    let lo = bound_str_to_smt(min, inner.base_type())?;
                    let hi = bound_str_to_smt(max, inner.base_type())?;
                    let hi_op = if *inclusive { "<=" } else { "<" };
                    self.extra_assertions.push(format!(
                        "(assert (and (>= {sym} {lo}) ({hi_op} {sym} {hi})))"
                    ));
                }
                Ok(val)
            }
            Ty::Proven(inner, _) | Ty::Presumed { inner, .. } => self.declare_var(name, inner),
            Ty::Struct(sname) => {
                let sinfo = self
                    .program
                    .structs
                    .get(sname)
                    .ok_or_else(|| format!("unknown struct `{sname}` in SMT emitter"))?;
                let mut fields = BTreeMap::new();
                for (fname, fty) in &sinfo.fields {
                    let sub_name = format!("{name}__{fname}");
                    let sub_val = self.declare_var(&sub_name, fty)?;
                    fields.insert(fname.clone(), sub_val);
                }
                Ok(SmtVal::Struct {
                    name: sname.clone(),
                    fields,
                })
            }
            Ty::List(elem_ty) => {
                let (cap, exact_from_guard) = self
                    .list_bounds
                    .get(name)
                    .map_or((DEFAULT_SMT_LIST_BOUND, false), |&k| {
                        (k.min(MAX_SMT_LIST_BOUND), true)
                    });
                self.bounded_list_assumptions
                    .push((name.to_string(), cap, exact_from_guard));
                let len_sym = sanitize_ident(&format!("{name}__len"));
                self.declarations
                    .push(format!("(declare-const {len_sym} Int)"));
                self.tracked_vars.push((len_sym.clone(), Ty::Int));
                self.extra_assertions.push(format!(
                    "(assert (and (>= {len_sym} 0) (<= {len_sym} {cap})))"
                ));
                let mut slots = Vec::with_capacity(cap);
                for idx in 0..cap {
                    let elem_name = format!("{name}__{idx}");
                    let elem_val = self.declare_var(&elem_name, elem_ty)?;
                    slots.push((format!("(< {idx} {len_sym})"), elem_val));
                }
                Ok(SmtVal::List {
                    elem_ty: (**elem_ty).clone(),
                    slots,
                })
            }
            Ty::Enum(ename) => {
                let sym = sanitize_ident(name);
                self.declarations.push(format!("(declare-const {sym} Int)"));
                self.tracked_vars.push((sym.clone(), ty.clone()));
                if let Some(einfo) = self.program.enums.get(ename)
                    && !einfo.variants.is_empty()
                {
                    self.extra_assertions.push(format!(
                        "(assert (and (>= {sym} 0) (< {sym} {})))",
                        einfo.variants.len()
                    ));
                }
                Ok(SmtVal::Atom(sym))
            }
            _ => {
                let sym = sanitize_ident(name);
                let sort = ty_to_smt_sort(ty)?;
                self.declarations
                    .push(format!("(declare-const {sym} {sort})"));
                self.tracked_vars.push((sym.clone(), ty.clone()));
                Ok(SmtVal::Atom(sym))
            }
        }
    }

    /// Lower an AST [`Expr`] to an [`SmtVal`] under symbolic environment `env`.
    pub fn emit_expr(
        &mut self,
        expr: &Expr,
        env: &BTreeMap<String, SmtVal>,
    ) -> Result<SmtVal, String> {
        match &expr.kind {
            ExprKind::BoolLit(b) => Ok(SmtVal::Atom(if *b { "true" } else { "false" }.to_string())),
            ExprKind::IntLit(i) => Ok(SmtVal::Atom(if *i < 0 {
                format!("(- {})", -i)
            } else {
                i.to_string()
            })),
            ExprKind::DecimalLit(s)
            | ExprKind::MoneyLit { amount: s, .. }
            | ExprKind::PhysicalLit { amount: s, .. } => {
                let d = ExactDecimal::parse(s)?;
                Ok(SmtVal::Atom(d.to_smt_real()))
            }
            ExprKind::PercentLit(s) => {
                let d = ExactDecimal::parse_percent(s)?;
                Ok(SmtVal::Atom(d.to_smt_real()))
            }
            ExprKind::DateLit(d) => {
                let days = juris_core::date::days_from_civil(*d);
                Ok(SmtVal::Atom(if days < 0 {
                    format!("(- {})", -days)
                } else {
                    days.to_string()
                }))
            }
            ExprKind::DurationLit { amount, unit } => {
                let days = match unit {
                    DurationUnit::Days => *amount,
                    DurationUnit::Months => amount.saturating_mul(30),
                    DurationUnit::Years => amount.saturating_mul(365),
                };
                Ok(SmtVal::Atom(if days < 0 {
                    format!("(- {})", -days)
                } else {
                    days.to_string()
                }))
            }
            ExprKind::Presumed {
                default_expr,
                rebuttal,
                ..
            } => {
                let d = self.emit_expr(default_expr, env)?.as_atom()?;
                let r = self.emit_expr(rebuttal, env)?.as_atom()?;
                Ok(SmtVal::Atom(format!("(ite {r} (not {d}) {d})")))
            }
            ExprKind::Ident(name) => env
                .get(name)
                .cloned()
                .ok_or_else(|| format!("unbound SMT variable `{name}`")),
            ExprKind::Path(segs) => {
                if segs.len() == 2
                    && let Some(einfo) = self.program.enums.get(&segs[0])
                    && let Some(idx) = einfo.variants.iter().position(|(v, _)| v == &segs[1])
                {
                    return Ok(SmtVal::Atom(idx.to_string()));
                }
                Err(format!("cannot lower path `{}` to SMT", segs.join("::")))
            }
            ExprKind::ListLit(elems) => {
                let mut slots = Vec::with_capacity(elems.len());
                for el in elems {
                    slots.push(("true".to_string(), self.emit_expr(el, env)?));
                }
                Ok(SmtVal::List {
                    elem_ty: Ty::Any,
                    slots,
                })
            }
            ExprKind::Index { target, index } => {
                let tv = self.emit_expr(target, env)?;
                let idx = self.emit_expr(index, env)?.as_atom()?;
                match tv {
                    SmtVal::List { slots, .. } => {
                        if slots.is_empty() {
                            return Err("cannot index empty list in SMT".to_string());
                        }
                        let mut iter = slots.into_iter().enumerate().rev();
                        let (_, (_, mut acc)) = iter
                            .next()
                            .ok_or_else(|| "cannot index empty list in SMT".to_string())?;
                        for (i, (_, elem)) in iter {
                            acc = ite_smt_val(&format!("(= {idx} {i})"), elem, acc)?;
                        }
                        Ok(acc)
                    }
                    _ => Err("cannot index non-list SMT value".to_string()),
                }
            }
            ExprKind::StructLit { name, fields } => {
                let mut map = BTreeMap::new();
                for (fname, fexpr) in fields {
                    map.insert(fname.clone(), self.emit_expr(fexpr, env)?);
                }
                Ok(SmtVal::Struct {
                    name: name.clone(),
                    fields: map,
                })
            }
            ExprKind::FieldAccess { target, field } => {
                let tv = self.emit_expr(target, env)?;
                match tv {
                    SmtVal::Struct { fields, .. } => fields
                        .get(field)
                        .cloned()
                        .ok_or_else(|| format!("missing struct field `{field}` in SMT")),
                    SmtVal::Atom(_) | SmtVal::List { .. } => Err(format!(
                        "cannot access field `{field}` on non-struct SMT value"
                    )),
                }
            }
            ExprKind::Unary { op, expr: inner } => {
                let v = self.emit_expr(inner, env)?.as_atom()?;
                match op {
                    UnaryOp::Not => Ok(SmtVal::Atom(format!("(not {v})"))),
                    UnaryOp::Neg => Ok(SmtVal::Atom(format!("(- {v})"))),
                }
            }
            ExprKind::Binary { op, left, right } => {
                let l = self.emit_expr(left, env)?.as_atom()?;
                let r = self.emit_expr(right, env)?.as_atom()?;
                let sym = match op {
                    BinaryOp::Add => "+",
                    BinaryOp::Sub => "-",
                    BinaryOp::Mul => "*",
                    BinaryOp::Div => "/",
                    BinaryOp::Eq => "=",
                    BinaryOp::Ne => return Ok(SmtVal::Atom(format!("(not (= {l} {r}))"))),
                    BinaryOp::Lt => "<",
                    BinaryOp::Le => "<=",
                    BinaryOp::Gt => ">",
                    BinaryOp::Ge => ">=",
                    BinaryOp::And => "and",
                    BinaryOp::Or => "or",
                };
                Ok(SmtVal::Atom(format!("({sym} {l} {r})")))
            }
            ExprKind::InList { item, list } => {
                let iv = self.emit_expr(item, env)?.as_atom()?;
                let lv = self.emit_expr(list, env)?;
                if let SmtVal::List { slots, .. } = lv {
                    if slots.is_empty() {
                        return Ok(SmtVal::Atom("false".to_string()));
                    }
                    let mut eqs = Vec::with_capacity(slots.len());
                    for (present, el) in slots {
                        let ev = el.as_atom()?;
                        if present == "true" {
                            eqs.push(format!("(= {iv} {ev})"));
                        } else {
                            eqs.push(format!("(and {present} (= {iv} {ev}))"));
                        }
                    }
                    if eqs.len() == 1 {
                        Ok(SmtVal::Atom(
                            eqs.pop().unwrap_or_else(|| "false".to_string()),
                        ))
                    } else {
                        Ok(SmtVal::Atom(format!("(or {})", eqs.join(" "))))
                    }
                } else {
                    Err("SMT lowering of `in` requires a List".to_string())
                }
            }
            ExprKind::If {
                cond,
                then_branch,
                else_branch,
            } => {
                let c = self.emit_expr(cond, env)?.as_atom()?;
                self.path_cond.push(c.clone());
                let t = self.emit_block(then_branch, env)?;
                self.path_cond.pop();
                let e = match else_branch {
                    Some(eb) => {
                        self.path_cond.push(format!("(not {c})"));
                        let ev = self.emit_expr(eb, env)?;
                        self.path_cond.pop();
                        ev
                    }
                    None => SmtVal::Atom("0.0".to_string()),
                };
                ite_smt_val(&c, t, e)
            }
            ExprKind::Match { scrutinee, arms } => {
                let sv = self.emit_expr(scrutinee, env)?.as_atom()?;
                self.emit_match_arms(&sv, arms, env)
            }
            ExprKind::Block(b) => self.emit_block(b, env),
            ExprKind::Discretionary(d) => {
                let ret_ty = resolve_smt_type(self.program, &d.return_type);
                let disc_key = format!("{}|{}|{}", d.citation, d.adjudicator, ret_ty);
                let fallback = if let Some(existing) = self.shared_discretionary.get(&disc_key) {
                    existing.clone()
                } else {
                    self.disc_counter += 1;
                    let sym_name = format!(
                        "__discretionary_{}_{}",
                        sanitize_ident(&d.adjudicator),
                        self.disc_counter
                    );
                    let sym = self.declare_var(&sym_name, &ret_ty)?.as_atom()?;
                    self.shared_discretionary.insert(disc_key, sym.clone());
                    sym
                };

                let mut sh_conds = Vec::with_capacity(d.safe_harbors.len());
                let mut sh_pairs = Vec::with_capacity(d.safe_harbors.len());
                for sh in &d.safe_harbors {
                    let cond = self.emit_expr(&sh.condition, env)?.as_atom()?;
                    let res = self.emit_expr(&sh.result, env)?.as_atom()?;
                    sh_conds.push(cond.clone());
                    sh_pairs.push((cond, res));
                }

                // Path-sensitive discretionary fallthrough condition:
                // all enclosing branch guards hold AND none of the safe harbors matched.
                let mut trigger_parts = self.path_cond.clone();
                for c in &sh_conds {
                    trigger_parts.push(format!("(not {c})"));
                }
                let trigger = match trigger_parts.len() {
                    0 => "true".to_string(),
                    1 => trigger_parts[0].clone(),
                    _ => format!("(and {})", trigger_parts.join(" ")),
                };
                let closed_trigger = self.wrap_active_lets(trigger);
                self.discretionary_triggers.push(closed_trigger);

                let mut acc = fallback;
                for (cond, res) in sh_pairs.into_iter().rev() {
                    acc = format!("(ite {cond} {res} {acc})");
                }
                Ok(SmtVal::Atom(acc))
            }
            ExprKind::Call { callee, args } => {
                let name = match &callee.kind {
                    ExprKind::Ident(n) => n.as_str(),
                    _ => return Err("unsupported complex callee in SMT".to_string()),
                };
                match name {
                    "min" if args.len() == 2 => {
                        let a = self.emit_expr(&args[0], env)?.as_atom()?;
                        let b = self.emit_expr(&args[1], env)?.as_atom()?;
                        Ok(SmtVal::Atom(self.emit_minmax_let("<=", a, b)))
                    }
                    "max" if args.len() == 2 => {
                        let a = self.emit_expr(&args[0], env)?.as_atom()?;
                        let b = self.emit_expr(&args[1], env)?.as_atom()?;
                        Ok(SmtVal::Atom(self.emit_minmax_let(">=", a, b)))
                    }
                    "clamp" if args.len() == 3 => {
                        let x = self.emit_expr(&args[0], env)?.as_atom()?;
                        let lo = self.emit_expr(&args[1], env)?.as_atom()?;
                        let hi = self.emit_expr(&args[2], env)?.as_atom()?;
                        Ok(SmtVal::Atom(self.emit_clamp_let(x, lo, hi)))
                    }
                    "abs" if args.len() == 1 => {
                        let x = self.emit_expr(&args[0], env)?.as_atom()?;
                        if is_simple_atom(&x) {
                            Ok(SmtVal::Atom(format!("(ite (< {x} 0.0) (- {x}) {x})")))
                        } else {
                            let sx = self.fresh_let("abs");
                            Ok(SmtVal::Atom(format!(
                                "(let (({sx} {x})) (ite (< {sx} 0.0) (- {sx}) {sx}))"
                            )))
                        }
                    }
                    "floor_dollars" if args.len() == 1 => {
                        let x = self.emit_expr(&args[0], env)?.as_atom()?;
                        Ok(SmtVal::Atom(format!("(to_real (to_int {x}))")))
                    }
                    "ceil_dollars" if args.len() == 1 => {
                        let x = self.emit_expr(&args[0], env)?.as_atom()?;
                        Ok(SmtVal::Atom(format!("(- (to_real (to_int (- {x}))))")))
                    }
                    "round_half_up" if args.len() == 1 => {
                        let x = self.emit_expr(&args[0], env)?.as_atom()?;
                        Ok(SmtVal::Atom(format!("(to_real (to_int (+ {x} 0.5)))")))
                    }
                    "days_between" if args.len() == 2 => {
                        let a = self.emit_expr(&args[0], env)?.as_atom()?;
                        let b = self.emit_expr(&args[1], env)?.as_atom()?;
                        Ok(SmtVal::Atom(format!("(- {b} {a})")))
                    }
                    "len" if args.len() == 1 => {
                        let lv = self.emit_expr(&args[0], env)?;
                        match lv {
                            SmtVal::List { slots, .. } => {
                                if slots.is_empty() {
                                    return Ok(SmtVal::Atom("0".to_string()));
                                }
                                if slots.iter().all(|(p, _)| p == "true") {
                                    return Ok(SmtVal::Atom(slots.len().to_string()));
                                }
                                let mut terms = Vec::with_capacity(slots.len());
                                for (present, _) in slots {
                                    if present == "true" {
                                        terms.push("1".to_string());
                                    } else {
                                        terms.push(format!("(ite {present} 1 0)"));
                                    }
                                }
                                if terms.len() == 1 {
                                    Ok(SmtVal::Atom(terms.pop().unwrap_or_else(|| "0".to_string())))
                                } else {
                                    Ok(SmtVal::Atom(format!("(+ {})", terms.join(" "))))
                                }
                            }
                            _ => Err("`len` requires a List in SMT lowering".to_string()),
                        }
                    }
                    "filter" if args.len() == 2 => self.emit_list_filter(&args[0], &args[1], env),
                    "sum" if args.len() == 2 => self.emit_list_sum(&args[0], &args[1], env),
                    "any" if args.len() == 2 => {
                        self.emit_list_quantifier(false, &args[0], &args[1], env)
                    }
                    "all" if args.len() == 2 => {
                        self.emit_list_quantifier(true, &args[0], &args[1], env)
                    }
                    "fold" if args.len() == 3 => {
                        self.emit_list_fold(&args[0], &args[1], &args[2], env)
                    }
                    "evidence" if !args.is_empty() => self.emit_expr(&args[0], env),
                    _ => {
                        let rule = self
                            .resolve_called_rule(name)
                            .ok_or_else(|| format!("undefined rule `{name}` in SMT"))?;
                        self.inline_rule(rule, args, env)
                    }
                }
            }
            _ => Err(format!(
                "expression `{:?}` is not supported in SMT lowering yet",
                expr.kind
            )),
        }
    }

    /// Inline a called rule's body into the current SMT formula, binding non-trivial scalar
    /// arguments via SSA `(let ...)` so repeated parameter uses never cause formula blowup.
    pub fn inline_rule(
        &mut self,
        rule: &CheckedRule,
        args: &[Expr],
        caller_env: &BTreeMap<String, SmtVal>,
    ) -> Result<SmtVal, String> {
        let mut rule_env = BTreeMap::new();
        let mut bindings: Vec<(String, String)> = Vec::new();
        for ((pname, _), arg) in rule.param_types.iter().zip(args.iter()) {
            let val = self.emit_expr(arg, caller_env)?;
            let bound = self.bind_val_ssa("arg", val, &mut bindings);
            rule_env.insert(pname.clone(), bound);
        }
        let stack_mark = self.let_stack.len();
        self.let_stack.extend(bindings.iter().cloned());
        let body = self.emit_block(&rule.decl.body, &rule_env);
        self.let_stack.truncate(stack_mark);
        Ok(wrap_val_with_lets(body?, &bindings))
    }

    /// Inline a rule's body with pre-bound symbolic argument values.
    pub fn inline_rule_with_vals(
        &mut self,
        rule: &CheckedRule,
        vals: Vec<(String, SmtVal)>,
    ) -> Result<SmtVal, String> {
        let mut rule_env = BTreeMap::new();
        let mut bindings: Vec<(String, String)> = Vec::new();
        for (k, v) in vals {
            let bound = self.bind_val_ssa("arg", v, &mut bindings);
            rule_env.insert(k, bound);
        }
        let stack_mark = self.let_stack.len();
        self.let_stack.extend(bindings.iter().cloned());
        let body = self.emit_block(&rule.decl.body, &rule_env);
        self.let_stack.truncate(stack_mark);
        Ok(wrap_val_with_lets(body?, &bindings))
    }

    fn bind_val_ssa(
        &mut self,
        prefix: &str,
        val: SmtVal,
        bindings: &mut Vec<(String, String)>,
    ) -> SmtVal {
        match val {
            SmtVal::Atom(s) if !is_simple_atom(&s) => {
                let sym = self.fresh_let(prefix);
                bindings.push((sym.clone(), s));
                SmtVal::Atom(sym)
            }
            SmtVal::Atom(s) => SmtVal::Atom(s),
            SmtVal::Struct { name, fields } => {
                let mut bound_fields = BTreeMap::new();
                for (fname, fval) in fields {
                    bound_fields.insert(fname, self.bind_val_ssa(prefix, fval, bindings));
                }
                SmtVal::Struct {
                    name,
                    fields: bound_fields,
                }
            }
            SmtVal::List { elem_ty, slots } => {
                let mut bound_slots = Vec::with_capacity(slots.len());
                for (present, elem) in slots {
                    let bp = if is_simple_atom(&present) {
                        present
                    } else {
                        let sym = self.fresh_let("lp");
                        bindings.push((sym.clone(), present));
                        sym
                    };
                    let be = self.bind_val_ssa(prefix, elem, bindings);
                    bound_slots.push((bp, be));
                }
                SmtVal::List {
                    elem_ty,
                    slots: bound_slots,
                }
            }
        }
    }

    fn emit_list_filter(
        &mut self,
        list_expr: &Expr,
        lambda_expr: &Expr,
        env: &BTreeMap<String, SmtVal>,
    ) -> Result<SmtVal, String> {
        let SmtVal::List { elem_ty, slots } = self.emit_expr(list_expr, env)? else {
            return Err("`filter` requires a List first argument in SMT".to_string());
        };
        let ExprKind::Lambda { params, body } = &lambda_expr.kind else {
            return Err("`filter` requires a lambda predicate in SMT".to_string());
        };
        let mut out_slots = Vec::with_capacity(slots.len());
        for (present, elem) in slots {
            let mut lenv = env.clone();
            if let Some(p0) = params.first() {
                lenv.insert(p0.clone(), elem.clone());
            }
            let pred = self.emit_expr(body, &lenv)?.as_atom()?;
            let new_present = if present == "true" {
                pred
            } else {
                format!("(and {present} {pred})")
            };
            out_slots.push((new_present, elem));
        }
        Ok(SmtVal::List {
            elem_ty,
            slots: out_slots,
        })
    }

    fn emit_list_sum(
        &mut self,
        list_expr: &Expr,
        lambda_expr: &Expr,
        env: &BTreeMap<String, SmtVal>,
    ) -> Result<SmtVal, String> {
        let SmtVal::List { slots, .. } = self.emit_expr(list_expr, env)? else {
            return Err("`sum` requires a List first argument in SMT".to_string());
        };
        let ExprKind::Lambda { params, body } = &lambda_expr.kind else {
            return Err("`sum` requires a lambda mapper in SMT".to_string());
        };
        let zero = if self.expr_looks_int(body) {
            "0"
        } else {
            "0.0"
        };
        if slots.is_empty() {
            return Ok(SmtVal::Atom(zero.to_string()));
        }
        let mut bindings = Vec::new();
        let mut terms = Vec::with_capacity(slots.len());
        for (present, elem) in slots {
            let mut lenv = env.clone();
            if let Some(p0) = params.first() {
                lenv.insert(p0.clone(), elem);
            }
            let val = self.emit_expr(body, &lenv)?.as_atom()?;
            let term = if present == "true" {
                val
            } else {
                format!("(ite {present} {val} {zero})")
            };
            if is_simple_atom(&term) {
                terms.push(term);
            } else {
                let sym = self.fresh_let("sum");
                bindings.push((sym.clone(), term));
                terms.push(sym);
            }
        }
        let sum_expr = if terms.len() == 1 {
            terms.pop().unwrap_or_else(|| zero.to_string())
        } else {
            format!("(+ {})", terms.join(" "))
        };
        Ok(SmtVal::Atom(wrap_expr_with_lets(sum_expr, &bindings)))
    }

    fn emit_list_quantifier(
        &mut self,
        is_all: bool,
        list_expr: &Expr,
        lambda_expr: &Expr,
        env: &BTreeMap<String, SmtVal>,
    ) -> Result<SmtVal, String> {
        let SmtVal::List { slots, .. } = self.emit_expr(list_expr, env)? else {
            return Err(format!(
                "`{}` requires a List first argument in SMT",
                if is_all { "all" } else { "any" }
            ));
        };
        let ExprKind::Lambda { params, body } = &lambda_expr.kind else {
            return Err("list quantifier requires a lambda predicate in SMT".to_string());
        };
        if slots.is_empty() {
            return Ok(SmtVal::Atom(
                if is_all { "true" } else { "false" }.to_string(),
            ));
        }
        let mut parts = Vec::with_capacity(slots.len());
        for (present, elem) in slots {
            let mut lenv = env.clone();
            if let Some(p0) = params.first() {
                lenv.insert(p0.clone(), elem);
            }
            let pred = self.emit_expr(body, &lenv)?.as_atom()?;
            if present == "true" {
                parts.push(pred);
            } else if is_all {
                parts.push(format!("(=> {present} {pred})"));
            } else {
                parts.push(format!("(and {present} {pred})"));
            }
        }
        if parts.len() == 1 {
            Ok(SmtVal::Atom(
                parts.pop().unwrap_or_else(|| "true".to_string()),
            ))
        } else {
            let op = if is_all { "and" } else { "or" };
            Ok(SmtVal::Atom(format!("({op} {})", parts.join(" "))))
        }
    }

    fn emit_list_fold(
        &mut self,
        list_expr: &Expr,
        init_expr: &Expr,
        lambda_expr: &Expr,
        env: &BTreeMap<String, SmtVal>,
    ) -> Result<SmtVal, String> {
        let SmtVal::List { slots, .. } = self.emit_expr(list_expr, env)? else {
            return Err("`fold` requires a List first argument in SMT".to_string());
        };
        let ExprKind::Lambda { params, body } = &lambda_expr.kind else {
            return Err("`fold` requires a 2-argument lambda in SMT".to_string());
        };
        let mut bindings = Vec::new();
        let init_val = self.emit_expr(init_expr, env)?;
        let mut acc = self.bind_val_ssa("fold", init_val, &mut bindings);
        for (present, elem) in slots {
            let mut lenv = env.clone();
            if let Some(p0) = params.first() {
                lenv.insert(p0.clone(), acc.clone());
            }
            if let Some(p1) = params.get(1) {
                lenv.insert(p1.clone(), elem);
            }
            let next = self.emit_expr(body, &lenv)?;
            let merged = if present == "true" {
                next
            } else {
                ite_smt_val(&present, next, acc)?
            };
            acc = self.bind_val_ssa("fold", merged, &mut bindings);
        }
        Ok(wrap_val_with_lets(acc, &bindings))
    }

    fn expr_looks_int(&self, expr: &Expr) -> bool {
        match &expr.kind {
            ExprKind::IntLit(_) | ExprKind::DateLit(_) | ExprKind::DurationLit { .. } => true,
            ExprKind::FieldAccess { field, .. } => self.program.structs.values().any(|s| {
                s.fields
                    .iter()
                    .any(|(f, t)| f == field && matches!(t.base_type(), Ty::Int | Ty::Date))
            }),
            ExprKind::Call { callee, .. } => match &callee.kind {
                ExprKind::Ident(n) if n == "len" || n == "days_between" => true,
                ExprKind::Ident(n) => self
                    .program
                    .rules
                    .iter()
                    .find(|r| r.name == *n)
                    .is_some_and(|r| matches!(r.return_type.base_type(), Ty::Int | Ty::Date)),
                _ => false,
            },
            _ => false,
        }
    }

    fn emit_minmax_let(&mut self, cmp_op: &str, a: String, b: String) -> String {
        let mut binds = Vec::new();
        let sa = if is_simple_atom(&a) {
            a
        } else {
            let sym = self.fresh_let("mm");
            binds.push((sym.clone(), a));
            sym
        };
        let sb = if is_simple_atom(&b) {
            b
        } else {
            let sym = self.fresh_let("mm");
            binds.push((sym.clone(), b));
            sym
        };
        let body = format!("(ite ({cmp_op} {sa} {sb}) {sa} {sb})");
        wrap_expr_with_lets(body, &binds)
    }

    fn emit_clamp_let(&mut self, x: String, lo: String, hi: String) -> String {
        let mut binds = Vec::new();
        let sx = if is_simple_atom(&x) {
            x
        } else {
            let sym = self.fresh_let("cl");
            binds.push((sym.clone(), x));
            sym
        };
        let slo = if is_simple_atom(&lo) {
            lo
        } else {
            let sym = self.fresh_let("cl");
            binds.push((sym.clone(), lo));
            sym
        };
        let shi = if is_simple_atom(&hi) {
            hi
        } else {
            let sym = self.fresh_let("cl");
            binds.push((sym.clone(), hi));
            sym
        };
        let body = format!("(ite (< {sx} {slo}) {slo} (ite (> {sx} {shi}) {shi} {sx}))");
        wrap_expr_with_lets(body, &binds)
    }

    /// Lower a statement [`Block`] to an [`SmtVal`].
    pub fn emit_block(
        &mut self,
        block: &Block,
        env: &BTreeMap<String, SmtVal>,
    ) -> Result<SmtVal, String> {
        self.emit_stmts(&block.stmts, block.tail.as_deref(), env)
    }

    fn emit_stmts(
        &mut self,
        stmts: &[Stmt],
        tail: Option<&Expr>,
        env: &BTreeMap<String, SmtVal>,
    ) -> Result<SmtVal, String> {
        if stmts.is_empty() {
            return tail.map_or_else(
                || Ok(SmtVal::Atom("0.0".to_string())),
                |t| self.emit_expr(t, env),
            );
        }

        let (first, rest) = (&stmts[0], &stmts[1..]);
        match first {
            Stmt::Let { name, value, .. } => {
                let v = self.emit_expr(value, env)?;
                let mut bindings = Vec::new();
                let bound = self.bind_val_ssa("l", v, &mut bindings);
                let mut next_env = env.clone();
                next_env.insert(name.clone(), bound);
                let stack_mark = self.let_stack.len();
                self.let_stack.extend(bindings.iter().cloned());
                let cont = self.emit_stmts(rest, tail, &next_env);
                self.let_stack.truncate(stack_mark);
                Ok(wrap_val_with_lets(cont?, &bindings))
            }
            Stmt::Require {
                cond, else_expr, ..
            } => {
                let c = self.emit_expr(cond, env)?.as_atom()?;
                self.path_cond.push(format!("(not {c})"));
                let else_v = self.emit_expr(else_expr, env)?;
                self.path_cond.pop();
                self.path_cond.push(c.clone());
                let cont_v = self.emit_stmts(rest, tail, env)?;
                self.path_cond.pop();
                ite_smt_val(&c, cont_v, else_v)
            }
            Stmt::Return { value, .. } => self.emit_expr(value, env),
            Stmt::Expr { expr, .. } => {
                let v = self.emit_expr(expr, env)?;
                if rest.is_empty() && tail.is_none() {
                    Ok(v)
                } else {
                    self.emit_stmts(rest, tail, env)
                }
            }
        }
    }

    fn emit_match_arms(
        &mut self,
        scrutinee: &str,
        arms: &[MatchArm],
        env: &BTreeMap<String, SmtVal>,
    ) -> Result<SmtVal, String> {
        if arms.is_empty() {
            return Err("empty match in SMT".to_string());
        }
        let mut acc: Option<String> = None;
        for arm in arms.iter().rev() {
            let body = self.emit_expr(&arm.body, env)?.as_atom()?;
            acc = Some(match (&arm.pattern, acc) {
                (Pattern::Variant(segs), Some(else_e)) => {
                    let tag = if segs.len() == 2 {
                        self.program
                            .enums
                            .get(&segs[0])
                            .and_then(|e| e.variants.iter().position(|(v, _)| v == &segs[1]))
                            .unwrap_or(0)
                    } else {
                        0
                    };
                    format!("(ite (= {scrutinee} {tag}) {body} {else_e})")
                }
                (Pattern::IntLit(i), Some(else_e)) => {
                    format!("(ite (= {scrutinee} {i}) {body} {else_e})")
                }
                (Pattern::BoolLit(b), Some(else_e)) => {
                    format!("(ite (= {scrutinee} {b}) {body} {else_e})")
                }
                _ => body,
            });
        }
        acc.map(SmtVal::Atom)
            .ok_or_else(|| "empty match in SMT".to_string())
    }

    /// Attempt to extract two scalar multiplicative factors `(a, b)` when `expr` is directly `a * b`
    /// or calls a pure wrapper rule whose body consists only of `let` bindings terminating in `a * b`.
    /// Used by sound bilinear monotonicity decomposition in `verify`.
    pub fn emit_bilinear_factors(
        &mut self,
        expr: &Expr,
        env: &BTreeMap<String, SmtVal>,
    ) -> Result<Option<(String, String)>, String> {
        match &expr.kind {
            ExprKind::Binary {
                op: BinaryOp::Mul,
                left,
                right,
            } => {
                let a = self.emit_expr(left, env)?.as_atom()?;
                let b = self.emit_expr(right, env)?.as_atom()?;
                Ok(Some((a, b)))
            }
            ExprKind::Call { callee, args } => {
                let ExprKind::Ident(name) = &callee.kind else {
                    return Ok(None);
                };
                let Some(rule) = self.resolve_called_rule(name) else {
                    return Ok(None);
                };
                if rule.decl.is_fixpoint || !rule.inferred_effects.is_pure() {
                    return Ok(None);
                }
                if !rule
                    .decl
                    .body
                    .stmts
                    .iter()
                    .all(|s| matches!(s, Stmt::Let { .. }))
                {
                    return Ok(None);
                }
                let Some(tail) = rule.decl.body.tail.as_deref() else {
                    return Ok(None);
                };
                let ExprKind::Binary {
                    op: BinaryOp::Mul,
                    left,
                    right,
                } = &tail.kind
                else {
                    return Ok(None);
                };
                let mut rule_env = BTreeMap::new();
                let mut bindings = Vec::new();
                for ((pname, _), arg) in rule.param_types.iter().zip(args.iter()) {
                    let val = self.emit_expr(arg, env)?;
                    let bound = self.bind_val_ssa("arg", val, &mut bindings);
                    rule_env.insert(pname.clone(), bound);
                }
                for stmt in &rule.decl.body.stmts {
                    if let Stmt::Let {
                        name: lname, value, ..
                    } = stmt
                    {
                        let val = self.emit_expr(value, &rule_env)?;
                        let bound = self.bind_val_ssa("l", val, &mut bindings);
                        rule_env.insert(lname.clone(), bound);
                    }
                }
                let a = self.emit_expr(left, &rule_env)?.as_atom()?;
                let b = self.emit_expr(right, &rule_env)?.as_atom()?;
                Ok(Some((
                    wrap_expr_with_lets(a, &bindings),
                    wrap_expr_with_lets(b, &bindings),
                )))
            }
            _ => Ok(None),
        }
    }

    /// Assemble the complete SMT-LIB2 script asserting `main_assertion`.
    pub fn build_script(&self, main_assertion: &str) -> String {
        let mut s = String::new();
        s.push_str("(set-logic ALL)\n");
        for d in &self.declarations {
            s.push_str(d);
            s.push('\n');
        }
        for a in &self.extra_assertions {
            s.push_str(a);
            s.push('\n');
        }
        let _ = writeln!(s, "(assert {main_assertion})");
        s.push_str("(check-sat)\n");
        s.push_str("(get-model)\n");
        s
    }

    fn resolve_called_rule(&self, name: &str) -> Option<&'a CheckedRule> {
        if let Some((event_date, as_of)) = self.temporal_snapshot {
            let res = resolve_rule_family(self.program, name, event_date, as_of);
            if let Some(&winner_idx) = res.winners.first() {
                return self.program.rules.get(winner_idx);
            }
        }
        self.program.rules.iter().find(|r| r.name == name)
    }
}

/// Lowered SMT-LIB2 representation of a scalar formula, flattened struct, or bounded list.
#[derive(Debug, Clone)]
pub enum SmtVal {
    /// Scalar SMT-LIB2 term string.
    Atom(String),
    /// Struct record lowered to field-level SMT values.
    Struct {
        /// Struct type name.
        name: String,
        /// Lowered fields keyed by name.
        fields: BTreeMap<String, Self>,
    },
    /// Bounded list lowered to fixed-capacity `(present_cond_smt, element_val)` slots.
    List {
        /// Element `juris` type (when known).
        elem_ty: Ty,
        /// Per-slot `(presence_guard_bool_smt, element_value)` pairs.
        slots: Vec<(String, Self)>,
    },
}

impl SmtVal {
    /// Extract the underlying scalar SMT-LIB2 term string.
    pub fn as_atom(&self) -> Result<String, String> {
        match self {
            Self::Atom(s) => Ok(s.clone()),
            Self::Struct { name, .. } => {
                Err(format!("expected scalar SMT value, found struct `{name}`"))
            }
            Self::List { .. } => Err("expected scalar SMT value, found List".to_string()),
        }
    }
}

fn ite_smt_val(cond: &str, then_v: SmtVal, else_v: SmtVal) -> Result<SmtVal, String> {
    match (then_v, else_v) {
        (SmtVal::Atom(t), SmtVal::Atom(e)) => Ok(SmtVal::Atom(format!("(ite {cond} {t} {e})"))),
        (
            SmtVal::Struct {
                name,
                fields: t_fields,
            },
            SmtVal::Struct {
                fields: mut e_fields,
                ..
            },
        ) => {
            let mut merged = BTreeMap::new();
            for (k, tv) in t_fields {
                let ev = e_fields
                    .remove(&k)
                    .ok_or_else(|| format!("mismatched struct field `{k}` in SMT ite"))?;
                merged.insert(k, ite_smt_val(cond, tv, ev)?);
            }
            Ok(SmtVal::Struct {
                name,
                fields: merged,
            })
        }
        (
            SmtVal::List {
                elem_ty,
                slots: t_slots,
            },
            SmtVal::List { slots: e_slots, .. },
        ) if t_slots.len() == e_slots.len() => {
            let mut merged = Vec::with_capacity(t_slots.len());
            for ((tp, tv), (ep, ev)) in t_slots.into_iter().zip(e_slots) {
                let p = if tp == ep {
                    tp
                } else {
                    format!("(ite {cond} {tp} {ep})")
                };
                merged.push((p, ite_smt_val(cond, tv, ev)?));
            }
            Ok(SmtVal::List {
                elem_ty,
                slots: merged,
            })
        }
        _ => Err("mismatched SMT value shapes across conditional branches".to_string()),
    }
}

fn extract_len_target(expr: &Expr) -> Option<String> {
    if let ExprKind::Call { callee, args } = &expr.kind
        && matches!(&callee.kind, ExprKind::Ident(n) if n == "len")
        && args.len() == 1
    {
        return flatten_var_path(&args[0]);
    }
    None
}

fn flatten_var_path(expr: &Expr) -> Option<String> {
    match &expr.kind {
        ExprKind::Ident(n) => Some(n.clone()),
        ExprKind::FieldAccess { target, field } => {
            Some(format!("{}__{field}", flatten_var_path(target)?))
        }
        _ => None,
    }
}

/// Map a resolved `juris` [`Ty`] to its SMT-LIB2 sort name.
pub fn ty_to_smt_sort(ty: &Ty) -> Result<&'static str, String> {
    match ty.base_type() {
        Ty::Bool => Ok("Bool"),
        Ty::Int | Ty::Date | Ty::Duration | Ty::Enum(_) => Ok("Int"),
        Ty::Decimal | Ty::Percent | Ty::Money(_) | Ty::Physical(_) => Ok("Real"),
        other => Err(format!(
            "type `{other}` cannot be directly lowered to an SMT sort"
        )),
    }
}

fn bound_str_to_smt(raw: &str, ty: &Ty) -> Result<String, String> {
    let s = raw.trim();
    if *ty == Ty::Int {
        let i: i128 = s
            .parse()
            .map_err(|_| format!("invalid Int bound '{raw}'"))?;
        return Ok(if i < 0 {
            format!("(- {})", -i)
        } else {
            i.to_string()
        });
    }
    let clean = s
        .replace(['$', ','], "")
        .trim_end_matches(".ft")
        .trim_end_matches(".sqft")
        .trim_end_matches(".mph")
        .trim_end_matches(".acres")
        .to_string();
    let d = if let Some(p) = clean.strip_suffix('%') {
        ExactDecimal::parse_percent(p)?
    } else {
        ExactDecimal::parse(&clean)?
    };
    Ok(d.to_smt_real())
}

/// Sanitize a `juris` identifier into an SMT-LIB2 safe symbol name.
pub fn sanitize_ident(s: &str) -> String {
    s.chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect()
}

/// Resolve an AST [`TypeExpr`] to a Core [`Ty`] for SMT lowering.
pub fn resolve_smt_type(program: &CheckedProgram, te: &TypeExpr) -> Ty {
    match te {
        TypeExpr::Named(n, _) => match n.as_str() {
            "Bool" => Ty::Bool,
            "Int" => Ty::Int,
            "Decimal" => Ty::Decimal,
            "Percent" => Ty::Percent,
            "Date" => Ty::Date,
            "Feet" => Ty::Physical(PhysicalUnit::Feet),
            "SqFt" => Ty::Physical(PhysicalUnit::SqFt),
            "Mph" => Ty::Physical(PhysicalUnit::Mph),
            "Acres" => Ty::Physical(PhysicalUnit::Acres),
            other => {
                if program.structs.contains_key(other) {
                    Ty::Struct(other.to_string())
                } else if program.enums.contains_key(other) {
                    Ty::Enum(other.to_string())
                } else {
                    Ty::Decimal
                }
            }
        },
        TypeExpr::Money { currency, .. } => Ty::Money(currency.clone()),
        TypeExpr::List(inner, _) => Ty::List(Box::new(resolve_smt_type(program, inner))),
        TypeExpr::Proven {
            inner, standard, ..
        } => Ty::Proven(Box::new(resolve_smt_type(program, inner)), *standard),
        TypeExpr::Bounded {
            inner,
            min,
            max,
            inclusive,
            ..
        } => Ty::Bounded {
            inner: Box::new(resolve_smt_type(program, inner)),
            min: bound_expr_str(min),
            max: bound_expr_str(max),
            inclusive: *inclusive,
        },
        _ => Ty::Decimal,
    }
}

fn is_simple_atom(s: &str) -> bool {
    !s.is_empty() && !s.contains('(') && !s.contains(' ')
}

fn wrap_expr_with_lets(mut body: String, bindings: &[(String, String)]) -> String {
    for (sym, rhs) in bindings.iter().rev() {
        body = format!("(let (({sym} {rhs})) {body})");
    }
    body
}

fn wrap_val_with_lets(val: SmtVal, bindings: &[(String, String)]) -> SmtVal {
    if bindings.is_empty() {
        return val;
    }
    match val {
        SmtVal::Atom(s) => SmtVal::Atom(wrap_expr_with_lets(s, bindings)),
        SmtVal::Struct { name, fields } => SmtVal::Struct {
            name,
            fields: fields
                .into_iter()
                .map(|(k, v)| (k, wrap_val_with_lets(v, bindings)))
                .collect(),
        },
        SmtVal::List { elem_ty, slots } => SmtVal::List {
            elem_ty,
            slots: slots
                .into_iter()
                .map(|(p, v)| {
                    (
                        wrap_expr_with_lets(p, bindings),
                        wrap_val_with_lets(v, bindings),
                    )
                })
                .collect(),
        },
    }
}

fn bound_expr_str(e: &Expr) -> String {
    match &e.kind {
        ExprKind::IntLit(v) => v.to_string(),
        ExprKind::DecimalLit(s) => s.clone(),
        ExprKind::MoneyLit { amount, .. } => format!("${amount}"),
        ExprKind::PercentLit(s) => format!("{s}%"),
        ExprKind::PhysicalLit { amount, unit } => format!("{amount}.{unit}"),
        ExprKind::Unary {
            op: UnaryOp::Neg,
            expr,
        } => format!("-{}", bound_expr_str(expr)),
        _ => "0".to_string(),
    }
}
