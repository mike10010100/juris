use juris_core::bitemporal::resolve_rule_family;
use juris_core::calendar::{
    ResolvedCalendar, holiday_epoch_days_in_range, max_non_business_streak,
};
use juris_core::date::duration_to_hours;
use juris_core::decimal::ExactDecimal;
use juris_core::ir::{CheckedHolding, CheckedInterpretation, CheckedProgram, CheckedRule};
use juris_core::types::Ty;
use juris_syntax::ast::{
    BinaryOp, Block, DateValue, Expr, ExprKind, MatchArm, Pattern, PhysicalUnit, QuantVar, Stmt,
    TypeExpr, UnaryOp,
};
use juris_syntax::span::Span;
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;

/// Classification of a structural branch or guard site recorded for dead-law hunting.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProbeKind {
    /// `if cond { ... }` then-branch reachability.
    IfThen,
    /// `if cond { ... } else { ... }` else-branch reachability.
    IfElse,
    /// `if cond { ... }` (without else) tautology check.
    IfNoElseVacuous,
    /// `require cond else ...` early-return reachability (if unsat, guard is vacuous).
    RequireElse,
    /// `require cond else ...` continuation reachability (if unsat, everything after `require` is dead).
    RequireContinue,
    /// Individual `match` arm reachability (`arm_index` is 1-based).
    MatchArm {
        /// 1-based arm index.
        arm_index: usize,
        /// Rendered pattern text.
        pattern_label: String,
    },
    /// Individual `safe_harbor` reachability inside a `discretionary` block.
    SafeHarbor {
        /// Enclosing discretionary citation.
        citation: String,
        /// Safe-harbor label.
        harbor_name: String,
    },
    /// Fallthrough (`ask(...)`) reachability of a `discretionary` block past all safe harbors.
    DiscretionaryFallthrough {
        /// Discretionary citation.
        citation: String,
        /// Owning adjudicator.
        adjudicator: String,
    },
}

/// Self-contained SMT reachability probe recorded at a rule branch, guard, match arm, or safe harbor.
#[derive(Debug, Clone)]
pub struct ReachabilityProbe {
    /// Probe classification.
    pub kind: ProbeKind,
    /// Human-readable site label.
    pub label: String,
    /// Source span of the site.
    pub span: Span,
    /// Closed SMT-LIB2 boolean formula for the enclosing path condition (parent reachability).
    pub parent_path_smt: String,
    /// Closed SMT-LIB2 boolean formula for reaching this specific site.
    pub reach_smt: String,
}

/// Default maximum length for quantified symbolic `List<T>` / `Map<K, V>` variables in SMT lowering.
pub const DEFAULT_SMT_LIST_BOUND: usize = 4;
/// Hard ceiling on bounded symbolic `List<T>` / `Map<K, V>` capacity in SMT lowering.
pub const MAX_SMT_LIST_BOUND: usize = 16;
/// Default unrolling depth for bounded monotonic `fixpoint` rules in SMT lowering.
pub const DEFAULT_FIXPOINT_UNROLL: usize = 4;
/// Hard ceiling on `fixpoint` recursion unrolling depth in SMT lowering.
pub const MAX_FIXPOINT_UNROLL: usize = 6;

