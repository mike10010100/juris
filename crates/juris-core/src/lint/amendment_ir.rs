//! Pure English-to-IR bill amendment parser and intra-bill topological dependency scheduler.
//!
//! Translates pending Congress.gov Bill XML prose instructions into a typed [`BillAmendmentPlan`]
//! of [`AmendmentOp`] operations before [`super::patch_engine`] mutates any statutory tree.

use super::LintFinding;
use super::corpus::check_drafting_typos;
use super::crosswalk::ActCrosswalk;
use crate::xml_ingest::{
    CrossRefKind, ProvisionNode, QuotedInsertion, StatutoryCorpus, SubdivisionKind,
};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

/// Mode describing how a `<quoted-block>` inserts subdivisions into a target provision.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum InsertMode {
    /// `"by adding at the end ..."` (checked for `L004` collisions and `L005` designation gaps).
    AddAtEnd,
    /// `"by inserting after/before ... the following:"` (tracks `L010` re-occupation of redesignated slots).
    Positional,
    /// `"by striking ... and inserting the following:"` (inline replacement).
    Inline,
}

/// A typed structural amendment operation parsed from a pending bill provision.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum AmendmentOp {
    /// Mark the target site (and enclosing section) as conforming-updated and optionally rewrite
    /// matching cross-reference suffixes (e.g., `(c)(1)` -> `(c)`).
    ConformingRefRewrite {
        /// Optional citation suffix to replace (empty when only marking site updated).
        old_suffix: String,
        /// Replacement citation suffix.
        new_suffix: String,
    },
    /// Verify `"at the end of <level> (<desig>)"` target actually has `<level>` subdivisions (`L006`).
    CheckAtEndOfLevel {
        /// Subdivision level named by the bill.
        level: SubdivisionKind,
        /// Subdivision designation named by the bill.
        desig: String,
    },
    /// Span strike (`"by striking <start_phrase> and all that follows through <end_phrase>"`).
    SpanStrike {
        /// Starting phrase within target prose.
        start_phrase: String,
        /// Ending phrase within a leaf child subdivision.
        end_phrase: String,
    },
    /// Explicit strike of a dangling relative phrase (`"subparagraph (A) or (B)"`).
    StrikeRelativeInternal,
    /// Structural deletion (`"by striking paragraph (2)"`, `"subsections (a) and (b)"`, `"paragraph (39)(B)"`).
    StrikeSubdivisions {
        /// Subdivision level named by the bill.
        level: SubdivisionKind,
        /// Designations (or chained paths like `"39/B"`) to delete.
        desigs: Vec<String>,
    },
    /// Structural redesignation (`"by redesignating ... as ..."`).
    Redesignate {
        /// Original subdivision level.
        from_kind: SubdivisionKind,
        /// Original designations in order.
        from_nums: Vec<String>,
        /// Destination subdivision level.
        to_kind: SubdivisionKind,
        /// Destination designations in order.
        to_nums: Vec<String>,
        /// True when disambiguating an already-duplicated designation
        /// (e.g., `"the second paragraph designated as paragraph (10)"`).
        keep_duplicate_source: bool,
    },
    /// Verify `"the matter following <level> (<desig>)"` has continuation text (`L007`).
    CheckMatterFollowing {
        /// Subdivision level named by the bill.
        level: SubdivisionKind,
        /// Subdivision designation named by the bill.
        desig: String,
    },
    /// Full-section or full-subdivision rewrite (`"is amended to read as follows:"`).
    ReplaceSubtree {
        /// Replacement subdivisions extracted from `<quoted-block>`.
        insertions: Vec<QuotedInsertion>,
    },
    /// Insert quoted subdivisions from a `<quoted-block>`.
    InsertSubdivisions {
        /// Insertion mode (`AddAtEnd`, `Positional`, or `Inline`).
        mode: InsertMode,
        /// Subdivisions extracted from `<quoted-block>`.
        insertions: Vec<QuotedInsertion>,
        /// True when the clause depends on an external Act or unscheduled bill section
        /// (e.g., `"as amended by section 2101 of [other bill]"`), suppressing speculative `L005` gaps.
        has_unresolved_dependency: bool,
    },
}

/// A single resolved bill instruction pairing its bill site, target statute ID, and typed [`AmendmentOp`].
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct ParsedBillOp {
    /// Canonical bill provision identifier (e.g., `/us/bill/hr930/s2/a/2/A`).
    pub site: String,
    /// Top-level bill section identifier (e.g., `"2"`, `"601"`) used for intra-bill dependency scheduling.
    pub bill_section: String,
    /// Target U.S. Code / eCFR provision identifier.
    pub target_id: String,
    /// Source filename of the bill XML.
    pub source_file: String,
    /// Typed structural amendment operation.
    pub op: AmendmentOp,
}

