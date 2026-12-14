//! Pure structural patch executor applying a parsed [`BillAmendmentPlan`] to a [`StatutoryCorpus`].
//!
//! Operates exclusively on typed [`AmendmentOp`] instructions produced by [`super::amendment_ir`]
//! with zero English prose parsing inside tree-mutation logic.

use super::amendment_ir::{AmendmentOp, InsertMode, parse_bill_amendments_with_crosswalk};
use super::crosswalk::ActCrosswalk;
use super::index::{CfrBackref, CrossTitleBackref};
use super::{
    BaselineKey, CfrImpact, LintBasis, LintFinding, LintKind, LintReport, LintSeverity,
    RamseyerContext, baseline_finding_keys, lint_corpus, push_finding,
};
use crate::xml_ingest::{
    CfrUscEdgeKind, CrossRefKind, ProvisionNode, ProvisionStatus, StatutoryCorpus, SubdivisionKind,
};
use std::collections::{BTreeMap, BTreeSet};

/// Apply a pending Congress.gov Bill XML corpus structurally against a base US Code/eCFR
/// [`StatutoryCorpus`] and lint both the bill's instructions and the resulting amended corpus.
///
/// Catches dangling internal references after strikes (`L001`), duplicate designations (`L004`),
/// designation gaps (`L005`), wrong subdivision level words (`L006`), orphaned `"matter following"`
/// edits (`L007`), drafting typos (`L008`), silent external cross-reference redirections (`L010`),
/// and phase-down/effective-date temporal overlaps (`L011`).
pub fn lint_bill_against_corpus(base: &StatutoryCorpus, bill: &StatutoryCorpus) -> LintReport {
    let baseline_keys = baseline_finding_keys(&lint_corpus(base));
    lint_bill_against_corpus_with_baseline(base, bill, &baseline_keys)
}

/// Like [`lint_bill_against_corpus`], but accepts precomputed [`BaselineKey`]s for `base` so
/// batch sweeps over many bills against the same U.S. Code title avoid re-running baseline lint.
pub fn lint_bill_against_corpus_with_baseline(
    base: &StatutoryCorpus,
    bill: &StatutoryCorpus,
    baseline_keys: &BTreeSet<BaselineKey>,
) -> LintReport {
    let cw = ActCrosswalk::builtin_federal();
    lint_bill_against_corpus_with_crosswalk(base, bill, baseline_keys, &cw)
}

/// Like [`lint_bill_against_corpus_with_baseline`], using a caller-supplied [`ActCrosswalk`].
pub fn lint_bill_against_corpus_with_crosswalk(
    base: &StatutoryCorpus,
    bill: &StatutoryCorpus,
    baseline_keys: &BTreeSet<BaselineKey>,
    crosswalk: &ActCrosswalk,
) -> LintReport {
    lint_bill_against_corpus_with_backrefs(base, bill, baseline_keys, crosswalk, None)
}

/// Like [`lint_bill_against_corpus_with_crosswalk`], also checking cross-title reverse citations.
///
/// When `cross_title_backrefs` (`backrefs.jidx.json`) is provided, silent redirections (`L010`)
/// are caught across **all 58 U.S. Code titles**—even titles the bill never directly amends.
pub fn lint_bill_against_corpus_with_backrefs(
    base: &StatutoryCorpus,
    bill: &StatutoryCorpus,
    baseline_keys: &BTreeSet<BaselineKey>,
    crosswalk: &ActCrosswalk,
    cross_title_backrefs: Option<&BTreeMap<String, Vec<CrossTitleBackref>>>,
) -> LintReport {
    lint_bill_against_corpus_full(
        base,
        bill,
        baseline_keys,
        crosswalk,
        cross_title_backrefs,
        None,
    )
}

