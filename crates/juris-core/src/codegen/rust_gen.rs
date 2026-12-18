use crate::codegen::{
    TypeEnv, all_program_calendars, duration_to_hours, escape_str, extract_calendar_literal,
    is_int_like_ty, is_scaled_ty, parse_micros, parse_percent_micros, program_uses_calendars,
    rule_doc_summary,
};
use crate::ir::{CheckedProgram, CheckedRule, EnumInfo, StructInfo};
use crate::types::Ty;
use juris_syntax::ast::{
    BinaryOp, Block, DiscretionaryExpr, Expr, ExprKind, HolidayRule, MatchArm, ObservedPolicy,
    Pattern, Stmt, UnaryOp,
};
use std::fmt::Write as _;

const RUST_PRELUDE: &str = r#"#![forbid(unsafe_code)]
#![allow(dead_code, unused_variables, unused_parens, unreachable_code, clippy::all)]

use std::collections::BTreeMap;
use std::fmt;
use std::ops::{Add, Div, Mul, Neg, Sub};

/// Fixed-point exact decimal scaled by `1_000_000` (6 fractional digits, zero IEEE-754 drift).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Default)]
pub struct JurisDec(pub i128);

impl JurisDec {
    pub const SCALE: i128 = 1_000_000;
    pub const ZERO: Self = Self(0);

    pub const fn from_micros(micros: i128) -> Self {
        Self(micros)
    }

    pub const fn from_int(n: i128) -> Self {
        Self(n.saturating_mul(Self::SCALE))
    }

    pub const fn abs(self) -> Self {
        Self(self.0.saturating_abs())
    }

    pub const fn floor_whole(self) -> Self {
        Self(self.0.div_euclid(Self::SCALE).saturating_mul(Self::SCALE))
    }

    pub const fn ceil_whole(self) -> Self {
        let rem = self.0.rem_euclid(Self::SCALE);
        let q = self.0.div_euclid(Self::SCALE);
        if rem == 0 {
            Self(q.saturating_mul(Self::SCALE))
        } else {
            Self((q + 1).saturating_mul(Self::SCALE))
        }
    }

    pub fn round_half_up(self, digits: i128) -> Self {
        let d = digits.clamp(0, 6) as u32;
        let unit = 10_i128.pow(6 - d);
        let half = unit / 2;
        if self.0 >= 0 {
            Self(((self.0.saturating_add(half)) / unit) * unit)
        } else {
            Self(((self.0.saturating_sub(half)) / unit) * unit)
        }
    }

    pub fn format_money(self, currency: &str) -> String {
        let rounded = self.round_half_up(2);
        let neg = rounded.0 < 0;
        let abs = rounded.0.saturating_abs();
        let whole = abs / Self::SCALE;
        let cents = (abs % Self::SCALE) / 10_000;
        let prefix = if currency == "USD" {
            "$".to_string()
        } else {
            format!("{currency} ")
        };
        if neg {
            format!("-{prefix}{whole}.{cents:02}")
        } else {
            format!("{prefix}{whole}.{cents:02}")
        }
    }
}

impl Add for JurisDec {
    type Output = Self;
    fn add(self, rhs: Self) -> Self {
        Self(self.0.saturating_add(rhs.0))
    }
}

impl Sub for JurisDec {
    type Output = Self;
    fn sub(self, rhs: Self) -> Self {
        Self(self.0.saturating_sub(rhs.0))
    }
}

impl Mul for JurisDec {
    type Output = Self;
    fn mul(self, rhs: Self) -> Self {
        Self(self.0.saturating_mul(rhs.0) / Self::SCALE)
    }
}

impl Div for JurisDec {
    type Output = Self;
    fn div(self, rhs: Self) -> Self {
        if rhs.0 == 0 {
            Self::ZERO
        } else {
            Self(self.0.saturating_mul(Self::SCALE) / rhs.0)
        }
    }
}

impl Neg for JurisDec {
    type Output = Self;
    fn neg(self) -> Self {
        Self(self.0.saturating_neg())
    }
}

impl fmt::Display for JurisDec {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let neg = self.0 < 0;
        let abs = self.0.saturating_abs();
        let whole = abs / Self::SCALE;
        let frac = abs % Self::SCALE;
        if neg {
            write!(f, "-")?;
        }
        if frac == 0 {
            write!(f, "{whole}")
        } else {
            let mut s = format!("{frac:06}");
            while s.ends_with('0') {
                s.pop();
            }
            write!(f, "{whole}.{s}")
        }
    }
}

/// Exact Gregorian calendar date (`YYYY-MM-DD`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub struct JurisDate {
    pub year: i128,
    pub month: i128,
    pub day: i128,
}

impl JurisDate {
    pub const fn new(year: i128, month: i128, day: i128) -> Self {
        Self { year, month, day }
    }

    pub const fn to_days(self) -> i128 {
        let y = self.year - if self.month <= 2 { 1 } else { 0 };
        let era = if y >= 0 { y } else { y - 399 } / 400;
        let yoe = y - era * 400;
        let m = self.month;
        let doy = (153 * (m + if m > 2 { -3 } else { 9 }) + 2) / 5 + self.day - 1;
        let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
        era * 146_097 + doe - 719_468
    }

