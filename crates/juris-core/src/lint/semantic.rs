//! Zero-hand-encoding semantic and drafting lints (`L013`–`L017`) over raw XML and `.docx` corpora.
//!
//! Runs directly on [`StatutoryCorpus`] trees parsed from OLRC USLM U.S. Code XML, Congress.gov
//! Bill DTD XML, eCFR XML, OASIS Akoma Ntoso, and Microsoft Word `.docx` drafts:
//! - **`L013`** (`BrokenDefinedTermRef`): `"the term 'X' has the meaning given in <ref>"` where `<ref>`
//!   is in-force in the corpus but never defines or mentions `'X'`.
//! - **`L014`** (`ConflictingOrCircularDefinition`): duplicate conflicting inline definitions of the
//!   same term within the same statutory scope, or circular definition dependency cycles (`A -> B -> A`).
//! - **`L015`** (`OrphanDefinedTerm`): locally scoped defined term (`"In this section..."`,
//!   `"For purposes of this subsection..."`, or `.docx` draft) never used outside its own definition.
//! - **`L016`** (`MixedConjunctiveDisjunctiveList`): sibling subdivisions at the same list level
//!   mixing `; and` and `; or` connectors without explicit grouping (syntactic boolean-precedence ambiguity).
//! - **`L017`** (`NumericBoundaryGapOrDateInversion`): effective date strictly after sunset/termination
//!   date, or sibling numeric thresholds leaving an exact boundary gap (`< V` vs `> V`) or double-inclusive
//!   overlap (`<= V` vs `>= V`).

use super::{LintBasis, LintFinding, LintKind, LintSeverity, push_finding};
use crate::date::{civil_from_days, days_from_civil};
use crate::xml_ingest::{ProvisionNode, StatutoryCorpus, SubdivisionKind, XmlSchemaKind};
use juris_syntax::ast::DateValue;
use std::collections::{BTreeMap, BTreeSet};

/// Run all raw-corpus semantic and drafting checks (`L013`–`L017`), appending deduplicated
/// findings to `findings`.
pub(super) fn lint_corpus_semantic(corpus: &StatutoryCorpus, findings: &mut Vec<LintFinding>) {
    lint_corpus_semantic_sections(corpus, None, findings);
}

/// Run raw-corpus semantic and drafting checks (`L013`–`L017`), optionally restricting source nodes
/// to those belonging to `section_prefixes` (for sub-millisecond incremental post-bill linting).
pub(super) fn lint_corpus_semantic_sections(
    corpus: &StatutoryCorpus,
    section_prefixes: Option<&BTreeSet<String>>,
    findings: &mut Vec<LintFinding>,
) {
    check_broken_defined_term_refs(corpus, section_prefixes, findings);
    check_definitions_hygiene(corpus, section_prefixes, findings);
    check_mixed_conjunctive_disjunctive_lists(corpus, section_prefixes, findings);
    check_dates_and_numeric_boundaries(corpus, section_prefixes, findings);
}

fn section_allowed(node_id: &str, section_prefixes: Option<&BTreeSet<String>>) -> bool {
    section_prefixes.is_none_or(|allowed| {
        let sec = crate::xml_ingest::section_prefix(node_id);
        allowed.contains(sec)
    })
}

// ============================================================================
// L013: Broken Defined-Term Cross-Reference
// ============================================================================

fn check_broken_defined_term_refs(
    corpus: &StatutoryCorpus,
    section_prefixes: Option<&BTreeSet<String>>,
    findings: &mut Vec<LintFinding>,
) {
    for node in corpus.provisions.values() {
        if !node.status.is_in_force()
            || node.cross_refs.is_empty()
            || node.text.is_empty()
            || !section_allowed(&node.id, section_prefixes)
        {
            continue;
        }
        // Fast ASCII pre-check before lowercasing whole provision text
        if !node.text.contains("meaning") && !node.text.contains("Meaning") {
            continue;
        }
        let lower = node.text.to_ascii_lowercase();
        let mut search_from = 0usize;
        while let Some(rel) = lower[search_from..].find("has the meaning given") {
            let phrase_pos = search_from + rel;
            search_from = phrase_pos + "has the meaning given".len();

            let before = &node.text[..phrase_pos];
            let Some(local_term) = extract_last_quoted_term(before, 96) else {
                continue;
            };
            if local_term.len() < 2 || local_term.len() > 64 {
                continue;
            }
            let after_slice = &node.text[search_from..];
            let window_end = floor_char_boundary(after_slice, 160);
            let after_window = &after_slice[..window_end];

            // Handle explicit aliased incorporation:
            //   `The term "cybersecurity vulnerability" has the meaning given the term "security vulnerability" in section 650`
            // When an explicit target term is named after "has the meaning given", verify THAT target term!
            let term = extract_aliased_target_term(after_window).unwrap_or(local_term);

            // Match the earliest cross-reference whose display_text appears in the short window
            // immediately following "has the meaning given [such term] in/by".
            let matched_xref = node
                .cross_refs
                .iter()
                .filter_map(|xr| {
                    if xr.display_text.trim().is_empty() {
                        return None;
                    }
                    after_window
                        .find(xr.display_text.trim())
                        .map(|pos| (pos, xr))
                })
                .min_by_key(|(pos, _)| *pos)
                .map(|(_, xr)| xr);

            let Some(xref) = matched_xref else {
                continue;
            };
            if xref.target_id == node.id {
                continue;
            }
            let Some(target_node) = corpus.provisions.get(&xref.target_id) else {
                continue;
            };
            if !target_node.status.is_in_force() {
                continue;
            }

            let subtree_text = collect_subtree_text(corpus, &xref.target_id, 6, 1200);
            // Skip tiny/stub nodes (e.g., compact stubs with no body text) to avoid false positives.
            if subtree_text.trim().len() < 24 {
                continue;
            }
            if !contains_term_flexible(&subtree_text, &term) {
                let target_preview = truncate_preview(&target_node.text, 90);
                push_finding(
                    findings,
                    LintFinding {
                        kind: LintKind::BrokenDefinedTermRef,
                        code: LintKind::BrokenDefinedTermRef.code().to_string(),
                        severity: LintSeverity::Error,
                        basis: LintBasis::StructuralProof,
                        site: node.id.clone(),
                        target: Some(xref.target_id.clone()),
                        message: format!(
                            "provision `{}` incorporates defined term \"{term}\" from `{}` (`{}`), but `{}` never defines or mentions \"{term}\" (target reads: \"{}\")",
                            node.id,
                            xref.target_id,
                            xref.display_text,
                            xref.target_id,
                            target_preview
                        ),
                        suggestion: Some(format!(
                            "verify the subdivision cited in `{}` or point to the provision that actually defines \"{term}\"",
                            xref.display_text
                        )),
                        ramseyer: None,
                    },
                );
            }
        }
    }
}

// ============================================================================
// L014 & L015: Definition Hygiene (Conflicting, Circular, and Orphan Definitions)
// ============================================================================

#[derive(Debug, Clone)]
struct ExtractedDef {
    term_raw: String,
    term_norm: String,
    node_id: String,
    scope_root: String,
    closed_local_scope: bool,
    body_text: String,
    body_norm: String,
    qualified_subscope: bool,
}