/// Full 3-layer bill linter (`Bills` → `U.S. Code` → `eCFR`).
///
/// Checks intra-title & cross-title `U.S. Code` backrefs (`backrefs.jidx.json`) AND downstream
/// `eCFR` regulatory authority/citation backrefs (`ecfr_backrefs.jidx.json`), reporting both
/// direct `L010` redirections inside live regulations and downstream `CfrImpact` alerts.
pub fn lint_bill_against_corpus_full(
    base: &StatutoryCorpus,
    bill: &StatutoryCorpus,
    baseline_keys: &BTreeSet<BaselineKey>,
    crosswalk: &ActCrosswalk,
    cross_title_backrefs: Option<&BTreeMap<String, Vec<CrossTitleBackref>>>,
    ecfr_backrefs: Option<&BTreeMap<String, Vec<CfrBackref>>>,
) -> LintReport {
    let plan = parse_bill_amendments_with_crosswalk(base, bill, crosswalk);

    let mut patched = base.clone();
    let mut bill_findings = plan.drafting_typos;
    let mut amendments_applied = 0usize;

    let mut struck_ids: BTreeSet<String> = BTreeSet::new();
    let mut redesignated_away: BTreeMap<String, String> = BTreeMap::new();
    let mut rebound_ids: BTreeMap<String, (String, String)> = BTreeMap::new();
    let mut conforming_updated_sites: BTreeSet<String> = BTreeSet::new();
    let mut pending_gap_checks: Vec<(String, String, SubdivisionKind, u32, String)> = Vec::new();
    let mut amended_usc_targets: BTreeSet<String> = BTreeSet::new();

    for parsed in &plan.ops {
        let target_id = &parsed.target_id;
        if target_id.starts_with("/us/usc/") {
            amended_usc_targets.insert(target_id.clone());
            amended_usc_targets.insert(crate::xml_ingest::section_prefix(target_id).to_string());
        }
        match &parsed.op {
            AmendmentOp::ConformingRefRewrite {
                old_suffix,
                new_suffix,
            } => {
                let parent_sec = crate::xml_ingest::section_prefix(target_id).to_string();
                conforming_updated_sites.insert(target_id.clone());
                conforming_updated_sites.insert(parent_sec);
                if !old_suffix.is_empty() && !new_suffix.is_empty() {
                    rewrite_cross_ref_suffixes(&mut patched, target_id, old_suffix, new_suffix);
                }
            }
            AmendmentOp::CheckAtEndOfLevel { level, desig } => {
                amendments_applied += 1;
                if let Some(tnode) = patched.provisions.get(target_id) {
                    let has_level = tnode
                        .child_designations
                        .iter()
                        .any(|(k, n, _)| k == level && n == desig);
                    if !has_level {
                        push_finding(
                            &mut bill_findings,
                            LintFinding {
                                kind: LintKind::WrongLevelWord,
                                code: LintKind::WrongLevelWord.code().to_string(),
                                severity: LintSeverity::Error,
                                basis: LintBasis::StructuralProof,
                                site: parsed.site.clone(),
                                target: Some(target_id.clone()),
                                message: format!(
                                    "bill amends `{} ({desig})` of `{target_id}`, which has no `{}` subdivisions ({} total children)",
                                    level.level_word(),
                                    level.level_word(),
                                    tnode.children.len()
                                ),
                                suggestion: Some(format!(
                                    "amend the prose sentence of `{target_id}` directly rather than referencing non-existent `{} ({desig})`",
                                    level.level_word()
                                )),
                                ramseyer: None,
                            },
                        );
                    }
                }
            }
            AmendmentOp::SpanStrike {
                start_phrase,
                end_phrase,
            } => {
                if let Some(tnode) = patched.provisions.get(target_id).cloned()
                    && !tnode.children.is_empty()
                {
                    let start_clean = start_phrase
                        .trim_start_matches(|c: char| {
                            c == '(' || c == ')' || c.is_ascii_alphanumeric() || c.is_whitespace()
                        })
                        .trim();
                    let matches_start = tnode.text.contains(start_phrase.as_str())
                        || (!start_clean.is_empty() && tnode.text.contains(start_clean));
                    if matches_start {
                        let last_leaf_hit = tnode.children.iter().rposition(|cid| {
                            patched.provisions.get(cid).is_some_and(|cn| {
                                cn.children.is_empty() && cn.text.contains(end_phrase.as_str())
                            })
                        });
                        if let Some(hit_idx) = last_leaf_hit {
                            amendments_applied += 1;
                            let victims: Vec<String> = tnode.children[..=hit_idx].to_vec();
                            if let Some(mut_node) = patched.provisions.get_mut(target_id) {
                                mut_node.children.retain(|c| !victims.contains(c));
                                mut_node
                                    .child_designations
                                    .retain(|(_, _, id)| !victims.contains(id));
                            }
                            for v in victims {
                                remove_subtree(&mut patched, &v, &mut struck_ids);
                            }
                        } else if let Some(hit_idx) = tnode.children.iter().rposition(|cid| {
                            patched
                                .provisions
                                .get(cid)
                                .is_some_and(|cn| cn.text.contains(end_phrase.as_str()))
                        }) && hit_idx > 0
                        {
                            amendments_applied += 1;
                            let victims: Vec<String> = tnode.children[..hit_idx].to_vec();
                            if let Some(mut_node) = patched.provisions.get_mut(target_id) {
                                mut_node.children.retain(|c| !victims.contains(c));
                                mut_node
                                    .child_designations
                                    .retain(|(_, _, id)| !victims.contains(id));
                            }
                            for v in victims {
                                remove_subtree(&mut patched, &v, &mut struck_ids);
                            }
                        } else if tnode.continuation_text.contains(end_phrase.as_str())
                            || tnode.text.contains(end_phrase.as_str())
                        {
                            // Span strike ends at the parent's mid-node `<continuation>` phrase
                            // (e.g., 5 U.S.C. § 4301(1) `"but does not include—"` separating
                            // subparagraphs `(A)`, `(B)` from clauses `(i)`, `(ii)`, `(iii)`).
                            if let Some((first_kind, _, _)) = tnode.child_designations.first() {
                                let split_idx = tnode
                                    .child_designations
                                    .iter()
                                    .position(|(k, _, _)| k != first_kind)
                                    .unwrap_or(0);
                                if split_idx > 0 {
                                    amendments_applied += 1;
                                    let victims: Vec<String> = tnode.child_designations
                                        [..split_idx]
                                        .iter()
                                        .map(|(_, _, id)| id.clone())
                                        .collect();
                                    if let Some(mut_node) = patched.provisions.get_mut(target_id) {
                                        mut_node.children.retain(|c| !victims.contains(c));
                                        mut_node
                                            .child_designations
                                            .retain(|(_, _, id)| !victims.contains(id));
                                    }
                                    for v in victims {
                                        remove_subtree(&mut patched, &v, &mut struck_ids);
                                    }
                                }
                            }
                        }
                    }
                }
            }
            AmendmentOp::StrikeRelativeInternal => {
                if let Some(mut_node) = patched.provisions.get_mut(target_id) {
                    amendments_applied += 1;
                    mut_node
                        .cross_refs
                        .retain(|r| r.kind != CrossRefKind::RelativeInternal);
                }
            }
            AmendmentOp::StrikeSubdivisions { level, desigs } => {
                amendments_applied += 1;
                for desig in desigs {
                    let victim_id = format!("{target_id}/{desig}");
                    if patched.provisions.contains_key(&victim_id) {
                        let direct_parent = victim_id
                            .rsplit_once('/')
                            .map_or(target_id.as_str(), |(p, _)| p);
                        let leaf_desig = desig.rsplit('/').next().unwrap_or(desig);
                        if let Some(parent) = patched.provisions.get_mut(direct_parent) {
                            parent.children.retain(|c| c != &victim_id);
                            parent.child_designations.retain(|(k, n, id)| {
                                !(id == &victim_id
                                    && (desig.contains('/') || (k == level && n == leaf_desig)))
                            });
                        }
                        remove_subtree(&mut patched, &victim_id, &mut struck_ids);
                    }
                }
            }
            AmendmentOp::Redesignate {
                from_kind,
                from_nums,
                to_kind,
                to_nums,
                keep_duplicate_source,
            } => {
                amendments_applied += 1;
                apply_redesignation(
                    &mut patched,
                    target_id,
                    RedesignateParams {
                        from_kind: *from_kind,
                        from_nums,
                        to_kind: *to_kind,
                        to_nums,
                        keep_duplicate_source: *keep_duplicate_source,
                    },
                    &struck_ids,
                    &mut redesignated_away,
                    &mut rebound_ids,
                );
            }
            AmendmentOp::CheckMatterFollowing { level, desig } => {
                amendments_applied += 1;
                let has_matter = patched.provisions.get(target_id).is_some_and(|tnode| {
                    let has_child = tnode
                        .child_designations
                        .iter()
                        .any(|(k, n, _)| k == level && n == desig);
                    has_child && !tnode.continuation_text.trim().is_empty()
                });
                if !has_matter {
                    push_finding(
                        &mut bill_findings,
                        LintFinding {
                            kind: LintKind::OrphanedMatterReference,
                            code: LintKind::OrphanedMatterReference.code().to_string(),
                            severity: LintSeverity::Error,
                            basis: LintBasis::StructuralProof,
                            site: parsed.site.clone(),
                            target: Some(target_id.clone()),
                            message: format!(
                                "bill edits `the matter following {} ({desig})` under `{target_id}`, which has no continuation prose after redesignation",
                                level.level_word()
                            ),
                            suggestion: Some(format!(
                                "target the parent provision holding the continuation prose (e.g., `following paragraph (2)` under `{}`)",
                                patched
                                    .provisions
                                    .get(target_id)
                                    .and_then(|n| n.parent_id.as_deref())
                                    .unwrap_or(target_id)
                            )),
                            ramseyer: None,
                        },
                    );
                }
            }
            AmendmentOp::ReplaceSubtree { insertions } => {
                if let Some(old_node) = patched.provisions.get(target_id).cloned() {
                    amendments_applied += 1;
                    let old_children = old_node.children.clone();
                    if let Some(mut_node) = patched.provisions.get_mut(target_id) {
                        mut_node.children.clear();
                        mut_node.child_designations.clear();
                        mut_node.cross_refs.clear();
                    }
                    let mut ignored_struck = BTreeSet::new();
                    for cid in old_children {
                        remove_subtree(&mut patched, &cid, &mut ignored_struck);
                    }
                    let parent_sec = crate::xml_ingest::section_prefix(target_id).to_string();
                    conforming_updated_sites.insert(target_id.clone());
                    conforming_updated_sites.insert(parent_sec);

                    for ins in insertions {
                        if ins.kind == old_node.kind && ins.num == old_node.num {
                            // Quoted block rewrites `target_id` itself; install its direct children.
                            for (ckind, cnum) in &ins.children {
                                let cid = format!("{target_id}/{cnum}");
                                if let Some(tnode) = patched.provisions.get_mut(target_id) {
                                    if !tnode.children.contains(&cid) {
                                        tnode.children.push(cid.clone());
                                    }
                                    tnode.child_designations.push((
                                        *ckind,
                                        cnum.clone(),
                                        cid.clone(),
                                    ));
                                }
                                patched.provisions.insert(
                                    cid.clone(),
                                    ProvisionNode {
                                        id: cid,
                                        parent_id: Some(target_id.clone()),
                                        kind: *ckind,
                                        num: cnum.clone(),
                                        heading: None,
                                        status: ProvisionStatus::InForce,
                                        text: String::new(),
                                        continuation_text: String::new(),
                                        children: Vec::new(),
                                        child_designations: Vec::new(),
                                        cross_refs: Vec::new(),
                                        quoted_insertions: Vec::new(),
                                        source_file: parsed.source_file.clone(),
                                    },
                                );
                            }
                        } else {
                            let new_id = format!("{target_id}/{}", ins.num);
                            let mut child_ids = Vec::new();
                            let mut child_desigs = Vec::new();
                            for (ckind, cnum) in &ins.children {
                                let cid = format!("{new_id}/{cnum}");
                                child_ids.push(cid.clone());
                                child_desigs.push((*ckind, cnum.clone(), cid.clone()));
                                patched.provisions.insert(
                                    cid.clone(),
                                    ProvisionNode {
                                        id: cid,
                                        parent_id: Some(new_id.clone()),
                                        kind: *ckind,
                                        num: cnum.clone(),
                                        heading: None,
                                        status: ProvisionStatus::InForce,
                                        text: String::new(),
                                        continuation_text: String::new(),
                                        children: Vec::new(),
                                        child_designations: Vec::new(),
                                        cross_refs: Vec::new(),
                                        quoted_insertions: Vec::new(),
                                        source_file: parsed.source_file.clone(),
                                    },
                                );
                            }
                            if let Some(tnode) = patched.provisions.get_mut(target_id) {
                                if !tnode.children.contains(&new_id) {
                                    tnode.children.push(new_id.clone());
                                }
                                tnode.child_designations.push((
                                    ins.kind,
                                    ins.num.clone(),
                                    new_id.clone(),
                                ));
                            }
                            patched.provisions.insert(
                                new_id.clone(),
                                ProvisionNode {
                                    id: new_id,
                                    parent_id: Some(target_id.clone()),
                                    kind: ins.kind,
                                    num: ins.num.clone(),
                                    heading: ins.heading.clone(),
                                    status: ProvisionStatus::InForce,
                                    text: ins.text.clone(),
                                    continuation_text: String::new(),
                                    children: child_ids,
                                    child_designations: child_desigs,
                                    cross_refs: Vec::new(),
                                    quoted_insertions: Vec::new(),
                                    source_file: parsed.source_file.clone(),
                                },
                            );
                        }
                    }
                }
            }
            AmendmentOp::InsertSubdivisions {
                mode,
                insertions,
                has_unresolved_dependency,
            } => {
                let target_is_section = patched
                    .provisions
                    .get(target_id)
                    .is_some_and(|n| n.kind == SubdivisionKind::Section);
                let is_add_at_end = *mode == InsertMode::AddAtEnd;
                for ins in insertions {
                    if ins.kind == SubdivisionKind::Section && target_is_section {
                        continue;
                    }
                    amendments_applied += 1;
                    // Handle `<quoted-block>` self-wrappers that re-emit the target's own header
                    // (e.g., amending `subsection (a)` by inserting `<subsection>(a)<paragraph>(1)...`):
                    // unwrap and attach the nested children directly under `target_id`.
                    if matches!(mode, InsertMode::Inline)
                        && !ins.children.is_empty()
                        && patched
                            .provisions
                            .get(target_id)
                            .is_some_and(|tn| tn.kind == ins.kind && tn.num == ins.num)
                    {
                        for (ckind, cnum) in &ins.children {
                            let cid = format!("{target_id}/{cnum}");
                            if let Some(tnode) = patched.provisions.get_mut(target_id) {
                                if !tnode.children.contains(&cid) {
                                    tnode.children.push(cid.clone());
                                }
                                if !tnode
                                    .child_designations
                                    .iter()
                                    .any(|(k, n, _)| *k == *ckind && n == cnum)
                                {
                                    tnode.child_designations.push((
                                        *ckind,
                                        cnum.clone(),
                                        cid.clone(),
                                    ));
                                }
                            }
                            patched.provisions.entry(cid.clone()).or_insert_with(|| {
                                ProvisionNode {
                                    id: cid,
                                    parent_id: Some(target_id.clone()),
                                    kind: *ckind,
                                    num: cnum.clone(),
                                    heading: None,
                                    status: ProvisionStatus::InForce,
                                    text: String::new(),
                                    continuation_text: String::new(),
                                    children: Vec::new(),
                                    child_designations: Vec::new(),
                                    cross_refs: Vec::new(),
                                    quoted_insertions: Vec::new(),
                                    source_file: parsed.source_file.clone(),
                                }
                            });
                        }
                        continue;
                    }
                    let new_id = format!("{target_id}/{}", ins.num);
                    let already_enacted = patched.provisions.get(&new_id).is_some_and(|existing| {
                        existing.status.is_in_force()
                            && insertion_matches_existing_node(existing, ins)
                    });
                    if already_enacted {
                        continue;
                    }
                    if is_add_at_end && let Some(tnode) = patched.provisions.get(target_id) {
                        let existing_active = patched
                            .provisions
                            .get(&new_id)
                            .is_some_and(|n| n.status.is_in_force());
                        let dup = tnode.child_designations.iter().any(|(k, n, cid)| {
                            *k == ins.kind
                                && n == &ins.num
                                && patched
                                    .provisions
                                    .get(cid)
                                    .is_none_or(|cn| cn.status.is_in_force())
                        });
                        if dup || existing_active {
                            let before_desc = patched.provisions.get(&new_id).map_or_else(
                                || format!("existing `{new_id}`"),
                                format_node_summary,
                            );
                            let after_desc = format_insertion_summary(ins);
                            push_finding(
                                &mut bill_findings,
                                LintFinding {
                                    kind: LintKind::DuplicateDesignation,
                                    code: LintKind::DuplicateDesignation.code().to_string(),
                                    severity: LintSeverity::Error,
                                    basis: LintBasis::StructuralProof,
                                    site: parsed.site.clone(),
                                    target: Some(new_id.clone()),
                                    message: format!(
                                        "bill adds new {} `({})` to `{target_id}`, which already contains `{new_id}`",
                                        ins.kind.level_word(),
                                        ins.num
                                    ),
                                    suggestion: Some(format!(
                                        "use the next unused {} designation after existing children of `{target_id}`",
                                        ins.kind.level_word()
                                    )),
                                    ramseyer: Some(RamseyerContext {
                                        provision: new_id.clone(),
                                        before: before_desc,
                                        after: after_desc,
                                    }),
                                },
                            );
                        }

                        if !*has_unresolved_dependency && let Ok(added_n) = ins.num.parse::<u32>() {
                            let direct_max = tnode
                                .child_designations
                                .iter()
                                .filter(|(k, _, _)| *k == ins.kind)
                                .filter_map(|(_, n, _)| n.parse::<u32>().ok())
                                .max()
                                .unwrap_or(0);
                            let single_wrapper_max = if direct_max == 0 && tnode.children.len() == 1
                            {
                                patched
                                    .provisions
                                    .get(&tnode.children[0])
                                    .and_then(|only_child| {
                                        only_child
                                            .child_designations
                                            .iter()
                                            .filter(|(k, _, _)| *k == ins.kind)
                                            .filter_map(|(_, n, _)| n.parse::<u32>().ok())
                                            .max()
                                    })
                                    .unwrap_or(0)
                            } else {
                                0
                            };
                            let existing_max = direct_max.max(single_wrapper_max);
                            if added_n > existing_max + 1 {
                                // Defer `L005` emission until all bill ops finish so later sections
                                // inserting the intermediate number (e.g., H.R. 6047 adding `(9)` in
                                // § 5 and `(8)` in § 6) do not produce false gap errors.
                                pending_gap_checks.push((
                                    parsed.site.clone(),
                                    target_id.clone(),
                                    ins.kind,
                                    added_n,
                                    new_id.clone(),
                                ));
                            }
                        }
                    }

                    if matches!(mode, InsertMode::Positional | InsertMode::Inline)
                        && let Some(moved_to) = redesignated_away.get(&new_id)
                    {
                        rebound_ids.entry(new_id.clone()).or_insert_with(|| {
                            (
                                format!("redesignated to `{moved_to}`"),
                                format!("newly inserted {} `({})`", ins.kind.level_word(), ins.num),
                            )
                        });
                    }

                    if is_add_at_end || !patched.provisions.contains_key(&new_id) {
                        let mut child_ids = Vec::new();
                        let mut child_desigs = Vec::new();
                        let mut child_nodes = Vec::new();
                        for (ckind, cnum) in &ins.children {
                            let cid = format!("{new_id}/{cnum}");
                            child_ids.push(cid.clone());
                            child_desigs.push((*ckind, cnum.clone(), cid.clone()));
                            child_nodes.push((
                                cid.clone(),
                                ProvisionNode {
                                    id: cid,
                                    parent_id: Some(new_id.clone()),
                                    kind: *ckind,
                                    num: cnum.clone(),
                                    heading: None,
                                    status: ProvisionStatus::InForce,
                                    text: String::new(),
                                    continuation_text: String::new(),
                                    children: Vec::new(),
                                    child_designations: Vec::new(),
                                    cross_refs: Vec::new(),
                                    quoted_insertions: Vec::new(),
                                    source_file: parsed.source_file.clone(),
                                },
                            ));
                        }
                        let new_node = ProvisionNode {
                            id: new_id.clone(),
                            parent_id: Some(target_id.clone()),
                            kind: ins.kind,
                            num: ins.num.clone(),
                            heading: ins.heading.clone(),
                            status: ProvisionStatus::InForce,
                            text: ins.text.clone(),
                            continuation_text: String::new(),
                            children: child_ids,
                            child_designations: child_desigs,
                            cross_refs: Vec::new(),
                            quoted_insertions: Vec::new(),
                            source_file: parsed.source_file.clone(),
                        };
                        if let Some(tnode) = patched.provisions.get_mut(target_id) {
                            if !tnode.children.contains(&new_id) {
                                tnode.children.push(new_id.clone());
                            }
                            if is_add_at_end
                                || !tnode
                                    .child_designations
                                    .iter()
                                    .any(|(k, n, _)| *k == ins.kind && n == &ins.num)
                            {
                                tnode.child_designations.push((
                                    ins.kind,
                                    ins.num.clone(),
                                    new_id.clone(),
                                ));
                            }
                        }
                        patched.provisions.entry(new_id).or_insert(new_node);
                        for (cid, cnode) in child_nodes {
                            patched.provisions.entry(cid).or_insert(cnode);
                        }
                    }
                }
            }
        }
    }

    // Finalize deferred `L005` designation-gap checks against the post-bill patched state
    for (site, target_id, ins_kind, added_n, new_id) in pending_gap_checks {
        if let Some(tnode) = patched.provisions.get(&target_id) {
            let max_below = tnode
                .child_designations
                .iter()
                .filter(|(k, _, _)| *k == ins_kind)
                .filter_map(|(_, n, _)| n.parse::<u32>().ok())
                .filter(|&n| n < added_n)
                .max()
                .unwrap_or(0);
            if added_n > max_below + 1 {
                push_finding(
                    &mut bill_findings,
                    LintFinding {
                        kind: LintKind::DesignationGap,
                        code: LintKind::DesignationGap.code().to_string(),
                        severity: LintSeverity::Error,
                        basis: LintBasis::StructuralProof,
                        site,
                        target: Some(new_id),
                        message: format!(
                            "bill adds {} `({added_n})` to `{target_id}`, skipping from highest existing {} `({max_below})`",
                            ins_kind.level_word(),
                            ins_kind.level_word()
                        ),
                        suggestion: Some(format!(
                            "insert inline wording or designate as `({})` matching `{target_id}`'s actual structure",
                            max_below + 1
                        )),
                        ramseyer: None,
                    },
                );
            }
        }
    }

    // Check for silent external cross-reference redirection on rebound IDs (`L010`)
    for node in patched.provisions.values() {
        if !node.status.is_in_force() {
            continue;
        }
        let node_sec = crate::xml_ingest::section_prefix(&node.id);
        for xref in &node.cross_refs {
            if xref.kind == CrossRefKind::ExplicitHref
                && let Some((old_desc, moved_from)) = rebound_ids.get(&xref.target_id)
            {
                let updated = conforming_updated_sites.contains(&node.id)
                    || conforming_updated_sites.contains(node_sec);
                let message = if old_desc.starts_with("redesignated to ") {
                    format!(
                        "un-updated citation `{}` in `{}` is silently redirected: `{}` was {old_desc} and replaced by {moved_from}",
                        xref.display_text, node.id, xref.target_id
                    )
                } else {
                    format!(
                        "un-updated citation `{}` in `{}` is silently redirected: `{}` ({old_desc}) was struck and reassigned from `{moved_from}`",
                        xref.display_text, node.id, xref.target_id
                    )
                };
                if !updated {
                    let old_target = base
                        .provisions
                        .get(&xref.target_id)
                        .map_or_else(|| old_desc.clone(), format_node_summary);
                    let new_target = patched
                        .provisions
                        .get(&xref.target_id)
                        .map_or_else(|| moved_from.clone(), format_node_summary);
                    let ref_excerpt = summarize_excerpt(&node.text, 160);
                    push_finding(
                        &mut bill_findings,
                        LintFinding {
                            kind: LintKind::SilentCrossReferenceRedirect,
                            code: LintKind::SilentCrossReferenceRedirect.code().to_string(),
                            severity: LintSeverity::Error,
                            basis: LintBasis::StructuralProof,
                            site: node.id.clone(),
                            target: Some(xref.target_id.clone()),
                            message,
                            suggestion: Some(format!(
                                "add a conforming amendment updating `{}` (e.g., citing `{}` at its new designation)",
                                node.id, xref.display_text
                            )),
                            ramseyer: Some(RamseyerContext {
                                provision: format!(
                                    "{} cites `{}` (\"{ref_excerpt}\")",
                                    node.id, xref.display_text
                                ),
                                before: format!("{} -> {old_target}", xref.target_id),
                                after: format!("{} -> {new_target}", xref.target_id),
                            }),
                        },
                    );
                }
            }
        }
    }

    // Check full-Code cross-title reverse citations (`backrefs.jidx.json`) for silent redirections
    // in foreign titles the bill never directly touched (e.g., 39 U.S.C. § 1003(b) -> 5 U.S.C. § 401(1))
    if let Some(backrefs) = cross_title_backrefs {
        for (rebound_target, (old_desc, moved_from)) in &rebound_ids {
            let Some(citers) = backrefs.get(rebound_target) else {
                continue;
            };
            let old_target = base
                .provisions
                .get(rebound_target)
                .map_or_else(|| old_desc.clone(), format_node_summary);
            let new_target = patched
                .provisions
                .get(rebound_target)
                .map_or_else(|| moved_from.clone(), format_node_summary);
            for citer in citers {
                if patched.provisions.contains_key(&citer.s) {
                    continue;
                }
                let citer_sec = crate::xml_ingest::section_prefix(&citer.s);
                if conforming_updated_sites.contains(&citer.s)
                    || conforming_updated_sites.contains(citer_sec)
                {
                    continue;
                }
                let message = if old_desc.starts_with("redesignated to ") {
                    format!(
                        "un-updated cross-title citation `{}` in `{}` is silently redirected: `{rebound_target}` was {old_desc} and replaced by {moved_from}",
                        citer.d, citer.s
                    )
                } else {
                    format!(
                        "un-updated cross-title citation `{}` in `{}` is silently redirected: `{rebound_target}` ({old_desc}) was struck and reassigned from `{moved_from}`",
                        citer.d, citer.s
                    )
                };
                let ref_excerpt = summarize_excerpt(&citer.sn, 160);
                push_finding(
                    &mut bill_findings,
                    LintFinding {
                        kind: LintKind::SilentCrossReferenceRedirect,
                        code: LintKind::SilentCrossReferenceRedirect.code().to_string(),
                        severity: LintSeverity::Error,
                        basis: LintBasis::StructuralProof,
                        site: citer.s.clone(),
                        target: Some(rebound_target.clone()),
                        message,
                        suggestion: Some(format!(
                            "add a conforming amendment updating `{}` (e.g., citing `{}` at its new designation)",
                            citer.s, citer.d
                        )),
                        ramseyer: Some(RamseyerContext {
                            provision: format!(
                                "{} cites `{}` (\"{ref_excerpt}\")",
                                citer.s, citer.d
                            ),
                            before: format!("{rebound_target} -> {old_target}"),
                            after: format!("{rebound_target} -> {new_target}"),
                        }),
                    },
                );
            }
        }
    }

    // Check for temporal phase-down vs effective-date overlap conflicts (`L011`)
    for (pd_site, pd_year, pd_desc) in &plan.phasedown_years {
        for (eff_site, eff_year, apply_year) in &plan.repeal_apply_years {
            if *pd_year >= *apply_year && *apply_year < *eff_year {
                push_finding(
                    &mut bill_findings,
                    LintFinding {
                        kind: LintKind::TemporalOverlapConflict,
                        code: LintKind::TemporalOverlapConflict.code().to_string(),
                        severity: LintSeverity::Error,
                        basis: LintBasis::MechanicalPattern,
                        site: format!("{pd_site} & {eff_site}"),
                        target: Some(format!("calendar year {pd_year}")),
                        message: format!(
                            "calendar year {pd_year} applications are governed by both transitional phase-down (`{pd_desc}` at `{pd_site}`) and retroactive repeal (`effective {eff_year}`, applying from `{apply_year}` at `{eff_site}`)"
                        ),
                        suggestion: Some(format!(
                            "align `{eff_site}` to apply on or after January 1, {eff_year} (or end phase-down before {apply_year}); verify formally with `juris verify`"
                        )),
                        ramseyer: None,
                    },
                );
            }
        }
    }

    // Run structural corpus lint over the patched post-bill corpus and baseline-diff!
    let post_report = super::corpus::lint_corpus_structural_only(&patched);
    let mut combined = bill_findings;
    for f in post_report.findings {
        if baseline_keys.contains(&(f.kind, f.site.clone(), f.target.clone())) {
            continue;
        }
        let already_covered = f.target.is_some()
            && combined
                .iter()
                .any(|e| e.kind == f.kind && e.target == f.target);
        if !already_covered {
            push_finding(&mut combined, f);
        }
    }

    // Incrementally run raw-corpus semantic checks (`L013`–`L017`) ONLY on the U.S. Code sections
    // actually touched by this bill (diffed by `(kind, section_prefix, target)` so redesignations
    // rekeying an existing pre-bill finding never surface as false new defects), plus on
    // freestanding sections of the bill itself.
    if !amended_usc_targets.is_empty() {
        let touched_sections: BTreeSet<String> = amended_usc_targets
            .iter()
            .map(|u| crate::xml_ingest::section_prefix(u).to_string())
            .collect();
        let mut sem_base = Vec::new();
        super::semantic::lint_corpus_semantic_sections(
            base,
            Some(&touched_sections),
            &mut sem_base,
        );
        let sem_base_sec_keys: BTreeSet<(LintKind, String, Option<String>)> = sem_base
            .into_iter()
            .map(|f| {
                (
                    f.kind,
                    crate::xml_ingest::section_prefix(&f.site).to_string(),
                    f.target,
                )
            })
            .collect();
        let mut sem_post = Vec::new();
        super::semantic::lint_corpus_semantic_sections(
            &patched,
            Some(&touched_sections),
            &mut sem_post,
        );
        for f in sem_post {
            // Skip synthetic post-patch `L016` on sections that underwent redesignation/strike,
            // because the structural patch engine intentionally preserves verbatim prose and does
            // not execute word-level `"striking 'or' at the end"` connector cleanup.
            if f.kind == LintKind::MixedConjunctiveDisjunctiveList
                && (!redesignated_away.is_empty() || !struck_ids.is_empty())
            {
                continue;
            }
            let exact_key = (f.kind, f.site.clone(), f.target.clone());
            let sec_key = (
                f.kind,
                crate::xml_ingest::section_prefix(&f.site).to_string(),
                f.target.clone(),
            );
            if baseline_keys.contains(&exact_key) || sem_base_sec_keys.contains(&sec_key) {
                continue;
            }
            push_finding(&mut combined, f);
        }
    }
    super::semantic::lint_corpus_semantic(bill, &mut combined);

    // Check 3-layer U.S. Code -> eCFR regulatory impact (`ecfr_backrefs.jidx.json`):
    // 1) Any eCFR section directly citing a silently redirected `rebound_id` triggers an `L010` error!
    // 2) Any eCFR `<AUTH>` authority grant or operative citation touching an amended/struck U.S.C.
    //    section is surfaced in `downstream_cfr_impacts`.
    let mut downstream_cfr_impacts: Vec<CfrImpact> = Vec::new();
    if let Some(ecfr_map) = ecfr_backrefs {
        for (rebound_target, (old_desc, moved_from)) in &rebound_ids {
            if let Some(cfr_refs) = ecfr_map.get(rebound_target) {
                let old_target = base
                    .provisions
                    .get(rebound_target)
                    .map_or_else(|| old_desc.clone(), format_node_summary);
                let new_target = patched
                    .provisions
                    .get(rebound_target)
                    .map_or_else(|| moved_from.clone(), format_node_summary);
                for cref in cfr_refs {
                    push_finding(
                        &mut combined,
                        LintFinding {
                            kind: LintKind::SilentCrossReferenceRedirect,
                            code: LintKind::SilentCrossReferenceRedirect.code().to_string(),
                            severity: LintSeverity::Error,
                            basis: LintBasis::StructuralProof,
                            site: cref.cfr_node.clone(),
                            target: Some(rebound_target.clone()),
                            message: format!(
                                "federal regulation `{}` ({}) cites `{}` (`{rebound_target}`), which is silently redirected ({old_desc} and replaced by {moved_from})",
                                cref.cfr_node, cref.cfr_heading, cref.raw_cite
                            ),
                            suggestion: Some(format!(
                                "issue a conforming regulatory update to `{}` or preserve `{rebound_target}`",
                                cref.cfr_node
                            )),
                            ramseyer: Some(RamseyerContext {
                                provision: format!(
                                    "{} ({}) cites `{}`",
                                    cref.cfr_node, cref.cfr_heading, cref.raw_cite
                                ),
                                before: format!("{rebound_target} -> {old_target}"),
                                after: format!("{rebound_target} -> {new_target}"),
                            }),
                        },
                    );
                }
            }
        }

        let mut seen_impacts: BTreeSet<(String, String, CfrUscEdgeKind)> = BTreeSet::new();
        for usc_uri in &amended_usc_targets {
            if let Some(cfr_refs) = ecfr_map.get(usc_uri) {
                let reason = if rebound_ids.contains_key(usc_uri) {
                    "statutory target redesignated and replaced (high risk of regulatory misdirection)"
                } else if struck_ids.contains(usc_uri) {
                    "statutory target struck by bill"
                } else {
                    "bill amends statutory provision referenced by regulation"
                };
                for cref in cfr_refs {
                    if seen_impacts.insert((cref.cfr_node.clone(), usc_uri.clone(), cref.kind)) {
                        downstream_cfr_impacts.push(CfrImpact {
                            cfr_node: cref.cfr_node.clone(),
                            cfr_heading: cref.cfr_heading.clone(),
                            usc_target: usc_uri.clone(),
                            raw_cite: cref.raw_cite.clone(),
                            edge_kind: cref.kind,
                            reason: reason.to_string(),
                        });
                    }
                }
            }
        }
        // Sort authority grants ahead of operative citations, then by CFR URI
        downstream_cfr_impacts.sort_by(|a, b| {
            a.edge_kind
                .cmp(&b.edge_kind)
                .then_with(|| a.cfr_node.cmp(&b.cfr_node))
                .then_with(|| a.usc_target.cmp(&b.usc_target))
        });
    }

    LintReport {
        title: format!("{} applied to {}", bill.title, base.title),
        provisions_checked: post_report.provisions_checked + bill.provisions.len(),
        references_checked: post_report.references_checked,
        external_refs_skipped: post_report.external_refs_skipped,
        amendments_applied,
        findings: combined,
        downstream_cfr_impacts,
    }
}