    pub const fn from_days(z: i128) -> Self {
        let z = z + 719_468;
        let era = if z >= 0 { z } else { z - 146_096 } / 146_097;
        let doe = z - era * 146_097;
        let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
        let y = yoe + era * 400;
        let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
        let mp = (5 * doy + 2) / 153;
        let d = doy - (153 * mp + 2) / 5 + 1;
        let m = mp + if mp < 10 { 3 } else { -9 };
        Self {
            year: y + if m <= 2 { 1 } else { 0 },
            month: m,
            day: d,
        }
    }

    pub const fn add_hours(self, hours: i128) -> Self {
        Self::from_days(self.to_days() + hours / 24)
    }

    pub const fn days_between(self, other: Self) -> i128 {
        other.to_days() - self.to_days()
    }
}

/// Structured escalation error returned when a `discretionary` statutory boundary has no matching safe harbor.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NeedsAdjudication {
    pub citation: &'static str,
    pub adjudicator: &'static str,
    pub prompt: &'static str,
    pub factors: &'static [&'static str],
}

impl fmt::Display for NeedsAdjudication {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "[{}] Requires adjudication by {}: {}",
            self.citation, self.adjudicator, self.prompt
        )
    }
}

impl std::error::Error for NeedsAdjudication {}

pub fn juris_min<T: Ord>(a: T, b: T) -> T {
    if a <= b { a } else { b }
}

pub fn juris_max<T: Ord>(a: T, b: T) -> T {
    if a >= b { a } else { b }
}

pub fn juris_clamp<T: Ord>(v: T, lo: T, hi: T) -> T {
    juris_min(juris_max(v, lo), hi)
}

pub fn juris_sum<T, F>(items: &[T], mut f: F) -> JurisDec
where
    F: FnMut(&T) -> JurisDec,
{
    let mut acc = JurisDec::ZERO;
    for item in items {
        acc = acc + f(item);
    }
    acc
}

pub fn juris_filter<T: Clone, F>(items: &[T], mut pred: F) -> Vec<T>
where
    F: FnMut(&T) -> bool,
{
    items.iter().filter(|x| pred(x)).cloned().collect()
}

pub fn juris_any<T, F>(items: &[T], mut pred: F) -> bool
where
    F: FnMut(&T) -> bool,
{
    items.iter().any(|x| pred(x))
}

pub fn juris_all<T, F>(items: &[T], mut pred: F) -> bool
where
    F: FnMut(&T) -> bool,
{
    items.iter().all(|x| pred(x))
}

pub fn juris_fold<T, A, F>(items: &[T], mut acc: A, mut f: F) -> A
where
    F: FnMut(A, &T) -> A,
{
    for item in items {
        acc = f(acc, item);
    }
    acc
}

pub fn juris_get_or<K: Ord, V: Clone>(m: &BTreeMap<K, V>, k: &K, default: V) -> V {
    m.get(k).cloned().unwrap_or(default)
}

pub fn juris_insert<K: Ord + Clone, V: Clone>(m: &BTreeMap<K, V>, k: K, v: V) -> BTreeMap<K, V> {
    let mut next = m.clone();
    next.insert(k, v);
    next
}
"#;

pub fn emit_rust(program: &CheckedProgram, active_rules: &[&CheckedRule]) -> String {
    let mut out = String::with_capacity(4096);
    let _ = writeln!(
        out,
        "//! Auto-generated production Rust module from `{}`.",
        escape_str(&program.source_name)
    );
    out.push_str("//! Generated by `juris compile --target rust` (`#![forbid(unsafe_code)]`, exact 6-decimal `JurisDec`).\n");
    if active_rules.iter().any(|r| {
        r.temporal.effective_start.is_some()
            || r.temporal.effective_end.is_some()
            || r.temporal.enacted.is_some()
    }) {
        out.push_str("//! NOTE: Compiled as a static point-in-time snapshot; bitemporal `effective`/`enacted` bounds are NOT enforced at runtime by this SDK.\n");
    }
    out.push('\n');
    out.push_str(RUST_PRELUDE);
    if program_uses_calendars(program, active_rules) {
        emit_calendar_runtime_rs(&mut out, program);
    }

    if !program.parties.is_empty() {
        out.push_str("\n// Declared Legal Parties\n");
        for party in &program.parties {
            let _ = writeln!(
                out,
                "pub const {}: &str = \"{}\";",
                party.to_ascii_uppercase(),
                escape_str(party)
            );
        }
    }

    for enum_info in program.enums.values() {
        emit_enum_rs(&mut out, enum_info);
    }

    for struct_info in program.structs.values() {
        emit_struct_rs(&mut out, struct_info);
    }

    let base_env = TypeEnv::new(program, active_rules);
    for &rule in active_rules {
        emit_rule_rs(&mut out, rule, &base_env);
    }

    out
}

fn emit_enum_rs(out: &mut String, info: &EnumInfo) {
    out.push('\n');
    let _ = writeln!(
        out,
        "#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]"
    );
    let _ = writeln!(out, "pub enum {} {{", info.name);
    for (v, payload) in &info.variants {
        match payload {
            Some(pty) => {
                let _ = writeln!(out, "    {v}({}),", rs_type(pty));
            }
            None => {
                let _ = writeln!(out, "    {v},");
            }
        }
    }
    out.push_str("}\n");
}

