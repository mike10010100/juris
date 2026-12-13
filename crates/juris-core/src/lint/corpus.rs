//! Standalone structural corpus linter (`lint_corpus`) and `.law` AST linter (`lint_checked_program`).

use super::index::GlobalStatusIndex;
use super::{LintBasis, LintFinding, LintKind, LintReport, LintSeverity, push_finding};
use crate::ir::CheckedProgram;
use crate::xml_ingest::{
    CrossRefKind, ProvisionNode, ProvisionStatus, StatutoryCorpus, SubdivisionKind,
};
use juris_syntax::ast::{Block, Expr, ExprKind, Stmt};
use std::collections::{BTreeMap, BTreeSet};

/// Lint a standalone ingested [`StatutoryCorpus`] for structural and drafting defects.
///
/// Citations to `Repealed`, `Reserved`, or `Omitted` provisions (`L002`) are emitted as
/// [`LintSeverity::Error`], whereas citations to editorially relocated `Transferred` provisions
/// and context-carried abbreviated relative references are emitted as [`LintSeverity::Warning`].
pub fn lint_corpus(corpus: &StatutoryCorpus) -> LintReport {
    lint_corpus_with_global_index(corpus, None)
}

/// Lint a [`StatutoryCorpus`] with an optional cross-title [`GlobalStatusIndex`].
///
/// Validates cross-title U.S. Code citations against `global_index` rather than skipping them as
/// out-of-scope.
pub fn lint_corpus_with_global_index(
    corpus: &StatutoryCorpus,
    global_index: Option<&GlobalStatusIndex>,
) -> LintReport {
    lint_corpus_inner(corpus, global_index, true)
}

/// Fast structural-only corpus lint (`L001`–`L008`), skipping `L013`–`L017` semantic scans so
/// bill-patch diffing can run semantic checks incrementally on only touched sections.
pub fn lint_corpus_structural_only(corpus: &StatutoryCorpus) -> LintReport {
    lint_corpus_inner(corpus, None, false)
}