fn check_definitions_hygiene(
    corpus: &StatutoryCorpus,
    section_prefixes: Option<&BTreeSet<String>>,
    findings: &mut Vec<LintFinding>,
) {
    let mut defs: Vec<ExtractedDef> = Vec::new();
    let is_docx = corpus.schema == XmlSchemaKind::Docx;

    for node in corpus.provisions.values() {
        if !node.status.is_in_force()
            || node.text.is_empty()
            || !section_allowed(&node.id, section_prefixes)
        {
            continue;
        }
        // Fast pre-check before allocating lowercase copy
        if !node.text.contains("mean") && !node.text.contains("Mean") {
            continue;
        }
        // Skip amendment instructions ("by striking ... and inserting ...") so redlines aren't
        // treated as conflicting with the surrounding statute or as orphan definitions.
        let lower_text = node.text.to_ascii_lowercase();
        if lower_text.contains("by striking")
            || lower_text.contains("is amended")
            || lower_text.contains("are amended")
        {
            continue;
        }

        for (term_raw, body_text, is_means_def) in extract_inline_definitions(&node.text, is_docx) {
            if !is_means_def {
                continue;
            }
            let term_norm = normalize_term(&term_raw);
            if term_norm.len() < 2 || term_norm.len() > 60 {
                continue;
            }
            let (scope_root, closed_local_scope) = resolve_definition_scope(corpus, node, is_docx);
            let body_norm = normalize_ws_lower(&body_text);
            let qualified_subscope = has_conditional_qualifier(&lower_text);
            defs.push(ExtractedDef {
                term_raw,
                term_norm,
                node_id: node.id.clone(),
                scope_root,
                closed_local_scope,
                body_text,
                body_norm,
                qualified_subscope,
            });
        }
    }

    if defs.is_empty() {
        return;
    }

    // Group definitions by scope_root
    let mut by_scope: BTreeMap<String, Vec<&ExtractedDef>> = BTreeMap::new();
    for d in &defs {
        by_scope.entry(d.scope_root.clone()).or_default().push(d);
    }

    for (scope_root, scope_defs) in &by_scope {
        // 1) L014a: Duplicate conflicting definitions within the exact same scope
        let mut by_term: BTreeMap<&str, Vec<&ExtractedDef>> = BTreeMap::new();
        for d in scope_defs {
            by_term.entry(d.term_norm.as_str()).or_default().push(d);
        }
        for group in by_term.values() {
            if group.len() < 2 {
                continue;
            }
            let first = group[0];
            for other in &group[1..] {
                if other.node_id == first.node_id
                    || first.qualified_subscope
                    || other.qualified_subscope
                {
                    continue;
                }
                // Check if defining bodies genuinely diverge (not identical restatements)
                if first.body_norm != other.body_norm
                    && !first.body_norm.is_empty()
                    && !other.body_norm.is_empty()
                {
                    push_finding(
                        findings,
                        LintFinding {
                            kind: LintKind::ConflictingOrCircularDefinition,
                            code: LintKind::ConflictingOrCircularDefinition.code().to_string(),
                            severity: LintSeverity::Error,
                            basis: LintBasis::StructuralProof,
                            site: other.node_id.clone(),
                            target: Some(first.node_id.clone()),
                            message: format!(
                                "conflicting duplicate definition of \"{}\" in scope `{scope_root}`: defined at `{}` (\"{}\") and again at `{}` (\"{}\")",
                                other.term_raw,
                                first.node_id,
                                truncate_preview(&first.body_text, 60),
                                other.node_id,
                                truncate_preview(&other.body_text, 60),
                            ),
                            suggestion: Some(format!(
                                "consolidate the definition of \"{}\" into a single provision or explicitly restrict each definition to its own subsection",
                                other.term_raw
                            )),
                            ramseyer: None,
                        },
                    );
                }
            }
        }

        // 2) L014b: Circular definition cycles (A defined via B, B defined via A) within scope
        if by_term.len() >= 2 {
            let term_keys: Vec<&str> = by_term.keys().copied().collect();
            let mut adj: BTreeMap<&str, BTreeSet<&str>> = BTreeMap::new();
            for (&t, group) in &by_term {
                let mut referenced_terms = BTreeSet::new();
                for d in group {
                    for &other_t in &term_keys {
                        if other_t == t {
                            continue;
                        }
                        // Skip lexical substring refinements (e.g., "tax expenditures budget" -> "tax expenditures")
                        // and overly generic single-word boilerplate terms.
                        if t.contains(other_t)
                            || other_t.contains(t)
                            || is_generic_definition_word(t)
                            || is_generic_definition_word(other_t)
                        {
                            continue;
                        }
                        if contains_phrase_word_boundary(&d.body_norm, other_t) {
                            referenced_terms.insert(other_t);
                        }
                    }
                }
                adj.insert(t, referenced_terms);
            }

            let cycles = find_definition_cycles(&adj);
            for cycle in cycles {
                // Only flag strict cycles where none of the terms are pure parent/subsidiary mutual
                // relational terms anchored by concrete external entities? No — if A defines B and B
                // defines A with short/unanchored bodies (or any cycle where both definitions depend
                // primarily on each other), flag! Specifically, check if every term in the cycle
                // actually references the next in its defining body AND isn't a classic reciprocal
                // organizational relationship ("parent"/"subsidiary", "affiliated", "related").
                if cycle.iter().any(|t| is_benign_reciprocal_term(t)) {
                    continue;
                }
                let chain = cycle
                    .iter()
                    .map(|t| format!("\"{t}\""))
                    .collect::<Vec<_>>()
                    .join(" -> ");
                let first_node = by_term
                    .get(cycle[0])
                    .and_then(|g| g.first())
                    .map_or_else(|| scope_root.clone(), |d| d.node_id.clone());
                push_finding(
                    findings,
                    LintFinding {
                        kind: LintKind::ConflictingOrCircularDefinition,
                        code: LintKind::ConflictingOrCircularDefinition.code().to_string(),
                        severity: LintSeverity::Error,
                        basis: LintBasis::StructuralProof,
                        site: first_node,
                        target: Some(chain.clone()),
                        message: format!(
                            "circular definition cycle in `{scope_root}`: {chain} -> \"{}\"",
                            cycle[0]
                        ),
                        suggestion: Some(
                            "ground at least one term in the cycle in concrete criteria or an external statutory definition"
                                .to_string(),
                        ),
                        ramseyer: None,
                    },
                );
            }
        }

        // 3) L015: Orphan locally-scoped defined terms
        let local_defs: Vec<&ExtractedDef> = scope_defs
            .iter()
            .copied()
            .filter(|d| d.closed_local_scope)
            .collect();
        if local_defs.is_empty() {
            continue;
        }
        // Build the combined non-definition text of the scope
        let def_node_ids: BTreeSet<&str> = local_defs.iter().map(|d| d.node_id.as_str()).collect();
        let (operative_text, non_def_node_count) =
            collect_scope_text_excluding(corpus, scope_root, &def_node_ids, is_docx);

        // Require at least one operative non-definition provision inside the scope (avoids flagging
        // standalone "Definitions" sections that accidentally say "In this section" instead of "In this chapter"
        // when the rest of the section is only definitions!).
        if non_def_node_count == 0 && !is_docx {
            continue;
        }
        if operative_text.trim().len() < 20 {
            continue;
        }
        let operative_norm = normalize_ws_lower(&operative_text);
        // Also collect text of *other* definitions in the same scope (a term used to define another
        // term inside the same section is NOT an orphan!).
        for d in &local_defs {
            let used_in_operative = contains_term_flexible_norm(&operative_norm, &d.term_norm);
            if used_in_operative {
                continue;
            }
            let used_in_other_def = scope_defs.iter().any(|other| {
                other.node_id != d.node_id
                    && contains_term_flexible_norm(&other.body_norm, &d.term_norm)
            });
            if used_in_other_def {
                continue;
            }
            // Also verify the defining node itself didn't use the term in a separate operative sentence
            // after the defining sentence.
            if let Some(def_node) = corpus.provisions.get(&d.node_id) {
                let occurrences_in_self = count_term_occurrences(&def_node.text, &d.term_raw);
                if occurrences_in_self >= 2 {
                    continue;
                }
            }
            push_finding(
                findings,
                LintFinding {
                    kind: LintKind::OrphanDefinedTerm,
                    code: LintKind::OrphanDefinedTerm.code().to_string(),
                    severity: LintSeverity::Warning,
                    basis: LintBasis::MechanicalPattern,
                    site: d.node_id.clone(),
                    target: Some(d.term_raw.clone()),
                    message: format!(
                        "locally scoped defined term \"{}\" (scope `{scope_root}`) is never used anywhere in `{scope_root}`",
                        d.term_raw
                    ),
                    suggestion: Some(format!(
                        "remove unused definition of \"{}\", widen its scope (e.g., `In this chapter`), or verify spelling in operative clauses",
                        d.term_raw
                    )),
                    ramseyer: None,
                },
            );
        }
    }
}

