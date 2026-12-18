//! Production code generation to exact-decimal Python, TypeScript, and Rust.
//!
//! Translates verified `juris` Core IR (`CheckedProgram`) into zero-dependency modules
//! without IEEE-754 floating-point drift:
//! - **Python**: stdlib `decimal.Decimal` (`ROUND_HALF_UP`, `ROUND_FLOOR`, `ROUND_CEILING`)
//! - **TypeScript**: exact 6-decimal fixed-point `bigint` (`SCALE = 1_000_000n`)
//! - **Rust**: `#![forbid(unsafe_code)]` exact 6-decimal `JurisDec(i128)` (`SCALE = 1_000_000`)

mod package;
mod python;
mod rust_gen;
mod typescript;

pub use package::{CodegenTestCase, PackageFile, compile_package};

use crate::decimal::ExactDecimal;
use crate::ir::{CheckedProgram, CheckedRule};
use crate::types::Ty;
use juris_syntax::ast::{
    BinaryOp, DateValue, DurationUnit, Expr, ExprKind, PhysicalUnit, TypeExpr,
};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::fmt;

/// Supported production compilation targets for `juris compile`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum CodegenTarget {
    /// Standalone Python 3.10+ module using stdlib `decimal.Decimal` and `@dataclass`.
    Python,
    /// Standalone strict TypeScript ESM module using exact 6-decimal `bigint` fixed-point math.
    TypeScript,
    /// Standalone `#![forbid(unsafe_code)]` Rust module using exact 6-decimal `JurisDec(i128)`.
    Rust,
}

impl CodegenTarget {
    /// Parse a CLI/WASM target identifier (`python`/`py`, `typescript`/`ts`, `rust`/`rs`).
    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "python" | "py" => Some(Self::Python),
            "typescript" | "ts" => Some(Self::TypeScript),
            "rust" | "rs" => Some(Self::Rust),
            _ => None,
        }
    }

    /// Canonical lowercase target name.
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Python => "python",
            Self::TypeScript => "typescript",
            Self::Rust => "rust",
        }
    }

    /// Default output file extension (without leading dot).
    pub const fn extension(self) -> &'static str {
        match self {
            Self::Python => "py",
            Self::TypeScript => "ts",
            Self::Rust => "rs",
        }
    }
}