fn lint_corpus_inner(
    corpus: &StatutoryCorpus,
    global_index: Option<&GlobalStatusIndex>,
    run_semantic: bool,
) -> LintReport {
    let mut findings = Vec::new();
    let mut references_checked = 0usize;
    let mut external_refs_skipped = 0usize;

    // 1. Duplicate IDs recorded directly during XML ingestion.
    // Suppress cascading duplicate errors on descendants whose parent is already duplicated
    // (e.g., when a section contains two paragraphs `(4)`, both carry identical child IDs `(4)/(A)`).
    let dup_node_ids: BTreeSet<&str> = corpus
        .duplicate_ids
        .iter()
        .map(|(_, dup_id, _)| dup_id.as_str())
        .collect();
    for (parent_id, dup_id, num) in &corpus.duplicate_ids {
        if has_duplicated_ancestor(parent_id, &dup_node_ids) {
            continue;
        }
        push_finding(
            &mut findings,
            LintFinding {
                kind: LintKind::DuplicateDesignation,
                code: LintKind::DuplicateDesignation.code().to_string(),
                severity: LintSeverity::Error,
                basis: LintBasis::StructuralProof,
                site: if parent_id.is_empty() {
                    dup_id.clone()
                } else {
                    parent_id.clone()
                },
                target: Some(dup_id.clone()),
                message: format!(
                    "duplicate sibling designation `({num})` under `{}`",
                    if parent_id.is_empty() {
                        "document root"
                    } else {
                        parent_id.as_str()
                    }
                ),
                suggestion: Some(format!(
                    "assign the next unused designation instead of repeating `({num})`"
                )),
                ramseyer: None,
            },
        );
    }

    // 2. Per-provision structural checks
    for node in corpus.provisions.values() {
        // Duplicate sibling designations on child_designations
        let mut seen_desigs: BTreeSet<(SubdivisionKind, String)> = BTreeSet::new();
        for (ckind, cnum, cid) in &node.child_designations {
            if !cnum.is_empty()
                && !seen_desigs.insert((*ckind, cnum.clone()))
                && !has_duplicated_ancestor(&node.id, &dup_node_ids)
            {
                push_finding(
                    &mut findings,
                    LintFinding {
                        kind: LintKind::DuplicateDesignation,
                        code: LintKind::DuplicateDesignation.code().to_string(),
                        severity: LintSeverity::Error,
                        basis: LintBasis::StructuralProof,
                        site: node.id.clone(),
                        target: Some(cid.clone()),
                        message: format!(
                            "duplicate {} designation `({cnum})` under `{}`",
                            ckind.level_word(),
                            node.id
                        ),
                        suggestion: Some(format!(
                            "renumber duplicate {} `({cnum})` to the next unused designation",
                            ckind.level_word()
                        )),
                        ramseyer: None,
                    },
                );
            }
        }

        // Skip reference checks for already-repealed/reserved provisions
        if !node.status.is_in_force() {
            continue;
        }

        // Cross-reference integrity checks
        for xref in &node.cross_refs {
            match xref.kind {
                CrossRefKind::ExplicitHref => {
                    if !xref.target_id.starts_with("/us/usc/")
                        && !xref.target_id.starts_with("/us/cfr/")
                        && !xref.target_id.starts_with("/akn/")
                    {
                        external_refs_skipped += 1;
                        continue;
                    }
                    if xref.target_id == node.id {
                        references_checked += 1;
                        if !is_benign_self_ref(&node.text, &xref.display_text) {
                            push_finding(
                                &mut findings,
                                LintFinding {
                                    kind: LintKind::SelfReference,
                                    code: LintKind::SelfReference.code().to_string(),
                                    severity: LintSeverity::Error,
                                    basis: LintBasis::StructuralProof,
                                    site: node.id.clone(),
                                    target: Some(xref.target_id.clone()),
                                    message: format!(
                                        "provision `{}` cites itself (`{}`)",
                                        node.id, xref.display_text
                                    ),
                                    suggestion: Some(
                                        "replace self-referential citation with intended target provision"
                                            .to_string(),
                                    ),
                                    ramseyer: None,
                                },
                            );
                        }
                        continue;
                    }
                    if let Some(target_node) = corpus
                        .provisions
                        .get(&xref.target_id)
                        .or_else(|| corpus.resolve_section_range(&xref.target_id))
                        .or_else(|| resolve_dash_section_range(corpus, &xref.target_id))
                        .or_else(|| resolve_inline_run_in_ancestor(corpus, &xref.target_id))
                    {
                        references_checked += 1;
                        if !target_node.status.is_in_force()
                            && !is_historical_grandfather_ref(&node.text, &xref.display_text)
                        {
                            let (severity, suggestion) = if target_node.status
                                == ProvisionStatus::Transferred
                            {
                                (
                                    LintSeverity::Warning,
                                    "update citation to relocated section after editorial transfer",
                                )
                            } else {
                                (
                                    LintSeverity::Error,
                                    "update citation to successor provision or remove obsolete cross-reference",
                                )
                            };
                            push_finding(
                                &mut findings,
                                LintFinding {
                                    kind: LintKind::RepealedOrReservedReference,
                                    code: LintKind::RepealedOrReservedReference.code().to_string(),
                                    severity,
                                    basis: LintBasis::StructuralProof,
                                    site: node.id.clone(),
                                    target: Some(xref.target_id.clone()),
                                    message: format!(
                                        "in-force provision `{}` cites `{}` ({}) whose status is `{}`",
                                        node.id,
                                        xref.target_id,
                                        xref.display_text,
                                        target_node.status
                                    ),
                                    suggestion: Some(suggestion.to_string()),
                                    ramseyer: None,
                                },
                            );
                        }
                    } else if corpus.is_in_loaded_scope(&xref.target_id) {
                        references_checked += 1;
                        push_finding(
                            &mut findings,
                            LintFinding {
                                kind: LintKind::DanglingReference,
                                code: LintKind::DanglingReference.code().to_string(),
                                severity: LintSeverity::Error,
                                basis: LintBasis::StructuralProof,
                                site: node.id.clone(),
                                target: Some(xref.target_id.clone()),
                                message: format!(
                                    "provision `{}` cites non-existent `{}` (`{}`)",
                                    node.id, xref.target_id, xref.display_text
                                ),
                                suggestion: Some(
                                    "verify target subdivision identifier or amend citation"
                                        .to_string(),
                                ),
                                ramseyer: None,
                            },
                        );
                    } else if let Some(gidx) = global_index
                        && gidx.is_in_scope(&xref.target_id)
                    {
                        references_checked += 1;
                        if let Some(ext_status) = gidx.resolve_status(&xref.target_id) {
                            if !ext_status.is_in_force()
                                && !is_historical_grandfather_ref(&node.text, &xref.display_text)
                            {
                                let (severity, suggestion) = if ext_status
                                    == ProvisionStatus::Transferred
                                {
                                    (
                                        LintSeverity::Warning,
                                        "update cross-title citation to relocated section after editorial transfer",
                                    )
                                } else {
                                    (
                                        LintSeverity::Error,
                                        "update cross-title citation to successor provision or remove obsolete cross-reference",
                                    )
                                };
                                push_finding(
                                    &mut findings,
                                    LintFinding {
                                        kind: LintKind::RepealedOrReservedReference,
                                        code: LintKind::RepealedOrReservedReference
                                            .code()
                                            .to_string(),
                                        severity,
                                        basis: LintBasis::StructuralProof,
                                        site: node.id.clone(),
                                        target: Some(xref.target_id.clone()),
                                        message: format!(
                                            "in-force provision `{}` cites cross-title `{}` ({}) whose status is `{ext_status}`",
                                            node.id, xref.target_id, xref.display_text
                                        ),
                                        suggestion: Some(suggestion.to_string()),
                                        ramseyer: None,
                                    },
                                );
                            }
                        } else {
                            // Only emit cross-title L001 when the entire cited section is missing
                            // (or target is a section-level citation), avoiding noisy inline run-in subdivisions across titles.
                            let sec_id = crate::xml_ingest::section_prefix(&xref.target_id);
                            if !gidx.statuses.contains_key(sec_id) {
                                push_finding(
                                    &mut findings,
                                    LintFinding {
                                        kind: LintKind::DanglingReference,
                                        code: LintKind::DanglingReference.code().to_string(),
                                        severity: LintSeverity::Error,
                                        basis: LintBasis::StructuralProof,
                                        site: node.id.clone(),
                                        target: Some(xref.target_id.clone()),
                                        message: format!(
                                            "provision `{}` cites non-existent cross-title `{}` (`{}`)",
                                            node.id, xref.target_id, xref.display_text
                                        ),
                                        suggestion: Some(
                                            "verify cross-title U.S. Code citation or update to successor section"
                                                .to_string(),
                                        ),
                                        ramseyer: None,
                                    },
                                );
                            }
                        }
                    } else {
                        external_refs_skipped += 1;
                    }
                }
                CrossRefKind::RelativeInternal => {
                    references_checked += 1;
                    if !corpus.provisions.contains_key(&xref.target_id)
                        && resolve_inline_run_in_ancestor(corpus, &xref.target_id).is_none()
                    {
                        let (severity, extra_note) = classify_relative_dangling(
                            corpus,
                            node,
                            &xref.target_id,
                            &xref.display_text,
                        );
                        push_finding(
                            &mut findings,
                            LintFinding {
                                kind: LintKind::DanglingReference,
                                code: LintKind::DanglingReference.code().to_string(),
                                severity,
                                basis: LintBasis::StructuralProof,
                                site: node.id.clone(),
                                target: Some(xref.target_id.clone()),
                                message: format!(
                                    "provision `{}` contains dangling internal reference `{}` -> `{}`{extra_note}",
                                    node.id, xref.display_text, xref.target_id
                                ),
                                suggestion: Some(
                                    "update internal reference to match existing subdivisions or name the value directly"
                                        .to_string(),
                                ),
                                ramseyer: None,
                            },
                        );
                    }
                }
            }
        }

        // Mechanical drafting typo check (e.g., `"Section 226 the Social Security Act"`)
        check_drafting_typos(&node.id, &node.text, &mut findings);
    }

    // 3. Raw-corpus semantic & drafting checks (`L013`–`L017`): defined-term integrity,
    // mixed conjunctive/disjunctive lists, date inversions, and numeric threshold boundary holes.
    if run_semantic {
        super::semantic::lint_corpus_semantic(corpus, &mut findings);
    }

    LintReport {
        title: corpus.title.clone(),
        provisions_checked: corpus.provisions.len(),
        references_checked,
        external_refs_skipped,
        amendments_applied: 0,
        findings,
        downstream_cfr_impacts: Vec::new(),
    }
}