// ============================================================================
// L016: Mixed Conjunctive / Disjunctive Sibling Lists (`; and` vs `; or`)
// ============================================================================

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ListConnector {
    And,
    Or,
    Semi,
    Other,
}

fn check_mixed_conjunctive_disjunctive_lists(
    corpus: &StatutoryCorpus,
    section_prefixes: Option<&BTreeSet<String>>,
    findings: &mut Vec<LintFinding>,
) {
    for node in corpus.provisions.values() {
        if !node.status.is_in_force()
            || node.child_designations.len() < 3
            || !section_allowed(&node.id, section_prefixes)
        {
            continue;
        }
        // Group consecutive children by SubdivisionKind (ignoring sections/titles/chapters which
        // aren't conjunctive/disjunctive lists).
        let mut by_kind: BTreeMap<SubdivisionKind, Vec<(&str, &str)>> = BTreeMap::new();
        for (ckind, cnum, cid) in &node.child_designations {
            if matches!(
                ckind,
                SubdivisionKind::Paragraph
                    | SubdivisionKind::Subparagraph
                    | SubdivisionKind::Clause
                    | SubdivisionKind::Subclause
                    | SubdivisionKind::Item
            ) {
                by_kind
                    .entry(*ckind)
                    .or_default()
                    .push((cnum.as_str(), cid.as_str()));
            }
        }

        for (ckind, items) in by_kind {
            if items.len() < 3 {
                continue;
            }
            // Inspect connectors on non-final siblings `0 .. items.len() - 1`
            let mut and_items: Vec<String> = Vec::new();
            let mut or_items: Vec<String> = Vec::new();
            let mut is_amendment_list = false;

            for &(cnum, cid) in &items[..items.len() - 1] {
                let Some(child) = corpus.provisions.get(cid) else {
                    continue;
                };
                if !child.status.is_in_force() {
                    continue;
                }
                let lower_c = child.text.to_ascii_lowercase();
                if lower_c.starts_with("by striking")
                    || lower_c.starts_with("by inserting")
                    || lower_c.starts_with("by redesignating")
                    || lower_c.starts_with("by adding")
                    || lower_c.starts_with("in subsection")
                    || lower_c.starts_with("in paragraph")
                {
                    is_amendment_list = true;
                    break;
                }
                // Only inspect the child's OWN terminating text (leaf node or explicit continuation_text).
                // Do NOT descend into sub-children, whose internal `; and` / `; or` belong to the nested list.
                let terminal_text = if child.children.is_empty() {
                    child.text.as_str()
                } else if !child.continuation_text.trim().is_empty() {
                    child.continuation_text.as_str()
                } else {
                    continue;
                };
                match classify_trailing_connector(terminal_text) {
                    ListConnector::And => and_items.push(format!("({cnum})")),
                    ListConnector::Or => or_items.push(format!("({cnum})")),
                    ListConnector::Semi | ListConnector::Other => {}
                }
            }

            if !is_amendment_list && !and_items.is_empty() && !or_items.is_empty() {
                push_finding(
                    findings,
                    LintFinding {
                        kind: LintKind::MixedConjunctiveDisjunctiveList,
                        code: LintKind::MixedConjunctiveDisjunctiveList.code().to_string(),
                        severity: LintSeverity::Warning,
                        basis: LintBasis::StructuralProof,
                        site: node.id.clone(),
                        target: Some(format!("{}s under {}", ckind.level_word(), node.id)),
                        message: format!(
                            "sibling {} list under `{}` mixes `; and` (after {}) with `; or` (after {}) at the same nesting level — boolean precedence is structurally ambiguous",
                            ckind.level_word(),
                            node.id,
                            and_items.join(", "),
                            or_items.join(", "),
                        ),
                        suggestion: Some(
                            "nest the conjunctive or disjunctive sub-group into child subdivisions (or use lead-in prose such as `all of the following` / `any of the following`) to eliminate grouping ambiguity"
                                .to_string(),
                        ),
                        ramseyer: None,
                    },
                );
            }
        }
    }
}

// ============================================================================
// L017: Effective/Sunset Date Inversion & Sibling Numeric Boundary Gaps/Overlaps
// ============================================================================

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum BoundOp {
    Lt,
    Gt,
    Le,
    Ge,
    Eq,
}

#[derive(Debug, Clone)]
struct ExtractedBound {
    op: BoundOp,
    display_val: String,
    node_id: String,
    num_label: String,
    is_tier_clause: bool,
}