impl fmt::Display for CodegenTarget {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Output produced by [`compile_program`].
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CodegenArtifact {
    /// Target language compiled to.
    pub target: CodegenTarget,
    /// Recommended output file extension (`"py"`, `"ts"`, or `"rs"`).
    pub extension: String,
    /// Generated self-contained source code.
    pub source: String,
    /// Number of active rules emitted.
    pub rule_count: usize,
    /// Number of struct types emitted.
    pub struct_count: usize,
    /// Number of enum types emitted.
    pub enum_count: usize,
    /// Non-fatal informational notes (e.g., superseded historical rule versions omitted).
    pub notes: Vec<String>,
}

/// Compile a checked `juris` program to a zero-dependency, exact-decimal production target.
pub fn compile_program(program: &CheckedProgram, target: CodegenTarget) -> CodegenArtifact {
    let (active_rules, notes) = select_active_rules(program);
    let source = match target {
        CodegenTarget::Python => python::emit_python(program, &active_rules),
        CodegenTarget::TypeScript => typescript::emit_typescript(program, &active_rules),
        CodegenTarget::Rust => rust_gen::emit_rust(program, &active_rules),
    };
    CodegenArtifact {
        target,
        extension: target.extension().to_string(),
        source,
        rule_count: active_rules.len(),
        struct_count: program.structs.len(),
        enum_count: program.enums.len(),
        notes,
    }
}

/// Select the single controlling rule per name (excluding unconditionally repealed rules,
/// preferring explicit `overrides`/`amends`, higher authority rank, and later effective/enacted dates).
pub(crate) fn select_active_rules(program: &CheckedProgram) -> (Vec<&CheckedRule>, Vec<String>) {
    let mut notes = Vec::new();
    let overridden_names: BTreeSet<&str> = program
        .rules
        .iter()
        .filter_map(|r| r.decl.overrides.as_deref())
        .collect();
    let repealed_names: BTreeSet<&str> = program
        .repeals
        .iter()
        .filter(|r| r.temporal.effective_start.is_none() && r.temporal.sunset.is_none())
        .map(|r| r.target.as_str())
        .collect();

    let mut grouped: BTreeMap<&str, Vec<(usize, &CheckedRule)>> = BTreeMap::new();
    for (idx, rule) in program.rules.iter().enumerate() {
        grouped
            .entry(rule.name.as_str())
            .or_default()
            .push((idx, rule));
    }

    let mut winners: Vec<(usize, &CheckedRule)> = Vec::new();
    for (name, candidates) in grouped {
        if repealed_names.contains(name) {
            notes.push(format!("omitted unconditionally repealed rule `{name}`"));
            continue;
        }
        if candidates.len() == 1 {
            if let Some(&(idx, r)) = candidates.first() {
                winners.push((idx, r));
            }
            continue;
        }
        // Choose highest priority: overrides/amends > authority rank > effective_start > enacted > source order
        let best = candidates.iter().copied().max_by_key(|&(idx, r)| {
            (
                u8::from(r.decl.overrides.is_some() || r.decl.amends.is_some()),
                r.authority.rank(),
                r.temporal.effective_start.unwrap_or(DateValue {
                    year: 0,
                    month: 1,
                    day: 1,
                }),
                r.temporal.enacted.unwrap_or(DateValue {
                    year: 0,
                    month: 1,
                    day: 1,
                }),
                idx,
            )
        });
        if let Some((idx, chosen)) = best {
            notes.push(format!(
                "rule `{name}` had {} bitemporal/authority versions; emitted controlling version ({}, effective {})",
                candidates.len(),
                chosen.authority,
                chosen
                    .temporal
                    .effective_start
                    .map_or_else(|| "always".to_string(), |d| d.to_string())
            ));
            winners.push((idx, chosen));
        }
    }

    if !overridden_names.is_empty() {
        notes.push(format!(
            "program contains explicit override targets ({}); callers should invoke the overriding rule directly where applicable",
            overridden_names.into_iter().collect::<Vec<_>>().join(", ")
        ));
    }

    // Preserve declaration order for clean readable output
    winners.sort_by_key(|(idx, _)| *idx);
    let ordered = winners.into_iter().map(|(_, r)| r).collect();
    (ordered, notes)
}

/// Convert a `DurationUnit` literal into canonical hours (matching `juris-core`).
pub(crate) const fn duration_to_hours(amount: i128, unit: DurationUnit) -> i128 {
    match unit {
        DurationUnit::Hours => amount,
        DurationUnit::Days => amount.saturating_mul(24),
        DurationUnit::Months => amount.saturating_mul(24 * 30),
        DurationUnit::Years => amount.saturating_mul(24 * 365),
    }
}

/// Parse an exact decimal string into 6-decimal fixed-point micro-units (`SCALE = 1_000_000`).
pub(crate) fn parse_micros(raw: &str) -> i128 {
    ExactDecimal::parse(raw).map_or(0, |d| d.0)
}

/// Parse a percent literal string (e.g., `"25"` for `25%`) into exact micro-units (`0.25` = `250_000`).
pub(crate) fn parse_percent_micros(raw: &str) -> i128 {
    ExactDecimal::parse_percent(raw).map_or(0, |d| d.0)
}

/// Convert a percent literal string (e.g., `"25"`, `"12.5"`) into a normalized decimal string (`"0.25"`, `"0.125"`).
pub(crate) fn percent_to_decimal_str(raw: &str) -> String {
    ExactDecimal::parse_percent(raw).map_or_else(|_| "0".to_string(), |d| d.to_string())
}

/// Normalize a numeric literal string by removing underscores.
pub(crate) fn clean_num_str(raw: &str) -> String {
    raw.replace('_', "")
}

/// Return `true` if a [`Ty`] is represented as an exact scaled decimal (`Money`, `Decimal`, `Percent`, `Physical`).
pub(crate) fn is_scaled_ty(ty: &Ty) -> bool {
    matches!(
        ty.base_type(),
        Ty::Decimal | Ty::Money(_) | Ty::Percent | Ty::Physical(_)
    )
}

/// Return `true` if a [`Ty`] is represented as an unscaled integer (`Int` or `Duration` hours).
pub(crate) fn is_int_like_ty(ty: &Ty) -> bool {
    matches!(ty.base_type(), Ty::Int | Ty::Duration)
}

/// Resolve a syntactic [`TypeExpr`] to a [`Ty`] using program declarations.
pub(crate) fn resolve_type_expr(program: &CheckedProgram, te: &TypeExpr) -> Ty {
    match te {
        TypeExpr::Named(name, _) => match name.as_str() {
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
                    Ty::Any
                }
            }
        },
        TypeExpr::Money { currency, .. } => Ty::Money(currency.clone()),
        TypeExpr::Proven { inner, .. }
        | TypeExpr::Presumed { inner, .. }
        | TypeExpr::Bounded { inner, .. } => resolve_type_expr(program, inner),
        TypeExpr::List(inner, _) => Ty::List(Box::new(resolve_type_expr(program, inner))),
        TypeExpr::Map(k, v, _) => Ty::Map(
            Box::new(resolve_type_expr(program, k)),
            Box::new(resolve_type_expr(program, v)),
        ),
    }
}

