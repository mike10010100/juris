//! Lawyer-readable statutory review packets and branch-by-branch decision tables (`juris report`).
//!
//! Designed to narrow the translation / isomorphism gap by rendering checked `juris` programs
//! into plain-English legal review documents (Markdown or standalone HTML) that domain attorneys
//! and policy staff can audit without reading Rust-like syntax.

use crate::audit::audit_program;
use crate::ir::{CheckedDeontic, CheckedProgram, CheckedRule};
use juris_syntax::ast::{
    BinaryOp, Block, BreachHandler, DeonticClause, DurationUnit, Expr, ExprKind, NormKind, Pattern,
    Stmt, UnaryOp, VerifyKind,
};
use serde::{Deserialize, Serialize};
use std::collections::BTreeSet;
use std::fmt::Write as _;

/// Output format for [`render_lawyer_report`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ReportFormat {
    /// Clean GitHub-Flavored Markdown review packet.
    Markdown,
    /// Self-contained printable HTML legal review brief (zero external network assets).
    Html,
}

impl ReportFormat {
    /// Parse a CLI/API format selector (`md`/`markdown` or `html`).
    pub fn parse(raw: &str) -> Option<Self> {
        match raw.trim().to_ascii_lowercase().as_str() {
            "md" | "markdown" => Some(Self::Markdown),
            "html" | "htm" => Some(Self::Html),
            _ => None,
        }
    }
}

/// One row in a rule's plain-English decision table.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DecisionRow {
    /// Step category (`"Prerequisite"`, `"Safe Harbor"`, `"Branch"`, `"Adjudication"`, `"Return"`).
    pub kind: String,
    /// Plain-English condition or trigger.
    pub condition: String,
    /// Plain-English outcome or escalation target.
    pub outcome: String,
    /// Statutory/contractual citation or safe-harbor label, if present.
    pub authority_note: String,
}

/// Structured lawyer-readable review summary for a single rule.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RuleBrief {
    /// Rule identifier.
    pub name: String,
    /// Statutory/contractual citation, if present.
    pub citation: Option<String>,
    /// Authority tier string.
    pub authority: String,
    /// Whether marked `non_derogable`.
    pub non_derogable: bool,
    /// Governing domain.
    pub domain: String,
    /// Effective date window.
    pub effective_window: String,
    /// Determinism classification (`"Deterministic (Pure)"` or `"Discretionary (...)"`).
    pub determinism: String,
    /// Plain-English input parameters.
    pub inputs: Vec<String>,
    /// Return type summary.
    pub output_type: String,
    /// Ordered decision-table rows.
    pub rows: Vec<DecisionRow>,
}

/// Complete structured lawyer review report for a [`CheckedProgram`].
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LawyerReport {
    /// Source filename or package name.
    pub source_name: String,
    /// Distinct legal domains covered.
    pub domains: Vec<String>,
    /// Distinct authority tiers active.
    pub authorities: Vec<String>,
    /// Total rules analyzed.
    pub rule_count: usize,
    /// Pure deterministic rule count.
    pub pure_rule_count: usize,
    /// Discretionary rule count.
    pub discretionary_rule_count: usize,
    /// Total discretionary sites.
    pub discretionary_site_count: usize,
    /// Rule-by-rule plain-English briefs and decision tables.
    pub rules: Vec<RuleBrief>,
    /// Rendered Markdown review packet.
    pub markdown: String,
}

/// Build a structured [`LawyerReport`] with plain-English decision tables for a checked program.
pub fn build_lawyer_report(
    program: &CheckedProgram,
    extra_verification_notes: &[String],
) -> LawyerReport {
    let audit = audit_program(program);
    let domains: Vec<String> = program
        .rules
        .iter()
        .map(|r| r.domain.clone())
        .chain(program.deontics.iter().map(|d| d.domain.clone()))
        .filter(|d| !d.is_empty())
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();
    let authorities: Vec<String> = program
        .rules
        .iter()
        .map(|r| r.authority.to_string())
        .chain(program.deontics.iter().map(|d| d.authority.to_string()))
        .collect::<BTreeSet<_>>()
        .into_iter()
        .collect();

    let rule_briefs: Vec<RuleBrief> = program.rules.iter().map(summarize_rule_brief).collect();
    let markdown = render_markdown(
        program,
        &audit,
        &domains,
        &authorities,
        &rule_briefs,
        extra_verification_notes,
    );

    LawyerReport {
        source_name: program.source_name.clone(),
        domains,
        authorities,
        rule_count: audit.total_rules,
        pure_rule_count: audit.pure_rules,
        discretionary_rule_count: audit.discretionary_rules,
        discretionary_site_count: audit.discretionary_sites.len(),
        rules: rule_briefs,
        markdown,
    }
}