fn check_dates_and_numeric_boundaries(
    corpus: &StatutoryCorpus,
    section_prefixes: Option<&BTreeSet<String>>,
    findings: &mut Vec<LintFinding>,
) {
    // 1) Date inversion check inside each provision
    for node in corpus.provisions.values() {
        if !node.status.is_in_force()
            || node.text.len() < 16
            || !section_allowed(&node.id, section_prefixes)
        {
            continue;
        }
        // Fast pre-check: must contain an effective anchor word AND a sunset/termination word AND a digit
        if !node.text.bytes().any(|b| b.is_ascii_digit())
            || (!node.text.contains("effect") && !node.text.contains("Effect"))
            || (!node.text.contains("terminat")
                && !node.text.contains("expir")
                && !node.text.contains("sunset")
                && !node.text.contains("cease")
                && !node.text.contains("apply after"))
        {
            continue;
        }
        let eff_dates = extract_anchored_dates(
            &node.text,
            &[
                "shall take effect on ",
                "takes effect on ",
                "effective on ",
                "effective as of ",
                "effective beginning ",
            ],
        );
        let end_dates = extract_anchored_dates(
            &node.text,
            &[
                "shall terminate on ",
                "terminates on ",
                "shall expire on ",
                "expires on ",
                "shall sunset on ",
                "cease to be effective on ",
                "cease to have effect on ",
                "shall not apply after ",
            ],
        );
        if let (Some(&earliest_eff), Some(&latest_end)) =
            (eff_dates.iter().min(), end_dates.iter().max())
            && earliest_eff > latest_end
        {
            push_finding(
                findings,
                LintFinding {
                    kind: LintKind::NumericBoundaryGapOrDateInversion,
                    code: LintKind::NumericBoundaryGapOrDateInversion
                        .code()
                        .to_string(),
                    severity: LintSeverity::Error,
                    basis: LintBasis::MechanicalPattern,
                    site: node.id.clone(),
                    target: Some(format!("{earliest_eff} > {latest_end}")),
                    message: format!(
                        "provision `{}` sets effective date `{earliest_eff}` strictly after its sunset/termination date `{latest_end}` (empty active window)",
                        node.id
                    ),
                    suggestion: Some(format!(
                        "ensure the effective date precedes or equals the termination date `{latest_end}`"
                    )),
                    ramseyer: None,
                },
            );
        }
    }

    // 2) Sibling numeric threshold boundary gaps (< V paired with > V) and double-inclusive overlaps (<= V paired with >= V)
    for node in corpus.provisions.values() {
        if !node.status.is_in_force()
            || node.child_designations.len() < 2
            || !section_allowed(&node.id, section_prefixes)
        {
            continue;
        }
        let mut by_kind: BTreeMap<SubdivisionKind, Vec<(&str, &str)>> = BTreeMap::new();
        for (ckind, cnum, cid) in &node.child_designations {
            if matches!(
                ckind,
                SubdivisionKind::Subsection
                    | SubdivisionKind::Paragraph
                    | SubdivisionKind::Subparagraph
                    | SubdivisionKind::Clause
                    | SubdivisionKind::Subclause
                    | SubdivisionKind::Item
            ) {
                by_kind
                    .entry(*ckind)
                    .or_default()
                    .push((cnum.as_str(), cid.as_str()));
            }
        }

        for items in by_kind.values() {
            if items.len() < 2 {
                continue;
            }
            let mut bounds_by_val: BTreeMap<String, Vec<ExtractedBound>> = BTreeMap::new();
            for &(cnum, cid) in items {
                let Some(child) = corpus.provisions.get(cid) else {
                    continue;
                };
                if !child.status.is_in_force()
                    || child.text.is_empty()
                    || !child.text.bytes().any(|b| b.is_ascii_digit())
                {
                    continue;
                }
                let is_cond_clause = is_conditional_tier_clause(&child.text);
                for (op, canonical_val, display_val, is_postfix) in
                    extract_numeric_bounds(&child.text)
                {
                    bounds_by_val
                        .entry(canonical_val)
                        .or_default()
                        .push(ExtractedBound {
                            op,
                            display_val,
                            node_id: cid.to_string(),
                            num_label: format!("({cnum})"),
                            is_tier_clause: is_cond_clause || is_postfix,
                        });
                }
            }

            for (canon, bounds) in &bounds_by_val {
                let strict_below: Vec<&ExtractedBound> =
                    bounds.iter().filter(|b| b.op == BoundOp::Lt).collect();
                let strict_above: Vec<&ExtractedBound> =
                    bounds.iter().filter(|b| b.op == BoundOp::Gt).collect();
                let incl_below: Vec<&ExtractedBound> =
                    bounds.iter().filter(|b| b.op == BoundOp::Le).collect();
                let incl_above: Vec<&ExtractedBound> =
                    bounds.iter().filter(|b| b.op == BoundOp::Ge).collect();
                let has_eq = bounds.iter().any(|b| b.op == BoundOp::Eq);

                // Gap: distinct siblings have strict `< V` and strict `> V`, with no `<= V`, `>= V`, or `== V`
                if !strict_below.is_empty()
                    && !strict_above.is_empty()
                    && incl_below.is_empty()
                    && incl_above.is_empty()
                    && !has_eq
                    && strict_below
                        .iter()
                        .any(|a| strict_above.iter().any(|b| a.node_id != b.node_id))
                {
                    let a = strict_below[0];
                    let b = strict_above
                        .iter()
                        .find(|x| x.node_id != a.node_id)
                        .copied()
                        .unwrap_or(strict_above[0]);
                    push_finding(
                        findings,
                        LintFinding {
                            kind: LintKind::NumericBoundaryGapOrDateInversion,
                            code: LintKind::NumericBoundaryGapOrDateInversion
                                .code()
                                .to_string(),
                            severity: LintSeverity::Warning,
                            basis: LintBasis::MechanicalPattern,
                            site: node.id.clone(),
                            target: Some(format!("boundary gap at {}", a.display_val)),
                            message: format!(
                                "sibling clauses {} and {} under `{}` test strict `< {}` and `> {}` without covering exact equality `== {}` (boundary hole at `{canon}`)",
                                a.num_label,
                                b.num_label,
                                node.id,
                                a.display_val,
                                b.display_val,
                                a.display_val
                            ),
                            suggestion: Some(format!(
                                "change one branch to an inclusive bound (e.g., `{} or less` or `at least {}`) so exact value {} is handled deterministically",
                                a.display_val, a.display_val, a.display_val
                            )),
                            ramseyer: None,
                        },
                    );
                }

                // Double-inclusive overlap: distinct siblings have `<= V` and `>= V` in mutually exclusive
                // conditional/tier clauses (e.g., `"$500 or less"` vs `"$500 or more"`, or `"if ..."` /
                // `"in the case of ..."`), avoiding unrelated spending caps paired with penalty floors.
                let tier_incl_below: Vec<&ExtractedBound> = incl_below
                    .iter()
                    .copied()
                    .filter(|b| b.is_tier_clause)
                    .collect();
                let tier_incl_above: Vec<&ExtractedBound> = incl_above
                    .iter()
                    .copied()
                    .filter(|b| b.is_tier_clause)
                    .collect();
                if !tier_incl_below.is_empty()
                    && !tier_incl_above.is_empty()
                    && strict_below.is_empty()
                    && strict_above.is_empty()
                    && tier_incl_below
                        .iter()
                        .any(|a| tier_incl_above.iter().any(|b| a.node_id != b.node_id))
                {
                    let a = tier_incl_below[0];
                    let b = tier_incl_above
                        .iter()
                        .find(|x| x.node_id != a.node_id)
                        .copied()
                        .unwrap_or(tier_incl_above[0]);
                    push_finding(
                        findings,
                        LintFinding {
                            kind: LintKind::NumericBoundaryGapOrDateInversion,
                            code: LintKind::NumericBoundaryGapOrDateInversion
                                .code()
                                .to_string(),
                            severity: LintSeverity::Warning,
                            basis: LintBasis::MechanicalPattern,
                            site: node.id.clone(),
                            target: Some(format!("boundary overlap at {}", a.display_val)),
                            message: format!(
                                "sibling clauses {} and {} under `{}` both include exact threshold `{}` (`<=` and `>=`), creating an overlapping boundary condition",
                                a.num_label, b.num_label, node.id, a.display_val
                            ),
                            suggestion: Some(format!(
                                "make one branch strict (e.g., `more than {}` or `less than {}`) so exact value {} belongs to a single branch",
                                a.display_val, a.display_val, a.display_val
                            )),
                            ramseyer: None,
                        },
                    );
                }
            }
        }
    }
}

// ============================================================================
// Pure Helper Functions
// ============================================================================