#[derive(Clone, Copy)]
struct RedesignateParams<'a> {
    from_kind: SubdivisionKind,
    from_nums: &'a [String],
    to_kind: SubdivisionKind,
    to_nums: &'a [String],
    keep_duplicate_source: bool,
}

fn apply_redesignation(
    corpus: &mut StatutoryCorpus,
    target_id: &str,
    op: RedesignateParams<'_>,
    struck_ids: &BTreeSet<String>,
    redesignated_away: &mut BTreeMap<String, String>,
    rebound_ids: &mut BTreeMap<String, (String, String)>,
) {
    let source_parent_id = if corpus.provisions.get(target_id).is_some_and(|n| {
        op.from_nums
            .iter()
            .all(|f| n.child_designations.iter().any(|(_, cn, _)| cn == f))
    }) {
        target_id.to_string()
    } else if let Some(child_container) = corpus.provisions.get(target_id).and_then(|n| {
        n.children
            .iter()
            .find(|cid| {
                corpus.provisions.get(cid.as_str()).is_some_and(|cn| {
                    op.from_nums
                        .iter()
                        .all(|f| cn.child_designations.iter().any(|(_, dn, _)| dn == f))
                })
            })
            .cloned()
    }) {
        child_container
    } else {
        return;
    };

    let wrapper_continuation = if source_parent_id == target_id {
        String::new()
    } else {
        corpus
            .provisions
            .get(&source_parent_id)
            .map_or_default(|n| n.continuation_text.clone())
    };

    let mut moved: Vec<(String, String, ProvisionNode)> = Vec::new();
    for (old_num, new_num) in op.from_nums.iter().zip(op.to_nums.iter()) {
        let old_id = format!("{source_parent_id}/{old_num}");
        let taken = if op.keep_duplicate_source {
            corpus.provisions.get(&old_id).cloned()
        } else {
            corpus.provisions.remove(&old_id)
        };
        if let Some(mut node) = taken {
            let new_id = format!("{target_id}/{new_num}");
            let old_children = node.children.clone();
            node.id.clone_from(&new_id);
            node.parent_id = Some(target_id.to_string());
            node.kind = op.to_kind;
            node.num.clone_from(new_num);

            let old_prefix = format!("{old_id}/");
            for xref in &mut node.cross_refs {
                if xref.kind == CrossRefKind::RelativeInternal
                    && let Some(suffix) = xref.target_id.strip_prefix(&old_prefix)
                {
                    xref.target_id = format!("{new_id}/{suffix}");
                }
            }

            let (new_children, new_child_desigs) = rekey_descendants_recursive(
                corpus,
                &old_children,
                &old_prefix,
                &new_id,
                &new_id,
                op.keep_duplicate_source,
            );
            node.children = new_children;
            node.child_designations = new_child_desigs;

            if !op.keep_duplicate_source && old_id != new_id {
                redesignated_away.insert(old_id.clone(), new_id.clone());
            }
            if struck_ids.contains(&new_id) {
                rebound_ids.insert(
                    new_id.clone(),
                    (
                        format!("previously struck {}", op.to_kind.level_word()),
                        old_id.clone(),
                    ),
                );
            }
            moved.push((old_id, new_id, node));
        }
    }

    if source_parent_id != target_id {
        corpus.provisions.remove(&source_parent_id);
        if let Some(t) = corpus.provisions.get_mut(target_id) {
            t.children.retain(|c| c != &source_parent_id);
            t.child_designations
                .retain(|(_, _, id)| id != &source_parent_id);
            if !wrapper_continuation.is_empty() && t.continuation_text.is_empty() {
                t.continuation_text = wrapper_continuation;
            }
        }
    } else if !op.keep_duplicate_source
        && let Some(t) = corpus.provisions.get_mut(target_id)
    {
        for (old_id, _, _) in &moved {
            t.children.retain(|c| c != old_id);
            t.child_designations.retain(|(_, _, id)| id != old_id);
        }
    }

    for (_, new_id, node) in moved {
        let kind = node.kind;
        let num = node.num.clone();
        let replacing_vacated = corpus
            .provisions
            .get(&new_id)
            .is_some_and(|existing| !existing.status.is_in_force());
        if let Some(t) = corpus.provisions.get_mut(target_id) {
            if replacing_vacated {
                t.children.retain(|c| c != &new_id);
                t.child_designations.retain(|(_, _, id)| id != &new_id);
            }
            t.children.push(new_id.clone());
            t.child_designations.push((kind, num, new_id.clone()));
        }
        corpus.provisions.insert(new_id, node);
    }

    let _ = op.from_kind;
}