/// Render a checked program as a lawyer-readable review packet in Markdown or standalone HTML.
pub fn render_lawyer_report(
    program: &CheckedProgram,
    format: ReportFormat,
    extra_verification_notes: &[String],
) -> String {
    let report = build_lawyer_report(program, extra_verification_notes);
    match format {
        ReportFormat::Markdown => report.markdown,
        ReportFormat::Html => wrap_markdown_as_html(&report),
    }
}

fn summarize_rule_brief(rule: &CheckedRule) -> RuleBrief {
    let effective_window = match (rule.temporal.effective_start, rule.temporal.effective_end) {
        (Some(s), Some(e)) => format!("{s} through {e}"),
        (Some(s), None) => format!("{s} onward"),
        (None, Some(e)) => format!("through {e}"),
        (None, None) => "Always in force (no dates specified)".to_string(),
    };
    let determinism = if rule.inferred_effects.is_pure() {
        "Deterministic (Pure)".to_string()
    } else {
        let adjs: Vec<&str> = rule
            .inferred_effects
            .discretionary_adjudicators
            .iter()
            .map(String::as_str)
            .collect();
        format!("Discretionary ({})", adjs.join(", "))
    };
    let inputs = rule
        .param_types
        .iter()
        .map(|(n, ty)| format!("`{n}` ({ty})"))
        .collect();

    let mut rows = Vec::new();
    collect_block_rows(&rule.decl.body, &[], &mut rows);

    RuleBrief {
        name: rule.name.clone(),
        citation: rule.decl.cite.clone(),
        authority: rule.authority.to_string(),
        non_derogable: rule.non_derogable,
        domain: rule.domain.clone(),
        effective_window,
        determinism,
        inputs,
        output_type: rule.return_type.to_string(),
        rows,
    }
}

fn collect_block_rows(block: &Block, active_conds: &[String], rows: &mut Vec<DecisionRow>) {
    let mut local_bindings: Vec<(String, String)> = Vec::new();
    for stmt in &block.stmts {
        match stmt {
            Stmt::Require {
                cond, else_expr, ..
            } => {
                let negated = humanize_negated_expr(cond);
                let out = humanize_expr(else_expr);
                let full_cond = join_conditions(active_conds, &negated);
                rows.push(DecisionRow {
                    kind: "Prerequisite (Early Exit)".to_string(),
                    condition: full_cond,
                    outcome: format!("Return {out}"),
                    authority_note: "Mandatory statutory gate".to_string(),
                });
            }
            Stmt::Let { name, value, .. } => {
                if let ExprKind::Discretionary(disc) = &value.kind {
                    emit_discretionary_rows(disc, active_conds, Some(name), rows);
                } else {
                    local_bindings.push((name.clone(), humanize_expr(value)));
                }
            }
            Stmt::Return { value, .. } => {
                let cond = if active_conds.is_empty() {
                    "All prior prerequisites satisfied".to_string()
                } else {
                    active_conds.join(" AND ")
                };
                rows.push(DecisionRow {
                    kind: "Return".to_string(),
                    condition: cond,
                    outcome: humanize_expr(value),
                    authority_note: String::new(),
                });
            }
            Stmt::Expr { expr, .. } => {
                if let ExprKind::Discretionary(disc) = &expr.kind {
                    emit_discretionary_rows(disc, active_conds, None, rows);
                }
            }
        }
    }

    if let Some(tail) = &block.tail {
        collect_expr_rows(tail, active_conds, &local_bindings, rows);
    }
}