const fn floor_char_boundary(s: &str, max_bytes: usize) -> usize {
    if max_bytes >= s.len() {
        return s.len();
    }
    let mut i = max_bytes;
    while i > 0 && !s.is_char_boundary(i) {
        i -= 1;
    }
    i
}

fn truncate_preview(s: &str, max_chars: usize) -> String {
    let compact: String = s.split_whitespace().collect::<Vec<_>>().join(" ");
    let mut chars = compact.chars();
    let head: String = chars.by_ref().take(max_chars).collect();
    if chars.next().is_some() {
        format!("{head}…")
    } else {
        head
    }
}

fn normalize_term(raw: &str) -> String {
    raw.trim()
        .trim_matches(|c: char| matches!(c, '"' | '“' | '”' | '\'' | '‘' | '’' | ',' | '.' | ';'))
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_ascii_lowercase()
}

fn normalize_ws_lower(s: &str) -> String {
    s.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_ascii_lowercase()
}

fn extract_last_quoted_term(before: &str, max_lookback: usize) -> Option<String> {
    let start_byte = if before.len() > max_lookback {
        let mut idx = before.len() - max_lookback;
        while idx < before.len() && !before.is_char_boundary(idx) {
            idx += 1;
        }
        idx
    } else {
        0
    };
    let window = &before[start_byte..];
    // Find the last closing quote (`”` or `"`) and matching opening quote (`“` or `"`)
    let mut close_pos = None;
    let mut close_is_smart = false;
    for (idx, ch) in window.char_indices() {
        if ch == '”' {
            close_pos = Some(idx);
            close_is_smart = true;
        } else if ch == '"' {
            close_pos = Some(idx);
            close_is_smart = false;
        }
    }
    let end = close_pos?;
    let head = &window[..end];
    let open = if close_is_smart {
        head.rfind('“')?
    } else {
        head.rfind('"')?
    };
    let open_len = if close_is_smart { '“'.len_utf8() } else { 1 };
    let term = head[open + open_len..].trim();
    if term.is_empty() || term.contains('\n') {
        None
    } else {
        Some(term.to_string())
    }
}

fn collect_subtree_text(
    corpus: &StatutoryCorpus,
    root_id: &str,
    max_depth: usize,
    max_nodes: usize,
) -> String {
    let mut out = String::new();
    let mut stack = vec![(root_id, 0usize)];
    let mut visited = 0usize;
    while let Some((nid, depth)) = stack.pop() {
        if visited >= max_nodes {
            break;
        }
        let Some(node) = corpus.provisions.get(nid) else {
            continue;
        };
        visited += 1;
        if let Some(h) = &node.heading {
            out.push_str(h);
            out.push(' ');
        }
        out.push_str(&node.text);
        out.push(' ');
        if !node.continuation_text.is_empty() {
            out.push_str(&node.continuation_text);
            out.push(' ');
        }
        if depth < max_depth {
            for cid in node.children.iter().rev() {
                stack.push((cid.as_str(), depth + 1));
            }
        }
    }
    out
}

fn contains_term_flexible(haystack: &str, term: &str) -> bool {
    let norm_h = normalize_ws_lower(haystack);
    let norm_t = normalize_term(term);
    contains_term_flexible_norm(&norm_h, &norm_t)
}

fn contains_term_flexible_norm(norm_h: &str, norm_t: &str) -> bool {
    if norm_t.is_empty() {
        return true;
    }
    if contains_phrase_word_boundary(norm_h, norm_t) {
        return true;
    }
    // Check common plural/singular inflections (e.g., "agency" <-> "agencies", "person" <-> "persons")
    let mut variants = Vec::with_capacity(4);
    if let Some(stem) = norm_t.strip_suffix("ies") {
        variants.push(format!("{stem}y"));
    } else if let Some(stem) = norm_t.strip_suffix('y') {
        variants.push(format!("{stem}ies"));
    }
    if let Some(stem) = norm_t.strip_suffix("es") {
        variants.push(stem.to_string());
    }
    if let Some(stem) = norm_t.strip_suffix('s') {
        variants.push(stem.to_string());
    } else {
        variants.push(format!("{norm_t}s"));
        variants.push(format!("{norm_t}es"));
    }
    variants
        .iter()
        .any(|v| v.len() >= 2 && contains_phrase_word_boundary(norm_h, v))
}

fn count_term_occurrences(haystack: &str, term: &str) -> usize {
    let norm_h = normalize_ws_lower(haystack);
    let norm_t = normalize_term(term);
    if norm_t.is_empty() {
        return 0;
    }
    let bytes = norm_h.as_bytes();
    let mut count = 0usize;
    let mut pos = 0usize;
    while let Some(rel) = norm_h[pos..].find(&norm_t) {
        let start = pos + rel;
        let end = start + norm_t.len();
        let left_ok = start == 0 || !bytes[start - 1].is_ascii_alphanumeric();
        let right_ok = end == bytes.len() || !bytes[end].is_ascii_alphanumeric();
        if left_ok && right_ok {
            count += 1;
        }
        pos = end;
    }
    count
}

fn contains_phrase_word_boundary(norm_haystack: &str, norm_needle: &str) -> bool {
    if norm_needle.is_empty() {
        return false;
    }
    let bytes = norm_haystack.as_bytes();
    let mut pos = 0usize;
    while let Some(rel) = norm_haystack[pos..].find(norm_needle) {
        let start = pos + rel;
        let end = start + norm_needle.len();
        let left_ok = start == 0 || !bytes[start - 1].is_ascii_alphanumeric();
        let right_ok = end == bytes.len() || !bytes[end].is_ascii_alphanumeric();
        if left_ok && right_ok {
            return true;
        }
        pos = start + 1;
        while pos < norm_haystack.len() && !norm_haystack.is_char_boundary(pos) {
            pos += 1;
        }
    }
    false
}

/// Extract `(term_raw, body_text, is_means_def)` tuples from a provision's text.
fn extract_inline_definitions(text: &str, is_docx: bool) -> Vec<(String, String, bool)> {
    let mut out = Vec::new();
    let lower = text.to_ascii_lowercase();

    // Pattern 1: `the term "X" means ...` / `the term “X” shall mean ...`
    let mut pos = 0usize;
    while let Some(rel) = lower[pos..].find("the term ") {
        let after_kw = pos + rel + "the term ".len();
        pos = after_kw;
        let rest = &text[after_kw..];
        let Some((term, after_quote)) = parse_leading_quoted(rest) else {
            continue;
        };
        let after_trim = after_quote.trim_start();
        let after_lower = after_trim.to_ascii_lowercase();
        let body_opt = after_lower
            .strip_prefix("means ")
            .or_else(|| after_lower.strip_prefix("shall mean "))
            .map(|b| &after_trim[after_trim.len() - b.len()..]);
        if let Some(body) = body_opt {
            out.push((term, body.trim().to_string(), true));
        }
    }

    // Pattern 2 (DOCX contracts/drafts): start-of-clause `"X" means ...`
    if is_docx && out.is_empty() {
        let trimmed = text.trim_start();
        if let Some((term, after_quote)) = parse_leading_quoted(trimmed) {
            let after_trim = after_quote.trim_start();
            let after_lower = after_trim.to_ascii_lowercase();
            let body_opt = after_lower
                .strip_prefix("means ")
                .or_else(|| after_lower.strip_prefix("shall mean "))
                .map(|b| &after_trim[after_trim.len() - b.len()..]);
            if let Some(body) = body_opt {
                out.push((term, body.trim().to_string(), true));
            }
        }
    }

    out
}