/// Recursively move and rekey an entire redesigned subtree's descendants so grandchildren and
/// deeper clauses follow their parent (and are cleanly deleted if a later op strikes a child).
fn rekey_descendants_recursive(
    corpus: &mut StatutoryCorpus,
    old_child_ids: &[String],
    root_old_prefix: &str,
    root_new_id: &str,
    new_parent_id: &str,
    keep_duplicate_source: bool,
) -> (Vec<String>, Vec<(SubdivisionKind, String, String)>) {
    let mut new_children = Vec::new();
    let mut new_child_desigs = Vec::new();
    for ocid in old_child_ids {
        let child_taken = if keep_duplicate_source {
            corpus.provisions.get(ocid).cloned()
        } else {
            corpus.provisions.remove(ocid)
        };
        if let Some(mut cnode) = child_taken {
            let cnum = cnode.num.clone();
            let ckind = cnode.kind;
            let ncid = format!("{new_parent_id}/{cnum}");
            let old_grandchildren = cnode.children.clone();
            cnode.id.clone_from(&ncid);
            cnode.parent_id = Some(new_parent_id.to_string());
            for xref in &mut cnode.cross_refs {
                if xref.kind == CrossRefKind::RelativeInternal
                    && let Some(suffix) = xref.target_id.strip_prefix(root_old_prefix)
                {
                    xref.target_id = format!("{root_new_id}/{suffix}");
                }
            }
            if !old_grandchildren.is_empty() {
                let (gc_ids, gc_desigs) = rekey_descendants_recursive(
                    corpus,
                    &old_grandchildren,
                    root_old_prefix,
                    root_new_id,
                    &ncid,
                    keep_duplicate_source,
                );
                cnode.children = gc_ids;
                cnode.child_designations = gc_desigs;
            }
            new_children.push(ncid.clone());
            new_child_desigs.push((ckind, cnum, ncid.clone()));
            corpus.provisions.insert(ncid, cnode);
        }
    }
    (new_children, new_child_desigs)
}

