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

const TS_PRELUDE: &str = r#"/** Fixed-point exact decimal scaled by 1_000_000 (6 fractional digits, zero IEEE-754 drift). */
export type JurisDec = bigint;

export const JURIS_SCALE: bigint = 1_000_000n;

export class NeedsAdjudication extends Error {
  readonly citation: string;
  readonly adjudicator: string;
  readonly prompt: string;
  readonly factors: readonly string[];

  constructor(
    citation: string,
    adjudicator: string,
    prompt: string,
    factors: readonly string[],
  ) {
    super(`[${citation}] Requires adjudication by ${adjudicator}: ${prompt}`);
    this.name = "NeedsAdjudication";
    this.citation = citation;
    this.adjudicator = adjudicator;
    this.prompt = prompt;
    this.factors = factors;
  }
}

export function dec(raw: string): JurisDec {
  const cleaned = raw.trim().replace(/[$,_\s]/g, "");
  const neg = cleaned.startsWith("-");
  const body = neg ? cleaned.slice(1) : cleaned;
  const [wholePart = "0", fracPart = ""] = body.split(".");
  const padded = (fracPart + "000000").slice(0, 6);
  const micros = BigInt(wholePart || "0") * JURIS_SCALE + BigInt(padded);
  return neg ? -micros : micros;
}

export function fromInt(n: bigint): JurisDec {
  return n * JURIS_SCALE;
}

export function mulDec(a: JurisDec, b: JurisDec): JurisDec {
  return (a * b) / JURIS_SCALE;
}

export function divDec(a: JurisDec, b: JurisDec): JurisDec {
  return (a * JURIS_SCALE) / b;
}

export function roundHalfUp(value: JurisDec, digits: bigint = 0n): JurisDec {
  const d = digits < 0n ? 0n : digits > 6n ? 6n : digits;
  const unit = 10n ** (6n - d);
  const half = unit / 2n;
  return value >= 0n ? ((value + half) / unit) * unit : ((value - half) / unit) * unit;
}

export function floorDollars(value: JurisDec): JurisDec {
  const rem = ((value % JURIS_SCALE) + JURIS_SCALE) % JURIS_SCALE;
  return value - rem;
}

export function ceilDollars(value: JurisDec): JurisDec {
  const rem = ((value % JURIS_SCALE) + JURIS_SCALE) % JURIS_SCALE;
  return rem === 0n ? value : value + (JURIS_SCALE - rem);
}

export function absVal(value: bigint): bigint {
  return value < 0n ? -value : value;
}

export function minVal(a: bigint, b: bigint): bigint {
  return a <= b ? a : b;
}

export function maxVal(a: bigint, b: bigint): bigint {
  return a >= b ? a : b;
}

export function clampVal(v: bigint, lo: bigint, hi: bigint): bigint {
  return minVal(maxVal(v, lo), hi);
}

export function formatMoney(value: JurisDec, currency = "USD"): string {
  const rounded = roundHalfUp(value, 2n);
  const neg = rounded < 0n;
  const abs = neg ? -rounded : rounded;
  const whole = abs / JURIS_SCALE;
  const cents = ((abs % JURIS_SCALE) / 10_000n).toString().padStart(2, "0");
  const prefix = currency === "USD" ? "$" : `${currency} `;
  return `${neg ? "-" : ""}${prefix}${whole}.${cents}`;
}

export function daysBetween(a: string, b: string): bigint {
  const msA = Date.parse(`${a}T00:00:00Z`);
  const msB = Date.parse(`${b}T00:00:00Z`);
  return BigInt(Math.round((msB - msA) / 86_400_000));
}

export function dateAddHours(iso: string, hours: bigint): string {
  const d = new Date(Date.parse(`${iso}T00:00:00Z`) + Number(hours / 24n) * 86_400_000);
  return d.toISOString().slice(0, 10);
}

export function dateField(iso: string, field: "year" | "month" | "day"): bigint {
  const parts = iso.split("-");
  if (field === "year") return BigInt(parts[0] ?? "0");
  if (field === "month") return BigInt(parts[1] ?? "1");
  return BigInt(parts[2] ?? "1");
}

export function jurisEq(a: unknown, b: unknown): boolean {
  if (a === b) return true;
  if (a === null || b === null || typeof a !== "object" || typeof b !== "object") {
    return false;
  }
  if (Array.isArray(a) && Array.isArray(b)) {
    return a.length === b.length && a.every((v, i) => jurisEq(v, b[i]));
  }
  const objA = a as Record<string, unknown>;
  const objB = b as Record<string, unknown>;
  const keysA = Object.keys(objA);
  const keysB = Object.keys(objB);
  if (keysA.length !== keysB.length) return false;
  return keysA.every((k) => Object.prototype.hasOwnProperty.call(objB, k) && jurisEq(objA[k], objB[k]));
}