/// Complete parsed amendment plan extracted from a pending bill before applying tree mutations.
#[derive(Debug, Clone)]
pub struct BillAmendmentPlan {
    /// Ordered structural amendment operations, respecting intra-bill `"as amended by section X"` dependencies.
    pub ops: Vec<ParsedBillOp>,
    /// Mechanical drafting typos (`L008`) detected directly in bill prose.
    pub drafting_typos: Vec<LintFinding>,
    /// Extracted transitional phase-down clauses `(site, calendar_year, text)`.
    pub phasedown_years: Vec<(String, i32, String)>,
    /// Extracted retroactive repeal effective/applicability clauses `(site, effective_year, applies_from_year)`.
    pub repeal_apply_years: Vec<(String, i32, i32)>,
}

/// Parse a pending Congress.gov Bill XML [`StatutoryCorpus`] against a base corpus into a
/// topologically scheduled [`BillAmendmentPlan`] using the built-in federal Act crosswalk.
pub fn parse_bill_amendments(base: &StatutoryCorpus, bill: &StatutoryCorpus) -> BillAmendmentPlan {
    let cw = ActCrosswalk::builtin_federal();
    parse_bill_amendments_with_crosswalk(base, bill, &cw)
}

/// Like [`parse_bill_amendments`], using a custom [`ActCrosswalk`] to resolve non-positive-law
/// Act references (e.g., `"Section 223 of the Social Security Act"` without `(42 U.S.C. 423)`).
pub fn parse_bill_amendments_with_crosswalk(
    base: &StatutoryCorpus,
    bill: &StatutoryCorpus,
    crosswalk: &ActCrosswalk,
) -> BillAmendmentPlan {
    let mut drafting_typos = Vec::new();
    let mut phasedown_years = Vec::new();
    let mut repeal_apply_years = Vec::new();

    // Determine stable execution order over top-level bill sections honoring intra-bill
    // `"as amended by section <N>"` dependencies (e.g., § 601 referencing § 604 executes § 604 first).
    let (ordered_sections, resolved_deps) = schedule_bill_sections(bill);

    let mut target_context: BTreeMap<String, String> = BTreeMap::new();
    let mut ops = Vec::new();

    for sec_id in &ordered_sections {
        let bill_sec_num = bill
            .provisions
            .get(sec_id)
            .map_or_else(String::new, |n| n.num.clone());
        let dfs_ids = collect_subtree_dfs(bill, sec_id);

        for bid in &dfs_ids {
            let Some(bnode) = bill.provisions.get(bid) else {
                continue;
            };

            check_drafting_typos(&bnode.id, &bnode.text, &mut drafting_typos);
            extract_temporal_clauses(bnode, &mut phasedown_years, &mut repeal_apply_years);

            // Inherit or update active target statute context
            let parent_target = bnode
                .parent_id
                .as_deref()
                .and_then(|pid| target_context.get(pid))
                .cloned();
            let lower_trim = bnode.text.trim_start().to_ascii_lowercase();
            let is_section_switch = parent_target.is_some()
                && (lower_trim.starts_with("in section ") || lower_trim.starts_with("section "));
            let mut active_target = if let Some(xref) = bnode.cross_refs.iter().find(|r| {
                r.kind == CrossRefKind::ExplicitHref && r.target_id.starts_with("/us/usc/")
            }) && (lower_trim.contains("amended") || is_section_switch)
            {
                if is_note_xref(&bnode.text, &xref.display_text) {
                    None
                } else {
                    Some(refine_bare_section_from_act_cite(
                        base,
                        &xref.target_id,
                        &bnode.text,
                        &xref.display_text,
                    ))
                }
            } else if (lower_trim.contains("amended") || is_section_switch)
                && let Some(cw_target) = crosswalk.resolve_in_text(&bnode.text)
            {
                if is_note_xref(&bnode.text, &cw_target) {
                    None
                } else {
                    Some(cw_target)
                }
            } else {
                parent_target
            };

            if let Some(cur) = active_target.clone()
                && let Some(refined) = refine_target_from_lead(&cur, &bnode.text)
            {
                active_target = Some(refined);
            }

            if let Some(t) = &active_target {
                target_context.insert(bnode.id.clone(), t.clone());
            }

            let Some(target_id) = active_target else {
                continue;
            };

            let lower = bnode.text.to_ascii_lowercase();
            let push_op = |ops: &mut Vec<ParsedBillOp>, op: AmendmentOp| {
                ops.push(ParsedBillOp {
                    site: bnode.id.clone(),
                    bill_section: bill_sec_num.clone(),
                    target_id: target_id.clone(),
                    source_file: bnode.source_file.clone(),
                    op,
                });
            };

            // 1. Conforming reference rewrite / update marker
            if lower.contains("by striking") && lower.contains("and inserting") {
                let (old_suffix, new_suffix) =
                    parse_conforming_ref_rewrite(&bnode.text).unwrap_or_default();
                push_op(
                    &mut ops,
                    AmendmentOp::ConformingRefRewrite {
                        old_suffix,
                        new_suffix,
                    },
                );
            }

            // 2. `"at the end of <level> (<desig>)"` level check (`L006`)
            if let Some((level, desig)) = parse_at_end_of_level(&bnode.text) {
                push_op(&mut ops, AmendmentOp::CheckAtEndOfLevel { level, desig });
            }

            // 3. Span strike (`"by striking X and all that follows through Y"`)
            if lower.contains("by striking")
                && lower.contains("and all that follows through")
                && let Some((start_phrase, end_phrase)) = extract_through_phrases(&bnode.text)
            {
                push_op(
                    &mut ops,
                    AmendmentOp::SpanStrike {
                        start_phrase,
                        end_phrase,
                    },
                );
            }

            // 4. Explicit strike of dangling relative phrase (`"subparagraph (A) or (B)"`)
            if lower.contains("by striking") && lower.contains("subparagraph (a) or (b)") {
                push_op(&mut ops, AmendmentOp::StrikeRelativeInternal);
            }

            // 5. Structural subdivision strike (excluding prose-only find-and-replace citations)
            let is_text_only_replace = bnode.quoted_insertions.is_empty()
                && lower.contains(" and inserting ")
                && !lower.contains("inserting the following");
            if !is_text_only_replace
                && let Some((level, desigs)) = parse_strike_subdivisions(&bnode.text)
            {
                push_op(&mut ops, AmendmentOp::StrikeSubdivisions { level, desigs });
            }

            // 6. Redesignation
            if let Some(op) = parse_redesignation(&bnode.text) {
                push_op(&mut ops, op);
            }

            // 6b. Inline prose designation of an initial subdivision (`(1)` / `(a)` / `(A)`)
            // e.g. `by designating the existing text as paragraph (1)` or
            // `by striking "The Secretary" and inserting "(1) The Secretary"`.
            if bnode.quoted_insertions.is_empty()
                && let Some((dkind, dnum)) = parse_inline_initial_designation(&bnode.text)
            {
                push_op(
                    &mut ops,
                    AmendmentOp::InsertSubdivisions {
                        mode: InsertMode::Inline,
                        insertions: vec![crate::xml_ingest::QuotedInsertion {
                            kind: dkind,
                            num: dnum,
                            heading: None,
                            text: String::new(),
                            children: Vec::new(),
                        }],
                        has_unresolved_dependency: false,
                    },
                );
            }

            // 7. `"the matter following <level> (<desig>)"` check (`L007`)
            if let Some((level, desig)) = parse_matter_following(&bnode.text) {
                push_op(&mut ops, AmendmentOp::CheckMatterFollowing { level, desig });
            }

            // 7b. Full-section / full-subdivision replacement (`"is amended to read as follows:"`)
            if lower.contains("amended to read as follows") {
                push_op(
                    &mut ops,
                    AmendmentOp::ReplaceSubtree {
                        insertions: bnode.quoted_insertions.clone(),
                    },
                );
                continue;
            }

            // 8. `<quoted-block>` subdivision insertion
            let mode = if lower.contains("adding at the end") {
                Some(InsertMode::AddAtEnd)
            } else if (lower.contains("inserting after ") || lower.contains("inserting before "))
                && lower.contains("the following")
            {
                Some(InsertMode::Positional)
            } else if lower.contains("inserting the following") {
                Some(InsertMode::Inline)
            } else {
                None
            };
            if let Some(mode) = mode
                && !bnode.quoted_insertions.is_empty()
            {
                let dep_sec = extract_amended_by_section(&bnode.text).or_else(|| {
                    bnode
                        .parent_id
                        .as_deref()
                        .and_then(|pid| bill.provisions.get(pid))
                        .and_then(|pn| extract_amended_by_section(&pn.text))
                });
                let mentions_title_dep = lower.contains("as amended by title ")
                    || bnode.parent_id.as_deref().is_some_and(|pid| {
                        bill.provisions.get(pid).is_some_and(|pn| {
                            pn.text
                                .to_ascii_lowercase()
                                .contains("as amended by title ")
                        })
                    });
                // If the referenced section exists in this bill AND was scheduled ahead of us,
                // the dependency is resolved and `L005` will run accurately in true execution order!
                let has_unresolved_dependency = mentions_title_dep
                    || dep_sec.as_ref().is_some_and(|dep| {
                        !resolved_deps.contains(&(bill_sec_num.clone(), dep.clone()))
                    });

                push_op(
                    &mut ops,
                    AmendmentOp::InsertSubdivisions {
                        mode,
                        insertions: bnode.quoted_insertions.clone(),
                        has_unresolved_dependency,
                    },
                );
            }
        }
    }

    BillAmendmentPlan {
        ops,
        drafting_typos,
        phasedown_years,
        repeal_apply_years,
    }
}