/// Emits clean SMT-LIB2 formulas from `juris` Core IR expressions and rules.
///
/// Supports bounded symbolic variables for `discretionary` blocks, `List<T>` / `Map<K, V>`,
/// tagged enum payloads, and bounded-unrolled `fixpoint` rules.
pub struct SmtEmitter<'a> {
    program: &'a CheckedProgram,
    /// Generated `(declare-const ...)` lines.
    pub declarations: Vec<String>,
    /// Generated auxiliary `(assert ...)` lines (bounds, enum tag domains, known facts).
    pub extra_assertions: Vec<String>,
    /// Symbolic variable names and their original `juris` types.
    pub tracked_vars: Vec<(String, Ty)>,
    /// Optional per-variable maximum list/map lengths inferred from `where len(xs) <= K` guards.
    pub list_bounds: BTreeMap<String, usize>,
    /// Bounded list/map assumptions introduced during lowering: `(var_name, capacity, exact_from_guard)`.
    pub bounded_list_assumptions: Vec<(String, usize, bool)>,
    /// Bounded fixpoint unrolling assumptions introduced during lowering: `(rule_name, max_depth)`.
    pub bounded_fixpoint_assumptions: Vec<(String, usize)>,
    /// Year horizon `(start_year, end_year)` over which statutory holidays are materialized in SMT.
    pub calendar_horizon: (i32, i32),
    /// `true` when all quantified `Date` variables have explicit bounds covered by `calendar_horizon`.
    pub calendar_horizon_exact: bool,
    /// Bounded calendar-horizon assumptions introduced when querying holiday calendars on unbounded dates.
    pub bounded_calendar_assumptions: Vec<(String, i32, i32)>,
    /// Calendar helper `(define-fun ...)` symbols already emitted into `declarations`.
    emitted_calendar_helpers: BTreeSet<String>,
    /// Optional bitemporal `(event_date, as_of)` snapshot used to resolve rule calls.
    pub temporal_snapshot: Option<(DateValue, DateValue)>,
    /// Shared symbolic discretionary uninterpreted functions/constants keyed by
    /// `(citation|adjudicator|return_type|arg_sorts)`.
    pub shared_discretionary: BTreeMap<String, String>,
    /// Stack of flattened `(smt_expr, smt_sort)` parameter tuples for active inlined rules/holdings/interpretations.
    active_call_args: Vec<Vec<(String, &'static str)>>,
    /// Path-guarded SMT boolean formulas indicating when a `discretionary` block falls through past all safe harbors.
    pub discretionary_triggers: Vec<String>,
    /// When `true`, records top-level branch/guard/safe-harbor [`ReachabilityProbe`]s for `juris hunt`.
    pub record_probes: bool,
    /// Recorded reachability probes captured when `record_probes` is enabled.
    pub probes: Vec<ReachabilityProbe>,
    /// Nesting depth of inlined helper rules (`0` = root rule being analyzed).
    inline_depth: usize,
    path_cond: Vec<String>,
    /// Active SMT `(let ...)` stack so top-level `discretionary_triggers` remain self-contained.
    let_stack: Vec<(String, String)>,
    /// Active recursion depth per `fixpoint` rule during bounded unrolling.
    fixpoint_depth: BTreeMap<String, usize>,
    /// Known local/declared variable types (used for `Date +/- Duration` scaling).
    var_types: BTreeMap<String, Ty>,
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
            bounded_fixpoint_assumptions: Vec::new(),
            calendar_horizon: (2020, 2035),
            calendar_horizon_exact: false,
            bounded_calendar_assumptions: Vec::new(),
            emitted_calendar_helpers: BTreeSet::new(),
            temporal_snapshot: None,
            shared_discretionary: BTreeMap::new(),
            active_call_args: Vec::new(),
            discretionary_triggers: Vec::new(),
            record_probes: false,
            probes: Vec::new(),
            inline_depth: 0,
            path_cond: Vec::new(),
            let_stack: Vec::new(),
            fixpoint_depth: BTreeMap::new(),
            var_types: BTreeMap::new(),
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
            bounded_fixpoint_assumptions: Vec::new(),
            calendar_horizon: (2020, 2035),
            calendar_horizon_exact: false,
            bounded_calendar_assumptions: Vec::new(),
            emitted_calendar_helpers: BTreeSet::new(),
            temporal_snapshot,
            shared_discretionary,
            active_call_args: Vec::new(),
            discretionary_triggers: Vec::new(),
            record_probes: false,
            probes: Vec::new(),
            inline_depth: 0,
            path_cond: Vec::new(),
            let_stack: Vec::new(),
            fixpoint_depth: BTreeMap::new(),
            var_types: BTreeMap::new(),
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

    /// Describe any unguarded bounded list/map or fixpoint unrolling assumptions used during SMT lowering.
    pub fn bounded_list_caveat(&self) -> Option<String> {
        let mut parts = Vec::new();
        let unguarded: Vec<String> = self
            .bounded_list_assumptions
            .iter()
            .filter(|(_, _, exact)| !*exact)
            .map(|(name, cap, _)| format!("`{name}` <= {cap} items"))
            .collect();
        if !unguarded.is_empty() {
            parts.push(format!(
                "bounded list verification ({})",
                unguarded.join(", ")
            ));
        }
        if !self.bounded_fixpoint_assumptions.is_empty() {
            let fps: Vec<String> = self
                .bounded_fixpoint_assumptions
                .iter()
                .map(|(name, d)| format!("`{name}` depth {d}"))
                .collect();
            parts.push(format!("bounded fixpoint unrolling ({})", fps.join(", ")));
        }
        if !self.bounded_calendar_assumptions.is_empty() {
            let cals: Vec<String> = self
                .bounded_calendar_assumptions
                .iter()
                .map(|(name, lo, hi)| format!("`{name}` holidays materialized for {lo}..={hi}"))
                .collect();
            parts.push(format!("bounded calendar horizon ({})", cals.join(", ")));
        }
        if parts.is_empty() {
            None
        } else {
            Some(parts.join("; "))
        }
    }

    /// Infer an exact holiday materialization horizon from quantified `Date in lo..=hi` bounds.
    ///
    /// When every quantified `Date` variable carries explicit date bounds, marks the horizon exact
    /// (covering `[min_year - 1 ..= max_year + 1]`) so Z3 emits zero bounded-horizon caveats.
    pub fn infer_calendar_horizon_from_vars(&mut self, vars: &[QuantVar]) {
        let mut saw_date = false;
        let mut all_bounded = true;
        let mut min_y = i32::MAX;
        let mut max_y = i32::MIN;
        for qv in vars {
            match &qv.ty {
                TypeExpr::Bounded {
                    inner, min, max, ..
                } if matches!(inner.as_ref(), TypeExpr::Named(name, _) if name == "Date") => {
                    saw_date = true;
                    if let (ExprKind::DateLit(lo), ExprKind::DateLit(hi)) = (&min.kind, &max.kind) {
                        min_y = min_y.min(lo.year);
                        max_y = max_y.max(hi.year);
                    } else {
                        all_bounded = false;
                    }
                }
                TypeExpr::Named(name, _) if name == "Date" => {
                    saw_date = true;
                    all_bounded = false;
                }
                _ => {}
            }
        }
        if saw_date && all_bounded && min_y <= max_y {
            self.calendar_horizon = (min_y.saturating_sub(1), max_y.saturating_add(1));
            self.calendar_horizon_exact = true;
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

    fn current_path_formula(&self) -> String {
        let raw = match self.path_cond.len() {
            0 => "true".to_string(),
            1 => self.path_cond[0].clone(),
            _ => format!("(and {})", self.path_cond.join(" ")),
        };
        self.wrap_active_lets(raw)
    }

    fn push_probe(&mut self, kind: ProbeKind, label: String, span: Span, extra_conds: &[String]) {
        if !self.record_probes || self.inline_depth > 0 {
            return;
        }
        let parent_path_smt = self.current_path_formula();
        let mut all = Vec::with_capacity(self.path_cond.len() + extra_conds.len());
        all.extend(self.path_cond.iter().cloned());
        all.extend(extra_conds.iter().cloned());
        let raw_reach = match all.len() {
            0 => "true".to_string(),
            1 => all[0].clone(),
            _ => format!("(and {})", all.join(" ")),
        };
        let reach_smt = self.wrap_active_lets(raw_reach);
        self.probes.push(ReachabilityProbe {
            kind,
            label,
            span,
            parent_path_smt,
            reach_smt,
        });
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

    /// Declare a top-level symbolic variable (flattening structs, tagged enums, lists, and maps)
    /// and attach any `Bounded` constraints automatically.
    pub fn declare_var(&mut self, name: &str, ty: &Ty) -> Result<SmtVal, String> {
        self.var_types
            .insert(name.to_string(), ty.base_type().clone());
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
            Ty::Map(key_ty, val_ty) => {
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
                let mut entries = Vec::with_capacity(cap);
                for idx in 0..cap {
                    let k_val = self.declare_var(&format!("{name}__k{idx}"), key_ty)?;
                    let v_val = self.declare_var(&format!("{name}__v{idx}"), val_ty)?;
                    entries.push((format!("(< {idx} {len_sym})"), k_val, v_val));
                }
                Ok(SmtVal::Map {
                    key_ty: (**key_ty).clone(),
                    val_ty: (**val_ty).clone(),
                    entries,
                })
            }
            Ty::Enum(ename) => {
                if enum_has_payload(self.program, ename) {
                    let einfo = self
                        .program
                        .enums
                        .get(ename)
                        .ok_or_else(|| format!("unknown enum `{ename}` in SMT emitter"))?;
                    let tag_sym = sanitize_ident(&format!("{name}__tag"));
                    self.declarations
                        .push(format!("(declare-const {tag_sym} Int)"));
                    self.tracked_vars.push((tag_sym.clone(), ty.clone()));
                    if !einfo.variants.is_empty() {
                        self.extra_assertions.push(format!(
                            "(assert (and (>= {tag_sym} 0) (< {tag_sym} {})))",
                            einfo.variants.len()
                        ));
                    }
                    let mut payloads = BTreeMap::new();
                    for (vname, pty_opt) in &einfo.variants {
                        if let Some(pty) = pty_opt {
                            let pv = self.declare_var(&format!("{name}__{vname}"), pty)?;
                            payloads.insert(vname.clone(), pv);
                        }
                    }
                    Ok(SmtVal::TaggedEnum {
                        enum_name: ename.clone(),
                        tag: tag_sym,
                        payloads,
                    })
                } else {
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
                let hours = duration_to_hours(*amount, *unit);
                Ok(SmtVal::Atom(if hours < 0 {
                    format!("(- {})", -hours)
                } else {
                    hours.to_string()
                }))
            }
            ExprKind::StringLit(s) => Ok(SmtVal::Atom(smt_string_lit(s))),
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
                    if enum_has_payload(self.program, &segs[0]) {
                        let mut payloads = BTreeMap::new();
                        for (vname, pty_opt) in &einfo.variants {
                            if let Some(pty) = pty_opt {
                                payloads.insert(vname.clone(), self.default_smt_val(pty)?);
                            }
                        }
                        return Ok(SmtVal::TaggedEnum {
                            enum_name: segs[0].clone(),
                            tag: idx.to_string(),
                            payloads,
                        });
                    }
                    return Ok(SmtVal::Atom(idx.to_string()));
                }
                Err(format!("cannot lower path `{}` to SMT", segs.join("::")))
            }
            ExprKind::ListLit(elems) => {
                let elem_ty = elems
                    .first()
                    .map_or(Ty::Any, |first| self.infer_expr_ty(first));
                let mut slots = Vec::with_capacity(elems.len());
                for el in elems {
                    slots.push(("true".to_string(), self.emit_expr(el, env)?));
                }
                Ok(SmtVal::List { elem_ty, slots })
            }
            ExprKind::MapLit(entries) => {
                let (key_ty, val_ty) = entries.first().map_or((Ty::Any, Ty::Any), |(ke, ve)| {
                    (self.infer_expr_ty(ke), self.infer_expr_ty(ve))
                });
                let mut out = Vec::with_capacity(entries.len());
                for (ke, ve) in entries {
                    let kv = self.emit_expr(ke, env)?;
                    let vv = self.emit_expr(ve, env)?;
                    out.push(("true".to_string(), kv, vv));
                }
                Ok(SmtVal::Map {
                    key_ty,
                    val_ty,
                    entries: out,
                })
            }
            ExprKind::Index { target, index } => {
                let tv = self.emit_expr(target, env)?;
                let idx_val = self.emit_expr(index, env)?;
                match tv {
                    SmtVal::List { elem_ty, slots } => {
                        let idx = idx_val.as_atom()?;
                        let resolved_elem_ty = if elem_ty != Ty::Any {
                            elem_ty
                        } else if let Ty::List(inner) = self.infer_expr_ty(target).base_type() {
                            (**inner).clone()
                        } else {
                            Ty::Any
                        };
                        if slots.is_empty() {
                            return if resolved_elem_ty == Ty::Any {
                                Err("cannot index empty list in SMT".to_string())
                            } else {
                                self.default_smt_val(&resolved_elem_ty)
                            };
                        }
                        let mut acc = if resolved_elem_ty != Ty::Any {
                            self.default_smt_val(&resolved_elem_ty)?
                        } else if let Some((_, sample)) = slots.first() {
                            default_smt_val_from_sample(sample)
                        } else {
                            self.default_smt_val(&resolved_elem_ty)?
                        };

                        // Check whether slots form a contiguous prefix (concrete literal or symbolic list);
                        // otherwise (e.g. post-`filter`), compute exact compacted prefix ranks per slot.
                        let is_contiguous = slots
                            .iter()
                            .enumerate()
                            .all(|(i, (p, _))| p == "true" || p.starts_with(&format!("(< {i} ")));

                        if is_contiguous {
                            for (i, (present, elem)) in slots.into_iter().enumerate().rev() {
                                let cond = if present == "true" {
                                    format!("(= {idx} {i})")
                                } else {
                                    format!("(and {present} (= {idx} {i}))")
                                };
                                acc = ite_smt_val(&cond, elem, acc)?;
                            }
                            Ok(acc)
                        } else {
                            let mut bindings: Vec<(String, String)> = Vec::new();
                            let mut ranks: Vec<String> = Vec::with_capacity(slots.len());
                            let mut cur_rank = "0".to_string();
                            for (present, _) in &slots {
                                ranks.push(cur_rank.clone());
                                let inc = if present == "true" {
                                    "1".to_string()
                                } else {
                                    format!("(ite {present} 1 0)")
                                };
                                let next_expr = if cur_rank == "0" {
                                    inc
                                } else {
                                    format!("(+ {cur_rank} {inc})")
                                };
                                let sym = self.fresh_let("rk");
                                bindings.push((sym.clone(), next_expr));
                                cur_rank = sym;
                            }
                            for ((present, elem), rank) in slots.into_iter().zip(ranks).rev() {
                                let cond = if present == "true" {
                                    format!("(= {idx} {rank})")
                                } else {
                                    format!("(and {present} (= {idx} {rank}))")
                                };
                                acc = ite_smt_val(&cond, elem, acc)?;
                            }
                            Ok(wrap_val_with_lets(acc, &bindings))
                        }
                    }
                    SmtVal::Map {
                        val_ty, entries, ..
                    } => {
                        let mut acc = if val_ty != Ty::Any {
                            self.default_smt_val(&val_ty)?
                        } else if let Some((_, _, sample)) = entries.first() {
                            default_smt_val_from_sample(sample)
                        } else {
                            self.default_smt_val(&val_ty)?
                        };
                        for (present, ek, ev) in entries {
                            let keq = smt_val_eq(self.program, &ek, &idx_val)?;
                            let cond = if present == "true" {
                                keq
                            } else {
                                format!("(and {present} {keq})")
                            };
                            acc = ite_smt_val(&cond, ev, acc)?;
                        }
                        Ok(acc)
                    }
                    _ => Err("cannot index non-list/non-map SMT value".to_string()),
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
                    SmtVal::Atom(_)
                    | SmtVal::List { .. }
                    | SmtVal::Map { .. }
                    | SmtVal::TaggedEnum { .. } => Err(format!(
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
                let lv = self.emit_expr(left, env)?;
                let rv = self.emit_expr(right, env)?;
                if matches!(op, BinaryOp::Eq | BinaryOp::Ne) {
                    let eq = smt_val_eq(self.program, &lv, &rv)?;
                    return Ok(SmtVal::Atom(if *op == BinaryOp::Ne {
                        format!("(not {eq})")
                    } else {
                        eq
                    }));
                }
                let l = lv.as_atom()?;
                let r = rv.as_atom()?;
                if matches!(op, BinaryOp::Add | BinaryOp::Sub) {
                    let l_date = self.expr_looks_date(left);
                    let r_date = self.expr_looks_date(right);
                    let r_dur = self.expr_looks_duration(right);
                    if l_date && r_dur {
                        let sym = if *op == BinaryOp::Add { "+" } else { "-" };
                        return Ok(SmtVal::Atom(format!("({sym} {l} (div {r} 24))")));
                    }
                    if *op == BinaryOp::Sub && l_date && r_date {
                        return Ok(SmtVal::Atom(format!("(* (- {l} {r}) 24)")));
                    }
                }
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
                let iv = self.emit_expr(item, env)?;
                let lv = self.emit_expr(list, env)?;
                match lv {
                    SmtVal::List { slots, .. } => {
                        if slots.is_empty() {
                            return Ok(SmtVal::Atom("false".to_string()));
                        }
                        let mut eqs = Vec::with_capacity(slots.len());
                        for (present, el) in slots {
                            let eq = smt_val_eq(self.program, &iv, &el)?;
                            if present == "true" {
                                eqs.push(eq);
                            } else {
                                eqs.push(format!("(and {present} {eq})"));
                            }
                        }
                        if eqs.len() == 1 {
                            Ok(SmtVal::Atom(
                                eqs.pop().unwrap_or_else(|| "false".to_string()),
                            ))
                        } else {
                            Ok(SmtVal::Atom(format!("(or {})", eqs.join(" "))))
                        }
                    }
                    SmtVal::Map { entries, .. } => self.emit_map_contains_entries(&entries, &iv),
                    _ => Err("SMT lowering of `in` requires a List or Map".to_string()),
                }
            }
            ExprKind::If {
                cond,
                then_branch,
                else_branch,
            } => {
                let c = self.emit_expr(cond, env)?.as_atom()?;
                self.push_probe(
                    ProbeKind::IfThen,
                    "if then-branch".to_string(),
                    then_branch.span.clone(),
                    std::slice::from_ref(&c),
                );
                self.path_cond.push(c.clone());
                let t = self.emit_block(then_branch, env)?;
                self.path_cond.pop();
                let not_c = format!("(not {c})");
                let e = if let Some(eb) = else_branch {
                    self.push_probe(
                        ProbeKind::IfElse,
                        "if else-branch".to_string(),
                        eb.span.clone(),
                        std::slice::from_ref(&not_c),
                    );
                    self.path_cond.push(not_c);
                    let ev = self.emit_expr(eb, env)?;
                    self.path_cond.pop();
                    ev
                } else {
                    self.push_probe(
                        ProbeKind::IfNoElseVacuous,
                        "if condition (no else)".to_string(),
                        cond.span.clone(),
                        std::slice::from_ref(&not_c),
                    );
                    SmtVal::Atom("0.0".to_string())
                };
                ite_smt_val(&c, t, e)
            }
            ExprKind::Match { scrutinee, arms } => {
                let sv = self.emit_expr(scrutinee, env)?;
                self.emit_match_arms(&sv, arms, env)
            }
            ExprKind::Block(b) => self.emit_block(b, env),
            ExprKind::Discretionary(d) => {
                let ret_ty = resolve_smt_type(self.program, &d.return_type);
                let call_args = self.active_call_args.last().cloned().unwrap_or_default();
                let arg_sorts: Vec<&str> = call_args.iter().map(|(_, s)| *s).collect();
                let arg_exprs: Vec<&str> = call_args.iter().map(|(e, _)| e.as_str()).collect();
                let disc_key = format!(
                    "{}|{}|{}|({})",
                    d.citation,
                    d.adjudicator,
                    ret_ty,
                    arg_sorts.join(",")
                );
                let fun_name = if let Some(existing) = self.shared_discretionary.get(&disc_key) {
                    existing.clone()
                } else {
                    self.disc_counter += 1;
                    let sym_name = format!(
                        "__discretionary_{}_{}",
                        sanitize_ident(&d.adjudicator),
                        self.disc_counter
                    );
                    let ret_sort = ty_to_smt_sort(&ret_ty)?;
                    if arg_sorts.is_empty() {
                        self.declarations
                            .push(format!("(declare-const {sym_name} {ret_sort})"));
                        self.tracked_vars.push((sym_name.clone(), ret_ty.clone()));
                    } else {
                        self.declarations.push(format!(
                            "(declare-fun {sym_name} ({}) {ret_sort})",
                            arg_sorts.join(" ")
                        ));
                    }
                    self.shared_discretionary.insert(disc_key, sym_name.clone());
                    sym_name
                };
                let fallback = if arg_exprs.is_empty() {
                    fun_name
                } else {
                    format!("({fun_name} {})", arg_exprs.join(" "))
                };
                // Enforce return bounds / enum tag domains at every call site (quantifier-free).
                self.assert_discretionary_call_domain(&fallback, &ret_ty)?;

                let mut sh_conds = Vec::with_capacity(d.safe_harbors.len());
                let mut sh_pairs = Vec::with_capacity(d.safe_harbors.len());
                let mut prior_negated: Vec<String> = Vec::with_capacity(d.safe_harbors.len());
                for sh in &d.safe_harbors {
                    let cond = self.emit_expr(&sh.condition, env)?.as_atom()?;
                    let mut sh_extra = prior_negated.clone();
                    sh_extra.push(cond.clone());
                    self.push_probe(
                        ProbeKind::SafeHarbor {
                            citation: d.citation.clone(),
                            harbor_name: sh.name.clone(),
                        },
                        format!("safe_harbor \"{}\"", sh.name),
                        sh.span.clone(),
                        &sh_extra,
                    );
                    let res = self.emit_expr(&sh.result, env)?.as_atom()?;
                    prior_negated.push(format!("(not {cond})"));
                    sh_conds.push(cond.clone());
                    sh_pairs.push((cond, res));
                }

                // Path-sensitive discretionary fallthrough condition:
                // all enclosing branch guards hold AND none of the safe harbors matched.
                self.push_probe(
                    ProbeKind::DiscretionaryFallthrough {
                        citation: d.citation.clone(),
                        adjudicator: d.adjudicator.clone(),
                    },
                    format!("discretionary(\"{}\") fallthrough", d.citation),
                    expr.span.clone(),
                    &prior_negated,
                );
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
                // Tagged enum payload constructor: `EnumName::Variant(payload_expr)`
                if let ExprKind::Path(segs) = &callee.kind
                    && segs.len() == 2
                    && let Some(einfo) = self.program.enums.get(&segs[0])
                    && let Some(idx) = einfo.variants.iter().position(|(v, _)| v == &segs[1])
                {
                    if args.len() != 1 {
                        return Err(format!(
                            "enum constructor `{}::{}` expects 1 payload argument in SMT",
                            segs[0], segs[1]
                        ));
                    }
                    let arg_val = self.emit_expr(&args[0], env)?;
                    let mut payloads = BTreeMap::new();
                    for (vname, pty_opt) in &einfo.variants {
                        if let Some(pty) = pty_opt {
                            if vname == &segs[1] {
                                payloads.insert(vname.clone(), arg_val.clone());
                            } else {
                                payloads.insert(vname.clone(), self.default_smt_val(pty)?);
                            }
                        }
                    }
                    return Ok(SmtVal::TaggedEnum {
                        enum_name: segs[0].clone(),
                        tag: idx.to_string(),
                        payloads,
                    });
                }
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
                        if is_simple_atom(&x) {
                            Ok(SmtVal::Atom(format!(
                                "(ite (>= {x} 0.0) (to_real (to_int (+ {x} 0.5))) (- (to_real (to_int (- 0.5 {x})))))"
                            )))
                        } else {
                            let sx = self.fresh_let("rhu");
                            Ok(SmtVal::Atom(format!(
                                "(let (({sx} {x})) (ite (>= {sx} 0.0) (to_real (to_int (+ {sx} 0.5))) (- (to_real (to_int (- 0.5 {sx}))))))"
                            )))
                        }
                    }
                    "days_between" if args.len() == 2 => {
                        let a = self.emit_expr(&args[0], env)?.as_atom()?;
                        let b = self.emit_expr(&args[1], env)?.as_atom()?;
                        Ok(SmtVal::Atom(format!("(- {b} {a})")))
                    }
                    "day_of_week"
                    | "is_weekend"
                    | "is_business_day"
                    | "next_business_day"
                    | "prev_business_day"
                    | "add_business_days"
                    | "business_days_between" => self.emit_calendar_builtin(name, args, env),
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
                            SmtVal::Map { entries, .. } => {
                                if entries.is_empty() {
                                    return Ok(SmtVal::Atom("0".to_string()));
                                }
                                if entries.iter().all(|(p, _, _)| p == "true") {
                                    return Ok(SmtVal::Atom(entries.len().to_string()));
                                }
                                let mut terms = Vec::with_capacity(entries.len());
                                for (present, _, _) in entries {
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
                            _ => Err("`len` requires a List or Map in SMT lowering".to_string()),
                        }
                    }
                    "get_or" if args.len() == 3 => {
                        let mv = self.emit_expr(&args[0], env)?;
                        let kv = self.emit_expr(&args[1], env)?;
                        let dv = self.emit_expr(&args[2], env)?;
                        let SmtVal::Map { entries, .. } = mv else {
                            return Err("`get_or` requires a Map first argument in SMT".to_string());
                        };
                        let mut acc = dv;
                        for (present, ek, ev) in entries {
                            let keq = smt_val_eq(self.program, &ek, &kv)?;
                            let cond = if present == "true" {
                                keq
                            } else {
                                format!("(and {present} {keq})")
                            };
                            acc = ite_smt_val(&cond, ev, acc)?;
                        }
                        Ok(acc)
                    }
                    "contains_key" if args.len() == 2 => {
                        let mv = self.emit_expr(&args[0], env)?;
                        let kv = self.emit_expr(&args[1], env)?;
                        let SmtVal::Map { entries, .. } = mv else {
                            return Err(
                                "`contains_key` requires a Map first argument in SMT".to_string()
                            );
                        };
                        self.emit_map_contains_entries(&entries, &kv)
                    }
                    "insert" if args.len() == 3 => {
                        let mv = self.emit_expr(&args[0], env)?;
                        let kv = self.emit_expr(&args[1], env)?;
                        let vv = self.emit_expr(&args[2], env)?;
                        let SmtVal::Map {
                            key_ty,
                            val_ty,
                            mut entries,
                        } = mv
                        else {
                            return Err("`insert` requires a Map first argument in SMT".to_string());
                        };
                        entries.push(("true".to_string(), kv, vv));
                        Ok(SmtVal::Map {
                            key_ty,
                            val_ty,
                            entries,
                        })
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
                        if let Some(rule) = self.resolve_called_rule(name) {
                            self.inline_rule(rule, args, env)
                        } else if let Some(holding) = self
                            .program
                            .find_holding(name)
                            .filter(|h| h.decl.body.is_some())
                        {
                            self.inline_holding(holding, args, env)
                        } else if let Some(interp) = self.program.find_interpretation(name) {
                            self.inline_interpretation(interp, args, env)
                        } else {
                            Err(format!(
                                "undefined rule, holding, or interpretation `{name}` in SMT"
                            ))
                        }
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
    /// Bounded `fixpoint` rules are unrolled up to `min(max_iters, MAX_FIXPOINT_UNROLL)` steps
    /// from their bottom element, recording an explicit bounded-fixpoint caveat.
    pub fn inline_rule(
        &mut self,
        rule: &CheckedRule,
        args: &[Expr],
        caller_env: &BTreeMap<String, SmtVal>,
    ) -> Result<SmtVal, String> {
        if rule.decl.is_fixpoint {
            let max_d = rule
                .decl
                .fixpoint
                .as_ref()
                .map_or(DEFAULT_FIXPOINT_UNROLL, |fp| {
                    fp.max_iters.clamp(1, MAX_FIXPOINT_UNROLL)
                });
            let cur_d = *self.fixpoint_depth.get(&rule.name).unwrap_or(&0);
            if cur_d >= max_d {
                if !self
                    .bounded_fixpoint_assumptions
                    .iter()
                    .any(|(n, _)| n == &rule.name)
                {
                    self.bounded_fixpoint_assumptions
                        .push((rule.name.clone(), max_d));
                }
                return self.default_smt_val(&rule.return_type);
            }
            self.fixpoint_depth.insert(rule.name.clone(), cur_d + 1);
            let res = self.inline_rule_inner(rule, args, caller_env);
            if cur_d == 0 {
                self.fixpoint_depth.remove(&rule.name);
            } else {
                self.fixpoint_depth.insert(rule.name.clone(), cur_d);
            }
            return res;
        }
        self.inline_rule_inner(rule, args, caller_env)
    }

    fn inline_rule_inner(
        &mut self,
        rule: &CheckedRule,
        args: &[Expr],
        caller_env: &BTreeMap<String, SmtVal>,
    ) -> Result<SmtVal, String> {
        let mut rule_env = BTreeMap::new();
        let mut bindings: Vec<(String, String)> = Vec::new();
        let mut prev_types = Vec::new();
        let mut flat_args = Vec::new();
        for ((pname, pty), arg) in rule.param_types.iter().zip(args.iter()) {
            let val = annotate_smt_val_ty(self.emit_expr(arg, caller_env)?, pty);
            let bound = self.bind_val_ssa("arg", val, &mut bindings);
            self.flatten_smt_val_with_sorts(&bound, pty, &mut flat_args)?;
            rule_env.insert(pname.clone(), bound);
            let old = self
                .var_types
                .insert(pname.clone(), pty.base_type().clone());
            prev_types.push((pname.clone(), old));
        }
        let stack_mark = self.let_stack.len();
        self.let_stack.extend(bindings.iter().cloned());
        self.active_call_args.push(flat_args);
        self.inline_depth += 1;
        let body = self.emit_block(&rule.decl.body, &rule_env);
        self.inline_depth = self.inline_depth.saturating_sub(1);
        self.active_call_args.pop();
        self.let_stack.truncate(stack_mark);
        for (pname, old) in prev_types {
            if let Some(t) = old {
                self.var_types.insert(pname, t);
            } else {
                self.var_types.remove(&pname);
            }
        }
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
        let mut prev_types = Vec::new();
        let mut flat_args = Vec::new();
        for ((k, v), (_, pty)) in vals.into_iter().zip(rule.param_types.iter()) {
            let bound = self.bind_val_ssa("arg", v, &mut bindings);
            self.flatten_smt_val_with_sorts(&bound, pty, &mut flat_args)?;
            let old = self.var_types.insert(k.clone(), pty.base_type().clone());
            prev_types.push((k.clone(), old));
            rule_env.insert(k, bound);
        }
        if rule.decl.is_fixpoint {
            self.fixpoint_depth.insert(rule.name.clone(), 1);
        }
        let stack_mark = self.let_stack.len();
        self.let_stack.extend(bindings.iter().cloned());
        self.active_call_args.push(flat_args);
        let body = self.emit_block(&rule.decl.body, &rule_env);
        self.active_call_args.pop();
        self.let_stack.truncate(stack_mark);
        if rule.decl.is_fixpoint {
            self.fixpoint_depth.remove(&rule.name);
        }
        for (pname, old) in prev_types {
            if let Some(t) = old {
                self.var_types.insert(pname, t);
            } else {
                self.var_types.remove(&pname);
            }
        }
        Ok(wrap_val_with_lets(body?, &bindings))
    }

    /// Inline an executable judicial [`CheckedHolding`]'s body into the current SMT formula.
    pub fn inline_holding(
        &mut self,
        holding: &CheckedHolding,
        args: &[Expr],
        caller_env: &BTreeMap<String, SmtVal>,
    ) -> Result<SmtVal, String> {
        let body_block = holding
            .decl
            .body
            .as_ref()
            .ok_or_else(|| format!("holding `{}` has no executable body", holding.name))?;
        let mut h_env = BTreeMap::new();
        let mut bindings: Vec<(String, String)> = Vec::new();
        let mut prev_types = Vec::new();
        let mut flat_args = Vec::new();
        for ((pname, pty), arg) in holding.param_types.iter().zip(args.iter()) {
            let val = self.emit_expr(arg, caller_env)?;
            let bound = self.bind_val_ssa("harg", val, &mut bindings);
            self.flatten_smt_val_with_sorts(&bound, pty, &mut flat_args)?;
            h_env.insert(pname.clone(), bound);
            let old = self
                .var_types
                .insert(pname.clone(), pty.base_type().clone());
            prev_types.push((pname.clone(), old));
        }
        let stack_mark = self.let_stack.len();
        self.let_stack.extend(bindings.iter().cloned());
        self.active_call_args.push(flat_args);
        self.inline_depth += 1;
        let body = self.emit_block(body_block, &h_env);
        self.inline_depth = self.inline_depth.saturating_sub(1);
        self.active_call_args.pop();
        self.let_stack.truncate(stack_mark);
        for (pname, old) in prev_types {
            if let Some(t) = old {
                self.var_types.insert(pname, t);
            } else {
                self.var_types.remove(&pname);
            }
        }
        Ok(wrap_val_with_lets(body?, &bindings))
    }

    /// Inline an executable judicial [`CheckedHolding`]'s body with pre-bound symbolic arguments.
    pub fn inline_holding_with_vals(
        &mut self,
        holding: &CheckedHolding,
        vals: Vec<(String, SmtVal)>,
    ) -> Result<SmtVal, String> {
        let body_block = holding
            .decl
            .body
            .as_ref()
            .ok_or_else(|| format!("holding `{}` has no executable body", holding.name))?;
        let mut h_env = BTreeMap::new();
        let mut bindings: Vec<(String, String)> = Vec::new();
        let mut prev_types = Vec::new();
        let mut flat_args = Vec::new();
        for ((k, v), (_, pty)) in vals.into_iter().zip(holding.param_types.iter()) {
            let bound = self.bind_val_ssa("harg", v, &mut bindings);
            self.flatten_smt_val_with_sorts(&bound, pty, &mut flat_args)?;
            let old = self.var_types.insert(k.clone(), pty.base_type().clone());
            prev_types.push((k.clone(), old));
            h_env.insert(k, bound);
        }
        let stack_mark = self.let_stack.len();
        self.let_stack.extend(bindings.iter().cloned());
        self.active_call_args.push(flat_args);
        let body = self.emit_block(body_block, &h_env);
        self.active_call_args.pop();
        self.let_stack.truncate(stack_mark);
        for (pname, old) in prev_types {
            if let Some(t) = old {
                self.var_types.insert(pname, t);
            } else {
                self.var_types.remove(&pname);
            }
        }
        Ok(wrap_val_with_lets(body?, &bindings))
    }

    /// Inline a competing statutory [`CheckedInterpretation`]'s body into the current SMT formula.
    pub fn inline_interpretation(
        &mut self,
        interp: &CheckedInterpretation,
        args: &[Expr],
        caller_env: &BTreeMap<String, SmtVal>,
    ) -> Result<SmtVal, String> {
        let mut i_env = BTreeMap::new();
        let mut bindings: Vec<(String, String)> = Vec::new();
        let mut prev_types = Vec::new();
        let mut flat_args = Vec::new();
        for ((pname, pty), arg) in interp.param_types.iter().zip(args.iter()) {
            let val = self.emit_expr(arg, caller_env)?;
            let bound = self.bind_val_ssa("iarg", val, &mut bindings);
            self.flatten_smt_val_with_sorts(&bound, pty, &mut flat_args)?;
            i_env.insert(pname.clone(), bound);
            let old = self
                .var_types
                .insert(pname.clone(), pty.base_type().clone());
            prev_types.push((pname.clone(), old));
        }
        let stack_mark = self.let_stack.len();
        self.let_stack.extend(bindings.iter().cloned());
        self.active_call_args.push(flat_args);
        self.inline_depth += 1;
        let body = self.emit_block(&interp.decl.body, &i_env);
        self.inline_depth = self.inline_depth.saturating_sub(1);
        self.active_call_args.pop();
        self.let_stack.truncate(stack_mark);
        for (pname, old) in prev_types {
            if let Some(t) = old {
                self.var_types.insert(pname, t);
            } else {
                self.var_types.remove(&pname);
            }
        }
        Ok(wrap_val_with_lets(body?, &bindings))
    }

    /// Inline a competing statutory [`CheckedInterpretation`]'s body with pre-bound symbolic arguments.
    pub fn inline_interpretation_with_vals(
        &mut self,
        interp: &CheckedInterpretation,
        vals: Vec<(String, SmtVal)>,
    ) -> Result<SmtVal, String> {
        let mut i_env = BTreeMap::new();
        let mut bindings: Vec<(String, String)> = Vec::new();
        let mut prev_types = Vec::new();
        let mut flat_args = Vec::new();
        for ((k, v), (_, pty)) in vals.into_iter().zip(interp.param_types.iter()) {
            let bound = self.bind_val_ssa("iarg", v, &mut bindings);
            self.flatten_smt_val_with_sorts(&bound, pty, &mut flat_args)?;
            let old = self.var_types.insert(k.clone(), pty.base_type().clone());
            prev_types.push((k.clone(), old));
            i_env.insert(k, bound);
        }
        let stack_mark = self.let_stack.len();
        self.let_stack.extend(bindings.iter().cloned());
        self.active_call_args.push(flat_args);
        let body = self.emit_block(&interp.decl.body, &i_env);
        self.active_call_args.pop();
        self.let_stack.truncate(stack_mark);
        for (pname, old) in prev_types {
            if let Some(t) = old {
                self.var_types.insert(pname, t);
            } else {
                self.var_types.remove(&pname);
            }
        }
        Ok(wrap_val_with_lets(body?, &bindings))
    }

    fn assert_discretionary_call_domain(&mut self, call_expr: &str, ty: &Ty) -> Result<(), String> {
        match ty {
            Ty::Bounded {
                inner,
                min,
                max,
                inclusive,
            } => {
                self.assert_discretionary_call_domain(call_expr, inner)?;
                let lo = bound_str_to_smt(min, inner.base_type())?;
                let hi = bound_str_to_smt(max, inner.base_type())?;
                let hi_op = if *inclusive { "<=" } else { "<" };
                let raw = format!("(and (>= {call_expr} {lo}) ({hi_op} {call_expr} {hi}))");
                let wrapped = self.wrap_active_lets(raw);
                self.extra_assertions.push(format!("(assert {wrapped})"));
                Ok(())
            }
            Ty::Proven(inner, _) | Ty::Presumed { inner, .. } => {
                self.assert_discretionary_call_domain(call_expr, inner)
            }
            Ty::Enum(ename) => {
                if let Some(einfo) = self.program.enums.get(ename)
                    && !einfo.variants.is_empty()
                {
                    let raw = format!(
                        "(and (>= {call_expr} 0) (< {call_expr} {}))",
                        einfo.variants.len()
                    );
                    let wrapped = self.wrap_active_lets(raw);
                    self.extra_assertions.push(format!("(assert {wrapped})"));
                }
                Ok(())
            }
            _ => Ok(()),
        }
    }

    fn flatten_smt_val_with_sorts(
        &self,
        val: &SmtVal,
        ty: &Ty,
        out: &mut Vec<(String, &'static str)>,
    ) -> Result<(), String> {
        match val {
            SmtVal::Atom(s) => {
                out.push((s.clone(), ty_to_smt_sort(ty)?));
            }
            SmtVal::Struct { name, fields } => {
                if let Some(sinfo) = self.program.structs.get(name) {
                    for (fname, fty) in &sinfo.fields {
                        if let Some(fval) = fields.get(fname) {
                            self.flatten_smt_val_with_sorts(fval, fty, out)?;
                        }
                    }
                }
            }
            SmtVal::TaggedEnum {
                enum_name,
                tag,
                payloads,
            } => {
                out.push((tag.clone(), "Int"));
                if let Some(einfo) = self.program.enums.get(enum_name) {
                    for (vname, pty_opt) in &einfo.variants {
                        if let (Some(pty), Some(pval)) = (pty_opt, payloads.get(vname)) {
                            self.flatten_smt_val_with_sorts(pval, pty, out)?;
                        }
                    }
                }
            }
            SmtVal::List { elem_ty, slots } => {
                for (active, elem) in slots {
                    out.push((active.clone(), "Bool"));
                    self.flatten_smt_val_with_sorts(elem, elem_ty, out)?;
                }
            }
            SmtVal::Map {
                key_ty,
                val_ty,
                entries,
            } => {
                for (active, k, v) in entries {
                    out.push((active.clone(), "Bool"));
                    self.flatten_smt_val_with_sorts(k, key_ty, out)?;
                    self.flatten_smt_val_with_sorts(v, val_ty, out)?;
                }
            }
        }
        Ok(())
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
            SmtVal::Map {
                key_ty,
                val_ty,
                entries,
            } => {
                let mut bound_entries = Vec::with_capacity(entries.len());
                for (present, k, v) in entries {
                    let bp = if is_simple_atom(&present) {
                        present
                    } else {
                        let sym = self.fresh_let("mp");
                        bindings.push((sym.clone(), present));
                        sym
                    };
                    let bk = self.bind_val_ssa(prefix, k, bindings);
                    let bv = self.bind_val_ssa(prefix, v, bindings);
                    bound_entries.push((bp, bk, bv));
                }
                SmtVal::Map {
                    key_ty,
                    val_ty,
                    entries: bound_entries,
                }
            }
            SmtVal::TaggedEnum {
                enum_name,
                tag,
                payloads,
            } => {
                let bt = if is_simple_atom(&tag) {
                    tag
                } else {
                    let sym = self.fresh_let("tag");
                    bindings.push((sym.clone(), tag));
                    sym
                };
                let mut bound_payloads = BTreeMap::new();
                for (vname, pv) in payloads {
                    bound_payloads.insert(vname, self.bind_val_ssa(prefix, pv, bindings));
                }
                SmtVal::TaggedEnum {
                    enum_name,
                    tag: bt,
                    payloads: bound_payloads,
                }
            }
        }
    }

    fn emit_map_contains_entries(
        &self,
        entries: &[(String, SmtVal, SmtVal)],
        needle: &SmtVal,
    ) -> Result<SmtVal, String> {
        if entries.is_empty() {
            return Ok(SmtVal::Atom("false".to_string()));
        }
        let mut eqs = Vec::with_capacity(entries.len());
        for (present, ek, _) in entries {
            let eq = smt_val_eq(self.program, ek, needle)?;
            if present == "true" {
                eqs.push(eq);
            } else {
                eqs.push(format!("(and {present} {eq})"));
            }
        }
        if eqs.len() == 1 {
            Ok(SmtVal::Atom(
                eqs.pop().unwrap_or_else(|| "false".to_string()),
            ))
        } else {
            Ok(SmtVal::Atom(format!("(or {})", eqs.join(" "))))
        }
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
            ExprKind::Ident(n) => self.var_types.get(n).cloned().unwrap_or(Ty::Any),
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
                BinaryOp::Sub if self.expr_looks_date(left) && self.expr_looks_date(right) => {
                    Ty::Duration
                }
                BinaryOp::Add | BinaryOp::Sub
                    if self.expr_looks_date(left) && self.expr_looks_duration(right) =>
                {
                    Ty::Date
                }
                _ => self.infer_expr_ty(left),
            },
            ExprKind::If { then_branch, .. } => then_branch
                .tail
                .as_deref()
                .map_or(Ty::Any, |t| self.infer_expr_ty(t)),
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
                    "filter" | "insert" | "min" | "max" | "clamp" | "abs" | "floor_dollars"
                    | "ceil_dollars" | "round_half_up" | "evidence" => {
                        args.first().map_or(Ty::Any, |a| self.infer_expr_ty(a))
                    }
                    "get_or" => args.get(2).map_or(Ty::Any, |a| self.infer_expr_ty(a)),
                    _ => self
                        .resolve_called_rule(n)
                        .map(|r| r.return_type.base_type().clone())
                        .or_else(|| {
                            self.program
                                .find_holding(n)
                                .and_then(|h| h.return_type.as_ref())
                                .map(|t| t.base_type().clone())
                        })
                        .unwrap_or(Ty::Any),
                },
                _ => Ty::Any,
            },
            _ => Ty::Any,
        }
    }

    fn default_smt_val(&self, ty: &Ty) -> Result<SmtVal, String> {
        match ty.base_type() {
            Ty::Bool => Ok(SmtVal::Atom("false".to_string())),
            Ty::Int | Ty::Date | Ty::Duration => Ok(SmtVal::Atom("0".to_string())),
            Ty::Decimal | Ty::Percent | Ty::Money(_) | Ty::Physical(_) => {
                Ok(SmtVal::Atom("0.0".to_string()))
            }
            Ty::String | Ty::Party => Ok(SmtVal::Atom("\"\"".to_string())),
            Ty::Enum(ename) => {
                if enum_has_payload(self.program, ename)
                    && let Some(einfo) = self.program.enums.get(ename)
                {
                    let mut payloads = BTreeMap::new();
                    for (vname, pty_opt) in &einfo.variants {
                        if let Some(pty) = pty_opt {
                            payloads.insert(vname.clone(), self.default_smt_val(pty)?);
                        }
                    }
                    Ok(SmtVal::TaggedEnum {
                        enum_name: ename.clone(),
                        tag: "0".to_string(),
                        payloads,
                    })
                } else {
                    Ok(SmtVal::Atom("0".to_string()))
                }
            }
            Ty::Struct(sname) => {
                let sinfo = self
                    .program
                    .structs
                    .get(sname)
                    .ok_or_else(|| format!("unknown struct `{sname}` in SMT default"))?;
                let mut fields = BTreeMap::new();
                for (fname, fty) in &sinfo.fields {
                    fields.insert(fname.clone(), self.default_smt_val(fty)?);
                }
                Ok(SmtVal::Struct {
                    name: sname.clone(),
                    fields,
                })
            }
            Ty::List(el) => Ok(SmtVal::List {
                elem_ty: (**el).clone(),
                slots: Vec::new(),
            }),
            Ty::Map(k, v) => Ok(SmtVal::Map {
                key_ty: (**k).clone(),
                val_ty: (**v).clone(),
                entries: Vec::new(),
            }),
            _ => Ok(SmtVal::Atom("0.0".to_string())),
        }
    }

    fn expr_looks_date(&self, expr: &Expr) -> bool {
        match &expr.kind {
            ExprKind::DateLit(_) => true,
            ExprKind::Ident(n) => matches!(self.var_types.get(n), Some(Ty::Date)),
            ExprKind::FieldAccess { field, .. } => self.program.structs.values().any(|s| {
                s.fields
                    .iter()
                    .any(|(f, t)| f == field && *t.base_type() == Ty::Date)
            }),
            ExprKind::Binary {
                op: BinaryOp::Add | BinaryOp::Sub,
                left,
                right,
            } => self.expr_looks_date(left) && self.expr_looks_duration(right),
            ExprKind::Call { callee, .. } => match &callee.kind {
                ExprKind::Ident(n)
                    if matches!(
                        n.as_str(),
                        "next_business_day" | "prev_business_day" | "add_business_days"
                    ) =>
                {
                    true
                }
                ExprKind::Ident(n) => self
                    .program
                    .rules
                    .iter()
                    .find(|r| r.name == *n)
                    .is_some_and(|r| *r.return_type.base_type() == Ty::Date),
                _ => false,
            },
            _ => false,
        }
    }

    fn expr_looks_duration(&self, expr: &Expr) -> bool {
        match &expr.kind {
            ExprKind::DurationLit { .. } => true,
            ExprKind::Ident(n) => matches!(self.var_types.get(n), Some(Ty::Duration)),
            ExprKind::FieldAccess { field, .. } => self.program.structs.values().any(|s| {
                s.fields
                    .iter()
                    .any(|(f, t)| f == field && *t.base_type() == Ty::Duration)
            }),
            ExprKind::Unary {
                op: UnaryOp::Neg,
                expr: inner,
            } => self.expr_looks_duration(inner),
            ExprKind::Binary {
                op: BinaryOp::Sub,
                left,
                right,
            } => {
                (self.expr_looks_date(left) && self.expr_looks_date(right))
                    || (self.expr_looks_duration(left) && self.expr_looks_duration(right))
            }
            ExprKind::Binary {
                op: BinaryOp::Add,
                left,
                right,
            } => self.expr_looks_duration(left) && self.expr_looks_duration(right),
            ExprKind::Call { callee, .. } => match &callee.kind {
                ExprKind::Ident(n)
                    if matches!(
                        n.as_str(),
                        "next_business_day" | "prev_business_day" | "add_business_days"
                    ) =>
                {
                    true
                }
                ExprKind::Ident(n) => self
                    .program
                    .rules
                    .iter()
                    .find(|r| r.name == *n)
                    .is_some_and(|r| *r.return_type.base_type() == Ty::Duration),
                _ => false,
            },
            _ => false,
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
                ExprKind::Ident(n)
                    if matches!(
                        n.as_str(),
                        "len"
                            | "days_between"
                            | "day_of_week"
                            | "business_days_between"
                            | "next_business_day"
                            | "prev_business_day"
                            | "add_business_days"
                    ) =>
                {
                    true
                }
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
            Stmt::Let {
                name, ty, value, ..
            } => {
                let inferred_ty = ty.as_ref().map_or_else(
                    || self.infer_expr_ty(value),
                    |t| resolve_smt_type(self.program, t).base_type().clone(),
                );
                let v = self.emit_expr(value, env)?;
                let mut bindings = Vec::new();
                let bound = self.bind_val_ssa("l", v, &mut bindings);
                let mut next_env = env.clone();
                next_env.insert(name.clone(), bound);
                let old_ty = if inferred_ty == Ty::Any {
                    None
                } else {
                    Some(self.var_types.insert(name.clone(), inferred_ty))
                };
                let stack_mark = self.let_stack.len();
                self.let_stack.extend(bindings.iter().cloned());
                let cont = self.emit_stmts(rest, tail, &next_env);
                self.let_stack.truncate(stack_mark);
                if let Some(prev) = old_ty {
                    if let Some(t) = prev {
                        self.var_types.insert(name.clone(), t);
                    } else {
                        self.var_types.remove(name);
                    }
                }
                Ok(wrap_val_with_lets(cont?, &bindings))
            }
            Stmt::Require {
                cond,
                else_expr,
                span,
            } => {
                let c = self.emit_expr(cond, env)?.as_atom()?;
                let not_c = format!("(not {c})");
                self.push_probe(
                    ProbeKind::RequireElse,
                    "require guard early-return".to_string(),
                    span.clone(),
                    std::slice::from_ref(&not_c),
                );
                self.push_probe(
                    ProbeKind::RequireContinue,
                    "post-require continuation".to_string(),
                    span.clone(),
                    std::slice::from_ref(&c),
                );
                self.path_cond.push(not_c);
                let else_v = self.emit_expr(else_expr, env)?;
                self.path_cond.pop();
                self.path_cond.push(c.clone());
                let cont_v = self.emit_stmts(rest, tail, env)?;
                self.path_cond.pop();
                ite_smt_val(&c, cont_v, else_v)
            }
            Stmt::Return { value, .. } => self.emit_expr(value, env),
            Stmt::Expr { expr, .. } => {
                if (!rest.is_empty() || tail.is_some())
                    && let Some(val) = self.try_emit_early_return_if(expr, rest, tail, env)?
                {
                    return Ok(val);
                }
                let v = self.emit_expr(expr, env)?;
                if rest.is_empty() && tail.is_none() {
                    Ok(v)
                } else {
                    self.emit_stmts(rest, tail, env)
                }
            }
        }
    }

    fn try_emit_early_return_if(
        &mut self,
        expr: &Expr,
        rest: &[Stmt],
        tail: Option<&Expr>,
        env: &BTreeMap<String, SmtVal>,
    ) -> Result<Option<SmtVal>, String> {
        let ExprKind::If {
            cond,
            then_branch,
            else_branch,
        } = &expr.kind
        else {
            return Ok(None);
        };
        if !block_returns_early(then_branch) {
            return Ok(None);
        }
        let c = self.emit_expr(cond, env)?.as_atom()?;
        let not_c = format!("(not {c})");
        self.push_probe(
            ProbeKind::IfThen,
            "if then-branch".to_string(),
            expr.span.clone(),
            std::slice::from_ref(&c),
        );
        self.push_probe(
            ProbeKind::IfElse,
            "if else-branch".to_string(),
            expr.span.clone(),
            std::slice::from_ref(&not_c),
        );
        self.path_cond.push(c.clone());
        let then_v = self.emit_block(then_branch, env)?;
        self.path_cond.pop();
        self.path_cond.push(not_c);
        let else_v = match else_branch {
            None => self.emit_stmts(rest, tail, env)?,
            Some(eb) => {
                if let Some(chained) = self.try_emit_early_return_if(eb, rest, tail, env)? {
                    chained
                } else if expr_returns_early(eb) {
                    self.emit_expr(eb, env)?
                } else {
                    let _ = self.emit_expr(eb, env)?;
                    self.emit_stmts(rest, tail, env)?
                }
            }
        };
        self.path_cond.pop();
        ite_smt_val(&c, then_v, else_v).map(Some)
    }

    fn emit_match_arms(
        &mut self,
        scrutinee: &SmtVal,
        arms: &[MatchArm],
        env: &BTreeMap<String, SmtVal>,
    ) -> Result<SmtVal, String> {
        if arms.is_empty() {
            return Err("empty match in SMT".to_string());
        }
        let tag_expr = match scrutinee {
            SmtVal::Atom(s) => s.clone(),
            SmtVal::TaggedEnum { tag, .. } => tag.clone(),
            _ => return Err("match scrutinee must be scalar or enum in SMT".to_string()),
        };

        let mut prior_negated: Vec<String> = Vec::with_capacity(arms.len());
        let mut evaluated_arms: Vec<(Option<String>, SmtVal)> = Vec::with_capacity(arms.len());
        for (idx, arm) in arms.iter().enumerate() {
            let (arm_cond, pat_label) = match &arm.pattern {
                Pattern::Variant { path, .. } => {
                    let tag = if path.len() == 2 {
                        self.program
                            .enums
                            .get(&path[0])
                            .and_then(|e| e.variants.iter().position(|(v, _)| v == &path[1]))
                            .unwrap_or(0)
                    } else {
                        0
                    };
                    (Some(format!("(= {tag_expr} {tag})")), path.join("::"))
                }
                Pattern::IntLit(i) => {
                    let lit = if *i < 0 {
                        format!("(- {})", -i)
                    } else {
                        i.to_string()
                    };
                    (Some(format!("(= {tag_expr} {lit})")), i.to_string())
                }
                Pattern::BoolLit(b) => (Some(format!("(= {tag_expr} {b})")), b.to_string()),
                Pattern::StringLit(s) => {
                    let lit = smt_string_lit(s);
                    (Some(format!("(= {tag_expr} {lit})")), format!("\"{s}\""))
                }
                Pattern::Wildcard => (None, "_".to_string()),
                Pattern::Ident(v) => (None, v.clone()),
            };

            let mut arm_extra = prior_negated.clone();
            if let Some(c) = &arm_cond {
                arm_extra.push(c.clone());
            }
            self.push_probe(
                ProbeKind::MatchArm {
                    arm_index: idx + 1,
                    pattern_label: pat_label.clone(),
                },
                format!("match arm #{} (`{pat_label}`)", idx + 1),
                arm.span.clone(),
                &arm_extra,
            );

            let mut arm_env = env.clone();
            let mut prev_var_ty: Option<(String, Option<Ty>)> = None;
            if let Pattern::Variant { path, binding } = &arm.pattern
                && let Some(bvar) = binding
                && bvar != "_"
                && let SmtVal::TaggedEnum { payloads, .. } = scrutinee
                && path.len() == 2
                && let Some(pval) = payloads.get(&path[1])
            {
                arm_env.insert(bvar.clone(), pval.clone());
                if let Some(pty) = self
                    .program
                    .enums
                    .get(&path[0])
                    .and_then(|e| e.variants.iter().find(|(v, _)| v == &path[1]))
                    .and_then(|(_, pt)| pt.as_ref())
                {
                    let old = self.var_types.insert(bvar.clone(), pty.base_type().clone());
                    prev_var_ty = Some((bvar.clone(), old));
                }
            } else if let Pattern::Ident(var) = &arm.pattern {
                arm_env.insert(var.clone(), scrutinee.clone());
            }

            let saved_path_len = self.path_cond.len();
            self.path_cond.extend(arm_extra);
            let body = self.emit_expr(&arm.body, &arm_env)?;
            self.path_cond.truncate(saved_path_len);

            if let Some((bvar, old)) = prev_var_ty {
                if let Some(t) = old {
                    self.var_types.insert(bvar, t);
                } else {
                    self.var_types.remove(&bvar);
                }
            }

            match &arm_cond {
                Some(c) => prior_negated.push(format!("(not {c})")),
                None => prior_negated.push("false".to_string()),
            }
            evaluated_arms.push((arm_cond, body));
        }

        let mut acc: Option<SmtVal> = None;
        for (cond_opt, body) in evaluated_arms.into_iter().rev() {
            acc = Some(match (cond_opt, acc) {
                (Some(c), Some(else_e)) => ite_smt_val(&c, body, else_e)?,
                (_, _) => body,
            });
        }
        acc.ok_or_else(|| "empty match in SMT".to_string())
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

    #[inline(never)]
    fn emit_calendar_builtin(
        &mut self,
        name: &str,
        args: &[Expr],
        env: &BTreeMap<String, SmtVal>,
    ) -> Result<SmtVal, String> {
        match name {
            "day_of_week" if args.len() == 1 => {
                let d = self.emit_expr(&args[0], env)?.as_atom()?;
                Ok(SmtVal::Atom(format!("(+ (mod (+ {d} 3) 7) 1)")))
            }
            "is_weekend" if args.len() == 1 => {
                let d = self.emit_expr(&args[0], env)?.as_atom()?;
                Ok(SmtVal::Atom(format!("(>= (+ (mod (+ {d} 3) 7) 1) 6)")))
            }
            "is_business_day" if (1..=2).contains(&args.len()) => {
                let d = self.emit_expr(&args[0], env)?.as_atom()?;
                let cal_name = smt_extract_calendar_name(args.get(1))?;
                let fn_name = self.ensure_smt_is_bday(cal_name)?;
                Ok(SmtVal::Atom(format!("({fn_name} {d})")))
            }
            "next_business_day" if (1..=2).contains(&args.len()) => {
                let d = self.emit_expr(&args[0], env)?.as_atom()?;
                let cal_name = smt_extract_calendar_name(args.get(1))?;
                let fn_name = self.ensure_smt_rollover_bday(cal_name, true)?;
                Ok(SmtVal::Atom(format!("({fn_name} {d})")))
            }
            "prev_business_day" if (1..=2).contains(&args.len()) => {
                let d = self.emit_expr(&args[0], env)?.as_atom()?;
                let cal_name = smt_extract_calendar_name(args.get(1))?;
                let fn_name = self.ensure_smt_rollover_bday(cal_name, false)?;
                Ok(SmtVal::Atom(format!("({fn_name} {d})")))
            }
            "add_business_days" if (2..=3).contains(&args.len()) => {
                let d = self.emit_expr(&args[0], env)?.as_atom()?;
                let n = self.emit_expr(&args[1], env)?.as_atom()?;
                let cal_name = smt_extract_calendar_name(args.get(2))?;
                if eval_const_int_expr(&args[1]) == Some(0) {
                    return Ok(SmtVal::Atom(d));
                }
                if eval_const_int_expr(&args[1]).is_none()
                    && self
                        .program
                        .resolve_calendar(cal_name)
                        .is_some_and(|c| !c.holidays.is_empty())
                {
                    self.calendar_horizon_exact = false;
                }
                let is_bday_fn = self.ensure_smt_is_bday(cal_name)?;
                let between_fn = self.ensure_smt_bdays_between(cal_name)?;
                let res_sym = self.fresh_let("abd");
                self.declarations
                    .push(format!("(declare-const {res_sym} Int)"));
                let def_body = match eval_const_int_expr(&args[1]) {
                    Some(k) if k > 0 => format!(
                        "(and (> {res_sym} {d}) ({is_bday_fn} {res_sym}) (= ({between_fn} {d} {res_sym}) {k}))"
                    ),
                    Some(k) if k < 0 => format!(
                        "(and (< {res_sym} {d}) ({is_bday_fn} {res_sym}) (= ({between_fn} (- {res_sym} 1) (- {d} 1)) {}))",
                        k.unsigned_abs()
                    ),
                    _ => format!(
                        "(and (=> (= {n} 0) (= {res_sym} {d})) (=> (> {n} 0) (and (> {res_sym} {d}) ({is_bday_fn} {res_sym}) (= ({between_fn} {d} {res_sym}) {n}))) (=> (< {n} 0) (and (< {res_sym} {d}) ({is_bday_fn} {res_sym}) (= ({between_fn} (- {res_sym} 1) (- {d} 1)) (- {n})))))"
                    ),
                };
                let wrapped = self.wrap_active_lets(def_body);
                self.extra_assertions.push(format!("(assert {wrapped})"));
                Ok(SmtVal::Atom(res_sym))
            }
            "business_days_between" if (2..=3).contains(&args.len()) => {
                let a = self.emit_expr(&args[0], env)?.as_atom()?;
                let b = self.emit_expr(&args[1], env)?.as_atom()?;
                let cal_name = smt_extract_calendar_name(args.get(2))?;
                let fn_name = self.ensure_smt_bdays_between(cal_name)?;
                Ok(SmtVal::Atom(format!("({fn_name} {a} {b})")))
            }
            _ => Err(format!(
                "invalid arguments to calendar builtin `{name}` in SMT lowering"
            )),
        }
    }

    fn resolve_smt_calendar(&mut self, cal_name: &str) -> Result<ResolvedCalendar, String> {
        let cal = self
            .program
            .resolve_calendar(cal_name)
            .ok_or_else(|| format!("unknown business-day calendar `{cal_name}`"))?;
        if !cal.holidays.is_empty() && !self.calendar_horizon_exact {
            let entry = (
                cal.name.clone(),
                self.calendar_horizon.0,
                self.calendar_horizon.1,
            );
            if !self.bounded_calendar_assumptions.contains(&entry) {
                self.bounded_calendar_assumptions.push(entry);
            }
        }
        Ok(cal)
    }

    fn ensure_smt_is_bday(&mut self, cal_name: &str) -> Result<String, String> {
        let cal = self.resolve_smt_calendar(cal_name)?;
        let safe = sanitize_smt_cal_name(&cal.name);
        let fn_name = format!("__juris_is_bday_{safe}");
        if self.emitted_calendar_helpers.contains(&fn_name) {
            return Ok(fn_name);
        }
        let mut clauses = Vec::new();
        if cal.weekends.len() == 2
            && cal.weekends.contains(&juris_syntax::ast::Weekday::Saturday)
            && cal.weekends.contains(&juris_syntax::ast::Weekday::Sunday)
        {
            clauses.push("(< dow 6)".to_string());
        } else {
            for wd in &cal.weekends {
                clauses.push(format!("(not (= dow {}))", wd.iso_number()));
            }
        }
        let holidays =
            holiday_epoch_days_in_range(&cal, self.calendar_horizon.0, self.calendar_horizon.1);
        for h in holidays {
            clauses.push(format!("(not (= d {}))", smt_int_lit(h)));
        }
        let inner_body = match clauses.len() {
            0 => "true".to_string(),
            1 => clauses.pop().unwrap_or_else(|| "true".to_string()),
            _ => format!("(and {})", clauses.join(" ")),
        };
        let body = if cal.weekends.is_empty() {
            inner_body
        } else {
            format!("(let ((dow (+ (mod (+ d 3) 7) 1))) {inner_body})")
        };
        self.declarations
            .push(format!("(define-fun {fn_name} ((d Int)) Bool {body})"));
        self.emitted_calendar_helpers.insert(fn_name.clone());
        Ok(fn_name)
    }

    fn ensure_smt_rollover_bday(
        &mut self,
        cal_name: &str,
        forward: bool,
    ) -> Result<String, String> {
        let is_bday_fn = self.ensure_smt_is_bday(cal_name)?;
        let cal = self.resolve_smt_calendar(cal_name)?;
        let safe = sanitize_smt_cal_name(&cal.name);
        let fn_name = if forward {
            format!("__juris_next_bday_{safe}")
        } else {
            format!("__juris_prev_bday_{safe}")
        };
        if self.emitted_calendar_helpers.contains(&fn_name) {
            return Ok(fn_name);
        }
        let streak =
            max_non_business_streak(&cal, self.calendar_horizon.0, self.calendar_horizon.1);
        let max_k = streak.saturating_add(2).clamp(7, 31);
        let mut acc = if forward {
            format!("(+ d {max_k})")
        } else {
            format!("(- d {max_k})")
        };
        for k in (0..max_k).rev() {
            let cand = if k == 0 {
                "d".to_string()
            } else if forward {
                format!("(+ d {k})")
            } else {
                format!("(- d {k})")
            };
            acc = format!("(ite ({is_bday_fn} {cand}) {cand} {acc})");
        }
        self.declarations
            .push(format!("(define-fun {fn_name} ((d Int)) Int {acc})"));
        self.emitted_calendar_helpers.insert(fn_name.clone());
        Ok(fn_name)
    }

    fn ensure_smt_bdays_between(&mut self, cal_name: &str) -> Result<String, String> {
        let cal = self.resolve_smt_calendar(cal_name)?;
        let safe = sanitize_smt_cal_name(&cal.name);
        let fn_name = format!("__juris_bdays_between_{safe}");
        if self.emitted_calendar_helpers.contains(&fn_name) {
            return Ok(fn_name);
        }
        let non_weekends_per_week = 7_usize.saturating_sub(cal.weekends.len());
        let not_weekend_expr = |day_expr: &str| -> String {
            if cal.weekends.is_empty() {
                return "true".to_string();
            }
            let conds: Vec<String> = cal
                .weekends
                .iter()
                .map(|w| {
                    format!(
                        "(not (= (+ (mod (+ {day_expr} 3) 7) 1) {}))",
                        w.iso_number()
                    )
                })
                .collect();
            if conds.len() == 1 {
                conds[0].clone()
            } else {
                format!("(and {})", conds.join(" "))
            }
        };

        let mut rem_terms = Vec::with_capacity(6);
        for k in 1..=6 {
            let nw = not_weekend_expr(&format!("(+ lo {k})"));
            rem_terms.push(format!("(ite (and (<= {k} r) {nw}) 1 0)"));
        }
        let mut sum_terms = vec![format!("(* {non_weekends_per_week} w)")];
        sum_terms.extend(rem_terms);
        let non_wk_sum = format!("(+ {})", sum_terms.join(" "));

        let holidays =
            holiday_epoch_days_in_range(&cal, self.calendar_horizon.0, self.calendar_horizon.1);
        let mut hol_terms = Vec::new();
        for h in holidays {
            let wd = juris_core::calendar::day_of_week(juris_core::date::civil_from_days(h));
            if !cal.weekends.contains(&wd) {
                let hs = smt_int_lit(h);
                hol_terms.push(format!("(ite (and (< lo {hs}) (<= {hs} hi)) 1 0)"));
            }
        }
        let count_expr = match hol_terms.len() {
            0 => non_wk_sum,
            1 => format!("(- {non_wk_sum} {})", hol_terms[0]),
            _ => format!("(- {non_wk_sum} (+ {}))", hol_terms.join(" ")),
        };

        let body = format!(
            "(ite (= a b) 0 (let ((lo (ite (< a b) a b)) (hi (ite (< a b) b a))) (let ((w (div (- hi lo) 7)) (r (mod (- hi lo) 7))) (let ((cnt {count_expr})) (ite (< a b) cnt (- cnt))))))"
        );
        self.declarations.push(format!(
            "(define-fun {fn_name} ((a Int) (b Int)) Int {body})"
        ));
        self.emitted_calendar_helpers.insert(fn_name.clone());
        Ok(fn_name)
    }
}

/// Lowered SMT-LIB2 representation of a scalar formula, struct, tagged enum, list, or map.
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
    /// Bounded map lookup table lowered to `(present_cond_smt, key_val, val_val)` entries.
    Map {
        /// Key `juris` type (when known).
        key_ty: Ty,
        /// Value `juris` type (when known).
        val_ty: Ty,
        /// Ordered `(presence_guard_bool_smt, key_smt, value_smt)` entries (later entries shadow earlier ones).
        entries: Vec<(String, Self, Self)>,
    },
    /// Payload-carrying enum lowered to an `Int` discriminant tag plus per-variant payload slots.
    TaggedEnum {
        /// Enum type name.
        enum_name: String,
        /// Discriminant `Int` SMT expression (`0..num_variants - 1`).
        tag: String,
        /// Per-variant lowered payload values keyed by variant name.
        payloads: BTreeMap<String, Self>,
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
            Self::Map { .. } => Err("expected scalar SMT value, found Map".to_string()),
            Self::TaggedEnum { enum_name, .. } => Err(format!(
                "expected scalar SMT value, found tagged enum `{enum_name}`"
            )),
        }
    }
}

/// Return `true` iff enum `ename` has at least one variant carrying a typed payload.
pub fn enum_has_payload(program: &CheckedProgram, ename: &str) -> bool {
    program
        .enums
        .get(ename)
        .is_some_and(|e| e.variants.iter().any(|(_, p)| p.is_some()))
}

fn smt_string_lit(s: &str) -> String {
    format!("\"{}\"", s.replace('"', "\"\""))
}

/// Emit an SMT-LIB2 boolean equality formula comparing two [`SmtVal`] values.
pub fn smt_val_eq(program: &CheckedProgram, a: &SmtVal, b: &SmtVal) -> Result<String, String> {
    match (a, b) {
        (SmtVal::Atom(x), SmtVal::Atom(y)) => Ok(format!("(= {x} {y})")),
        (SmtVal::Struct { fields: fa, .. }, SmtVal::Struct { fields: fb, .. }) => {
            let mut parts = Vec::with_capacity(fa.len());
            for (k, va) in fa {
                let vb = fb
                    .get(k)
                    .ok_or_else(|| format!("mismatched struct field `{k}` in SMT equality"))?;
                parts.push(smt_val_eq(program, va, vb)?);
            }
            match parts.len() {
                0 => Ok("true".to_string()),
                1 => Ok(parts.pop().unwrap_or_else(|| "true".to_string())),
                _ => Ok(format!("(and {})", parts.join(" "))),
            }
        }
        (
            SmtVal::TaggedEnum {
                enum_name,
                tag: ta,
                payloads: pa,
            },
            SmtVal::TaggedEnum {
                tag: tb,
                payloads: pb,
                ..
            },
        ) => {
            let mut parts = vec![format!("(= {ta} {tb})")];
            if let Some(einfo) = program.enums.get(enum_name) {
                for (idx, (vname, pty_opt)) in einfo.variants.iter().enumerate() {
                    if pty_opt.is_some()
                        && let (Some(va), Some(vb)) = (pa.get(vname), pb.get(vname))
                    {
                        let peq = smt_val_eq(program, va, vb)?;
                        parts.push(format!("(=> (= {ta} {idx}) {peq})"));
                    }
                }
            }
            if parts.len() == 1 {
                Ok(parts.pop().unwrap_or_else(|| "true".to_string()))
            } else {
                Ok(format!("(and {})", parts.join(" ")))
            }
        }
        _ => Err("incompatible SMT value shapes in equality comparison".to_string()),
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
        (
            SmtVal::Map {
                key_ty,
                val_ty,
                entries: t_entries,
            },
            SmtVal::Map {
                entries: e_entries, ..
            },
        ) => {
            let mut merged = Vec::with_capacity(t_entries.len() + e_entries.len());
            for (tp, tk, tv) in t_entries {
                let gp = if tp == "true" {
                    cond.to_string()
                } else {
                    format!("(and {cond} {tp})")
                };
                merged.push((gp, tk, tv));
            }
            for (ep, ek, ev) in e_entries {
                let gp = if ep == "true" {
                    format!("(not {cond})")
                } else {
                    format!("(and (not {cond}) {ep})")
                };
                merged.push((gp, ek, ev));
            }
            Ok(SmtVal::Map {
                key_ty,
                val_ty,
                entries: merged,
            })
        }
        (
            SmtVal::TaggedEnum {
                enum_name,
                tag: t_tag,
                payloads: t_pay,
            },
            SmtVal::TaggedEnum {
                tag: e_tag,
                payloads: mut e_pay,
                ..
            },
        ) => {
            let tag = if t_tag == e_tag {
                t_tag
            } else {
                format!("(ite {cond} {t_tag} {e_tag})")
            };
            let mut payloads = BTreeMap::new();
            for (vname, tv) in t_pay {
                let ev = e_pay
                    .remove(&vname)
                    .ok_or_else(|| format!("mismatched enum payload `{vname}` in SMT ite"))?;
                payloads.insert(vname, ite_smt_val(cond, tv, ev)?);
            }
            Ok(SmtVal::TaggedEnum {
                enum_name,
                tag,
                payloads,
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
        Ty::String | Ty::Party => Ok("String"),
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
    if *ty == Ty::Date {
        let d = juris_core::date::parse_iso_date(s)?;
        return Ok(smt_int_lit(juris_core::date::days_from_civil(d)));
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
            "Duration" => Ty::Duration,
            "String" => Ty::String,
            "Party" => Ty::Party,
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
        TypeExpr::Map(k, v, _) => Ty::Map(
            Box::new(resolve_smt_type(program, k)),
            Box::new(resolve_smt_type(program, v)),
        ),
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
        TypeExpr::Presumed { inner, .. } => resolve_smt_type(program, inner),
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
        SmtVal::Map {
            key_ty,
            val_ty,
            entries,
        } => SmtVal::Map {
            key_ty,
            val_ty,
            entries: entries
                .into_iter()
                .map(|(p, k, v)| {
                    (
                        wrap_expr_with_lets(p, bindings),
                        wrap_val_with_lets(k, bindings),
                        wrap_val_with_lets(v, bindings),
                    )
                })
                .collect(),
        },
        SmtVal::TaggedEnum {
            enum_name,
            tag,
            payloads,
        } => SmtVal::TaggedEnum {
            enum_name,
            tag: wrap_expr_with_lets(tag, bindings),
            payloads: payloads
                .into_iter()
                .map(|(k, v)| (k, wrap_val_with_lets(v, bindings)))
                .collect(),
        },
    }
}

fn annotate_smt_val_ty(val: SmtVal, ty: &Ty) -> SmtVal {
    match (val, ty.base_type()) {
        (
            SmtVal::List {
                elem_ty: Ty::Any,
                slots,
            },
            Ty::List(inner),
        ) => SmtVal::List {
            elem_ty: (**inner).clone(),
            slots,
        },
        (
            SmtVal::Map {
                key_ty,
                val_ty,
                entries,
            },
            Ty::Map(k, v),
        ) => SmtVal::Map {
            key_ty: if key_ty == Ty::Any {
                (**k).clone()
            } else {
                key_ty
            },
            val_ty: if val_ty == Ty::Any {
                (**v).clone()
            } else {
                val_ty
            },
            entries,
        },
        (other, _) => other,
    }
}

fn default_smt_val_from_sample(sample: &SmtVal) -> SmtVal {
    match sample {
        SmtVal::Atom(s) => {
            if s == "true" || s == "false" {
                SmtVal::Atom("false".to_string())
            } else if s.starts_with('"') {
                SmtVal::Atom("\"\"".to_string())
            } else if s.contains('.') || s.contains('/') {
                SmtVal::Atom("0.0".to_string())
            } else {
                SmtVal::Atom("0".to_string())
            }
        }
        SmtVal::Struct { name, fields } => SmtVal::Struct {
            name: name.clone(),
            fields: fields
                .iter()
                .map(|(k, v)| (k.clone(), default_smt_val_from_sample(v)))
                .collect(),
        },
        SmtVal::List { elem_ty, .. } => SmtVal::List {
            elem_ty: elem_ty.clone(),
            slots: Vec::new(),
        },
        SmtVal::Map { key_ty, val_ty, .. } => SmtVal::Map {
            key_ty: key_ty.clone(),
            val_ty: val_ty.clone(),
            entries: Vec::new(),
        },
        SmtVal::TaggedEnum {
            enum_name,
            payloads,
            ..
        } => SmtVal::TaggedEnum {
            enum_name: enum_name.clone(),
            tag: "0".to_string(),
            payloads: payloads
                .iter()
                .map(|(k, v)| (k.clone(), default_smt_val_from_sample(v)))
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
        ExprKind::DateLit(d) => d.to_string(),
        ExprKind::PhysicalLit { amount, unit } => format!("{amount}.{unit}"),
        ExprKind::Unary {
            op: UnaryOp::Neg,
            expr,
        } => format!("-{}", bound_expr_str(expr)),
        _ => "0".to_string(),
    }
}

fn block_returns_early(block: &Block) -> bool {
    block.stmts.iter().any(|s| match s {
        Stmt::Return { .. } => true,
        Stmt::Expr { expr, .. } => expr_returns_early(expr),
        _ => false,
    })
}

fn expr_returns_early(expr: &Expr) -> bool {
    match &expr.kind {
        ExprKind::Block(b) => block_returns_early(b),
        ExprKind::If {
            then_branch,
            else_branch,
            ..
        } => {
            block_returns_early(then_branch)
                || else_branch.as_deref().is_some_and(expr_returns_early)
        }
        _ => false,
    }
}

fn smt_extract_calendar_name(arg: Option<&Expr>) -> Result<&str, String> {
    arg.map_or(Ok("USFederal"), |e| match &e.kind {
        ExprKind::Ident(s) | ExprKind::StringLit(s) => Ok(s.as_str()),
        _ => Err("calendar argument must be a calendar identifier or string literal".to_string()),
    })
}

fn eval_const_int_expr(expr: &Expr) -> Option<i64> {
    match &expr.kind {
        ExprKind::IntLit(v) => i64::try_from(*v).ok(),
        ExprKind::Unary {
            op: UnaryOp::Neg,
            expr: inner,
        } => eval_const_int_expr(inner).and_then(i64::checked_neg),
        _ => None,
    }
}

fn smt_int_lit(v: i64) -> String {
    if v < 0 {
        format!("(- {})", v.unsigned_abs())
    } else {
        v.to_string()
    }
}

fn sanitize_smt_cal_name(name: &str) -> String {
    name.chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect()
}