/// Lightweight expression type inference helper shared across Python, TypeScript, and Rust backends.
pub(crate) struct TypeEnv<'a> {
    pub program: &'a CheckedProgram,
    pub rules_by_name: BTreeMap<&'a str, &'a CheckedRule>,
    pub vars: BTreeMap<String, Ty>,
}

impl<'a> TypeEnv<'a> {
    pub fn new(program: &'a CheckedProgram, active_rules: &[&'a CheckedRule]) -> Self {
        let mut rules_by_name = BTreeMap::new();
        for &r in active_rules {
            rules_by_name.insert(r.name.as_str(), r);
        }
        Self {
            program,
            rules_by_name,
            vars: BTreeMap::new(),
        }
    }

    pub fn with_rule(&self, rule: &CheckedRule) -> Self {
        let mut vars = BTreeMap::new();
        for (name, ty) in &rule.param_types {
            vars.insert(name.clone(), ty.base_type().clone());
        }
        Self {
            program: self.program,
            rules_by_name: self.rules_by_name.clone(),
            vars,
        }
    }

    pub fn infer_expr(&self, expr: &Expr) -> Ty {
        match &expr.kind {
            ExprKind::IntLit(_) | ExprKind::DurationLit { .. } => {
                if matches!(expr.kind, ExprKind::DurationLit { .. }) {
                    Ty::Duration
                } else {
                    Ty::Int
                }
            }
            ExprKind::DecimalLit(_) => Ty::Decimal,
            ExprKind::MoneyLit { currency, .. } => Ty::Money(currency.clone()),
            ExprKind::PercentLit(_) => Ty::Percent,
            ExprKind::DateLit(_) => Ty::Date,
            ExprKind::PhysicalLit { unit, .. } => Ty::Physical(*unit),
            ExprKind::BoolLit(_) | ExprKind::InList { .. } => Ty::Bool,
            ExprKind::UnknownLit => Ty::Any,
            ExprKind::StringLit(_) => Ty::String,
            ExprKind::Ident(name) => self.vars.get(name).cloned().unwrap_or_else(|| {
                if self.program.parties.contains(name) {
                    Ty::Party
                } else {
                    Ty::Any
                }
            }),
            ExprKind::Path(segs) => {
                if segs.len() >= 2 {
                    let enum_name = &segs[segs.len() - 2];
                    if self.program.enums.contains_key(enum_name) {
                        return Ty::Enum(enum_name.clone());
                    }
                }
                Ty::Any
            }
            ExprKind::ListLit(items) => {
                let inner = items.first().map_or(Ty::Any, |e| self.infer_expr(e));
                Ty::List(Box::new(inner))
            }
            ExprKind::MapLit(entries) => {
                let (kt, vt) = entries.first().map_or((Ty::Any, Ty::Any), |(k, v)| {
                    (self.infer_expr(k), self.infer_expr(v))
                });
                Ty::Map(Box::new(kt), Box::new(vt))
            }
            ExprKind::StructLit { name, .. } => Ty::Struct(name.clone()),
            ExprKind::Unary { op, expr: inner } => match op {
                juris_syntax::ast::UnaryOp::Not => Ty::Bool,
                juris_syntax::ast::UnaryOp::Neg => self.infer_expr(inner),
            },
            ExprKind::Binary { op, left, right } => match op {
                BinaryOp::Eq
                | BinaryOp::Ne
                | BinaryOp::Lt
                | BinaryOp::Le
                | BinaryOp::Gt
                | BinaryOp::Ge
                | BinaryOp::And
                | BinaryOp::Or => Ty::Bool,
                BinaryOp::Add | BinaryOp::Sub => {
                    let lt = self.infer_expr(left);
                    let rt = self.infer_expr(right);
                    if *op == BinaryOp::Sub && lt == Ty::Date && rt == Ty::Date {
                        Ty::Duration
                    } else if lt == Ty::Date || rt == Ty::Date {
                        Ty::Date
                    } else if is_scaled_ty(&lt) {
                        lt
                    } else if is_scaled_ty(&rt) {
                        rt
                    } else {
                        lt
                    }
                }
                BinaryOp::Mul | BinaryOp::Div => {
                    let lt = self.infer_expr(left);
                    let rt = self.infer_expr(right);
                    if is_scaled_ty(&lt) {
                        lt
                    } else if is_scaled_ty(&rt) {
                        rt
                    } else {
                        lt
                    }
                }
            },
            ExprKind::Call { callee, args } => match &callee.kind {
                ExprKind::Ident(name) => match name.as_str() {
                    "len" | "days_between" | "day_of_week" | "business_days_between" => Ty::Int,
                    "any" | "all" | "contains_key" | "is_weekend" | "is_business_day" => Ty::Bool,
                    "next_business_day" | "prev_business_day" | "add_business_days" => Ty::Date,
                    "min" | "max" | "clamp" | "abs" | "round_half_up" | "floor_dollars"
                    | "ceil_dollars" | "filter" | "insert" => {
                        args.first().map_or(Ty::Any, |a| self.infer_expr(a))
                    }
                    "sum" => {
                        if let Some(Expr {
                            kind: ExprKind::Lambda { params, body },
                            ..
                        }) = args.get(1)
                        {
                            let mut sub = self.clone_env();
                            if let Some(p) = params.first()
                                && let Some(list_arg) = args.first()
                                && let Ty::List(elem) = self.infer_expr(list_arg)
                            {
                                sub.vars.insert(p.clone(), (*elem).clone());
                            }
                            sub.infer_expr(body)
                        } else {
                            Ty::Decimal
                        }
                    }
                    "fold" | "get_or" => args
                        .get(if name == "fold" { 1 } else { 2 })
                        .map_or(Ty::Any, |a| self.infer_expr(a)),
                    other => self
                        .rules_by_name
                        .get(other)
                        .map_or(Ty::Any, |r| r.return_type.base_type().clone()),
                },
                ExprKind::Path(segs) => {
                    if segs.len() >= 2 {
                        let enum_name = &segs[segs.len() - 2];
                        if self.program.enums.contains_key(enum_name) {
                            return Ty::Enum(enum_name.clone());
                        }
                    }
                    if let Some(last) = segs.last()
                        && let Some(r) = self.rules_by_name.get(last.as_str())
                    {
                        return r.return_type.base_type().clone();
                    }
                    Ty::Any
                }
                _ => Ty::Any,
            },
            ExprKind::FieldAccess { target, field } => {
                let tt = self.infer_expr(target);
                if tt == Ty::Date {
                    return Ty::Int;
                }
                if let Ty::Struct(sname) = tt.base_type()
                    && let Some(si) = self.program.structs.get(sname)
                    && let Some((_, fty)) = si.fields.iter().find(|(f, _)| f == field)
                {
                    return fty.base_type().clone();
                }
                Ty::Any
            }
            ExprKind::Index { target, .. } => match self.infer_expr(target).base_type() {
                Ty::List(elem) => (**elem).clone(),
                Ty::Map(_, val) => (**val).clone(),
                _ => Ty::Any,
            },
            ExprKind::If { then_branch, .. } => self.infer_block(then_branch),
            ExprKind::Match { arms, .. } => {
                arms.first().map_or(Ty::Any, |a| self.infer_expr(&a.body))
            }
            ExprKind::Block(blk) => self.infer_block(blk),
            ExprKind::Lambda { body, .. } => self.infer_expr(body),
            ExprKind::Discretionary(d) => resolve_type_expr(self.program, &d.return_type),
            ExprKind::Presumed { default_expr, .. } => self.infer_expr(default_expr),
        }
    }

    pub fn infer_block(&self, blk: &juris_syntax::ast::Block) -> Ty {
        let mut sub = self.clone_env();
        for stmt in &blk.stmts {
            if let juris_syntax::ast::Stmt::Let {
                name, ty, value, ..
            } = stmt
            {
                let inferred = ty.as_ref().map_or_else(
                    || sub.infer_expr(value),
                    |t| resolve_type_expr(self.program, t),
                );
                sub.vars.insert(name.clone(), inferred.base_type().clone());
            }
        }
        blk.tail.as_ref().map_or(Ty::Any, |t| sub.infer_expr(t))
    }

    pub fn clone_env(&self) -> Self {
        Self {
            program: self.program,
            rules_by_name: self.rules_by_name.clone(),
            vars: self.vars.clone(),
        }
    }
}