/// Topologically order top-level bill sections so `"as amended by section <B>"` dependencies
/// execute `<B>` before `<A>`, preserving original document order for all independent sections.
/// Returns `(ordered_section_ids, resolved_pairs)` where `(A_num, B_num)` is in `resolved_pairs`
/// iff `B` exists in `bill` and was scheduled strictly before `A`.
fn schedule_bill_sections(bill: &StatutoryCorpus) -> (Vec<String>, BTreeSet<(String, String)>) {
    let n = bill.section_order.len();
    if n <= 1 {
        return (bill.section_order.clone(), BTreeSet::new());
    }

    let mut sec_num_to_idx: BTreeMap<String, usize> = BTreeMap::new();
    let mut idx_to_num: Vec<String> = Vec::with_capacity(n);
    for (idx, sid) in bill.section_order.iter().enumerate() {
        let num = bill
            .provisions
            .get(sid)
            .map_or_else(String::new, |p| p.num.clone());
        if !num.is_empty() {
            sec_num_to_idx.entry(num.clone()).or_insert(idx);
        }
        idx_to_num.push(num);
    }

    // Collect directed edges `dep_idx -> cur_idx`
    let mut adj: Vec<Vec<usize>> = vec![Vec::new(); n];
    let mut in_deg: Vec<usize> = vec![0; n];
    let mut raw_deps: Vec<(usize, usize)> = Vec::new();
    for (cur_idx, sid) in bill.section_order.iter().enumerate() {
        let subtree = collect_subtree_dfs(bill, sid);
        let mut seen_deps: BTreeSet<usize> = BTreeSet::new();
        for bid in subtree {
            if let Some(node) = bill.provisions.get(&bid)
                && let Some(dep_num) = extract_amended_by_section(&node.text)
                && let Some(&dep_idx) = sec_num_to_idx.get(&dep_num)
                && dep_idx != cur_idx
                && seen_deps.insert(dep_idx)
            {
                adj[dep_idx].push(cur_idx);
                in_deg[cur_idx] += 1;
                raw_deps.push((cur_idx, dep_idx));
            }
        }
    }

    // Fast path: no intra-bill section dependencies
    if raw_deps.is_empty() {
        return (bill.section_order.clone(), BTreeSet::new());
    }

    // Stable Kahn's topological sort using `BTreeSet` (always emits lowest original index ready)
    let mut ready: BTreeSet<usize> = (0..n).filter(|&i| in_deg[i] == 0).collect();
    let mut order_idx: Vec<usize> = Vec::with_capacity(n);
    while let Some(u) = ready.pop_first() {
        order_idx.push(u);
        for &v in &adj[u] {
            in_deg[v] -= 1;
            if in_deg[v] == 0 {
                ready.insert(v);
            }
        }
    }

    // Append any remaining cyclic nodes in original document order
    if order_idx.len() < n {
        let emitted: BTreeSet<usize> = order_idx.iter().copied().collect();
        for i in 0..n {
            if !emitted.contains(&i) {
                order_idx.push(i);
            }
        }
    }

    let mut pos_in_order: Vec<usize> = vec![0; n];
    for (pos, &idx) in order_idx.iter().enumerate() {
        pos_in_order[idx] = pos;
    }

    let mut resolved = BTreeSet::new();
    for (cur_idx, dep_idx) in raw_deps {
        if pos_in_order[dep_idx] < pos_in_order[cur_idx] {
            resolved.insert((idx_to_num[cur_idx].clone(), idx_to_num[dep_idx].clone()));
        }
    }

    let ordered_ids = order_idx
        .into_iter()
        .map(|i| bill.section_order[i].clone())
        .collect();
    (ordered_ids, resolved)
}