fn rs_ident(name: &str) -> String {
    const RESERVED: &[&str] = &[
        "as", "async", "await", "break", "const", "continue", "crate", "dyn", "else", "enum",
        "extern", "false", "fn", "for", "if", "impl", "in", "let", "loop", "match", "mod", "move",
        "mut", "pub", "ref", "return", "self", "Self", "static", "struct", "super", "trait",
        "true", "type", "unsafe", "use", "where", "while", "yield", "box", "try",
    ];
    if RESERVED.contains(&name) {
        format!("r#{name}")
    } else {
        name.to_string()
    }
}

fn emit_struct_rs(out: &mut String, info: &StructInfo) {
    out.push('\n');
    let _ = writeln!(
        out,
        "#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash)]"
    );
    let _ = writeln!(out, "pub struct {} {{", info.name);
    for (fname, fty) in &info.fields {
        let _ = writeln!(out, "    pub {}: {},", rs_ident(fname), rs_type(fty));
    }
    out.push_str("}\n");
}

fn rs_type(ty: &Ty) -> String {
    match ty.base_type() {
        Ty::Bool => "bool".to_string(),
        Ty::Int | Ty::Duration => "i128".to_string(),
        Ty::Date => "JurisDate".to_string(),
        Ty::String | Ty::Party => "String".to_string(),
        Ty::Struct(s) | Ty::Enum(s) => s.clone(),
        Ty::List(inner) => format!("Vec<{}>", rs_type(inner)),
        Ty::Map(k, v) => format!("BTreeMap<{}, {}>", rs_type(k), rs_type(v)),
        _ => "JurisDec".to_string(),
    }
}

fn is_copy_rs_ty(ty: &Ty) -> bool {
    matches!(
        ty.base_type(),
        Ty::Bool
            | Ty::Int
            | Ty::Duration
            | Ty::Decimal
            | Ty::Money(_)
            | Ty::Percent
            | Ty::Physical(_)
            | Ty::Date
    )
}

struct RsEmitter<'a> {
    env: TypeEnv<'a>,
    in_result_fn: bool,
    fixpoint_name: Option<String>,
}