/// Lint an eCFR regulatory corpus against a full-Code U.S. Code [`GlobalStatusIndex`].
///
/// Validates both intra-title CFR citations, operative CFR→U.S.C. citations, and `<AUTH>`
/// statutory authority grants (flagging regulations citing repealed or non-existent statutes).
pub fn lint_ecfr_against_usc_index(
    ecfr: &StatutoryCorpus,
    global_index: &GlobalStatusIndex,
) -> LintReport {
    let mut report = lint_corpus_with_global_index(ecfr, Some(global_index));
    for edge in &ecfr.cfr_usc_edges {
        if edge.kind != crate::xml_ingest::CfrUscEdgeKind::AuthorityGrant {
            continue;
        }
        // Skip expanded section ranges (e.g., `15 U.S.C. 41-58`) where individual intermediate
        // sections may have been repealed while the surrounding Act remains in force.
        if edge.raw_cite.contains('-') || edge.raw_cite.contains('\u{2013}') {
            continue;
        }
        if !global_index.is_in_scope(&edge.usc_target) {
            continue;
        }
        report.references_checked += 1;
        if let Some(st) = global_index.resolve_status(&edge.usc_target) {
            if !st.is_in_force() {
                let severity = if st == ProvisionStatus::Transferred {
                    LintSeverity::Warning
                } else {
                    LintSeverity::Error
                };
                push_finding(
                    &mut report.findings,
                    LintFinding {
                        kind: LintKind::RepealedOrReservedReference,
                        code: LintKind::RepealedOrReservedReference.code().to_string(),
                        severity,
                        basis: LintBasis::StructuralProof,
                        site: edge.cfr_node.clone(),
                        target: Some(edge.usc_target.clone()),
                        message: format!(
                            "regulation `{}` ({}) declares `<AUTH>` statutory authority `{}` (`{}`) whose status is `{st}`",
                            edge.cfr_node, edge.cfr_heading, edge.raw_cite, edge.usc_target
                        ),
                        suggestion: Some(
                            "update the CFR part's Authority citation to the current statutory grant or review rule validity"
                                .to_string(),
                        ),
                        ramseyer: None,
                    },
                );
            }
        } else {
            let sec_id = crate::xml_ingest::section_prefix(&edge.usc_target);
            if !global_index.statuses.contains_key(sec_id) {
                push_finding(
                    &mut report.findings,
                    LintFinding {
                        kind: LintKind::DanglingReference,
                        code: LintKind::DanglingReference.code().to_string(),
                        severity: LintSeverity::Error,
                        basis: LintBasis::StructuralProof,
                        site: edge.cfr_node.clone(),
                        target: Some(edge.usc_target.clone()),
                        message: format!(
                            "regulation `{}` ({}) declares `<AUTH>` statutory authority `{}` (`{}`), which does not exist in the U.S. Code",
                            edge.cfr_node, edge.cfr_heading, edge.raw_cite, edge.usc_target
                        ),
                        suggestion: Some(
                            "verify the statutory authority citation in the CFR part header"
                                .to_string(),
                        ),
                        ramseyer: None,
                    },
                );
            }
        }
    }
    report
}