fn collect_subtree_dfs(corpus: &StatutoryCorpus, root_id: &str) -> Vec<String> {
    fn visit(corpus: &StatutoryCorpus, id: &str, out: &mut Vec<String>) {
        out.push(id.to_string());
        if let Some(node) = corpus.provisions.get(id) {
            for cid in &node.children {
                visit(corpus, cid, out);
            }
        }
    }
    let mut out = Vec::new();
    visit(corpus, root_id, &mut out);
    out
}

/// Extract the section number referenced by `"as amended by section <N>"` (e.g., `"604(b)"` -> `"604"`).
fn extract_amended_by_section(text: &str) -> Option<String> {
    let lower = text.to_ascii_lowercase();
    let idx = lower.find("as amended by section ")?;
    let rest = text[idx + "as amended by section ".len()..].trim_start();
    let tok = rest
        .split_whitespace()
        .next()?
        .trim_end_matches([',', ';', '.', ')']);
    let sec_num = tok.split('(').next().unwrap_or(tok);
    if sec_num.is_empty() || !sec_num.chars().next().is_some_and(|c| c.is_ascii_digit()) {
        None
    } else {
        Some(sec_num.to_string())
    }
}

/// Return `true` when an `<external-xref>` in a bill cites an uncodified statutory note
/// (e.g., `"Section 8219 of WRDA 2022 (33 U.S.C. 652 note) is amended"`).
fn is_note_xref(text: &str, display_text: &str) -> bool {
    if display_text.is_empty() {
        return false;
    }
    if let Some(pos) = text.find(display_text) {
        let after = text[pos + display_text.len()..].trim_start();
        if after.to_ascii_lowercase().starts_with("note") {
            return true;
        }
    }
    false
}