impl RsEmitter<'_> {
    fn wrap_ret(&self, val: &str) -> String {
        if self.in_result_fn {
            format!("Ok({val})")
        } else {
            val.to_string()
        }
    }

    fn emit_block_stmts(
        &mut self,
        block: &Block,
        indent: usize,
        out: &mut String,
        is_return: bool,
    ) {
        let pad = " ".repeat(indent);
        for stmt in &block.stmts {
            match stmt {
                Stmt::Let {
                    name, ty, value, ..
                } => {
                    let inferred = ty.as_ref().map_or_else(
                        || self.env.infer_expr(value),
                        |t| crate::codegen::resolve_type_expr(self.env.program, t),
                    );
                    let rendered = self.emit_expr(value);
                    let _ = writeln!(out, "{pad}let {} = {rendered};", rs_ident(name));
                    self.env
                        .vars
                        .insert(name.clone(), inferred.base_type().clone());
                }
                Stmt::Require {
                    cond, else_expr, ..
                } => {
                    let c = self.emit_expr(cond);
                    let e = self.emit_expr(else_expr);
                    let _ = writeln!(out, "{pad}if !({c}) {{");
                    let _ = writeln!(out, "{pad}    return {};", self.wrap_ret(&e));
                    let _ = writeln!(out, "{pad}}}");
                }
                Stmt::Return { value, .. } => {
                    let v = self.emit_expr(value);
                    let _ = writeln!(out, "{pad}return {};", self.wrap_ret(&v));
                }
                Stmt::Expr { expr, .. } => {
                    let v = self.emit_expr(expr);
                    let _ = writeln!(out, "{pad}let _ = {v};");
                }
            }
        }
        if let Some(tail) = &block.tail {
            let v = self.emit_expr(tail);
            if is_return {
                let _ = writeln!(out, "{pad}{}", self.wrap_ret(&v));
            } else {
                let _ = writeln!(out, "{pad}{v}");
            }
        }
    }

    fn emit_expr(&mut self, expr: &Expr) -> String {
        match &expr.kind {
            ExprKind::IntLit(n) => format!("{n}_i128"),
            ExprKind::DecimalLit(s)
            | ExprKind::MoneyLit { amount: s, .. }
            | ExprKind::PhysicalLit { amount: s, .. } => {
                format!("JurisDec::from_micros({})", parse_micros(s))
            }
            ExprKind::PercentLit(s) => {
                format!("JurisDec::from_micros({})", parse_percent_micros(s))
            }
            ExprKind::DateLit(d) => format!("JurisDate::new({}, {}, {})", d.year, d.month, d.day),
            ExprKind::DurationLit { amount, unit } => {
                format!("{}_i128", duration_to_hours(*amount, *unit))
            }
            ExprKind::BoolLit(b) => b.to_string(),
            ExprKind::UnknownLit => "JurisDec::ZERO".to_string(),
            ExprKind::StringLit(s) => format!("String::from(\"{}\")", escape_str(s)),
            ExprKind::Ident(name) => {
                if self.env.program.parties.contains(name) && !self.env.vars.contains_key(name) {
                    format!("String::from(\"{}\")", escape_str(name))
                } else if let Some(ty) = self.env.vars.get(name) {
                    let id = rs_ident(name);
                    if is_copy_rs_ty(ty) {
                        id
                    } else {
                        format!("{id}.clone()")
                    }
                } else {
                    rs_ident(name)
                }
            }
            ExprKind::Path(segs) => {
                if segs.len() >= 2 {
                    let ename = &segs[segs.len() - 2];
                    let vname = &segs[segs.len() - 1];
                    if self.env.program.enums.contains_key(ename) {
                        return format!("{ename}::{vname}");
                    }
                }
                segs.last().cloned().unwrap_or_default()
            }
            ExprKind::ListLit(items) => {
                let inner = items
                    .iter()
                    .map(|e| self.emit_expr(e))
                    .collect::<Vec<_>>()
                    .join(", ");
                format!("vec![{inner}]")
            }
            ExprKind::MapLit(entries) => {
                let mut buf = String::from("{ let mut _m = BTreeMap::new(); ");
                for (k, v) in entries {
                    let _ = write!(
                        buf,
                        "_m.insert({}, {}); ",
                        self.emit_expr(k),
                        self.emit_expr(v)
                    );
                }
                buf.push_str("_m }");
                buf
            }
            ExprKind::StructLit { name, fields } => {
                let inner = fields
                    .iter()
                    .map(|(f, v)| format!("{}: {}", rs_ident(f), self.emit_expr(v)))
                    .collect::<Vec<_>>()
                    .join(", ");
                format!("{name} {{ {inner} }}")
            }
            ExprKind::Unary { op, expr: inner } => {
                let v = self.emit_expr(inner);
                match op {
                    UnaryOp::Neg => format!("(-({v}))"),
                    UnaryOp::Not => format!("(!({v}))"),
                }
            }
            ExprKind::Binary { op, left, right } => self.emit_binary_rs(*op, left, right),
            ExprKind::InList { item, list } => {
                let lt = self.env.infer_expr(list);
                let i = self.emit_expr(item);
                let l = self.emit_expr(list);
                if matches!(lt.base_type(), Ty::Map(_, _)) {
                    format!("{l}.contains_key(&({i}))")
                } else {
                    format!("{l}.contains(&({i}))")
                }
            }
            ExprKind::Call { callee, args } => self.emit_call_rs(callee, args),
            ExprKind::FieldAccess { target, field } => {
                let ft = self.env.infer_expr(expr);
                let t = match &target.kind {
                    ExprKind::Ident(n) => rs_ident(n),
                    _ => self.emit_expr(target),
                };
                let rf = rs_ident(field);
                if is_copy_rs_ty(&ft) {
                    format!("{t}.{rf}")
                } else {
                    format!("{t}.{rf}.clone()")
                }
            }
            ExprKind::Index { target, index } => {
                let tt = self.env.infer_expr(target);
                let t = match &target.kind {
                    ExprKind::Ident(n) => n.clone(),
                    _ => self.emit_expr(target),
                };
                let idx = self.emit_expr(index);
                if matches!(tt.base_type(), Ty::Map(_, _)) {
                    format!("{t}.get(&({idx})).cloned().unwrap_or_default()")
                } else {
                    format!("{t}[({idx}) as usize].clone()")
                }
            }
            ExprKind::If {
                cond,
                then_branch,
                else_branch,
            } => {
                let c = self.emit_expr(cond);
                let mut buf = format!("if {c} {{\n");
                self.emit_block_stmts(then_branch, 4, &mut buf, false);
                buf.push('}');
                if let Some(eb) = else_branch {
                    buf.push_str(" else {\n    ");
                    buf.push_str(&self.emit_expr(eb));
                    buf.push_str("\n}");
                }
                buf
            }
            ExprKind::Block(blk) => {
                let mut buf = String::from("{\n");
                self.emit_block_stmts(blk, 4, &mut buf, false);
                buf.push('}');
                buf
            }
            ExprKind::Match { scrutinee, arms } => self.emit_match_rs(scrutinee, arms),
            ExprKind::Lambda { params, body } => {
                let plist = params.join(", ");
                let b = self.emit_expr(body);
                format!("|{plist}| {b}")
            }
            ExprKind::Discretionary(disc) => self.emit_discretionary_rs(disc),
            ExprKind::Presumed { default_expr, .. } => self.emit_expr(default_expr),
        }
    }

    fn emit_discretionary_rs(&mut self, disc: &DiscretionaryExpr) -> String {
        let mut buf = String::from("{\n");
        for (i, sh) in disc.safe_harbors.iter().enumerate() {
            let cond = self.emit_expr(&sh.condition);
            let res = self.emit_expr(&sh.result);
            let kw = if i == 0 { "if" } else { "else if" };
            let _ = writeln!(buf, "    {kw} {cond} {{ {res} }}");
        }
        let factors = disc
            .factors
            .iter()
            .map(|f| format!("\"{}\"", escape_str(f)))
            .collect::<Vec<_>>()
            .join(", ");
        let err_expr = format!(
            "return Err(NeedsAdjudication {{ citation: \"{}\", adjudicator: \"{}\", prompt: \"{}\", factors: &[{factors}] }})",
            escape_str(&disc.citation),
            escape_str(&disc.adjudicator),
            escape_str(&disc.prompt),
        );
        if disc.safe_harbors.is_empty() {
            let _ = writeln!(buf, "    {err_expr}");
        } else {
            let _ = writeln!(buf, "    else {{ {err_expr}; }}");
        }
        buf.push('}');
        buf
    }

    fn emit_match_rs(&mut self, scrutinee: &Expr, arms: &[MatchArm]) -> String {
        let s = self.emit_expr(scrutinee);
        let mut buf = format!("match {s} {{\n");
        for arm in arms {
            let pat = match &arm.pattern {
                Pattern::Wildcard => "_".to_string(),
                Pattern::Ident(v) => v.clone(),
                Pattern::BoolLit(b) => b.to_string(),
                Pattern::IntLit(n) => format!("{n}_i128"),
                Pattern::StringLit(st) => format!("\"{}\"", escape_str(st)),
                Pattern::Variant { path, binding } => {
                    let qualified = if path.len() >= 2 {
                        format!("{}::{}", path[path.len() - 2], path[path.len() - 1])
                    } else {
                        path.first().cloned().unwrap_or_default()
                    };
                    match binding {
                        Some(b) => format!("{qualified}({b})"),
                        None => qualified,
                    }
                }
            };
            let body = self.emit_expr(&arm.body);
            let _ = writeln!(buf, "    {pat} => {body},");
        }
        buf.push('}');
        buf
    }

    fn emit_binary_rs(&mut self, op: BinaryOp, left: &Expr, right: &Expr) -> String {
        let lt = self.env.infer_expr(left);
        let rt = self.env.infer_expr(right);
        let l = self.emit_expr(left);
        let r = self.emit_expr(right);
        let ls = is_scaled_ty(&lt);
        let rs = is_scaled_ty(&rt);

        let (l_coerced, r_coerced) = if ls && is_int_like_ty(&rt) {
            (l, format!("JurisDec::from_int({r})"))
        } else if is_int_like_ty(&lt) && rs {
            (format!("JurisDec::from_int({l})"), r)
        } else {
            (l, r)
        };

        match op {
            BinaryOp::Sub if lt == Ty::Date && rt == Ty::Date => {
                format!("(({r_coerced}).days_between({l_coerced}) * 24_i128)")
            }
            BinaryOp::Add if lt == Ty::Date => format!("{l_coerced}.add_hours({r_coerced})"),
            BinaryOp::Sub if lt == Ty::Date => format!("{l_coerced}.add_hours(-({r_coerced}))"),
            BinaryOp::Add => format!("({l_coerced} + {r_coerced})"),
            BinaryOp::Sub => format!("({l_coerced} - {r_coerced})"),
            BinaryOp::Mul => format!("({l_coerced} * {r_coerced})"),
            BinaryOp::Div => format!("({l_coerced} / {r_coerced})"),
            BinaryOp::Eq => format!("({l_coerced} == {r_coerced})"),
            BinaryOp::Ne => format!("({l_coerced} != {r_coerced})"),
            BinaryOp::Lt => format!("({l_coerced} < {r_coerced})"),
            BinaryOp::Le => format!("({l_coerced} <= {r_coerced})"),
            BinaryOp::Gt => format!("({l_coerced} > {r_coerced})"),
            BinaryOp::Ge => format!("({l_coerced} >= {r_coerced})"),
            BinaryOp::And => format!("({l_coerced} && {r_coerced})"),
            BinaryOp::Or => format!("({l_coerced} || {r_coerced})"),
        }
    }

    fn emit_call_rs(&mut self, callee: &Expr, args: &[Expr]) -> String {
        match &callee.kind {
            ExprKind::Ident(name) => match name.as_str() {
                "evidence" if args.len() == 1 => self.emit_expr(&args[0]),
                "min" if args.len() == 2 => {
                    format!(
                        "juris_min({}, {})",
                        self.emit_expr(&args[0]),
                        self.emit_expr(&args[1])
                    )
                }
                "max" if args.len() == 2 => {
                    format!(
                        "juris_max({}, {})",
                        self.emit_expr(&args[0]),
                        self.emit_expr(&args[1])
                    )
                }
                "clamp" if args.len() == 3 => format!(
                    "juris_clamp({}, {}, {})",
                    self.emit_expr(&args[0]),
                    self.emit_expr(&args[1]),
                    self.emit_expr(&args[2])
                ),
                "abs" if args.len() == 1 => format!("({}).abs()", self.emit_expr(&args[0])),
                "round_half_up" if !args.is_empty() => {
                    let digits = args
                        .get(1)
                        .map_or_else(|| "0_i128".to_string(), |a| self.emit_expr(a));
                    format!("({}).round_half_up({digits})", self.emit_expr(&args[0]))
                }
                "floor_dollars" if args.len() == 1 => {
                    format!("({}).floor_whole()", self.emit_expr(&args[0]))
                }
                "ceil_dollars" if args.len() == 1 => {
                    format!("({}).ceil_whole()", self.emit_expr(&args[0]))
                }
                "days_between" if args.len() == 2 => format!(
                    "({}).days_between({})",
                    self.emit_expr(&args[0]),
                    self.emit_expr(&args[1])
                ),
                "day_of_week" if args.len() == 1 => {
                    format!("juris_day_of_week({})", self.emit_expr(&args[0]))
                }
                "is_weekend" if args.len() == 1 => {
                    format!("juris_is_weekend({})", self.emit_expr(&args[0]))
                }
                "is_business_day" if !args.is_empty() => {
                    let cal = escape_str(extract_calendar_literal(args.get(1)));
                    format!(
                        "juris_is_business_day({}, \"{cal}\")",
                        self.emit_expr(&args[0])
                    )
                }
                "next_business_day" if !args.is_empty() => {
                    let cal = escape_str(extract_calendar_literal(args.get(1)));
                    format!(
                        "juris_next_business_day({}, \"{cal}\")",
                        self.emit_expr(&args[0])
                    )
                }
                "prev_business_day" if !args.is_empty() => {
                    let cal = escape_str(extract_calendar_literal(args.get(1)));
                    format!(
                        "juris_prev_business_day({}, \"{cal}\")",
                        self.emit_expr(&args[0])
                    )
                }
                "add_business_days" if args.len() >= 2 => {
                    let cal = escape_str(extract_calendar_literal(args.get(2)));
                    format!(
                        "juris_add_business_days({}, {}, \"{cal}\")",
                        self.emit_expr(&args[0]),
                        self.emit_expr(&args[1])
                    )
                }
                "business_days_between" if args.len() >= 2 => {
                    let cal = escape_str(extract_calendar_literal(args.get(2)));
                    format!(
                        "juris_business_days_between({}, {}, \"{cal}\")",
                        self.emit_expr(&args[0]),
                        self.emit_expr(&args[1])
                    )
                }
                "len" if args.len() == 1 => {
                    format!("(({}).len() as i128)", self.emit_expr(&args[0]))
                }
                "sum" if args.len() == 2 => {
                    let list = self.emit_expr(&args[0]);
                    let func = self.emit_lambda_with_list_elem(&args[0], &args[1]);
                    format!("juris_sum(&({list}), {func})")
                }
                "filter" if args.len() == 2 => {
                    let list = self.emit_expr(&args[0]);
                    let func = self.emit_lambda_with_list_elem(&args[0], &args[1]);
                    format!("juris_filter(&({list}), {func})")
                }
                "any" if args.len() == 2 => {
                    let list = self.emit_expr(&args[0]);
                    let func = self.emit_lambda_with_list_elem(&args[0], &args[1]);
                    format!("juris_any(&({list}), {func})")
                }
                "all" if args.len() == 2 => {
                    let list = self.emit_expr(&args[0]);
                    let func = self.emit_lambda_with_list_elem(&args[0], &args[1]);
                    format!("juris_all(&({list}), {func})")
                }
                "fold" if args.len() == 3 => {
                    let list = self.emit_expr(&args[0]);
                    let init = self.emit_expr(&args[1]);
                    let func = self.emit_lambda_with_list_elem(&args[0], &args[2]);
                    format!("juris_fold(&({list}), {init}, {func})")
                }
                "get_or" if args.len() == 3 => format!(
                    "juris_get_or(&({}), &({}), {})",
                    self.emit_expr(&args[0]),
                    self.emit_expr(&args[1]),
                    self.emit_expr(&args[2])
                ),
                "contains_key" if args.len() == 2 => format!(
                    "({}).contains_key(&({}))",
                    self.emit_expr(&args[0]),
                    self.emit_expr(&args[1])
                ),
                "insert" if args.len() == 3 => format!(
                    "juris_insert(&({}), {}, {})",
                    self.emit_expr(&args[0]),
                    self.emit_expr(&args[1]),
                    self.emit_expr(&args[2])
                ),
                other => {
                    let mut rendered_args: Vec<String> =
                        args.iter().map(|a| self.emit_expr(a)).collect();
                    let is_recursive_fp = self.fixpoint_name.as_deref() == Some(other);
                    let call_name = if is_recursive_fp {
                        rendered_args.push("_fuel.saturating_sub(1)".to_string());
                        format!("{other}_step")
                    } else {
                        other.to_string()
                    };
                    let callee_is_discretionary = self
                        .env
                        .rules_by_name
                        .get(other)
                        .is_some_and(|r| !r.inferred_effects.is_pure());
                    let suffix = if callee_is_discretionary && self.in_result_fn {
                        "?"
                    } else {
                        ""
                    };
                    format!("{call_name}({}){suffix}", rendered_args.join(", "))
                }
            },
            ExprKind::Path(segs) => {
                let rendered_args: Vec<String> = args.iter().map(|a| self.emit_expr(a)).collect();
                if segs.len() >= 2 {
                    let ename = &segs[segs.len() - 2];
                    let vname = &segs[segs.len() - 1];
                    if self.env.program.enums.contains_key(ename) {
                        return format!("{ename}::{vname}({})", rendered_args.join(", "));
                    }
                }
                let name = segs.last().map_or("", String::as_str);
                format!("{name}({})", rendered_args.join(", "))
            }
            _ => {
                let rendered_args: Vec<String> = args.iter().map(|a| self.emit_expr(a)).collect();
                format!("{}({})", self.emit_expr(callee), rendered_args.join(", "))
            }
        }
    }

    fn emit_lambda_with_list_elem(&mut self, list_expr: &Expr, lambda_expr: &Expr) -> String {
        if let ExprKind::Lambda { params, body } = &lambda_expr.kind {
            let elem_ty = match self.env.infer_expr(list_expr).base_type() {
                Ty::List(inner) => (**inner).clone(),
                _ => Ty::Any,
            };
            let saved = self.env.vars.clone();
            if let Some(p) = params.last() {
                self.env.vars.insert(p.clone(), elem_ty);
            }
            let b = self.emit_expr(body);
            self.env.vars = saved;
            format!("|{}| {b}", params.join(", "))
        } else {
            self.emit_expr(lambda_expr)
        }
    }
}