/// Lint a checked `juris` `.law` / `.law.md` program for structural issues such as unguarded
/// circular call cycles among non-`fixpoint` rules (`L009`) and zombie precedent citations (`L012`).
pub fn lint_checked_program(program: &CheckedProgram) -> LintReport {
    let mut findings = Vec::new();
    let non_fixpoint_names: BTreeSet<&str> = program
        .rules
        .iter()
        .filter(|r| !r.decl.is_fixpoint)
        .map(|r| r.name.as_str())
        .collect();

    let mut edges: BTreeMap<&str, BTreeSet<String>> = BTreeMap::new();
    let mut references_checked = 0usize;
    for rule in &program.rules {
        if rule.decl.is_fixpoint {
            continue;
        }
        let mut calls = BTreeSet::new();
        collect_block_callees(&rule.decl.body, &mut calls);
        references_checked += calls.len();
        edges.insert(rule.name.as_str(), calls);
    }

    // Detect cycles among non-fixpoint rules via DFS
    let mut visited = BTreeSet::new();
    let mut in_stack = BTreeSet::new();
    for &start in &non_fixpoint_names {
        if !visited.contains(start) {
            detect_cycle_dfs(
                start,
                &edges,
                &non_fixpoint_names,
                &mut visited,
                &mut in_stack,
                &mut findings,
            );
        }
    }

    // Detect zombie precedent citations (`L012`): live holdings or rules following overruled/abrogated holdings
    let zombies = crate::precedent::find_zombie_precedents(program);
    for z in zombies {
        references_checked += 1;
        push_finding(
            &mut findings,
            LintFinding {
                kind: LintKind::ZombiePrecedent,
                code: LintKind::ZombiePrecedent.code().to_string(),
                severity: LintSeverity::Error,
                basis: LintBasis::StructuralProof,
                site: format!("{} `{}`", z.dependent_kind, z.dependent_name),
                target: Some(z.dead_holding.clone()),
                message: format!(
                    "{} `{}` transitively follows dead precedent `{}` ({}) via chain: {}",
                    z.dependent_kind,
                    z.dependent_name,
                    z.dead_holding,
                    z.dead_status,
                    z.taint_chain.join(" -> ")
                ),
                suggestion: Some(format!(
                    "update `{}` to follow controlling precedent or overrule/repeal it",
                    z.dependent_name
                )),
                ramseyer: None,
            },
        );
    }

    LintReport {
        title: program.source_name.clone(),
        provisions_checked: program.rules.len() + program.deontics.len() + program.holdings.len(),
        references_checked,
        external_refs_skipped: 0,
        amendments_applied: 0,
        findings,
        downstream_cfr_impacts: Vec::new(),
    }
}

fn detect_cycle_dfs<'a>(
    node: &'a str,
    edges: &BTreeMap<&'a str, BTreeSet<String>>,
    allowed: &BTreeSet<&'a str>,
    visited: &mut BTreeSet<&'a str>,
    in_stack: &mut BTreeSet<&'a str>,
    findings: &mut Vec<LintFinding>,
) {
    visited.insert(node);
    in_stack.insert(node);
    if let Some(neighbors) = edges.get(node) {
        for next in neighbors {
            let Some(&next_ref) = allowed.get(next.as_str()) else {
                continue;
            };
            if in_stack.contains(next_ref) {
                push_finding(
                    findings,
                    LintFinding {
                        kind: LintKind::CircularDefinition,
                        code: LintKind::CircularDefinition.code().to_string(),
                        severity: LintSeverity::Error,
                        basis: LintBasis::StructuralProof,
                        site: node.to_string(),
                        target: Some(next_ref.to_string()),
                        message: format!(
                            "unguarded circular call cycle `{node}` -> `{next_ref}` in non-`fixpoint` rule"
                        ),
                        suggestion: Some(
                            "declare cyclic statutory definitions as `fixpoint` with explicit `max_iters`"
                                .to_string(),
                        ),
                        ramseyer: None,
                    },
                );
            } else if !visited.contains(next_ref) {
                detect_cycle_dfs(next_ref, edges, allowed, visited, in_stack, findings);
            }
        }
    }
    in_stack.remove(node);
}