fn parse_leading_quoted(s: &str) -> Option<(String, &str)> {
    let mut chars = s.chars();
    let first = chars.next()?;
    let (close_ch, open_len) = match first {
        '“' => ('”', '“'.len_utf8()),
        '"' => ('"', 1),
        _ => return None,
    };
    let rest = &s[open_len..];
    let close_idx = rest.find(close_ch)?;
    let term = rest[..close_idx].trim();
    if term.is_empty() || term.len() > 64 || term.contains('\n') {
        return None;
    }
    let after = &rest[close_idx + close_ch.len_utf8()..];
    Some((term.to_string(), after))
}

fn extract_aliased_target_term(after_window: &str) -> Option<String> {
    let trimmed = after_window.trim_start();
    let lower = trimmed.to_ascii_lowercase();
    for prefix in ["the term ", "to the term ", "such term "] {
        if let Some(rest_l) = lower.strip_prefix(prefix) {
            let orig = &trimmed[trimmed.len() - rest_l.len()..];
            if let Some((aliased, _)) = parse_leading_quoted(orig.trim_start())
                && aliased.len() >= 2
                && aliased.len() <= 64
            {
                return Some(aliased);
            }
        }
    }
    None
}

fn is_generic_definition_word(term: &str) -> bool {
    matches!(
        term,
        "cost"
            | "state"
            | "person"
            | "entity"
            | "person or entity"
            | "organization"
            | "plan"
            | "amount"
            | "date"
            | "period"
            | "program"
            | "account"
            | "secretary"
            | "agency"
            | "department"
            | "commission"
            | "board"
            | "service"
            | "fund"
            | "system"
            | "officer"
            | "employee"
            | "member"
            | "credit"
            | "loan"
            | "property"
            | "income"
            | "tax"
            | "modification"
    )
}

fn is_conditional_tier_clause(text: &str) -> bool {
    let lower = text.trim_start().to_ascii_lowercase();
    lower.starts_with("if ")
        || lower.starts_with("in the case of ")
        || lower.starts_with("for ")
        || lower.starts_with("with respect to ")
        || lower.starts_with("when ")
        || lower.starts_with("where ")
}

fn resolve_definition_scope(
    corpus: &StatutoryCorpus,
    node: &ProvisionNode,
    is_docx: bool,
) -> (String, bool) {
    // Walk up ancestors capturing nearest enclosing clause/subparagraph/paragraph/subsection/section.
    let mut cur = Some(node);
    let mut enclosing_section: Option<String> = None;
    let mut enclosing_subsection: Option<String> = None;
    let mut enclosing_paragraph: Option<String> = None;
    let mut enclosing_subparagraph: Option<String> = None;
    let mut enclosing_clause: Option<String> = None;

    for _ in 0..8 {
        let Some(n) = cur else {
            break;
        };
        match n.kind {
            SubdivisionKind::Section if enclosing_section.is_none() => {
                enclosing_section = Some(n.id.clone());
            }
            SubdivisionKind::Subsection if enclosing_subsection.is_none() => {
                enclosing_subsection = Some(n.id.clone());
            }
            SubdivisionKind::Paragraph if enclosing_paragraph.is_none() => {
                enclosing_paragraph = Some(n.id.clone());
            }
            SubdivisionKind::Subparagraph if enclosing_subparagraph.is_none() => {
                enclosing_subparagraph = Some(n.id.clone());
            }
            SubdivisionKind::Clause if enclosing_clause.is_none() => {
                enclosing_clause = Some(n.id.clone());
            }
            _ => {}
        }
        cur = n
            .parent_id
            .as_deref()
            .and_then(|pid| corpus.provisions.get(pid));
    }

    // Check local node and immediate ancestors for explicit scope declaration
    let mut check_cur = Some(node);
    for _ in 0..3 {
        let Some(n) = check_cur else {
            break;
        };
        let lower = n.text.to_ascii_lowercase();
        if lower.contains("in this clause")
            || lower.contains("for purposes of this clause")
            || lower.contains("as used in this clause")
        {
            let root = enclosing_clause.unwrap_or_else(|| n.id.clone());
            return (root, true);
        }
        if lower.contains("in this subparagraph")
            || lower.contains("for purposes of this subparagraph")
            || lower.contains("as used in this subparagraph")
        {
            let root = enclosing_subparagraph.unwrap_or_else(|| n.id.clone());
            return (root, true);
        }
        if lower.contains("in this paragraph")
            || lower.contains("for purposes of this paragraph")
            || lower.contains("as used in this paragraph")
        {
            let root = enclosing_paragraph.unwrap_or_else(|| n.id.clone());
            return (root, true);
        }
        if lower.contains("in this subsection")
            || lower.contains("for purposes of this subsection")
            || lower.contains("as used in this subsection")
        {
            let root = enclosing_subsection.unwrap_or_else(|| n.id.clone());
            return (root, true);
        }
        if lower.contains("in this section")
            || lower.contains("for purposes of this section")
            || lower.contains("as used in this section")
        {
            let root = enclosing_section.unwrap_or_else(|| n.id.clone());
            return (root, true);
        }
        if lower.contains("in this title")
            || lower.contains("in this chapter")
            || lower.contains("in this subchapter")
            || lower.contains("in this part")
            || lower.contains("in this subtitle")
            || lower.contains("in this act")
            || lower.contains("for purposes of this title")
            || lower.contains("for purposes of this chapter")
            || lower.contains("for purposes of this subchapter")
            || lower.contains("for purposes of this part")
            || lower.contains("for purposes of this subtitle")
            || lower.contains("for purposes of this act")
        {
            let root = enclosing_section.unwrap_or_else(|| node.id.clone());
            return (root, false);
        }
        check_cur = n
            .parent_id
            .as_deref()
            .and_then(|pid| corpus.provisions.get(pid));
    }

    if is_docx {
        return ("document".to_string(), true);
    }
    let root = enclosing_section.unwrap_or_else(|| node.id.clone());
    (root, false)
}

fn has_conditional_qualifier(lower_text: &str) -> bool {
    lower_text.contains("for purposes of subparagraph")
        || lower_text.contains("for purposes of clause")
        || lower_text.contains("for purposes of paragraph")
        || lower_text.contains("for purposes of subsection")
        || lower_text.contains("in the case of ")
        || lower_text.contains("with respect to ")
        || lower_text.contains("before ")
        || lower_text.contains("prior to ")
        || lower_text.contains("after ")
        || lower_text.contains("except as provided")
}

fn is_benign_reciprocal_term(term: &str) -> bool {
    matches!(
        term,
        "parent"
            | "subsidiary"
            | "affiliate"
            | "affiliated"
            | "holding company"
            | "control"
            | "controlling"
            | "controlled"
            | "member"
            | "group"
            | "related person"
            | "spouse"
            | "dependent"
            | "issuer"
            | "security"
            | "employer"
            | "employee"
            | "plan"
            | "participant"
    )
}