/// Escape a string for double-quoted string literals in Python, TypeScript, and Rust.
pub(crate) fn escape_str(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    for ch in s.chars() {
        match ch {
            '\\' => out.push_str("\\\\"),
            '"' => out.push_str("\\\""),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c => out.push(c),
        }
    }
    out
}

/// Format a rule citation/authority header line for docstrings/comments.
pub(crate) fn rule_doc_summary(rule: &CheckedRule) -> String {
    let cite = rule
        .decl
        .cite
        .as_deref()
        .map_or_else(String::new, |c| format!("Cite: {c} | "));
    let eff = match (rule.temporal.effective_start, rule.temporal.effective_end) {
        (Some(s), Some(e)) => format!(" | Effective: {s}..{e}"),
        (Some(s), None) => format!(" | Effective: {s}.."),
        (None, Some(e)) => format!(" | Effective: ..{e}"),
        (None, None) => String::new(),
    };
    let purity = if rule.inferred_effects.is_pure() {
        "Pure"
    } else {
        "Discretionary"
    };
    format!(
        "{cite}Authority: {} | Domain: {} | {purity}{eff}",
        rule.authority, rule.domain
    )
}

/// Extract the calendar name literal for codegen from an optional calendar argument (`Ident` or `StringLit`).
pub(crate) fn extract_calendar_literal(arg: Option<&Expr>) -> &str {
    match arg.map(|e| &e.kind) {
        Some(ExprKind::Ident(s) | ExprKind::StringLit(s)) => s.as_str(),
        _ => "USFederal",
    }
}