export function jurisSum<T>(items: readonly T[], fn: (item: T) => bigint): bigint {
  let total = 0n;
  for (const item of items) {
    total += fn(item);
  }
  return total;
}

export function jurisLen(xs: readonly unknown[] | Map<unknown, unknown> | string): bigint {
  if (xs instanceof Map) return BigInt(xs.size);
  return BigInt(xs.length);
}

export function jurisGetOr<K, V>(m: ReadonlyMap<K, V>, k: K, fallback: V): V {
  return m.has(k) ? (m.get(k) as V) : fallback;
}

export function jurisInsert<K, V>(m: ReadonlyMap<K, V>, k: K, v: V): Map<K, V> {
  const next = new Map<K, V>(m);
  next.set(k, v);
  return next;
}

export function jurisIn<T>(item: T, container: readonly T[] | ReadonlyMap<T, unknown>): boolean {
  if (container instanceof Map) return container.has(item);
  return (container as readonly T[]).some((el) => jurisEq(el, item));
}
"#;

pub fn emit_typescript(program: &CheckedProgram, active_rules: &[&CheckedRule]) -> String {
    let mut out = String::with_capacity(4096);
    let _ = writeln!(
        out,
        "// Auto-generated production TypeScript module from `{}`.",
        escape_str(&program.source_name)
    );
    out.push_str("// Generated by `juris compile --target typescript` (exact 6-decimal bigint math, zero deps).\n");
    if active_rules.iter().any(|r| {
        r.temporal.effective_start.is_some()
            || r.temporal.effective_end.is_some()
            || r.temporal.enacted.is_some()
    }) {
        out.push_str("// NOTE: Compiled as a static point-in-time snapshot; bitemporal `effective`/`enacted` bounds are NOT enforced at runtime by this SDK.\n");
    }
    out.push('\n');
    out.push_str(TS_PRELUDE);
    if program_uses_calendars(program, active_rules) {
        emit_calendar_runtime_ts(&mut out, program);
    }

    if !program.parties.is_empty() {
        out.push_str("\n// Declared Legal Parties\n");
        for party in &program.parties {
            let _ = writeln!(out, "export const {party} = \"{}\";", escape_str(party));
        }
    }

    for enum_info in program.enums.values() {
        emit_enum_ts(&mut out, enum_info);
    }

    for struct_info in program.structs.values() {
        emit_struct_ts(&mut out, struct_info);
    }

    let base_env = TypeEnv::new(program, active_rules);
    for &rule in active_rules {
        emit_rule_ts(&mut out, rule, &base_env);
    }

    out
}

fn emit_enum_ts(out: &mut String, info: &EnumInfo) {
    out.push('\n');
    let variants: Vec<String> = info
        .variants
        .iter()
        .map(|(v, payload)| {
            payload.as_ref().map_or_else(
                || format!("{{ readonly tag: \"{v}\" }}"),
                |pty| {
                    format!(
                        "{{ readonly tag: \"{v}\"; readonly value: {} }}",
                        ts_type(pty)
                    )
                },
            )
        })
        .collect();
    let _ = writeln!(out, "export type {} = {};", info.name, variants.join(" | "));
    let _ = writeln!(out, "export const {} = {{", info.name);
    for (v, payload) in &info.variants {
        match payload {
            Some(pty) => {
                let _ = writeln!(
                    out,
                    "  {v}: (value: {}): {} => ({{ tag: \"{v}\", value }}),",
                    ts_type(pty),
                    info.name
                );
            }
            None => {
                let _ = writeln!(out, "  {v}: {{ tag: \"{v}\" }} as const,");
            }
        }
    }
    out.push_str("} as const;\n");
}

fn emit_struct_ts(out: &mut String, info: &StructInfo) {
    out.push('\n');
    let _ = writeln!(out, "export interface {} {{", info.name);
    for (fname, fty) in &info.fields {
        let _ = writeln!(out, "  readonly {fname}: {};", ts_type(fty));
    }
    out.push_str("}\n");
}

fn ts_type(ty: &Ty) -> String {
    match ty.base_type() {
        Ty::Bool => "boolean".to_string(),
        Ty::Int | Ty::Duration => "bigint".to_string(),
        Ty::Decimal | Ty::Money(_) | Ty::Percent | Ty::Physical(_) => "JurisDec".to_string(),
        Ty::Date | Ty::String | Ty::Party => "string".to_string(),
        Ty::Struct(s) => s.clone(),
        Ty::Enum(e) => e.clone(),
        Ty::List(inner) => format!("readonly ({})[]", ts_type(inner)),
        Ty::Map(k, v) => format!("ReadonlyMap<{}, {}>", ts_type(k), ts_type(v)),
        _ => "unknown".to_string(),
    }
}