fn collect_block_callees(block: &Block, out: &mut BTreeSet<String>) {
    for stmt in &block.stmts {
        match stmt {
            Stmt::Let { value, .. } | Stmt::Return { value, .. } => {
                collect_expr_callees(value, out);
            }
            Stmt::Require {
                cond, else_expr, ..
            } => {
                collect_expr_callees(cond, out);
                collect_expr_callees(else_expr, out);
            }
            Stmt::Expr { expr, .. } => collect_expr_callees(expr, out),
        }
    }
    if let Some(tail) = &block.tail {
        collect_expr_callees(tail, out);
    }
}

fn collect_expr_callees(expr: &Expr, out: &mut BTreeSet<String>) {
    match &expr.kind {
        ExprKind::Call { callee, args } => {
            if let ExprKind::Ident(n) = &callee.kind {
                out.insert(n.clone());
            } else {
                collect_expr_callees(callee, out);
            }
            for a in args {
                collect_expr_callees(a, out);
            }
        }
        ExprKind::ListLit(xs) => {
            for x in xs {
                collect_expr_callees(x, out);
            }
        }
        ExprKind::MapLit(entries) => {
            for (k, v) in entries {
                collect_expr_callees(k, out);
                collect_expr_callees(v, out);
            }
        }
        ExprKind::StructLit { fields, .. } => {
            for (_, v) in fields {
                collect_expr_callees(v, out);
            }
        }
        ExprKind::FieldAccess { target, .. } | ExprKind::Unary { expr: target, .. } => {
            collect_expr_callees(target, out);
        }
        ExprKind::Index { target, index } => {
            collect_expr_callees(target, out);
            collect_expr_callees(index, out);
        }
        ExprKind::Binary { left, right, .. }
        | ExprKind::InList {
            item: left,
            list: right,
        } => {
            collect_expr_callees(left, out);
            collect_expr_callees(right, out);
        }
        ExprKind::If {
            cond,
            then_branch,
            else_branch,
        } => {
            collect_expr_callees(cond, out);
            collect_block_callees(then_branch, out);
            if let Some(eb) = else_branch {
                collect_expr_callees(eb, out);
            }
        }
        ExprKind::Match { scrutinee, arms } => {
            collect_expr_callees(scrutinee, out);
            for a in arms {
                collect_expr_callees(&a.body, out);
            }
        }
        ExprKind::Block(b) => collect_block_callees(b, out),
        ExprKind::Lambda { body, .. } => collect_expr_callees(body, out),
        ExprKind::Discretionary(d) => {
            for sh in &d.safe_harbors {
                collect_expr_callees(&sh.condition, out);
                collect_expr_callees(&sh.result, out);
            }
        }
        ExprKind::Presumed {
            default_expr,
            rebuttal,
            ..
        } => {
            collect_expr_callees(default_expr, out);
            collect_expr_callees(rebuttal, out);
        }
        _ => {}
    }
}

fn has_duplicated_ancestor(node_id: &str, dup_node_ids: &BTreeSet<&str>) -> bool {
    if node_id.is_empty() {
        return false;
    }
    let mut cur = node_id;
    loop {
        if dup_node_ids.contains(cur) {
            return true;
        }
        let Some((parent, _)) = cur.rsplit_once('/') else {
            return false;
        };
        if parent.is_empty() {
            return false;
        }
        cur = parent;
    }
}

/// Resolve OLRC en-dash section range `<ref>` targets like `/us/usc/t16/s528–531` or
/// `/us/usc/t16/s1–4` when the exact hyphenated ID is not a single section and both endpoints
/// are numeric with `end > start` (resolving against the start section so live ranges pass and
/// repealed ranges report `L002` instead of `L001`).
fn resolve_dash_section_range<'a>(
    corpus: &'a StatutoryCorpus,
    target_id: &str,
) -> Option<&'a ProvisionNode> {
    if target_id.bytes().filter(|&b| b == b'/').count() != 4 {
        return None;
    }
    let (tp, sec_seg) = target_id.rsplit_once("/s")?;
    let (start_s, end_s) = sec_seg
        .split_once('\u{2013}')
        .or_else(|| sec_seg.split_once('-'))?;
    let start_n = start_s.parse::<u64>().ok()?;
    let end_n = end_s.parse::<u64>().ok()?;
    if end_n <= start_n {
        return None;
    }
    let start_id = format!("{tp}/s{start_s}");
    corpus
        .provisions
        .get(&start_id)
        .or_else(|| corpus.resolve_section_range(&start_id))
}