/// Return all built-in + program-declared calendars in deterministic order.
pub(crate) fn all_program_calendars(
    program: &CheckedProgram,
) -> Vec<crate::calendar::ResolvedCalendar> {
    let mut out = Vec::new();
    for name in crate::calendar::BUILTIN_CALENDAR_NAMES {
        if let Some(cal) = crate::calendar::builtin_calendar(name) {
            out.push(cal);
        }
    }
    for cal in program.calendars.values() {
        out.push(cal.clone());
    }
    out
}

/// Return `true` if `program` declares any `calendar` or any active rule calls a business-day / weekday built-in.
pub(crate) fn program_uses_calendars(
    program: &CheckedProgram,
    active_rules: &[&CheckedRule],
) -> bool {
    if !program.calendars.is_empty() {
        return true;
    }
    active_rules
        .iter()
        .any(|r| block_uses_calendar_builtins(&r.decl.body))
}

fn block_uses_calendar_builtins(block: &juris_syntax::ast::Block) -> bool {
    block.stmts.iter().any(|s| match s {
        juris_syntax::ast::Stmt::Let { value, .. }
        | juris_syntax::ast::Stmt::Return { value, .. } => expr_uses_calendar_builtins(value),
        juris_syntax::ast::Stmt::Require {
            cond, else_expr, ..
        } => expr_uses_calendar_builtins(cond) || expr_uses_calendar_builtins(else_expr),
        juris_syntax::ast::Stmt::Expr { expr, .. } => expr_uses_calendar_builtins(expr),
    }) || block
        .tail
        .as_deref()
        .is_some_and(expr_uses_calendar_builtins)
}