fn rewrite_cross_ref_suffixes(
    corpus: &mut StatutoryCorpus,
    target_id: &str,
    old_suffix: &str,
    new_suffix: &str,
) {
    let prefix_slash = format!("{target_id}/");
    for (id, node) in &mut corpus.provisions {
        if id == target_id || id.starts_with(&prefix_slash) {
            for xref in &mut node.cross_refs {
                if let Some(stem) = xref.target_id.strip_suffix(old_suffix) {
                    xref.target_id = format!("{stem}{new_suffix}");
                }
            }
        }
    }
}

fn remove_subtree(corpus: &mut StatutoryCorpus, root_id: &str, struck_ids: &mut BTreeSet<String>) {
    let mut stack = vec![root_id.to_string()];
    while let Some(id) = stack.pop() {
        struck_ids.insert(id.clone());
        if let Some(node) = corpus.provisions.remove(&id) {
            stack.extend(node.children);
        }
    }
}

fn summarize_excerpt(text: &str, max_chars: usize) -> String {
    let normalized: String = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if normalized.chars().count() <= max_chars {
        normalized
    } else {
        let mut s: String = normalized
            .chars()
            .take(max_chars.saturating_sub(1))
            .collect();
        s.push('…');
        s
    }
}

fn format_node_summary(node: &ProvisionNode) -> String {
    let snippet = summarize_excerpt(&node.text, 160);
    match &node.heading {
        Some(h) if !h.trim().is_empty() && !snippet.is_empty() => {
            format!("\"{}\" — \"{snippet}\"", h.trim())
        }
        Some(h) if !h.trim().is_empty() => format!("\"{}\"", h.trim()),
        _ if !snippet.is_empty() => format!("\"{snippet}\""),
        _ => format!("{} ({})", node.kind.level_word(), node.num),
    }
}