/// Resolve OLRC run-in inline subdivisions (where an ancestor has inline `(A)` / `(2)` text
/// rather than separate XML elements):
/// 1. Leaf run-in: ancestor has no XML children and defines all remaining segments inline
///    (e.g., `8 U.S.C. § 1101(a)(42)(A)`).
/// 2. Chapeau run-in skipped segment: ancestor defines an inline segment `(2)` in `<chapeau>`
///    and skipping that segment lands on an existing XML child (e.g., NEPA `42 U.S.C. § 4332(2)(C)`
///    -> `/us/usc/t42/s4332/C`).
/// 3. Single-child run-in: OLRC puts `(B)`, `(C)`, `(D)` run-in inside a single child `(A)`
///    (e.g., Medicaid `42 U.S.C. § 1396d(a)(4)(B)–(E)` inside `/s1396d/a/4/A`).
fn resolve_inline_run_in_ancestor<'a>(
    corpus: &'a StatutoryCorpus,
    target_id: &str,
) -> Option<&'a ProvisionNode> {
    let mut rem_segs: Vec<&str> = Vec::new();
    let mut cur = target_id;
    while let Some((parent, seg)) = cur.rsplit_once('/') {
        if seg.is_empty() || parent.bytes().filter(|&b| b == b'/').count() < 4 {
            return None;
        }
        rem_segs.push(seg);
        if let Some(anc) = corpus.provisions.get(parent) {
            if anc.children.is_empty()
                && rem_segs.iter().all(|s| has_inline_definition(&anc.text, s))
            {
                return Some(anc);
            }
            // Case 2: Chapeau inline segment skipped in XML child identifier (e.g. s4332/2/C -> s4332/C)
            if rem_segs.len() >= 2 {
                let first_missing = rem_segs[rem_segs.len() - 1];
                if has_inline_definition(&anc.text, first_missing) {
                    let mut skipped = parent.to_string();
                    for s in rem_segs[..rem_segs.len() - 1].iter().rev() {
                        skipped.push('/');
                        skipped.push_str(s);
                    }
                    if let Some(real_node) = corpus.provisions.get(&skipped) {
                        return Some(real_node);
                    }
                }
            }
            // Case 3: Single-child run-in siblings (e.g. (B)..(E) inside single child (A))
            if anc.children.len() == 1
                && let Some(only_child) = corpus.provisions.get(&anc.children[0])
                && rem_segs
                    .iter()
                    .all(|s| has_inline_definition(&only_child.text, s))
            {
                return Some(only_child);
            }
            return None;
        }
        cur = parent;
    }
    None
}

/// Return `true` when `({seg})` appears in `text` as an inline run-in subdivision definition
/// (e.g., `"means (A) any person"`, `"an alien (i) ... (b) subject to"`) rather than as a
/// citation such as `"subparagraph (A)"` or `"subparagraph (A) or (B)"`.
fn has_inline_definition(text: &str, seg: &str) -> bool {
    let needle = format!("({seg})");
    let lower = text.to_ascii_lowercase();
    let mut start = 0usize;
    while let Some(rel) = text[start..].find(&needle) {
        let pos = start + rel;
        let before = lower[..pos].trim_end();
        let preceded_by_level = [
            "subparagraph",
            "subparagraphs",
            "paragraph",
            "paragraphs",
            "subsection",
            "subsections",
            "clause",
            "clauses",
            "subclause",
            "subclauses",
            "item",
            "items",
        ]
        .iter()
        .any(|w| before.ends_with(w));
        let preceded_by_cite_list = (before.ends_with(") or")
            || before.ends_with(") and")
            || before.ends_with("),")
            || before.ends_with(") through"))
            && {
                let win_start = pos.saturating_sub(48);
                let mut ws = win_start;
                while ws < lower.len() && !lower.is_char_boundary(ws) {
                    ws += 1;
                }
                let win = &lower[ws..pos];
                win.contains("subparagraph (")
                    || win.contains("subparagraphs (")
                    || win.contains("paragraph (")
                    || win.contains("paragraphs (")
                    || win.contains("clause (")
                    || win.contains("clauses (")
            };
        let chained_subcite = before.ends_with(')');
        if !preceded_by_level && !preceded_by_cite_list && !chained_subcite {
            return true;
        }
        start = pos + needle.len();
    }
    false
}

/// Return `true` when a self-citation is a benign Act short-title (`"7 U.S.C. 361a et seq."`)
/// or historical pre-amendment reference (`"section 7702(f) of this title as such section was in effect..."`).
fn is_benign_self_ref(node_text: &str, display_text: &str) -> bool {
    let lower = node_text.to_ascii_lowercase();
    if is_historical_grandfather_ref(node_text, display_text) {
        return true;
    }
    if display_text.is_empty() {
        return false;
    }
    let disp_lower = display_text.to_ascii_lowercase();
    if let Some(pos) = lower.find(&disp_lower) {
        let after = lower[pos + disp_lower.len()..].trim_start();
        if after.starts_with("et seq") || after.starts_with("] et seq") {
            return true;
        }
    }
    false
}