fn expr_uses_calendar_builtins(expr: &Expr) -> bool {
    match &expr.kind {
        ExprKind::Call { callee, args } => {
            if let ExprKind::Ident(n) = &callee.kind
                && matches!(
                    n.as_str(),
                    "day_of_week"
                        | "is_weekend"
                        | "is_business_day"
                        | "next_business_day"
                        | "prev_business_day"
                        | "add_business_days"
                        | "business_days_between"
                )
            {
                return true;
            }
            expr_uses_calendar_builtins(callee) || args.iter().any(expr_uses_calendar_builtins)
        }
        ExprKind::Unary { expr: inner, .. } => expr_uses_calendar_builtins(inner),
        ExprKind::Binary { left, right, .. } => {
            expr_uses_calendar_builtins(left) || expr_uses_calendar_builtins(right)
        }
        ExprKind::If {
            cond,
            then_branch,
            else_branch,
        } => {
            expr_uses_calendar_builtins(cond)
                || block_uses_calendar_builtins(then_branch)
                || else_branch
                    .as_deref()
                    .is_some_and(expr_uses_calendar_builtins)
        }
        ExprKind::Match { scrutinee, arms } => {
            expr_uses_calendar_builtins(scrutinee)
                || arms.iter().any(|a| expr_uses_calendar_builtins(&a.body))
        }
        ExprKind::Block(b) => block_uses_calendar_builtins(b),
        ExprKind::ListLit(xs) => xs.iter().any(expr_uses_calendar_builtins),
        ExprKind::MapLit(es) => es
            .iter()
            .any(|(k, v)| expr_uses_calendar_builtins(k) || expr_uses_calendar_builtins(v)),
        ExprKind::StructLit { fields, .. } => {
            fields.iter().any(|(_, v)| expr_uses_calendar_builtins(v))
        }
        ExprKind::FieldAccess { target, .. } => expr_uses_calendar_builtins(target),
        ExprKind::Index { target, index } => {
            expr_uses_calendar_builtins(target) || expr_uses_calendar_builtins(index)
        }
        ExprKind::InList { item, list } => {
            expr_uses_calendar_builtins(item) || expr_uses_calendar_builtins(list)
        }
        ExprKind::Lambda { body, .. } => expr_uses_calendar_builtins(body),
        ExprKind::Presumed {
            default_expr,
            rebuttal,
            ..
        } => expr_uses_calendar_builtins(default_expr) || expr_uses_calendar_builtins(rebuttal),
        ExprKind::Discretionary(d) => d.safe_harbors.iter().any(|sh| {
            expr_uses_calendar_builtins(&sh.condition) || expr_uses_calendar_builtins(&sh.result)
        }),
        _ => false,
    }
}