struct TsEmitter<'a> {
    env: TypeEnv<'a>,
    fixpoint_name: Option<String>,
}

impl TsEmitter<'_> {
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
                    let _ = writeln!(out, "{pad}const {name} = {rendered};");
                    self.env
                        .vars
                        .insert(name.clone(), inferred.base_type().clone());
                }
                Stmt::Require {
                    cond, else_expr, ..
                } => {
                    let c = self.emit_expr(cond);
                    let e = self.emit_expr(else_expr);
                    let _ = writeln!(out, "{pad}if (!({c})) {{");
                    let _ = writeln!(out, "{pad}  return {e};");
                    let _ = writeln!(out, "{pad}}}");
                }
                Stmt::Return { value, .. } => {
                    let v = self.emit_expr(value);
                    let _ = writeln!(out, "{pad}return {v};");
                }
                Stmt::Expr { expr, .. } => {
                    let v = self.emit_expr(expr);
                    let _ = writeln!(out, "{pad}{v};");
                }
            }
        }
        if let Some(tail) = &block.tail {
            if is_return {
                self.emit_return_expr(tail, indent, out);
            } else {
                let v = self.emit_expr(tail);
                let _ = writeln!(out, "{pad}{v};");
            }
        }
    }

    fn emit_return_expr(&mut self, expr: &Expr, indent: usize, out: &mut String) {
        let pad = " ".repeat(indent);
        match &expr.kind {
            ExprKind::If {
                cond,
                then_branch,
                else_branch,
            } => {
                let c = self.emit_expr(cond);
                let _ = writeln!(out, "{pad}if ({c}) {{");
                self.emit_block_stmts(then_branch, indent + 2, out, true);
                if let Some(eb) = else_branch {
                    let _ = writeln!(out, "{pad}}} else {{");
                    self.emit_return_expr(eb, indent + 2, out);
                }
                let _ = writeln!(out, "{pad}}}");
            }
            ExprKind::Block(blk) => {
                self.emit_block_stmts(blk, indent, out, true);
            }
            ExprKind::Discretionary(disc) => {
                self.emit_discretionary_stmts(disc, indent, out);
            }
            ExprKind::Match { scrutinee, arms } => {
                let s = self.emit_expr(scrutinee);
                let _ = writeln!(out, "{pad}const _scrutinee = {s};");
                self.emit_match_stmts("_scrutinee", arms, indent, out);
            }
            _ => {
                let v = self.emit_expr(expr);
                let _ = writeln!(out, "{pad}return {v};");
            }
        }
    }

    fn emit_discretionary_stmts(
        &mut self,
        disc: &DiscretionaryExpr,
        indent: usize,
        out: &mut String,
    ) {
        let pad = " ".repeat(indent);
        for sh in &disc.safe_harbors {
            let cond = self.emit_expr(&sh.condition);
            let res = self.emit_expr(&sh.result);
            let _ = writeln!(out, "{pad}// Safe harbor: {}", sh.name);
            let _ = writeln!(out, "{pad}if ({cond}) {{");
            let _ = writeln!(out, "{pad}  return {res};");
            let _ = writeln!(out, "{pad}}}");
        }
        let factors = disc
            .factors
            .iter()
            .map(|f| format!("\"{}\"", escape_str(f)))
            .collect::<Vec<_>>()
            .join(", ");
        let _ = writeln!(
            out,
            "{pad}throw new NeedsAdjudication(\"{}\", \"{}\", \"{}\", [{factors}]);",
            escape_str(&disc.citation),
            escape_str(&disc.adjudicator),
            escape_str(&disc.prompt),
        );
    }

    fn emit_match_stmts(&mut self, scr: &str, arms: &[MatchArm], indent: usize, out: &mut String) {
        let pad = " ".repeat(indent);
        for (i, arm) in arms.iter().enumerate() {
            let kw = if i == 0 { "if" } else { "else if" };
            match &arm.pattern {
                Pattern::Wildcard => {
                    if i == 0 {
                        self.emit_return_expr(&arm.body, indent, out);
                    } else {
                        let _ = writeln!(out, "{pad}else {{");
                        self.emit_return_expr(&arm.body, indent + 2, out);
                        let _ = writeln!(out, "{pad}}}");
                    }
                    return;
                }
                Pattern::Ident(var) => {
                    if i == 0 {
                        let _ = writeln!(out, "{pad}const {var} = {scr};");
                        self.emit_return_expr(&arm.body, indent, out);
                    } else {
                        let _ = writeln!(out, "{pad}else {{");
                        let _ = writeln!(out, "{pad}  const {var} = {scr};");
                        self.emit_return_expr(&arm.body, indent + 2, out);
                        let _ = writeln!(out, "{pad}}}");
                    }
                    return;
                }
                Pattern::BoolLit(b) => {
                    let _ = writeln!(out, "{pad}{kw} ({scr} === {b}) {{");
                    self.emit_return_expr(&arm.body, indent + 2, out);
                    let _ = writeln!(out, "{pad}}}");
                }
                Pattern::IntLit(n) => {
                    let _ = writeln!(out, "{pad}{kw} ({scr} === {n}n) {{");
                    self.emit_return_expr(&arm.body, indent + 2, out);
                    let _ = writeln!(out, "{pad}}}");
                }
                Pattern::StringLit(s) => {
                    let _ = writeln!(out, "{pad}{kw} ({scr} === \"{}\") {{", escape_str(s));
                    self.emit_return_expr(&arm.body, indent + 2, out);
                    let _ = writeln!(out, "{pad}}}");
                }
                Pattern::Variant { path, binding } => {
                    let vname = path.last().map_or("", String::as_str);
                    let _ = writeln!(out, "{pad}{kw} ({scr}.tag === \"{vname}\") {{");
                    if let Some(bind) = binding
                        && bind != "_"
                    {
                        let _ = writeln!(out, "{pad}  const {bind} = {scr}.value;");
                    }
                    self.emit_return_expr(&arm.body, indent + 2, out);
                    let _ = writeln!(out, "{pad}}}");
                }
            }
        }
        let _ = writeln!(out, "{pad}throw new Error(\"Non-exhaustive Juris match\");");
    }

    fn emit_expr(&mut self, expr: &Expr) -> String {
        match &expr.kind {
            ExprKind::IntLit(n) => format!("{n}n"),
            ExprKind::DecimalLit(s)
            | ExprKind::MoneyLit { amount: s, .. }
            | ExprKind::PhysicalLit { amount: s, .. } => format!("{}n", parse_micros(s)),
            ExprKind::PercentLit(s) => format!("{}n", parse_percent_micros(s)),
            ExprKind::DateLit(d) => format!("\"{d}\""),
            ExprKind::DurationLit { amount, unit } => {
                format!("{}n", duration_to_hours(*amount, *unit))
            }
            ExprKind::BoolLit(b) => b.to_string(),
            ExprKind::UnknownLit => "undefined".to_string(),
            ExprKind::StringLit(s) => format!("\"{}\"", escape_str(s)),
            ExprKind::Ident(name) => name.clone(),
            ExprKind::Path(segs) => {
                if segs.len() >= 2 {
                    let ename = &segs[segs.len() - 2];
                    let vname = &segs[segs.len() - 1];
                    if self.env.program.enums.contains_key(ename) {
                        return format!("{ename}.{vname}");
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
                format!("[{inner}]")
            }
            ExprKind::MapLit(entries) => {
                let inner = entries
                    .iter()
                    .map(|(k, v)| format!("[{}, {}]", self.emit_expr(k), self.emit_expr(v)))
                    .collect::<Vec<_>>()
                    .join(", ");
                format!("new Map([{inner}])")
            }
            ExprKind::StructLit { fields, .. } => {
                let inner = fields
                    .iter()
                    .map(|(f, v)| format!("{f}: {}", self.emit_expr(v)))
                    .collect::<Vec<_>>()
                    .join(", ");
                format!("({{ {inner} }})")
            }
            ExprKind::Unary { op, expr: inner } => {
                let v = self.emit_expr(inner);
                match op {
                    UnaryOp::Neg => format!("(-({v}))"),
                    UnaryOp::Not => format!("(!({v}))"),
                }
            }
            ExprKind::Binary { op, left, right } => self.emit_binary_ts(*op, left, right),
            ExprKind::InList { item, list } => {
                format!(
                    "jurisIn({}, {})",
                    self.emit_expr(item),
                    self.emit_expr(list)
                )
            }
            ExprKind::Call { callee, args } => self.emit_call_ts(callee, args),
            ExprKind::FieldAccess { target, field } => {
                let tt = self.env.infer_expr(target);
                let t = self.emit_expr(target);
                if tt == Ty::Date && matches!(field.as_str(), "year" | "month" | "day") {
                    format!("dateField({t}, \"{field}\")")
                } else {
                    format!("{t}.{field}")
                }
            }
            ExprKind::Index { target, index } => {
                let tt = self.env.infer_expr(target);
                let t = self.emit_expr(target);
                let idx = self.emit_expr(index);
                if matches!(tt.base_type(), Ty::Map(_, _)) {
                    format!("{t}.get({idx})!")
                } else {
                    format!("{t}[Number({idx})]!")
                }
            }
            ExprKind::Lambda { params, body } => {
                let plist = params.join(", ");
                let b = self.emit_expr(body);
                format!("(({plist}) => {b})")
            }
            ExprKind::If {
                cond,
                then_branch,
                else_branch,
            } => {
                if then_branch.stmts.is_empty()
                    && let (Some(t), Some(eb)) = (&then_branch.tail, else_branch)
                    && !matches!(
                        t.kind,
                        ExprKind::Block(_) | ExprKind::Match { .. } | ExprKind::Discretionary(_)
                    )
                    && !matches!(
                        eb.kind,
                        ExprKind::Block(_) | ExprKind::Match { .. } | ExprKind::Discretionary(_)
                    )
                {
                    let c = self.emit_expr(cond);
                    let tv = self.emit_expr(t);
                    let ev = self.emit_expr(eb);
                    return format!("(({c}) ? ({tv}) : ({ev}))");
                }
                self.wrap_iife(expr)
            }
            ExprKind::Block(blk) => {
                if blk.stmts.is_empty()
                    && let Some(tail) = &blk.tail
                {
                    return self.emit_expr(tail);
                }
                self.wrap_iife(expr)
            }
            ExprKind::Match { .. } | ExprKind::Discretionary(_) => self.wrap_iife(expr),
            ExprKind::Presumed {
                default_expr,
                rebuttal,
                ..
            } => {
                let d = self.emit_expr(default_expr);
                let r = self.emit_expr(rebuttal);
                format!("(({r}) ?? ({d}))")
            }
        }
    }

    fn wrap_iife(&mut self, expr: &Expr) -> String {
        let mut buf = String::from("(() => {\n");
        self.emit_return_expr(expr, 2, &mut buf);
        buf.push_str("})()");
        buf
    }

    fn emit_binary_ts(&mut self, op: BinaryOp, left: &Expr, right: &Expr) -> String {
        let lt = self.env.infer_expr(left);
        let rt = self.env.infer_expr(right);
        let l = self.emit_expr(left);
        let r = self.emit_expr(right);
        let ls = is_scaled_ty(&lt);
        let rs = is_scaled_ty(&rt);

        match op {
            BinaryOp::Add => {
                if lt == Ty::Date {
                    format!("dateAddHours({l}, {r})")
                } else if ls && is_int_like_ty(&rt) {
                    format!("({l} + fromInt({r}))")
                } else if is_int_like_ty(&lt) && rs {
                    format!("(fromInt({l}) + {r})")
                } else {
                    format!("({l} + {r})")
                }
            }
            BinaryOp::Sub => {
                if lt == Ty::Date && rt == Ty::Date {
                    format!("(daysBetween({r}, {l}) * 24n)")
                } else if lt == Ty::Date {
                    format!("dateAddHours({l}, -({r}))")
                } else if ls && is_int_like_ty(&rt) {
                    format!("({l} - fromInt({r}))")
                } else if is_int_like_ty(&lt) && rs {
                    format!("(fromInt({l}) - {r})")
                } else {
                    format!("({l} - {r})")
                }
            }
            BinaryOp::Mul => {
                if ls && rs {
                    format!("mulDec({l}, {r})")
                } else {
                    format!("({l} * {r})")
                }
            }
            BinaryOp::Div => {
                if ls && rs {
                    format!("divDec({l}, {r})")
                } else if is_int_like_ty(&lt) && rs {
                    format!("divDec(fromInt({l}), {r})")
                } else {
                    format!("({l} / {r})")
                }
            }
            BinaryOp::Eq => {
                if ls && is_int_like_ty(&rt) {
                    format!("({l} === fromInt({r}))")
                } else if is_int_like_ty(&lt) && rs {
                    format!("(fromInt({l}) === {r})")
                } else {
                    format!("jurisEq({l}, {r})")
                }
            }
            BinaryOp::Ne => {
                if ls && is_int_like_ty(&rt) {
                    format!("({l} !== fromInt({r}))")
                } else if is_int_like_ty(&lt) && rs {
                    format!("(fromInt({l}) !== {r})")
                } else {
                    format!("(!jurisEq({l}, {r}))")
                }
            }
            BinaryOp::Lt | BinaryOp::Le | BinaryOp::Gt | BinaryOp::Ge => {
                let sym = match op {
                    BinaryOp::Lt => "<",
                    BinaryOp::Le => "<=",
                    BinaryOp::Gt => ">",
                    _ => ">=",
                };
                if ls && is_int_like_ty(&rt) {
                    format!("({l} {sym} fromInt({r}))")
                } else if is_int_like_ty(&lt) && rs {
                    format!("(fromInt({l}) {sym} {r})")
                } else {
                    format!("({l} {sym} {r})")
                }
            }
            BinaryOp::And => format!("({l} && {r})"),
            BinaryOp::Or => format!("({l} || {r})"),
        }
    }

    fn emit_call_ts(&mut self, callee: &Expr, args: &[Expr]) -> String {
        if let ExprKind::Ident(name) = &callee.kind {
            match name.as_str() {
                "day_of_week" if args.len() == 1 => {
                    return format!("dayOfWeek({})", self.emit_expr(&args[0]));
                }
                "is_weekend" if args.len() == 1 => {
                    return format!("isWeekend({})", self.emit_expr(&args[0]));
                }
                "is_business_day" if !args.is_empty() => {
                    let cal = escape_str(extract_calendar_literal(args.get(1)));
                    return format!("isBusinessDay({}, \"{cal}\")", self.emit_expr(&args[0]));
                }
                "next_business_day" if !args.is_empty() => {
                    let cal = escape_str(extract_calendar_literal(args.get(1)));
                    return format!("nextBusinessDay({}, \"{cal}\")", self.emit_expr(&args[0]));
                }
                "prev_business_day" if !args.is_empty() => {
                    let cal = escape_str(extract_calendar_literal(args.get(1)));
                    return format!("prevBusinessDay({}, \"{cal}\")", self.emit_expr(&args[0]));
                }
                "add_business_days" if args.len() >= 2 => {
                    let cal = escape_str(extract_calendar_literal(args.get(2)));
                    return format!(
                        "addBusinessDays({}, {}, \"{cal}\")",
                        self.emit_expr(&args[0]),
                        self.emit_expr(&args[1])
                    );
                }
                "business_days_between" if args.len() >= 2 => {
                    let cal = escape_str(extract_calendar_literal(args.get(2)));
                    return format!(
                        "businessDaysBetween({}, {}, \"{cal}\")",
                        self.emit_expr(&args[0]),
                        self.emit_expr(&args[1])
                    );
                }
                _ => {}
            }
        }
        let rendered_args: Vec<String> = args.iter().map(|a| self.emit_expr(a)).collect();
        match &callee.kind {
            ExprKind::Ident(name) => match name.as_str() {
                "evidence" if rendered_args.len() == 1 => rendered_args[0].clone(),
                "min" => format!("minVal({})", rendered_args.join(", ")),
                "max" => format!("maxVal({})", rendered_args.join(", ")),
                "abs" => format!("absVal({})", rendered_args.join(", ")),
                "clamp" => format!("clampVal({})", rendered_args.join(", ")),
                "round_half_up" => format!("roundHalfUp({})", rendered_args.join(", ")),
                "floor_dollars" => format!("floorDollars({})", rendered_args.join(", ")),
                "ceil_dollars" => format!("ceilDollars({})", rendered_args.join(", ")),
                "days_between" => format!("daysBetween({})", rendered_args.join(", ")),
                "len" => format!("jurisLen({})", rendered_args.join(", ")),
                "sum" => format!("jurisSum({})", rendered_args.join(", ")),
                "filter" => {
                    if rendered_args.len() == 2 {
                        format!("{}.filter({})", rendered_args[0], rendered_args[1])
                    } else {
                        format!("filter({})", rendered_args.join(", "))
                    }
                }
                "any" => {
                    if rendered_args.len() == 2 {
                        format!("{}.some({})", rendered_args[0], rendered_args[1])
                    } else {
                        format!("any({})", rendered_args.join(", "))
                    }
                }
                "all" => {
                    if rendered_args.len() == 2 {
                        format!("{}.every({})", rendered_args[0], rendered_args[1])
                    } else {
                        format!("all({})", rendered_args.join(", "))
                    }
                }
                "fold" => {
                    if rendered_args.len() == 3 {
                        format!(
                            "{}.reduce({}, {})",
                            rendered_args[0], rendered_args[2], rendered_args[1]
                        )
                    } else {
                        format!("fold({})", rendered_args.join(", "))
                    }
                }
                "get_or" => format!("jurisGetOr({})", rendered_args.join(", ")),
                "contains_key" => {
                    if rendered_args.len() == 2 {
                        format!("{}.has({})", rendered_args[0], rendered_args[1])
                    } else {
                        format!("containsKey({})", rendered_args.join(", "))
                    }
                }
                "insert" => format!("jurisInsert({})", rendered_args.join(", ")),
                other => {
                    if self.fixpoint_name.as_deref() == Some(other) {
                        let mut all_args = rendered_args;
                        all_args.push("_fuel - 1".to_string());
                        return format!("{other}({})", all_args.join(", "));
                    }
                    format!("{other}({})", rendered_args.join(", "))
                }
            },
            ExprKind::Path(segs) => {
                if segs.len() >= 2 {
                    let ename = &segs[segs.len() - 2];
                    let vname = &segs[segs.len() - 1];
                    if self.env.program.enums.contains_key(ename) {
                        return format!("{ename}.{vname}({})", rendered_args.join(", "));
                    }
                }
                let name = segs.last().map_or("", String::as_str);
                format!("{name}({})", rendered_args.join(", "))
            }
            _ => format!("{}({})", self.emit_expr(callee), rendered_args.join(", ")),
        }
    }
}

fn ts_bottom_for_ty(ty: &Ty) -> &'static str {
    match ty.base_type() {
        Ty::Bool => "false",
        _ => "0n",
    }
}