fn collect_expr_rows(
    expr: &Expr,
    active_conds: &[String],
    local_bindings: &[(String, String)],
    rows: &mut Vec<DecisionRow>,
) {
    match &expr.kind {
        ExprKind::If {
            cond,
            then_branch,
            else_branch,
        } => {
            let c = humanize_expr(cond);
            let mut then_conds = active_conds.to_vec();
            then_conds.push(c);
            collect_block_rows(then_branch, &then_conds, rows);

            if let Some(eb) = else_branch {
                let mut else_conds = active_conds.to_vec();
                else_conds.push(humanize_negated_expr(cond));
                collect_expr_rows(eb, &else_conds, local_bindings, rows);
            }
        }
        ExprKind::Match { scrutinee, arms } => {
            let scr = humanize_expr(scrutinee);
            for arm in arms {
                let pat = match &arm.pattern {
                    Pattern::Wildcard => "Otherwise".to_string(),
                    Pattern::Ident(v) => format!("Any remaining value (as {v})"),
                    Pattern::BoolLit(b) => format!("{scr} is {b}"),
                    Pattern::IntLit(n) => format!("{scr} = {n}"),
                    Pattern::StringLit(s) => format!("{scr} = \"{s}\""),
                    Pattern::Variant { path, binding } => {
                        let label = path.join("::");
                        match binding {
                            Some(b) if b != "_" => format!("{scr} is {label}({b})"),
                            _ => format!("{scr} is {label}"),
                        }
                    }
                };
                let mut arm_conds = active_conds.to_vec();
                arm_conds.push(pat);
                collect_expr_rows(&arm.body, &arm_conds, local_bindings, rows);
            }
        }
        ExprKind::Block(blk) => collect_block_rows(blk, active_conds, rows),
        ExprKind::Discretionary(disc) => emit_discretionary_rows(disc, active_conds, None, rows),
        _ => {
            let cond = if active_conds.is_empty() {
                "All prerequisites satisfied".to_string()
            } else {
                active_conds.join(" AND ")
            };
            let note = if local_bindings.is_empty() {
                String::new()
            } else {
                let defs = local_bindings
                    .iter()
                    .take(3)
                    .map(|(k, v)| format!("{k} = {v}"))
                    .collect::<Vec<_>>()
                    .join("; ");
                format!("Where {defs}")
            };
            rows.push(DecisionRow {
                kind: "Outcome".to_string(),
                condition: cond,
                outcome: humanize_expr(expr),
                authority_note: note,
            });
        }
    }
}

fn emit_discretionary_rows(
    disc: &juris_syntax::ast::DiscretionaryExpr,
    active_conds: &[String],
    bound_to: Option<&str>,
    rows: &mut Vec<DecisionRow>,
) {
    let target = bound_to.map_or_else(|| "Return".to_string(), |b| format!("Set `{b}` ="));
    for sh in &disc.safe_harbors {
        let c = join_conditions(active_conds, &humanize_expr(&sh.condition));
        rows.push(DecisionRow {
            kind: "Safe Harbor (Pure Bypass)".to_string(),
            condition: c,
            outcome: format!(
                "{target} {} (bypasses {})",
                humanize_expr(&sh.result),
                disc.adjudicator
            ),
            authority_note: format!("{} ({})", sh.name, disc.citation),
        });
    }
    let fallback_cond = if disc.safe_harbors.is_empty() {
        if active_conds.is_empty() {
            "Always requires human adjudication".to_string()
        } else {
            active_conds.join(" AND ")
        }
    } else {
        join_conditions(active_conds, "No safe harbor applies")
    };
    let factors = if disc.factors.is_empty() {
        String::new()
    } else {
        format!(" Factors: {}.", disc.factors.join("; "))
    };
    rows.push(DecisionRow {
        kind: "Human Adjudication".to_string(),
        condition: fallback_cond,
        outcome: format!(
            "Escalate to **{}**: \"{}\"{factors}",
            disc.adjudicator, disc.prompt
        ),
        authority_note: disc.citation.clone(),
    });
}

fn join_conditions(prefix: &[String], extra: &str) -> String {
    if prefix.is_empty() {
        extra.to_string()
    } else {
        format!("{} AND {extra}", prefix.join(" AND "))
    }
}

fn humanize_negated_expr(expr: &Expr) -> String {
    match &expr.kind {
        ExprKind::Unary {
            op: UnaryOp::Not,
            expr: inner,
        } => humanize_expr(inner),
        ExprKind::Binary { op, left, right } => {
            let inv = match op {
                BinaryOp::Eq => Some("≠"),
                BinaryOp::Ne => Some("="),
                BinaryOp::Lt => Some("≥"),
                BinaryOp::Le => Some(">"),
                BinaryOp::Gt => Some("≤"),
                BinaryOp::Ge => Some("<"),
                _ => None,
            };
            inv.map_or_else(
                || format!("NOT ({})", humanize_expr(expr)),
                |sym| format!("{} {sym} {}", humanize_expr(left), humanize_expr(right)),
            )
        }
        _ => format!("NOT ({})", humanize_expr(expr)),
    }
}