fn find_definition_cycles<'a>(adj: &BTreeMap<&'a str, BTreeSet<&'a str>>) -> Vec<Vec<&'a str>> {
    let mut cycles: Vec<Vec<&'a str>> = Vec::new();
    let mut seen_sigs: BTreeSet<Vec<&'a str>> = BTreeSet::new();
    let mut state: BTreeMap<&'a str, u8> = BTreeMap::new(); // 0=unvisited, 1=visiting, 2=done
    let mut stack: Vec<&'a str> = Vec::new();

    for &start in adj.keys() {
        if state.get(start).copied().unwrap_or(0) == 0 {
            dfs_def_cycles(
                start,
                adj,
                &mut state,
                &mut stack,
                &mut cycles,
                &mut seen_sigs,
            );
        }
    }
    cycles
}

fn dfs_def_cycles<'a>(
    u: &'a str,
    adj: &BTreeMap<&'a str, BTreeSet<&'a str>>,
    state: &mut BTreeMap<&'a str, u8>,
    stack: &mut Vec<&'a str>,
    cycles: &mut Vec<Vec<&'a str>>,
    seen_sigs: &mut BTreeSet<Vec<&'a str>>,
) {
    state.insert(u, 1);
    stack.push(u);
    if let Some(neighbors) = adj.get(u) {
        for &v in neighbors {
            match state.get(v).copied().unwrap_or(0) {
                1 => {
                    if let Some(idx) = stack.iter().position(|&x| x == v) {
                        let raw_cycle = stack[idx..].to_vec();
                        // Canonicalize cycle rotation by lexicographically smallest element
                        if let Some((min_i, _)) =
                            raw_cycle.iter().enumerate().min_by_key(|(_, s)| *s)
                        {
                            let mut rotated = Vec::with_capacity(raw_cycle.len());
                            rotated.extend_from_slice(&raw_cycle[min_i..]);
                            rotated.extend_from_slice(&raw_cycle[..min_i]);
                            if seen_sigs.insert(rotated.clone()) {
                                cycles.push(rotated);
                            }
                        }
                    }
                }
                0 => dfs_def_cycles(v, adj, state, stack, cycles, seen_sigs),
                _ => {}
            }
        }
    }
    stack.pop();
    state.insert(u, 2);
}

fn collect_scope_text_excluding(
    corpus: &StatutoryCorpus,
    scope_root: &str,
    excluded_ids: &BTreeSet<&str>,
    is_docx: bool,
) -> (String, usize) {
    let mut out = String::new();
    let mut operative_nodes = 0usize;

    if is_docx && scope_root == "document" {
        for node in corpus.provisions.values() {
            if !node.status.is_in_force() || excluded_ids.contains(node.id.as_str()) {
                continue;
            }
            operative_nodes += 1;
            if let Some(h) = &node.heading {
                out.push_str(h);
                out.push(' ');
            }
            out.push_str(&node.text);
            out.push(' ');
        }
        return (out, operative_nodes);
    }

    let mut stack = vec![scope_root];
    let mut visited = 0usize;
    while let Some(nid) = stack.pop() {
        if visited >= 4000 {
            break;
        }
        let Some(node) = corpus.provisions.get(nid) else {
            continue;
        };
        visited += 1;
        if !excluded_ids.contains(nid) {
            if nid != scope_root && !node.text.trim().is_empty() {
                operative_nodes += 1;
            }
            if let Some(h) = &node.heading {
                out.push_str(h);
                out.push(' ');
            }
            out.push_str(&node.text);
            out.push(' ');
            if !node.continuation_text.is_empty() {
                out.push_str(&node.continuation_text);
                out.push(' ');
            }
        }
        for cid in node.children.iter().rev() {
            stack.push(cid.as_str());
        }
    }
    (out, operative_nodes)
}

fn classify_trailing_connector(text: &str) -> ListConnector {
    let trimmed = text.trim_end().trim_end_matches(['"', '”', '\'', '’', ' ']);
    let lower = trimmed.to_ascii_lowercase();
    if lower.ends_with("; and") {
        ListConnector::And
    } else if lower.ends_with("; or") {
        ListConnector::Or
    } else if lower.ends_with(';') {
        ListConnector::Semi
    } else {
        ListConnector::Other
    }
}

fn extract_anchored_dates(text: &str, anchors: &[&str]) -> Vec<DateValue> {
    let lower = text.to_ascii_lowercase();
    let mut dates = Vec::new();
    for &anchor in anchors {
        let mut pos = 0usize;
        while let Some(rel) = lower[pos..].find(anchor) {
            let start = pos + rel + anchor.len();
            pos = start;
            let rest = text[start..].trim_start();
            if let Some(d) = parse_leading_date(rest) {
                dates.push(d);
            }
        }
    }
    dates
}

fn make_valid_date(year: i32, month: u8, day: u8) -> Option<DateValue> {
    if !(1..=12).contains(&month) || !(1..=31).contains(&day) || !(1700..=2200).contains(&year) {
        return None;
    }
    let dt = DateValue { year, month, day };
    if civil_from_days(days_from_civil(dt)) == dt {
        Some(dt)
    } else {
        None
    }
}

fn parse_leading_date(s: &str) -> Option<DateValue> {
    const MONTHS: &[(&str, u8)] = &[
        ("january ", 1),
        ("february ", 2),
        ("march ", 3),
        ("april ", 4),
        ("may ", 5),
        ("june ", 6),
        ("july ", 7),
        ("august ", 8),
        ("september ", 9),
        ("october ", 10),
        ("november ", 11),
        ("december ", 12),
    ];
    // 1) ISO YYYY-MM-DD
    if s.len() >= 10 {
        let head = &s[..floor_char_boundary(s, 10)];
        if head.len() == 10
            && head.as_bytes()[4] == b'-'
            && head.as_bytes()[7] == b'-'
            && let (Ok(y), Ok(m), Ok(d)) = (
                head[0..4].parse::<i32>(),
                head[5..7].parse::<u8>(),
                head[8..10].parse::<u8>(),
            )
        {
            return make_valid_date(y, m, d);
        }
    }
    // 2) Month DD, YYYY (e.g., "January 1, 2028")
    let lower = s[..floor_char_boundary(s, 32)].to_ascii_lowercase();
    for &(mname, mnum) in MONTHS {
        if let Some(after_m) = lower.strip_prefix(mname) {
            let after_m = after_m.trim_start();
            let day_end = after_m
                .find(|c: char| !c.is_ascii_digit())
                .unwrap_or(after_m.len());
            if day_end == 0 || day_end > 2 {
                return None;
            }
            let day: u8 = after_m[..day_end].parse().ok()?;
            let after_day = after_m[day_end..].trim_start();
            let after_comma = after_day.strip_prefix(',')?.trim_start();
            if after_comma.len() < 4 || !after_comma[..4].chars().all(|c| c.is_ascii_digit()) {
                return None;
            }
            let year: i32 = after_comma[..4].parse().ok()?;
            return make_valid_date(year, mnum, day);
        }
    }
    None
}