/// When a bill cites a popular Act subdivision paired with a bare U.S. Code section parenthetical
/// (e.g., `"Section 487(a) of the Higher Education Act of 1965 (20 U.S.C. 1094) is amended"`),
/// append the Act subdivision path `(a)` onto `/us/usc/t20/s1094` if `/us/usc/t20/s1094/a` exists.
fn refine_bare_section_from_act_cite(
    corpus: &StatutoryCorpus,
    target_id: &str,
    bill_text: &str,
    display_text: &str,
) -> String {
    if target_id.bytes().filter(|&b| b == b'/').count() != 4 {
        return target_id.to_string();
    }
    let before_xref = if !display_text.is_empty()
        && let Some(pos) = bill_text.find(display_text)
    {
        &bill_text[..pos]
    } else {
        bill_text
    };
    let lower = before_xref.to_ascii_lowercase();
    let Some(sec_pos) = lower.find("section ") else {
        return target_id.to_string();
    };
    let after_sec = before_xref[sec_pos + "section ".len()..].trim_start();
    let tok = after_sec
        .split_whitespace()
        .next()
        .unwrap_or_default()
        .trim_end_matches([',', ';', '.']);
    let Some(open) = tok.find('(') else {
        return target_id.to_string();
    };
    let mut candidate = target_id.to_string();
    let mut rem = &tok[open..];
    while let Some(after_open) = rem.strip_prefix('(') {
        let Some(close) = after_open.find(')') else {
            break;
        };
        let seg = after_open[..close].trim();
        if !seg.is_empty() && seg.len() <= 5 && seg.chars().all(char::is_alphanumeric) {
            candidate.push('/');
            candidate.push_str(seg);
            rem = &after_open[close + 1..];
        } else {
            break;
        }
    }
    if candidate != target_id && corpus.provisions.contains_key(&candidate) {
        candidate
    } else {
        target_id.to_string()
    }
}

fn refine_target_from_lead(current: &str, text: &str) -> Option<String> {
    let trimmed = text.trim_start();
    let lower = trimmed.to_ascii_lowercase();
    // Handle chapter-level lead-ins (`Chapter 9 of title 31 is amended— (1) in section 902(a)—`)
    // Only apply when `current` is a bare title URI (`/us/usc/t31`), never overriding an active section.
    if !current.contains("/s")
        && let Some(rest) = lower.strip_prefix("in section ")
    {
        let orig_rest = &trimmed["in section ".len()..];
        let sec_len = rest
            .bytes()
            .take_while(|b| b.is_ascii_alphanumeric() || *b == b'-')
            .count();
        if sec_len > 0
            && let Some(title_part) = current
                .strip_prefix("/us/usc/t")
                .and_then(|s| s.split('/').next())
            && !title_part.is_empty()
        {
            let sec_num = &orig_rest[..sec_len];
            let mut out = format!("/us/usc/t{title_part}/s{sec_num}");
            let mut rem = &orig_rest[sec_len..];
            while let Some(after_open) = rem.strip_prefix('(') {
                let Some(close) = after_open.find(')') else {
                    break;
                };
                let seg = after_open[..close].trim();
                if seg.is_empty() || seg.len() > 5 || !seg.chars().all(char::is_alphanumeric) {
                    break;
                }
                out.push('/');
                out.push_str(seg);
                rem = &after_open[close + 1..];
            }
            return Some(out);
        }
    }
    let lead_trimmed = lower.find("is amended, ").map_or(trimmed, |i| {
        trimmed[i + "is amended, ".len()..].trim_start()
    });
    let lead_lower = lead_trimmed.to_ascii_lowercase();
    for (prefix, kind) in [
        ("in subsection (", SubdivisionKind::Subsection),
        ("in paragraph (", SubdivisionKind::Paragraph),
        ("in subparagraph (", SubdivisionKind::Subparagraph),
        ("in clause (", SubdivisionKind::Clause),
    ] {
        if lead_lower.starts_with(prefix) {
            let mut rem = &lead_trimmed[prefix.len() - 1..];
            let mut segs: Vec<&str> = Vec::new();
            while let Some(after_open) = rem.strip_prefix('(') {
                let Some(close) = after_open.find(')') else {
                    break;
                };
                let seg = after_open[..close].trim();
                if seg.is_empty() || seg.len() > 5 || !seg.chars().all(char::is_alphanumeric) {
                    break;
                }
                segs.push(seg);
                rem = &after_open[close + 1..];
            }
            if !segs.is_empty() {
                let base = if kind == SubdivisionKind::Subsection {
                    crate::xml_ingest::section_prefix(current)
                } else {
                    current
                };
                let mut out = base.to_string();
                for seg in segs {
                    out.push('/');
                    out.push_str(seg);
                }
                return Some(out);
            }
        }
    }
    None
}