fn humanize_expr(expr: &Expr) -> String {
    match &expr.kind {
        ExprKind::IntLit(n) => n.to_string(),
        ExprKind::DecimalLit(s) => s.clone(),
        ExprKind::MoneyLit { currency, amount } => {
            if currency == "USD" {
                format!("${amount}")
            } else {
                format!("{currency} {amount}")
            }
        }
        ExprKind::PercentLit(s) => format!("{s}%"),
        ExprKind::DateLit(d) => d.to_string(),
        ExprKind::DurationLit { amount, unit } => {
            let u = match unit {
                DurationUnit::Hours => "hours",
                DurationUnit::Days => "days",
                DurationUnit::Months => "months",
                DurationUnit::Years => "years",
            };
            format!("{amount} {u}")
        }
        ExprKind::PhysicalLit { amount, unit } => format!("{amount} {unit}"),
        ExprKind::BoolLit(b) => if *b { "true" } else { "false" }.to_string(),
        ExprKind::UnknownLit => "unknown".to_string(),
        ExprKind::StringLit(s) => format!("\"{s}\""),
        ExprKind::Ident(name) => name.clone(),
        ExprKind::Path(segs) => segs.join("::"),
        ExprKind::ListLit(items) => {
            let inner = items
                .iter()
                .map(humanize_expr)
                .collect::<Vec<_>>()
                .join(", ");
            format!("[{inner}]")
        }
        ExprKind::MapLit(entries) => format!("lookup table ({} entries)", entries.len()),
        ExprKind::StructLit { name, fields } => {
            let inner = fields
                .iter()
                .map(|(f, v)| format!("{f}: {}", humanize_expr(v)))
                .collect::<Vec<_>>()
                .join(", ");
            format!("{name}({inner})")
        }
        ExprKind::Unary { op, expr: inner } => match op {
            UnaryOp::Neg => format!("-{}", humanize_expr(inner)),
            UnaryOp::Not => format!("NOT {}", humanize_expr(inner)),
        },
        ExprKind::Binary { op, left, right } => {
            let sym = match op {
                BinaryOp::Add => "+",
                BinaryOp::Sub => "−",
                BinaryOp::Mul => "×",
                BinaryOp::Div => "÷",
                BinaryOp::Eq => "=",
                BinaryOp::Ne => "≠",
                BinaryOp::Lt => "<",
                BinaryOp::Le => "≤",
                BinaryOp::Gt => ">",
                BinaryOp::Ge => "≥",
                BinaryOp::And => "AND",
                BinaryOp::Or => "OR",
            };
            format!("{} {sym} {}", humanize_expr(left), humanize_expr(right))
        }
        ExprKind::InList { item, list } => {
            format!("{} is in {}", humanize_expr(item), humanize_expr(list))
        }
        ExprKind::Call { callee, args } => {
            let fname = humanize_expr(callee);
            let rargs: Vec<String> = args.iter().map(humanize_expr).collect();
            match (fname.as_str(), rargs.as_slice()) {
                ("min", [a, b]) => format!("lesser of ({a}) and ({b})"),
                ("max", [a, b]) => format!("greater of ({a}) and ({b})"),
                ("clamp", [v, lo, hi]) => format!("{v} bounded between {lo} and {hi}"),
                ("floor_dollars", [v]) => format!("floor({v})"),
                ("ceil_dollars", [v]) => format!("ceil({v})"),
                ("round_half_up", [v, d]) => format!("round({v} to {d} decimal places)"),
                _ => format!("{fname}({})", rargs.join(", ")),
            }
        }
        ExprKind::FieldAccess { target, field } => format!("{}.{field}", humanize_expr(target)),
        ExprKind::Index { target, index } => {
            format!("{}[{}]", humanize_expr(target), humanize_expr(index))
        }
        ExprKind::If {
            cond,
            then_branch,
            else_branch,
        } => {
            let t = then_branch
                .tail
                .as_ref()
                .map_or_else(|| "...".to_string(), |e| humanize_expr(e));
            let e = else_branch
                .as_ref()
                .map_or_else(|| "otherwise none".to_string(), |eb| humanize_expr(eb));
            format!("if {} then {t} else {e}", humanize_expr(cond))
        }
        ExprKind::Match { scrutinee, arms } => {
            format!("match {} ({} cases)", humanize_expr(scrutinee), arms.len())
        }
        ExprKind::Block(blk) => blk
            .tail
            .as_ref()
            .map_or_else(|| "(block)".to_string(), |e| humanize_expr(e)),
        ExprKind::Lambda { params, body } => {
            format!("for each {}: {}", params.join(", "), humanize_expr(body))
        }
        ExprKind::Discretionary(d) => {
            format!(
                "discretionary decision by {} ({})",
                d.adjudicator, d.citation
            )
        }
        ExprKind::Presumed {
            default_expr,
            rebuttable_by,
            standard,
            ..
        } => format!(
            "presumed {} (rebuttable by {rebuttable_by} at {standard})",
            humanize_expr(default_expr)
        ),
    }
}