fn rs_bottom_for_ty(ty: &Ty) -> &'static str {
    match ty.base_type() {
        Ty::Bool => "false",
        Ty::Int | Ty::Duration => "0_i128",
        _ => "JurisDec::ZERO",
    }
}

fn emit_rule_rs(out: &mut String, rule: &CheckedRule, base_env: &TypeEnv<'_>) {
    let params: Vec<String> = rule
        .param_types
        .iter()
        .map(|(n, ty)| format!("{}: {}", rs_ident(n), rs_type(ty)))
        .collect();
    let is_pure = rule.inferred_effects.is_pure();
    let is_fixpoint = rule.inferred_effects.is_fixpoint;
    let base_ret = rs_type(&rule.return_type);
    let ret_sig = if is_pure {
        base_ret
    } else {
        format!("Result<{base_ret}, NeedsAdjudication>")
    };

    out.push('\n');
    let _ = writeln!(out, "/// {}", rule_doc_summary(rule));

    if is_fixpoint {
        let max_iters = rule.decl.fixpoint.as_ref().map_or(64, |f| f.max_iters);
        let arg_names: Vec<&str> = rule.param_types.iter().map(|(n, _)| n.as_str()).collect();
        let _ = writeln!(
            out,
            "pub fn {}({}) -> {ret_sig} {{",
            rule.name,
            params.join(", ")
        );
        let mut call_args = arg_names
            .iter()
            .map(|n| (*n).to_string())
            .collect::<Vec<_>>();
        call_args.push(format!("{max_iters}_usize"));
        let _ = writeln!(out, "    {}_step({})", rule.name, call_args.join(", "));
        out.push_str("}\n\n");

        let mut step_params = params;
        step_params.push("_fuel: usize".to_string());
        let _ = writeln!(
            out,
            "fn {}_step({}) -> {ret_sig} {{",
            rule.name,
            step_params.join(", ")
        );
        let bottom = rs_bottom_for_ty(&rule.return_type);
        let ret_bottom = if is_pure {
            bottom.to_string()
        } else {
            format!("Ok({bottom})")
        };
        let _ = writeln!(out, "    if _fuel == 0 {{ return {ret_bottom}; }}");
        let mut emitter = RsEmitter {
            env: base_env.with_rule(rule),
            in_result_fn: !is_pure,
            fixpoint_name: Some(rule.name.clone()),
        };
        emitter.emit_block_stmts(&rule.decl.body, 4, out, true);
        out.push_str("}\n");
        return;
    }

    let _ = writeln!(
        out,
        "pub fn {}({}) -> {ret_sig} {{",
        rule.name,
        params.join(", ")
    );
    let mut emitter = RsEmitter {
        env: base_env.with_rule(rule),
        in_result_fn: !is_pure,
        fixpoint_name: None,
    };
    emitter.emit_block_stmts(&rule.decl.body, 4, out, true);
    out.push_str("}\n");
}