fn parse_at_end_of_level(text: &str) -> Option<(SubdivisionKind, String)> {
    let lower = text.to_ascii_lowercase();
    for (pat, kind) in [
        ("at the end of subsection (", SubdivisionKind::Subsection),
        ("at the end of paragraph (", SubdivisionKind::Paragraph),
        (
            "at the end of subparagraph (",
            SubdivisionKind::Subparagraph,
        ),
    ] {
        if let Some(idx) = lower.find(pat) {
            let start = idx + pat.len();
            if let Some(close) = text[start..].find(')') {
                let desig = text[start..start + close].trim();
                if !desig.is_empty() {
                    return Some((kind, desig.to_string()));
                }
            }
        }
    }
    None
}

fn parse_strike_subdivisions(text: &str) -> Option<(SubdivisionKind, Vec<String>)> {
    let lower = text.to_ascii_lowercase();
    let idx = lower.find("by striking ")?;
    let rest = &text[idx + "by striking ".len()..];
    let rest_lower = rest.to_ascii_lowercase();
    let mut end = rest.len();
    for stop in [
        " and all that follows",
        " and inserting",
        " and redesignating",
        " and by ",
        ", and inserting",
        ", and by ",
        ";",
        ".",
    ] {
        if let Some(pos) = rest_lower.find(stop) {
            end = end.min(pos);
        }
    }
    let phrase = rest[..end].trim();
    let (kind, nums) = parse_level_and_desig_list(phrase)?;
    if nums.is_empty() {
        None
    } else {
        Some((kind, nums))
    }
}

fn parse_redesignation(text: &str) -> Option<AmendmentOp> {
    let lower = text.to_ascii_lowercase();
    let (idx, prefix_len) = lower
        .find("by redesignating ")
        .map(|i| (i, "by redesignating ".len()))
        .or_else(|| {
            lower
                .find(" and redesignating ")
                .map(|i| (i, " and redesignating ".len()))
        })?;
    let rest = &text[idx + prefix_len..];
    let rest_lower = rest.to_ascii_lowercase();
    let search_from = rest_lower
        .find("designated as ")
        .map_or(0, |p| p + "designated as ".len());
    let rel_as = rest_lower[search_from..].find(" as ")?;
    let as_idx = search_from + rel_as;
    let lhs = &rest[..as_idx];
    let keep_duplicate_source = lhs.to_ascii_lowercase().contains("designated as ");
    let rhs_full = &rest[as_idx + " as ".len()..];
    let rhs_lower = rhs_full.to_ascii_lowercase();
    let mut rhs_end = rhs_full.len();
    for stop in [
        ", respectively",
        " respectively",
        ", and by ",
        ", and inserting",
        " and inserting",
        ", and adding",
        " and adding",
        ", and indenting",
        " and indenting",
        ", and striking",
        " and striking",
        ", and moving",
        ", by ",
        ";",
        ".",
    ] {
        if let Some(pos) = rhs_lower.find(stop) {
            rhs_end = rhs_end.min(pos);
        }
    }
    let rhs = rhs_full[..rhs_end].trim();

    let (from_kind, from_nums) = parse_level_and_desig_list(lhs)?;
    let (to_kind, to_nums) = if rhs.starts_with('(') {
        (from_kind, parse_desig_list_only(rhs, from_kind))
    } else {
        parse_level_and_desig_list(rhs)?
    };
    if from_nums.is_empty() || from_nums.len() != to_nums.len() {
        return None;
    }
    Some(AmendmentOp::Redesignate {
        from_kind,
        from_nums,
        to_kind,
        to_nums,
        keep_duplicate_source,
    })
}

fn parse_level_and_desig_list(phrase: &str) -> Option<(SubdivisionKind, Vec<String>)> {
    let trimmed = phrase.trim();
    let effective = trimmed
        .to_ascii_lowercase()
        .find("designated as ")
        .map_or(trimmed, |pos| &trimmed[pos + "designated as ".len()..]);
    let (level_word, rest) = effective.trim().split_once(char::is_whitespace)?;
    let kind = SubdivisionKind::from_level_word(level_word)?;
    Some((kind, parse_desig_list_only(rest, kind)))
}