fn format_insertion_summary(ins: &crate::xml_ingest::QuotedInsertion) -> String {
    let snippet = summarize_excerpt(&ins.text, 160);
    match &ins.heading {
        Some(h) if !h.trim().is_empty() && !snippet.is_empty() => {
            format!("bill inserts \"{}\" — \"{snippet}\"", h.trim())
        }
        Some(h) if !h.trim().is_empty() => format!("bill inserts \"{}\"", h.trim()),
        _ if !snippet.is_empty() => format!("bill inserts \"{snippet}\""),
        _ => format!("bill inserts {} ({})", ins.kind.level_word(), ins.num),
    }
}

fn normalize_alnum_lower(s: &str) -> String {
    s.chars()
        .filter(char::is_ascii_alphanumeric)
        .map(|c| c.to_ascii_lowercase())
        .collect()
}

/// Returns `true` when a bill's `AddChild` insertion matches an already in-force U.S.C. node
/// at the exact same URI (for example, when a pending companion bill's text was already enacted
/// via another Public Law in the current U.S.C. release point).
fn insertion_matches_existing_node(
    existing: &ProvisionNode,
    ins: &crate::xml_ingest::QuotedInsertion,
) -> bool {
    let eh = existing
        .heading
        .as_deref()
        .map_or_default(normalize_alnum_lower);
    let ih = ins.heading.as_deref().map_or_default(normalize_alnum_lower);
    let headings_both_present = !eh.is_empty() && !ih.is_empty();
    if headings_both_present && eh != ih {
        return false;
    }

    let et = normalize_alnum_lower(&existing.text);
    let it = normalize_alnum_lower(&ins.text);
    if et.is_empty() || it.is_empty() {
        return headings_both_present && eh.len() >= 12;
    }

    let min_match_len = if headings_both_present { 24 } else { 48 };
    let shorter = et.len().min(it.len());
    shorter >= min_match_len && (et == it || it.starts_with(&et) || et.starts_with(&it))
}