fn emit_calendar_runtime_rs(out: &mut String, program: &CheckedProgram) {
    out.push_str(
        r"
// Business-day & legal-holiday calendar runtime
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum JurisObservedPolicy {
    NearestWeekday,
    MondayIfSunday,
    None,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum JurisHolidayRule {
    Fixed { month: i128, day: i128, since: Option<i128> },
    NthWeekday { month: i128, weekday: i128, nth: i128, day_offset: i128, since: Option<i128> },
    LastWeekday { month: i128, weekday: i128, day_offset: i128, since: Option<i128> },
    SpecificDate { year: i128, month: i128, day: i128 },
}

#[derive(Debug, Clone, Copy)]
pub struct JurisCalendarDef {
    pub weekends: &'static [i128],
    pub observed: JurisObservedPolicy,
    pub holidays: &'static [JurisHolidayRule],
}

fn juris_calendar_by_name(name: &str) -> JurisCalendarDef {
    match name {
",
    );
    for cal in all_program_calendars(program) {
        let weekends: Vec<String> = cal
            .weekends
            .iter()
            .map(|w| format!("{}_i128", w.iso_number()))
            .collect();
        let obs = match cal.observed {
            ObservedPolicy::NearestWeekday => "JurisObservedPolicy::NearestWeekday",
            ObservedPolicy::MondayIfSunday => "JurisObservedPolicy::MondayIfSunday",
            ObservedPolicy::None => "JurisObservedPolicy::None",
        };
        let mut rules_rs = Vec::new();
        for rule in &cal.holidays {
            match rule {
                HolidayRule::Fixed { month, day, since } => {
                    let s = since.map_or_else(|| "None".to_string(), |y| format!("Some({y})"));
                    rules_rs.push(format!(
                        "JurisHolidayRule::Fixed {{ month: {month}, day: {day}, since: {s} }}"
                    ));
                }
                HolidayRule::NthWeekday {
                    month,
                    weekday,
                    nth,
                    day_offset,
                    since,
                } => {
                    let s = since.map_or_else(|| "None".to_string(), |y| format!("Some({y})"));
                    rules_rs.push(format!(
                        "JurisHolidayRule::NthWeekday {{ month: {month}, weekday: {}, nth: {nth}, day_offset: {day_offset}, since: {s} }}",
                        weekday.iso_number()
                    ));
                }
                HolidayRule::LastWeekday {
                    month,
                    weekday,
                    day_offset,
                    since,
                } => {
                    let s = since.map_or_else(|| "None".to_string(), |y| format!("Some({y})"));
                    rules_rs.push(format!(
                        "JurisHolidayRule::LastWeekday {{ month: {month}, weekday: {}, day_offset: {day_offset}, since: {s} }}",
                        weekday.iso_number()
                    ));
                }
                HolidayRule::SpecificDate(d) => {
                    rules_rs.push(format!(
                        "JurisHolidayRule::SpecificDate {{ year: {}, month: {}, day: {} }}",
                        d.year, d.month, d.day
                    ));
                }
            }
        }
        let _ = writeln!(
            out,
            "        \"{}\" => JurisCalendarDef {{ weekends: &[{}], observed: {obs}, holidays: &[{}] }},",
            escape_str(&cal.name),
            weekends.join(", "),
            rules_rs.join(", ")
        );
    }
    out.push_str(
        r"        _ => JurisCalendarDef {
            weekends: &[6_i128, 7_i128],
            observed: JurisObservedPolicy::None,
            holidays: &[],
        },
    }
}

const fn juris_days_in_month(year: i128, month: i128) -> i128 {
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        2 => {
            if (year % 4 == 0 && year % 100 != 0) || year % 400 == 0 {
                29
            } else {
                28
            }
        }
        _ => 30,
    }
}

pub const fn juris_day_of_week(d: JurisDate) -> i128 {
    (d.to_days() + 3).rem_euclid(7) + 1
}

pub const fn juris_is_weekend(d: JurisDate) -> bool {
    juris_day_of_week(d) >= 6
}

fn juris_eval_holiday(rule: JurisHolidayRule, year: i128, obs: JurisObservedPolicy) -> Option<JurisDate> {
    match rule {
        JurisHolidayRule::Fixed { month, day, since } => {
            if since.is_some_and(|s| year < s) || day > juris_days_in_month(year, month) {
                return None;
            }
            let raw = JurisDate::new(year, month, day);
            let wd = juris_day_of_week(raw);
            let shifted = match obs {
                JurisObservedPolicy::NearestWeekday if wd == 6 => JurisDate::from_days(raw.to_days() - 1),
                JurisObservedPolicy::NearestWeekday if wd == 7 => JurisDate::from_days(raw.to_days() + 1),
                JurisObservedPolicy::MondayIfSunday if wd == 7 => JurisDate::from_days(raw.to_days() + 1),
                _ => raw,
            };
            Some(shifted)
        }
        JurisHolidayRule::NthWeekday { month, weekday, nth, day_offset, since } => {
            if since.is_some_and(|s| year < s) {
                return None;
            }
            let first_wd = juris_day_of_week(JurisDate::new(year, month, 1));
            let delta = (weekday - first_wd).rem_euclid(7);
            let day_num = 1 + delta + (nth - 1) * 7;
            if day_num > juris_days_in_month(year, month) {
                return None;
            }
            let base = JurisDate::new(year, month, day_num);
            Some(JurisDate::from_days(base.to_days() + day_offset))
        }
        JurisHolidayRule::LastWeekday { month, weekday, day_offset, since } => {
            if since.is_some_and(|s| year < s) {
                return None;
            }
            let dim = juris_days_in_month(year, month);
            let last_wd = juris_day_of_week(JurisDate::new(year, month, dim));
            let back = (last_wd - weekday).rem_euclid(7);
            let base = JurisDate::new(year, month, dim - back);
            Some(JurisDate::from_days(base.to_days() + day_offset))
        }
        JurisHolidayRule::SpecificDate { year: y, month, day } => {
            (y == year).then_some(JurisDate::new(y, month, day))
        }
    }
}

pub fn juris_is_business_day(d: JurisDate, cal_name: &str) -> bool {
    let cal = juris_calendar_by_name(cal_name);
    let wd = juris_day_of_week(d);
    if cal.weekends.contains(&wd) {
        return false;
    }
    for probe in [d.year - 1, d.year, d.year + 1] {
        for &rule in cal.holidays {
            if juris_eval_holiday(rule, probe, cal.observed) == Some(d) {
                return false;
            }
        }
    }
    true
}

pub fn juris_next_business_day(d: JurisDate, cal_name: &str) -> JurisDate {
    let mut z = d.to_days();
    for _ in 0..3660 {
        let cur = JurisDate::from_days(z);
        if juris_is_business_day(cur, cal_name) {
            return cur;
        }
        z += 1;
    }
    d
}

pub fn juris_prev_business_day(d: JurisDate, cal_name: &str) -> JurisDate {
    let mut z = d.to_days();
    for _ in 0..3660 {
        let cur = JurisDate::from_days(z);
        if juris_is_business_day(cur, cal_name) {
            return cur;
        }
        z -= 1;
    }
    d
}

pub fn juris_add_business_days(d: JurisDate, n: i128, cal_name: &str) -> JurisDate {
    if n == 0 {
        return d;
    }
    let step = if n > 0 { 1 } else { -1 };
    let mut rem = n.abs();
    let mut z = d.to_days();
    while rem > 0 {
        z += step;
        if juris_is_business_day(JurisDate::from_days(z), cal_name) {
            rem -= 1;
        }
    }
    JurisDate::from_days(z)
}

pub fn juris_business_days_between(a: JurisDate, b: JurisDate, cal_name: &str) -> i128 {
    let za = a.to_days();
    let zb = b.to_days();
    if za == zb {
        return 0;
    }
    let (lo, hi, sign) = if zb > za { (za, zb, 1_i128) } else { (zb, za, -1_i128) };
    let mut count = 0_i128;
    let mut z = lo + 1;
    while z <= hi {
        if juris_is_business_day(JurisDate::from_days(z), cal_name) {
            count += 1;
        }
        z += 1;
    }
    count * sign
}
",
    );
}