fn md_cell(raw: &str) -> String {
    raw.replace('|', "\\|").replace('\n', " ")
}

fn render_markdown(
    program: &CheckedProgram,
    audit: &crate::audit::AuditReport,
    domains: &[String],
    authorities: &[String],
    briefs: &[RuleBrief],
    extra_verification_notes: &[String],
) -> String {
    let mut out = String::with_capacity(4096);
    let _ = writeln!(
        out,
        "# Statutory & Legal Logic Review Packet: `{}`\n",
        program.source_name
    );
    let _ = writeln!(
        out,
        "> **Scope & Epistemic Notice:** This review packet translates encoded `juris` rules into plain-English decision tables for attorney and policy review. Formal verification (Z3 / Lean 4) checks mathematical consistency of the *encoded rules* under stated assumptions; domain counsel must verify that each rule faithfully reflects underlying statutory text, agency guidance, and open-textured definitions.\n"
    );

    out.push_str("## 1. Executive Summary\n\n");
    let _ = writeln!(
        out,
        "- **Domains:** {}",
        if domains.is_empty() {
            "Unspecified".to_string()
        } else {
            domains.join(", ")
        }
    );
    let _ = writeln!(
        out,
        "- **Authority Tiers:** {}",
        if authorities.is_empty() {
            "Unspecified".to_string()
        } else {
            authorities.join(", ")
        }
    );
    let safe_harbor_total: usize = audit
        .discretionary_sites
        .iter()
        .map(|s| s.safe_harbor_count)
        .sum();
    let _ = writeln!(
        out,
        "- **Rule Determinism:** {} total rules — **{} deterministic (pure)**, **{} discretionary** ({} human-adjudication boundaries, {} safe-harbor bypasses)",
        audit.total_rules,
        audit.pure_rules,
        audit.discretionary_rules,
        audit.discretionary_sites.len(),
        safe_harbor_total
    );
    let _ = writeln!(
        out,
        "- **Additional Artifacts:** {} deontic schedules, {} encoded precedent holdings, {} formal `verify` invariants, {} `optimize` objectives, {} executable `test` cases\n",
        program.deontics.len(),
        program.holdings.len(),
        program.verifies.len(),
        program.optimizes.len(),
        program.tests.len()
    );

    if !briefs.is_empty() {
        out.push_str("## 2. Rule Authority & Effective-Date Inventory\n\n");
        out.push_str(
            "| Rule | Citation | Authority | Non-Derogable | Effective Window | Determinism |\n",
        );
        out.push_str("| --- | --- | --- | :---: | --- | --- |\n");
        for b in briefs {
            let _ = writeln!(
                out,
                "| `{}` | {} | {} | {} | {} | {} |",
                md_cell(&b.name),
                md_cell(b.citation.as_deref().unwrap_or("—")),
                md_cell(&b.authority),
                if b.non_derogable { "Yes" } else { "No" },
                md_cell(&b.effective_window),
                md_cell(&b.determinism),
            );
        }
        out.push('\n');

        out.push_str("## 3. Branch-by-Branch Decision Tables\n\n");
        for b in briefs {
            let cite_suffix = b
                .citation
                .as_deref()
                .map_or_else(String::new, |c| format!(" — *{c}*"));
            let _ = writeln!(out, "### `{}`{cite_suffix}\n", b.name);
            let _ = writeln!(
                out,
                "- **Authority / Domain:** {} ({}) | **Effective:** {}",
                b.authority, b.domain, b.effective_window
            );
            let _ = writeln!(
                out,
                "- **Inputs:** {} → **Output:** `{}`\n",
                if b.inputs.is_empty() {
                    "None".to_string()
                } else {
                    b.inputs.join(", ")
                },
                b.output_type
            );
            if !b.rows.is_empty() {
                out.push_str(
                    "| Step | Condition / Trigger | Outcome / Action | Citation / Note |\n",
                );
                out.push_str("| --- | --- | --- | --- |\n");
                for r in &b.rows {
                    let _ = writeln!(
                        out,
                        "| {} | {} | {} | {} |",
                        md_cell(&r.kind),
                        md_cell(&r.condition),
                        md_cell(&r.outcome),
                        md_cell(if r.authority_note.is_empty() {
                            "—"
                        } else {
                            &r.authority_note
                        })
                    );
                }
                out.push('\n');
            }
        }
    }

    if !program.deontics.is_empty() {
        out.push_str("## 4. Obligation, Permission & Prohibition Schedules (`deontic`)\n\n");
        out.push_str(
            "> *Note:* `deontic` models mechanical obligations, statutory floors, and deadline/remedy cascades—not open-ended equitable contract doctrines (waiver, estoppel, force majeure).\n\n",
        );
        for d in &program.deontics {
            render_deontic_table(&mut out, d);
        }
    }

    if !program.holdings.is_empty() {
        out.push_str("## 5. Encoded Precedent & Citation Hygiene (`holding`)\n\n");
        out.push_str(
            "> *Note:* `holding` tracks explicitly modeled precedential rules and citation-graph validity (e.g., overruled/abrogated citations); it does not model analogical common-law reasoning or fact-bound distinguishing.\n\n",
        );
        out.push_str("| Holding | Court | Decided | Status | Interprets | Overrules / Follows |\n");
        out.push_str("| --- | --- | --- | --- | --- | --- |\n");
        for h in &program.holdings {
            let mut rels = Vec::new();
            if !h.overrules.is_empty() {
                rels.push(format!("overrules {}", h.overrules.join(", ")));
            }
            if !h.follows.is_empty() {
                rels.push(format!("follows {}", h.follows.join(", ")));
            }
            if !h.distinguishes.is_empty() {
                rels.push(format!("distinguishes {}", h.distinguishes.join(", ")));
            }
            let interprets_str = if h.interprets.is_empty() {
                "—".to_string()
            } else {
                h.interprets.join(", ")
            };
            let rels_str = if rels.is_empty() {
                "—".to_string()
            } else {
                rels.join("; ")
            };
            let _ = writeln!(
                out,
                "| `{}` | {} | {} | {} | {} | {} |",
                md_cell(&h.name),
                md_cell(&h.court.to_string()),
                h.decided.map_or_else(|| "—".to_string(), |d| d.to_string()),
                md_cell(&h.status.to_string()),
                md_cell(&interprets_str),
                md_cell(&rels_str),
            );
        }
        out.push('\n');
    }

    if !program.verifies.is_empty()
        || !program.optimizes.is_empty()
        || !extra_verification_notes.is_empty()
    {
        out.push_str("## 6. Formal Invariants & Verification Findings\n\n");
        for v in &program.verifies {
            let desc = match &v.kind {
                VerifyKind::Forall { vars, guard, body } => {
                    let vlist = vars.iter().map(|q| q.name.as_str()).collect::<Vec<_>>().join(", ");
                    let g = guard
                        .as_ref()
                        .map_or_else(String::new, |ge| format!(" whenever {}", humanize_expr(ge)));
                    format!("For all ({vlist}){g}: {}", humanize_expr(body))
                }
                VerifyKind::ForbidRetroactive { domain } => domain.as_ref().map_or_else(
                    || "Forbid retroactive provisions (`effective < enacted`) across all domains".to_string(),
                    |d| format!("Forbid retroactive provisions (`effective < enacted`) in domain `{d}`"),
                ),
                VerifyKind::NoConflicts => "Verify static override and authority conflict freedom".to_string(),
                VerifyKind::DeonticConsistent { target } => {
                    format!("Symbolic consistency & Catch-22 deadlock check for `{target}`")
                }
                VerifyKind::NoZombiePrecedent => {
                    "Verify zero live holdings transitively cite an overruled or abrogated precedent".to_string()
                }
                VerifyKind::NoCircuitSplit { target } => target.as_ref().map_or_else(
                    || "Check appellate circuit uniformity across all interpreted targets".to_string(),
                    |t| format!("Check appellate circuit uniformity on `{t}`"),
                ),
                VerifyKind::PreemptionSound { target } => target.as_ref().map_or_else(
                    || "Verify all lower-authority overrides respect higher-authority floor/ceiling preemption bounds".to_string(),
                    |t| format!("Verify lower-authority overrides of `{t}` respect floor/ceiling preemption bounds"),
                ),
            };
            let _ = writeln!(out, "- **Verify `{}`:** {desc}", v.name);
        }
        for o in &program.optimizes {
            let _ = writeln!(
                out,
                "- **Optimize `{}`:** {} `{}`",
                o.name,
                o.direction,
                humanize_expr(&o.objective)
            );
        }
        for note in extra_verification_notes {
            let _ = writeln!(out, "- **Live Verification Result:** {note}");
        }
        out.push('\n');
    }

    out
}