fn parse_desig_list_only(rest: &str, kind: SubdivisionKind) -> Vec<String> {
    let mut nums: Vec<String> = Vec::new();
    let mut rem = rest;
    let mut first = true;
    while let Some(open) = rem.find('(') {
        let between = rem[..open].to_ascii_lowercase();
        let is_through = between.contains("through");
        let is_chained = !first && open == 0;
        first = false;
        let after = &rem[open + 1..];
        let Some(close) = after.find(')') else {
            break;
        };
        let d = after[..close].trim();
        if !d.is_empty() && d.len() <= 5 {
            if is_chained && let Some(last) = nums.last_mut() {
                last.push('/');
                last.push_str(d);
            } else if is_through
                && let Some(start) = nums.last().cloned()
                && let Some(expanded) = expand_desig_range(&start, d, kind)
            {
                nums.extend(expanded);
            } else {
                nums.push(d.to_string());
            }
        }
        rem = &after[close + 1..];
    }
    nums
}

fn expand_desig_range(start: &str, end: &str, kind: SubdivisionKind) -> Option<Vec<String>> {
    const ROMAN_LOWER: [&str; 20] = [
        "i", "ii", "iii", "iv", "v", "vi", "vii", "viii", "ix", "x", "xi", "xii", "xiii", "xiv",
        "xv", "xvi", "xvii", "xviii", "xix", "xx",
    ];
    const ROMAN_UPPER: [&str; 20] = [
        "I", "II", "III", "IV", "V", "VI", "VII", "VIII", "IX", "X", "XI", "XII", "XIII", "XIV",
        "XV", "XVI", "XVII", "XVIII", "XIX", "XX",
    ];
    if let (Ok(s), Ok(e)) = (start.parse::<u32>(), end.parse::<u32>())
        && e > s
        && e - s <= 64
    {
        return Some(((s + 1)..=e).map(|n| n.to_string()).collect());
    }
    if (kind == SubdivisionKind::Clause || start.len() > 1 || end.len() > 1)
        && let (Some(si), Some(ei)) = (
            ROMAN_LOWER.iter().position(|&r| r == start),
            ROMAN_LOWER.iter().position(|&r| r == end),
        )
        && ei > si
    {
        return Some(
            ROMAN_LOWER[(si + 1)..=ei]
                .iter()
                .map(|&s| s.to_string())
                .collect(),
        );
    }
    if (kind == SubdivisionKind::Subclause || start.len() > 1 || end.len() > 1)
        && let (Some(si), Some(ei)) = (
            ROMAN_UPPER.iter().position(|&r| r == start),
            ROMAN_UPPER.iter().position(|&r| r == end),
        )
        && ei > si
    {
        return Some(
            ROMAN_UPPER[(si + 1)..=ei]
                .iter()
                .map(|&s| s.to_string())
                .collect(),
        );
    }
    if start.len() == 1 && end.len() == 1 {
        let sb = start.as_bytes()[0];
        let eb = end.as_bytes()[0];
        if ((sb.is_ascii_lowercase() && eb.is_ascii_lowercase())
            || (sb.is_ascii_uppercase() && eb.is_ascii_uppercase()))
            && eb > sb
        {
            return Some(((sb + 1)..=eb).map(|b| (b as char).to_string()).collect());
        }
    }
    None
}

fn parse_inline_initial_designation(text: &str) -> Option<(SubdivisionKind, String)> {
    let lower = text.to_ascii_lowercase();
    // Pattern A: `"by designating ... as <level> (<num>)"`
    if let Some(idx) = lower.find("by designating ") {
        let rest = &text[idx + "by designating ".len()..];
        let rest_lower = rest.to_ascii_lowercase();
        if let Some(as_idx) = rest_lower.find(" as ") {
            let rhs = &rest[as_idx + " as ".len()..];
            if let Some((kind, nums)) = parse_level_and_desig_list(rhs)
                && nums.len() == 1
                && let Some(first) = nums.into_iter().next()
            {
                return Some((kind, first));
            }
        }
    }
    // Pattern B: `"by inserting \"(1)"` / `"and inserting (1)"` (splitting unnumbered prose into `(1)` + `(2)`)
    for marker in ["and inserting ", "by inserting "] {
        if let Some(idx) = lower.find(marker) {
            let after = text[idx + marker.len()..]
                .trim_start()
                .trim_start_matches(['"', '\u{201C}', '\'']);
            if after.starts_with("(1)") {
                return Some((SubdivisionKind::Paragraph, "1".to_string()));
            }
        }
    }
    None
}

fn parse_matter_following(text: &str) -> Option<(SubdivisionKind, String)> {
    let lower = text.to_ascii_lowercase();
    for (pat, kind) in [
        (
            "the matter following subsection (",
            SubdivisionKind::Subsection,
        ),
        (
            "the matter following paragraph (",
            SubdivisionKind::Paragraph,
        ),
        (
            "the matter following subparagraph (",
            SubdivisionKind::Subparagraph,
        ),
        ("the matter following clause (", SubdivisionKind::Clause),
    ] {
        if let Some(idx) = lower.find(pat) {
            let start = idx + pat.len();
            if let Some(close) = text[start..].find(')') {
                let desig = text[start..start + close].trim();
                if !desig.is_empty() {
                    return Some((kind, desig.to_string()));
                }
            }
        }
    }
    None
}