/// Return `true` when a provision explicitly cites a repealed/omitted statute as historical law
/// (e.g., `"as such sections were in effect before September 30, 1996"` or `"prior to its repeal"`).
fn is_historical_grandfather_ref(node_text: &str, display_text: &str) -> bool {
    let lower = node_text.to_ascii_lowercase();
    let window = if !display_text.is_empty()
        && let Some(pos) = lower.find(&display_text.to_ascii_lowercase())
    {
        let start = pos.saturating_sub(40);
        let mut s = start;
        while s < lower.len() && !lower.is_char_boundary(s) {
            s += 1;
        }
        let end = (pos + display_text.len() + 140).min(lower.len());
        let mut e = end;
        while e > s && !lower.is_char_boundary(e) {
            e -= 1;
        }
        &lower[s..e]
    } else {
        lower.as_str()
    };
    window.contains("as in effect")
        || window.contains("as it existed before")
        || window.contains("as it existed prior")
        || window.contains("as in effect prior")
        || window.contains("was in effect")
        || window.contains("were in effect")
        || window.contains("in effect before")
        || window.contains("in effect on the day before")
        || window.contains("prior to repeal")
        || window.contains("prior to the repeal")
        || window.contains("prior to its repeal")
        || window.contains("before its repeal")
        || window.contains("before the repeal")
        || window.contains("before the date of repeal")
        || window.contains("formerly ")
}

/// Mechanical drafting typo check (`L008`).
///
/// Detects:
/// - Pattern A: missing space before `of` (`section 24(c)of the`)
/// - Pattern B: missing word `of` before Act/Code title (`Section 226 the Social Security Act`)
/// - Pattern C: missing words `of the` before multi-word Act title (`Section 3(2) Endangered Species Act`),
///   excluding quoted Act/program short titles (`“Doug Bereuter Section 502 ... Act”`).
pub fn check_drafting_typos(site: &str, text: &str, findings: &mut Vec<LintFinding>) {
    let words: Vec<&str> = text.split_whitespace().collect();
    for i in 0..words.len() {
        if !words[i].eq_ignore_ascii_case("section") || i + 2 >= words.len() {
            continue;
        }
        let num_tok = words[i + 1];
        if !num_tok.chars().next().is_some_and(|c| c.is_ascii_digit()) {
            continue;
        }
        let next_tok = words[i + 2];

        // Pattern A: Missing space before `of`, e.g. `section 24(c)of the`
        if let Some(stem) = num_tok.strip_suffix("of")
            && !stem.is_empty()
            && next_tok.eq_ignore_ascii_case("the")
        {
            push_finding(
                findings,
                LintFinding {
                    kind: LintKind::DraftingTypo,
                    code: LintKind::DraftingTypo.code().to_string(),
                    severity: LintSeverity::Error,
                    basis: LintBasis::MechanicalPattern,
                    site: site.to_string(),
                    target: None,
                    message: format!(
                        "missing space before `of` in statutory citation: `{} {num_tok} {next_tok}`",
                        words[i]
                    ),
                    suggestion: Some(format!("change to `{} {stem} of {next_tok}`", words[i])),
                    ramseyer: None,
                },
            );
            continue;
        }

        // Pattern B: Missing `of` before an Act/Code name
        // Pattern C: Missing `of the` before a multi-word Act name
        if num_tok.ends_with([',', ';', '.', ':', '"', '\u{201d}', '\'', '?', '!']) {
            continue;
        }
        let is_missing_of_only = next_tok.eq_ignore_ascii_case("the");
        let is_missing_of_the = !is_missing_of_only
            && next_tok
                .trim_matches(|c: char| !c.is_ascii_alphanumeric())
                .chars()
                .next()
                .is_some_and(char::is_uppercase)
            && next_tok.trim_matches(|c: char| !c.is_ascii_alphanumeric()) != "Act";
        if !is_missing_of_only && !is_missing_of_the {
            continue;
        }
        let scan_start = if is_missing_of_only { i + 3 } else { i + 2 };
        let mut head_idx: Option<usize> = None;
        let max_look = (scan_start + 6).min(words.len());
        for (j, raw_w) in words.iter().enumerate().take(max_look).skip(scan_start) {
            let clean = raw_w.trim_matches(|c: char| !c.is_ascii_alphanumeric());
            if clean == "Act" || (is_missing_of_only && clean == "Code") {
                head_idx = Some(j);
                break;
            }
            let is_cap = clean.chars().next().is_some_and(char::is_uppercase);
            let is_conn = matches!(clean, "of" | "and" | "for" | "on" | "in" | "to" | "the");
            if !(is_cap || (j > scan_start && is_conn)) {
                break;
            }
        }
        let Some(end_j) = head_idx else {
            continue;
        };
        if is_missing_of_the && end_j <= i + 2 {
            continue;
        }
        if is_missing_of_the {
            let starts_quoted = words[i].starts_with(['"', '\u{201c}']);
            let ends_quoted = words[end_j].contains(['"', '\u{201d}']);
            let prev_is_title_word = i > 0
                && !words[i - 1].starts_with('(')
                && !words[i - 1].ends_with(['.', ';', ':', '!', '?'])
                && words[i - 1]
                    .trim_matches(|c: char| !c.is_ascii_alphanumeric())
                    .chars()
                    .next()
                    .is_some_and(char::is_uppercase);
            if starts_quoted || ends_quoted || prev_is_title_word {
                continue;
            }
        }
        let prev_is_prep = i > 0
            && matches!(
                words[i - 1].to_ascii_lowercase().as_str(),
                "under" | "after" | "before" | "by"
            );
        let followed_by_subject_verb = words.get(end_j + 1).is_some_and(|w| {
            matches!(
                w.trim_matches(|c: char| !c.is_ascii_alphabetic())
                    .to_ascii_lowercase()
                    .as_str(),
                "shall"
                    | "may"
                    | "must"
                    | "does"
                    | "do"
                    | "provides"
                    | "requires"
                    | "applies"
                    | "authorizes"
                    | "prohibits"
                    | "establishes"
                    | "allows"
                    | "permits"
                    | "imposes"
            )
        });
        if prev_is_prep && followed_by_subject_verb {
            continue;
        }

        let phrase = words[i..=end_j].join(" ");
        let (missing_desc, suggestion) = if is_missing_of_only {
            (
                "missing word `of`",
                format!("change to `{} {num_tok} of {next_tok}`", words[i]),
            )
        } else {
            (
                "missing words `of the`",
                format!("change to `{} {num_tok} of the {next_tok}`", words[i]),
            )
        };
        push_finding(
            findings,
            LintFinding {
                kind: LintKind::DraftingTypo,
                code: LintKind::DraftingTypo.code().to_string(),
                severity: LintSeverity::Error,
                basis: LintBasis::MechanicalPattern,
                site: site.to_string(),
                target: None,
                message: format!("{missing_desc} in statutory citation: `{phrase}`"),
                suggestion: Some(suggestion),
                ramseyer: None,
            },
        );
    }
}