fn render_deontic_table(out: &mut String, d: &CheckedDeontic) {
    let _ = writeln!(
        out,
        "### `{}` ({}{})\n",
        d.name,
        d.authority,
        if d.non_derogable {
            ", non-derogable floor"
        } else {
            ""
        }
    );
    out.push_str("| Clause | Modality | Bearer | Action | Deadline | On Breach |\n");
    out.push_str("| --- | --- | --- | --- | --- | --- |\n");
    for clause in &d.decl.clauses {
        render_deontic_clause_row(out, clause, "");
    }
    out.push('\n');
}

fn render_deontic_clause_row(out: &mut String, c: &DeonticClause, prefix: &str) {
    let modality = match c.kind {
        NormKind::Obligation => "MUST (Obligation)",
        NormKind::Permission => "MAY (Permission)",
        NormKind::Prohibition => "MUST NOT (Prohibition)",
        NormKind::Power => "POWER (Delegates/Enacts)",
        NormKind::Immunity => "IMMUNITY (Immune From)",
    };
    let deadline = c.deadline.as_ref().map_or_else(
        || "—".to_string(),
        |dl| {
            format!(
                "within {} of {}",
                humanize_expr(&dl.duration),
                dl.trigger_event
            )
        },
    );
    let breach = match c.on_breach.as_deref() {
        None => "—".to_string(),
        Some(BreachHandler::Remedy(rems)) => rems
            .iter()
            .map(|r| {
                if r.args.is_empty() {
                    r.name.clone()
                } else {
                    let args = r
                        .args
                        .iter()
                        .map(humanize_expr)
                        .collect::<Vec<_>>()
                        .join(", ");
                    format!("{}({args})", r.name)
                }
            })
            .collect::<Vec<_>>()
            .join(" + "),
        Some(BreachHandler::Clause(inner)) => {
            format!("Triggers `{}`", inner.id)
        }
        Some(BreachHandler::Block(list)) => {
            format!("Triggers {} cascade clause(s)", list.len())
        }
    };
    let bearer_str = humanize_expr(&c.bearer);
    let _ = writeln!(
        out,
        "| `{prefix}{}` | {modality} | `{}` | `{}` | {} | {} |",
        md_cell(&c.id),
        md_cell(&bearer_str),
        md_cell(&c.action.name),
        md_cell(&deadline),
        md_cell(&breach),
    );
}