fn extract_through_phrases(text: &str) -> Option<(String, String)> {
    let lower = text.to_ascii_lowercase();
    let s = lower.find("by striking ")?;
    let rest = &text[s + "by striking ".len()..];
    let rest_lower = rest.to_ascii_lowercase();
    let mid = rest_lower.find(" and all that follows through ")?;
    let start_phrase = rest[..mid]
        .trim()
        .trim_matches(['"', '\u{201c}', '\u{201d}'])
        .trim()
        .to_string();
    let after_through = &rest[mid + " and all that follows through ".len()..];
    let after_lower = after_through.to_ascii_lowercase();
    let end_raw = after_lower
        .find(" and inserting ")
        .map_or(after_through, |idx| &after_through[..idx]);
    let end_phrase = end_raw
        .trim()
        .trim_end_matches([';', '.'])
        .trim()
        .trim_matches(['"', '\u{201c}', '\u{201d}'])
        .trim()
        .to_string();
    if start_phrase.is_empty() || end_phrase.is_empty() {
        None
    } else {
        Some((start_phrase, end_phrase))
    }
}

fn parse_conforming_ref_rewrite(bill_text: &str) -> Option<(String, String)> {
    let lower = bill_text.to_ascii_lowercase();
    let s = lower.find("by striking ")?;
    let rest = &bill_text[s + "by striking ".len()..];
    let ins_idx = rest.to_ascii_lowercase().find(" and inserting ")?;
    let old_tok = rest[..ins_idx]
        .trim()
        .trim_matches(['"', '\u{201c}', '\u{201d}'])
        .trim();
    let new_tok = rest[ins_idx + " and inserting ".len()..]
        .trim()
        .trim_end_matches([';', '.'])
        .trim()
        .trim_matches(['"', '\u{201c}', '\u{201d}'])
        .trim();

    if old_tok.len() > 48
        || new_tok.len() > 48
        || old_tok.split_whitespace().count() > 6
        || new_tok.split_whitespace().count() > 6
        || old_tok.to_ascii_lowercase().contains(" through ")
        || new_tok.to_ascii_lowercase().contains(" through ")
    {
        return None;
    }
    let old_suffix = paren_cite_to_path_suffix(old_tok);
    let new_suffix = paren_cite_to_path_suffix(new_tok);
    if old_suffix.is_empty() || new_suffix.is_empty() {
        None
    } else {
        Some((old_suffix, new_suffix))
    }
}

fn paren_cite_to_path_suffix(tok: &str) -> String {
    let trimmed = tok.trim();
    let inner = if trimmed.starts_with('(') && trimmed.ends_with(')') && trimmed.contains(' ') {
        &trimmed[1..trimmed.len() - 1]
    } else {
        trimmed
    };
    let Some(first_open) = inner.find('(') else {
        return String::new();
    };
    let mut suffix = String::new();
    let mut rem = &inner[first_open..];
    while let Some(after) = rem.strip_prefix('(') {
        let Some(close) = after.find(')') else {
            break;
        };
        let seg = after[..close].trim();
        if seg.is_empty() || seg.len() > 5 || !seg.chars().all(char::is_alphanumeric) {
            break;
        }
        suffix.push('/');
        suffix.push_str(seg);
        rem = &after[close + 1..];
    }
    suffix
}

fn extract_temporal_clauses(
    node: &ProvisionNode,
    phasedown_years: &mut Vec<(String, i32, String)>,
    repeal_apply_years: &mut Vec<(String, i32, i32)>,
) {
    let lower = node.text.to_ascii_lowercase();
    if let Some(idx) = lower.find("calendar year ")
        && let Some(yr) = parse_leading_year(&node.text[idx + "calendar year ".len()..])
        && (lower.contains("substitute") || lower.contains("waiting period"))
    {
        phasedown_years.push((node.id.clone(), yr, node.text.clone()));
    }
    if let Some(eff_idx) = lower.find("take effect on january 1, ")
        && let Some(eff_yr) =
            parse_leading_year(&node.text[eff_idx + "take effect on january 1, ".len()..])
        && let Some(app_idx) = lower.find("filed on or after january 1, ")
        && let Some(app_yr) =
            parse_leading_year(&node.text[app_idx + "filed on or after january 1, ".len()..])
    {
        repeal_apply_years.push((node.id.clone(), eff_yr, app_yr));
    }
}

fn parse_leading_year(s: &str) -> Option<i32> {
    let digits: String = s.chars().take_while(char::is_ascii_digit).collect();
    if digits.len() == 4 {
        digits.parse::<i32>().ok()
    } else {
        None
    }
}