/// Surgical triage for relative internal `L001` references:
/// - Downgrades to [`LintSeverity::Warning`] when the referring text explicitly names a sibling
///   container that holds a matching leaf designation (context-carried abbreviated citation, e.g.,
///   `26 U.S.C. § 108(b)(3)(B)` naming `paragraph (2)` right before `subparagraph (A)`).
/// - Downgrades to [`LintSeverity::Warning`] when a numeric designation is called `"subparagraph (1)"`
///   under a parent whose own `<paragraph>` uses `(1)` (1938 FDCA / Title 21 statutory convention).
/// - Preserves hard [`LintSeverity::Error`] for genuinely broken internal citations such as
///   `Pub. L. 119-21 § 100010(c)(2)` (where paragraph `(2)` never references paragraph `(1)`).
fn classify_relative_dangling(
    corpus: &StatutoryCorpus,
    node: &ProvisionNode,
    target_id: &str,
    display_text: &str,
) -> (LintSeverity, String) {
    let leaf = target_id.rsplit('/').next().unwrap_or("");
    let lower_display = display_text.trim().to_ascii_lowercase();
    let lower_text = node.text.to_ascii_lowercase();

    // Case A: Non-standard pre-1950 statutory level word (`"subparagraph (1)"` where `(1)` exists as a sibling/parent paragraph)
    if lower_display.starts_with("subparagraph ")
        && !leaf.is_empty()
        && leaf.bytes().all(|b| b.is_ascii_digit())
    {
        let mut cursor = node.parent_id.as_deref();
        for _ in 0..3 {
            let Some(anc_id) = cursor else { break };
            let candidate = format!("{anc_id}/{leaf}");
            if let Some(found) = corpus.provisions.get(&candidate)
                && found.kind == SubdivisionKind::Paragraph
            {
                return (
                    LintSeverity::Warning,
                    format!(
                        " (non-standard statutory level-word convention: numbered paragraph exists at `{candidate}`)"
                    ),
                );
            }
            cursor = corpus
                .provisions
                .get(anc_id)
                .and_then(|n| n.parent_id.as_deref());
        }
    }

    // Case B: Context-carried abbreviated ref where the sentence explicitly names a sibling container
    // (e.g., `"paragraph (2)"` or `"subsection (b)"`) whose descendant matches `leaf`.
    if !leaf.is_empty() {
        let mut cursor = Some(node.id.as_str());
        for _ in 0..2 {
            let Some(cur_id) = cursor else { break };
            let Some(parent_id) = corpus
                .provisions
                .get(cur_id)
                .and_then(|n| n.parent_id.as_deref())
            else {
                break;
            };
            if let Some(parent) = corpus.provisions.get(parent_id) {
                for (sib_kind, sib_num, sib_id) in &parent.child_designations {
                    if sib_id == cur_id || sib_num.is_empty() {
                        continue;
                    }
                    let sib_cue = format!(
                        "{} ({})",
                        sib_kind.level_word(),
                        sib_num.to_ascii_lowercase()
                    );
                    let cand = format!("{sib_id}/{leaf}");
                    if lower_text.contains(&sib_cue) && corpus.provisions.contains_key(&cand) {
                        return (
                            LintSeverity::Warning,
                            format!(
                                " (context-carried abbreviated citation via `{sib_cue}`; matching provision exists at `{cand}`)"
                            ),
                        );
                    }
                }
            }
            cursor = Some(parent_id);
        }
    }

    (LintSeverity::Error, String::new())
}