fn emit_rule_ts(out: &mut String, rule: &CheckedRule, base_env: &TypeEnv<'_>) {
    let mut params: Vec<String> = rule
        .param_types
        .iter()
        .map(|(n, ty)| format!("{n}: {}", ts_type(ty)))
        .collect();
    let is_fixpoint = rule.inferred_effects.is_fixpoint;
    if is_fixpoint {
        let max_iters = rule.decl.fixpoint.as_ref().map_or(64, |f| f.max_iters);
        params.push(format!("_fuel: number = {max_iters}"));
    }
    let ret_ty = ts_type(&rule.return_type);

    out.push('\n');
    let _ = writeln!(out, "/** {} */", rule_doc_summary(rule));
    let _ = writeln!(
        out,
        "export function {}({}): {ret_ty} {{",
        rule.name,
        params.join(", ")
    );
    if is_fixpoint {
        let _ = writeln!(out, "  if (_fuel <= 0) {{");
        let _ = writeln!(out, "    return {};", ts_bottom_for_ty(&rule.return_type));
        let _ = writeln!(out, "  }}");
    }

    let mut emitter = TsEmitter {
        env: base_env.with_rule(rule),
        fixpoint_name: is_fixpoint.then(|| rule.name.clone()),
    };
    emitter.emit_block_stmts(&rule.decl.body, 2, out, true);
    out.push_str("}\n");
}