/// Extract `(BoundOp, canonical_val, display_val, is_postfix)` numeric thresholds from English statutory prose.
fn extract_numeric_bounds(text: &str) -> Vec<(BoundOp, String, String, bool)> {
    const PREFIX_PATTERNS: &[(&str, BoundOp)] = &[
        ("less than or equal to ", BoundOp::Le),
        ("equal to or less than ", BoundOp::Le),
        ("greater than or equal to ", BoundOp::Ge),
        ("equal to or greater than ", BoundOp::Ge),
        ("more than or equal to ", BoundOp::Ge),
        ("equal to or more than ", BoundOp::Ge),
        ("not more than ", BoundOp::Le),
        ("no more than ", BoundOp::Le),
        ("not to exceed ", BoundOp::Le),
        ("not exceeding ", BoundOp::Le),
        ("does not exceed ", BoundOp::Le),
        ("do not exceed ", BoundOp::Le),
        ("at most ", BoundOp::Le),
        ("not less than ", BoundOp::Ge),
        ("no less than ", BoundOp::Ge),
        ("not fewer than ", BoundOp::Ge),
        ("at least ", BoundOp::Ge),
        ("less than ", BoundOp::Lt),
        ("fewer than ", BoundOp::Lt),
        ("more than ", BoundOp::Gt),
        ("greater than ", BoundOp::Gt),
        ("in excess of ", BoundOp::Gt),
        ("exceeds ", BoundOp::Gt),
        ("exceeding ", BoundOp::Gt),
        ("equal to ", BoundOp::Eq),
        ("equals ", BoundOp::Eq),
    ];
    const POSTFIX_PATTERNS: &[(&str, BoundOp)] = &[
        (" or less", BoundOp::Le),
        (" or fewer", BoundOp::Le),
        (" or more", BoundOp::Ge),
    ];

    let lower = text.to_ascii_lowercase();
    let mut out = Vec::new();
    let has_prefix_kw = lower.contains("than")
        || lower.contains("exceed")
        || lower.contains("most ")
        || lower.contains("least ")
        || lower.contains("excess ")
        || lower.contains("equal");
    let has_postfix_kw =
        lower.contains(" or less") || lower.contains(" or fewer") || lower.contains(" or more");
    if !has_prefix_kw && !has_postfix_kw {
        return out;
    }

    let mut claimed_val_starts: BTreeSet<usize> = BTreeSet::new();
    if has_prefix_kw {
        for &(pat, op) in PREFIX_PATTERNS {
            let mut pos = 0usize;
            while let Some(rel) = lower[pos..].find(pat) {
                let match_start = pos + rel;
                let val_start = match_start + pat.len();
                pos = val_start;
                // Ensure word boundary before phrase and avoid double-matching substrings of longer
                // inclusive phrases (e.g. "less than " inside "not less than ").
                if match_start > 0 && lower.as_bytes()[match_start - 1].is_ascii_alphanumeric() {
                    continue;
                }
                if claimed_val_starts.contains(&val_start) {
                    continue;
                }
                if let Some((canon, disp)) = parse_leading_threshold_value(&text[val_start..]) {
                    claimed_val_starts.insert(val_start);
                    out.push((op, canon, disp, false));
                }
            }
        }
    }

    if has_postfix_kw {
        for &(pat, op) in POSTFIX_PATTERNS {
            let mut pos = 0usize;
            while let Some(rel) = lower[pos..].find(pat) {
                let match_start = pos + rel;
                pos = match_start + pat.len();
                let before = &text[..match_start];
                if let Some((canon, disp)) = parse_trailing_threshold_value(before) {
                    out.push((op, canon, disp, true));
                }
            }
        }
    }

    out
}

fn parse_leading_threshold_value(s: &str) -> Option<(String, String)> {
    let trimmed = s.trim_start();
    if trimmed.is_empty() {
        return None;
    }
    let is_money = trimmed.starts_with('$');
    let num_part = if is_money { &trimmed[1..] } else { trimmed };
    let mut end = 0usize;
    let bytes = num_part.as_bytes();
    while end < bytes.len()
        && (bytes[end].is_ascii_digit() || bytes[end] == b',' || bytes[end] == b'.')
    {
        end += 1;
    }
    // Trim trailing period (sentence end)
    while end > 0 && bytes[end - 1] == b'.' {
        end -= 1;
    }
    if end == 0 {
        return None;
    }
    let raw_num = &num_part[..end];
    if !raw_num.chars().any(|c| c.is_ascii_digit()) {
        return None;
    }
    let rest = num_part[end..].trim_start();
    let rest_lower = rest[..floor_char_boundary(rest, 24)].to_ascii_lowercase();

    // Check unit suffix: currency (with optional million/billion), percent, or recognized count unit
    let (scale_tag, unit_tag, unit_disp) = if is_money {
        if rest_lower.starts_with("billion") {
            ("B", "$", " billion")
        } else if rest_lower.starts_with("million") {
            ("M", "$", " million")
        } else {
            ("", "$", "")
        }
    } else if rest.starts_with('%') {
        ("", "%", "%")
    } else if rest_lower.starts_with("percent") {
        ("", "%", " percent")
    } else {
        let u = match_recognized_unit(&rest_lower)?;
        ("", u, "")
    };

    let clean_num = normalize_numeric_literal(raw_num)?;
    let canon = format!("{unit_tag}{clean_num}{scale_tag}");
    let display = if is_money {
        format!("${raw_num}{unit_disp}")
    } else if unit_tag == "%" {
        format!("{raw_num}{unit_disp}")
    } else {
        format!("{raw_num} {unit_tag}")
    };
    Some((canon, display))
}

fn parse_trailing_threshold_value(before: &str) -> Option<(String, String)> {
    let trimmed = before.trim_end();
    if trimmed.is_empty() {
        return None;
    }
    // Check last 1-2 tokens before "or less" / "or more"
    let tokens: Vec<&str> = trimmed.split_whitespace().collect();
    let last = *tokens.last()?;
    if last.starts_with('$') {
        return parse_leading_threshold_value(last);
    }
    if last.ends_with('%') {
        return parse_leading_threshold_value(last);
    }
    if tokens.len() >= 2 {
        let prev = tokens[tokens.len() - 2];
        let joined = format!("{prev} {last}");
        return parse_leading_threshold_value(&joined);
    }
    None
}

fn match_recognized_unit(rest_lower: &str) -> Option<&'static str> {
    const UNITS: &[(&str, &str)] = &[
        ("employees", "employees"),
        ("employee", "employees"),
        ("years", "years"),
        ("year", "years"),
        ("days", "days"),
        ("day", "days"),
        ("months", "months"),
        ("month", "months"),
        ("hours", "hours"),
        ("hour", "hours"),
        ("acres", "acres"),
        ("acre", "acres"),
        ("feet", "feet"),
        ("tons", "tons"),
        ("pounds", "pounds"),
        ("individuals", "individuals"),
        ("persons", "persons"),
        ("members", "members"),
        ("children", "children"),
    ];
    for &(prefix, canonical) in UNITS {
        if let Some(after) = rest_lower.strip_prefix(prefix)
            && (after.is_empty() || !after.as_bytes()[0].is_ascii_alphanumeric())
        {
            return Some(canonical);
        }
    }
    None
}

fn normalize_numeric_literal(raw: &str) -> Option<String> {
    let stripped: String = raw.chars().filter(|&c| c != ',').collect();
    if stripped.is_empty() {
        return None;
    }
    // Trim redundant trailing `.00` for canonical comparison (`$10,000` == `$10,000.00`)
    if let Some((whole, frac)) = stripped.split_once('.') {
        let trimmed_frac = frac.trim_end_matches('0');
        if trimmed_frac.is_empty() {
            Some(whole.to_string())
        } else {
            Some(format!("{whole}.{trimmed_frac}"))
        }
    } else {
        Some(stripped)
    }
}