fn html_escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
}

fn wrap_markdown_as_html(report: &LawyerReport) -> String {
    let escaped_title = html_escape(&report.source_name);
    let mut body = String::with_capacity(report.markdown.len() * 2);
    let mut in_table = false;
    let mut in_list = false;
    let mut is_header_row = false;

    let close_blocks = |in_table: &mut bool, in_list: &mut bool, out: &mut String| {
        if *in_table {
            out.push_str("</tbody></table>\n");
            *in_table = false;
        }
        if *in_list {
            out.push_str("</ul>\n");
            *in_list = false;
        }
    };

    for raw in report.markdown.lines() {
        let line = raw.trim();
        if line.is_empty() {
            close_blocks(&mut in_table, &mut in_list, &mut body);
            continue;
        }
        if let Some(rest) = line.strip_prefix("# ") {
            close_blocks(&mut in_table, &mut in_list, &mut body);
            let _ = writeln!(body, "<h1>{}</h1>", inline_md_to_html(rest));
        } else if let Some(rest) = line.strip_prefix("## ") {
            close_blocks(&mut in_table, &mut in_list, &mut body);
            let _ = writeln!(body, "<h2>{}</h2>", inline_md_to_html(rest));
        } else if let Some(rest) = line.strip_prefix("### ") {
            close_blocks(&mut in_table, &mut in_list, &mut body);
            let _ = writeln!(body, "<h3>{}</h3>", inline_md_to_html(rest));
        } else if let Some(rest) = line.strip_prefix("> ") {
            close_blocks(&mut in_table, &mut in_list, &mut body);
            let _ = writeln!(body, "<blockquote>{}</blockquote>", inline_md_to_html(rest));
        } else if let Some(rest) = line.strip_prefix("- ") {
            if in_table {
                body.push_str("</tbody></table>\n");
                in_table = false;
            }
            if !in_list {
                body.push_str("<ul>\n");
                in_list = true;
            }
            let _ = writeln!(body, "  <li>{}</li>", inline_md_to_html(rest));
        } else if line.starts_with('|') && line.ends_with('|') {
            if in_list {
                body.push_str("</ul>\n");
                in_list = false;
            }
            let inner = &line[1..line.len().saturating_sub(1)];
            let cells: Vec<&str> = inner.split('|').map(str::trim).collect();
            if cells
                .iter()
                .all(|c| !c.is_empty() && c.chars().all(|ch| matches!(ch, '-' | ':' | ' ')))
            {
                is_header_row = false;
                continue;
            }
            if !in_table {
                body.push_str("<table><thead><tr>");
                for c in &cells {
                    let _ = write!(body, "<th>{}</th>", inline_md_to_html(c));
                }
                body.push_str("</tr></thead><tbody>\n");
                in_table = true;
                is_header_row = true;
            } else if !is_header_row {
                body.push_str("<tr>");
                for c in &cells {
                    let _ = write!(body, "<td>{}</td>", inline_md_to_html(c));
                }
                body.push_str("</tr>\n");
            }
        } else {
            close_blocks(&mut in_table, &mut in_list, &mut body);
            let _ = writeln!(body, "<p>{}</p>", inline_md_to_html(line));
        }
    }
    close_blocks(&mut in_table, &mut in_list, &mut body);

    format!(
        r#"<!DOCTYPE html>
<html lang="en">
<head>
  <meta charset="utf-8">
  <meta name="viewport" content="width=device-width, initial-scale=1">
  <title>Juris Legal Review Packet — {escaped_title}</title>
  <style>
    body {{ font-family: Georgia, 'Times New Roman', serif; max-width: 1020px; margin: 2rem auto; padding: 0 1.25rem; line-height: 1.55; color: #0f172a; background: #ffffff; }}
    h1 {{ font-size: 1.65rem; border-bottom: 2px solid #1d4ed8; padding-bottom: 0.45rem; }}
    h2 {{ font-size: 1.25rem; margin-top: 2rem; color: #1e3a8a; border-bottom: 1px solid #cbd5e1; padding-bottom: 0.2rem; }}
    h3 {{ font-size: 1.05rem; margin-top: 1.25rem; }}
    blockquote {{ margin: 1rem 0; padding: 0.75rem 1rem; border-left: 4px solid #1d4ed8; background: #f8fafc; color: #334155; font-size: 0.94rem; }}
    table {{ width: 100%; border-collapse: collapse; margin: 0.85rem 0 1.25rem; font-family: system-ui, -apple-system, sans-serif; font-size: 0.88rem; }}
    th, td {{ border: 1px solid #cbd5e1; padding: 0.45rem 0.65rem; text-align: left; vertical-align: top; }}
    thead th {{ background: #f1f5f9; font-weight: 600; color: #0f172a; }}
    tbody tr:nth-child(even) {{ background: #f8fafc; }}
    code {{ font-family: ui-monospace, SFMono-Regular, Menlo, monospace; font-size: 0.86em; background: #f1f5f9; padding: 0.1rem 0.3rem; border-radius: 3px; }}
    ul {{ padding-left: 1.4rem; }}
    li {{ margin: 0.25rem 0; }}
    @media print {{ body {{ max-width: none; margin: 0.5in; }} table {{ page-break-inside: auto; }} tr {{ page-break-inside: avoid; }} }}
  </style>
</head>
<body>
{body}
</body>
</html>
"#
    )
}

fn inline_md_to_html(raw: &str) -> String {
    let unescaped = raw.replace("\\$", "$").replace("\\|", "|");
    let escaped = html_escape(&unescaped);
    let mut out = String::with_capacity(escaped.len() + 16);
    let bytes = escaped.as_bytes();
    let mut i = 0;
    let mut in_code = false;
    let mut in_bold = false;
    while i < bytes.len() {
        if !in_code && i + 1 < bytes.len() && bytes[i] == b'*' && bytes[i + 1] == b'*' {
            out.push_str(if in_bold { "</strong>" } else { "<strong>" });
            in_bold = !in_bold;
            i += 2;
        } else if bytes[i] == b'`' {
            out.push_str(if in_code { "</code>" } else { "<code>" });
            in_code = !in_code;
            i += 1;
        } else if let Some(ch) = escaped[i..].chars().next() {
            out.push(ch);
            i += ch.len_utf8();
        } else {
            break;
        }
    }
    if in_code {
        out.push_str("</code>");
    }
    if in_bold {
        out.push_str("</strong>");
    }
    out
}