fn emit_calendar_runtime_ts(out: &mut String, program: &CheckedProgram) {
    out.push_str("\n// Business-day & legal-holiday calendar runtime\n");
    out.push_str("type JurisHolidayRule =\n");
    out.push_str("  | { kind: \"fixed\"; month: number; day: number; since?: number }\n");
    out.push_str("  | { kind: \"nth\"; month: number; weekday: number; nth: number; offset: number; since?: number }\n");
    out.push_str(
        "  | { kind: \"last\"; month: number; weekday: number; offset: number; since?: number }\n",
    );
    out.push_str("  | { kind: \"date\"; year: number; month: number; day: number };\n\n");
    out.push_str("interface JurisCalendarDef {\n  weekends: readonly number[];\n  observed: \"NearestWeekday\" | \"MondayIfSunday\" | \"None\";\n  holidays: readonly JurisHolidayRule[];\n}\n\n");
    out.push_str("const JURIS_CALENDARS: Record<string, JurisCalendarDef> = {\n");
    for cal in all_program_calendars(program) {
        let weekends: Vec<String> = cal
            .weekends
            .iter()
            .map(|w| w.iso_number().to_string())
            .collect();
        let obs = match cal.observed {
            ObservedPolicy::NearestWeekday => "NearestWeekday",
            ObservedPolicy::MondayIfSunday => "MondayIfSunday",
            ObservedPolicy::None => "None",
        };
        let mut rules_ts = Vec::new();
        for rule in &cal.holidays {
            match rule {
                HolidayRule::Fixed { month, day, since } => {
                    let s = since.map_or_else(String::new, |y| format!(", since: {y}"));
                    rules_ts.push(format!(
                        "{{ kind: \"fixed\", month: {month}, day: {day}{s} }}"
                    ));
                }
                HolidayRule::NthWeekday {
                    month,
                    weekday,
                    nth,
                    day_offset,
                    since,
                } => {
                    let s = since.map_or_else(String::new, |y| format!(", since: {y}"));
                    rules_ts.push(format!(
                        "{{ kind: \"nth\", month: {month}, weekday: {}, nth: {nth}, offset: {day_offset}{s} }}",
                        weekday.iso_number()
                    ));
                }
                HolidayRule::LastWeekday {
                    month,
                    weekday,
                    day_offset,
                    since,
                } => {
                    let s = since.map_or_else(String::new, |y| format!(", since: {y}"));
                    rules_ts.push(format!(
                        "{{ kind: \"last\", month: {month}, weekday: {}, offset: {day_offset}{s} }}",
                        weekday.iso_number()
                    ));
                }
                HolidayRule::SpecificDate(d) => {
                    rules_ts.push(format!(
                        "{{ kind: \"date\", year: {}, month: {}, day: {} }}",
                        d.year, d.month, d.day
                    ));
                }
            }
        }
        let _ = writeln!(
            out,
            "  \"{}\": {{ weekends: [{}], observed: \"{obs}\", holidays: [{}] }},",
            escape_str(&cal.name),
            weekends.join(", "),
            rules_ts.join(", ")
        );
    }
    out.push_str("};\n");
    out.push_str(
        r#"
function isoToDays(iso: string): number {
  return Math.round(Date.parse(`${iso}T00:00:00Z`) / 86_400_000);
}

function daysToIso(z: number): string {
  return new Date(z * 86_400_000).toISOString().slice(0, 10);
}

function daysInMonthTs(year: number, month: number): number {
  if (month === 1 || month === 3 || month === 5 || month === 7 || month === 8 || month === 10 || month === 12) return 31;
  if (month === 2) return (year % 4 === 0 && year % 100 !== 0) || year % 400 === 0 ? 29 : 28;
  return 30;
}

function ymdToDays(year: number, month: number, day: number): number {
  return Math.round(Date.UTC(year, month - 1, day) / 86_400_000);
}

function dowFromDays(z: number): number {
  return ((((z + 3) % 7) + 7) % 7) + 1;
}

export function dayOfWeek(iso: string): bigint {
  return BigInt(dowFromDays(isoToDays(iso)));
}

export function isWeekend(iso: string): boolean {
  return dowFromDays(isoToDays(iso)) >= 6;
}

function evalHolidayTs(rule: JurisHolidayRule, year: number, obs: string): number | null {
  if (rule.kind === "fixed") {
    if (rule.since !== undefined && year < rule.since) return null;
    if (rule.day > daysInMonthTs(year, rule.month)) return null;
    const raw = ymdToDays(year, rule.month, rule.day);
    const wd = dowFromDays(raw);
    if (obs === "NearestWeekday") {
      if (wd === 6) return raw - 1;
      if (wd === 7) return raw + 1;
    } else if (obs === "MondayIfSunday" && wd === 7) {
      return raw + 1;
    }
    return raw;
  }
  if (rule.kind === "nth") {
    if (rule.since !== undefined && year < rule.since) return null;
    const firstWd = dowFromDays(ymdToDays(year, rule.month, 1));
    const delta = (((rule.weekday - firstWd) % 7) + 7) % 7;
    const dayNum = 1 + delta + (rule.nth - 1) * 7;
    if (dayNum > daysInMonthTs(year, rule.month)) return null;
    return ymdToDays(year, rule.month, dayNum) + rule.offset;
  }
  if (rule.kind === "last") {
    if (rule.since !== undefined && year < rule.since) return null;
    const dim = daysInMonthTs(year, rule.month);
    const lastWd = dowFromDays(ymdToDays(year, rule.month, dim));
    const back = (((lastWd - rule.weekday) % 7) + 7) % 7;
    return ymdToDays(year, rule.month, dim - back) + rule.offset;
  }
  return rule.year === year ? ymdToDays(rule.year, rule.month, rule.day) : null;
}

function isBusinessDayDays(z: number, calName: string): boolean {
  const cal = JURIS_CALENDARS[calName];
  if (!cal) throw new Error(`Unknown business-day calendar: ${calName}`);
  if (cal.weekends.includes(dowFromDays(z))) return false;
  const year = new Date(z * 86_400_000).getUTCFullYear();
  for (const probe of [year - 1, year, year + 1]) {
    for (const rule of cal.holidays) {
      if (evalHolidayTs(rule, probe, cal.observed) === z) return false;
    }
  }
  return true;
}

export function isBusinessDay(iso: string, calName = "USFederal"): boolean {
  return isBusinessDayDays(isoToDays(iso), calName);
}

export function nextBusinessDay(iso: string, calName = "USFederal"): string {
  let z = isoToDays(iso);
  for (let i = 0; i < 3660; i++) {
    if (isBusinessDayDays(z, calName)) return daysToIso(z);
    z += 1;
  }
  return iso;
}

export function prevBusinessDay(iso: string, calName = "USFederal"): string {
  let z = isoToDays(iso);
  for (let i = 0; i < 3660; i++) {
    if (isBusinessDayDays(z, calName)) return daysToIso(z);
    z -= 1;
  }
  return iso;
}

export function addBusinessDays(iso: string, n: bigint, calName = "USFederal"): string {
  if (n === 0n) return iso;
  const step = n > 0n ? 1 : -1;
  let rem = Number(n < 0n ? -n : n);
  let z = isoToDays(iso);
  while (rem > 0) {
    z += step;
    if (isBusinessDayDays(z, calName)) rem -= 1;
  }
  return daysToIso(z);
}

export function businessDaysBetween(a: string, b: string, calName = "USFederal"): bigint {
  const za = isoToDays(a);
  const zb = isoToDays(b);
  if (za === zb) return 0n;
  const [lo, hi, sign] = zb > za ? [za, zb, 1n] : [zb, za, -1n];
  let count = 0n;
  for (let z = lo + 1; z <= hi; z++) {
    if (isBusinessDayDays(z, calName)) count += 1n;
  }
  return count * sign;
}
"#,
    );
}
