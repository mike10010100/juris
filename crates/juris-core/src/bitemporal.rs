use crate::date::{civil_from_days, days_from_civil};
use crate::ir::{CheckedProgram, CheckedRepeal, CheckedRule};
use juris_syntax::ast::{DateValue, TemporalSpec};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

/// Result of resolving which rule(s) govern `name` at `(event_date, as_of)`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ResolutionResult {
    /// Winning active rule indices (into `program.rules`).
    /// Length 1 = unambiguous winner; 0 = none active; >1 = unresolved conflict.
    pub winners: Vec<usize>,
    /// Rules that were active in the date window but superseded by `amends`, `overrides`, or higher `authority`.
    pub superseded: Vec<SupersededRule>,
    /// Rules that were repealed at `(event_date, as_of)` (unless grandfathered at runtime).
    pub repealed: Vec<RepealedRuleInfo>,
    /// Rules whose grandfather predicates must be checked at runtime (for amendments or repeals).
    pub grandfather_candidates: Vec<GrandfatherCandidate>,
}

/// Record of a rule superseded during bitemporal/authority resolution.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SupersededRule {
    /// Index of the superseded rule in `CheckedProgram::rules`.
    pub rule_index: usize,
    /// Name of the superseded rule.
    pub rule_name: String,
    /// Name or description of the winning rule or tier.
    pub superseded_by: String,
    /// Reason for supersession.
    pub reason: String,
}

/// Record of a rule repealed at `(event_date, as_of)`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RepealedRuleInfo {
    /// Index of the repealed rule.
    pub rule_index: usize,
    /// Name of the repealed rule.
    pub rule_name: String,
    /// Optional statutory citation of the repealing provision.
    pub repealed_by_cite: Option<String>,
}

/// Candidate pre-amendment or pre-repeal rule that may survive via `grandfather_if`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GrandfatherCandidate {
    /// Index of the original rule in `CheckedProgram::rules`.
    pub original_index: usize,
    /// Optional index of the amending/overriding rule.
    pub superseding_index: Option<usize>,
    /// Optional index of the repealing directive in `CheckedProgram::repeals`.
    pub repeal_index: Option<usize>,
}

/// Uncovered calendar gap between consecutive versions of the same rule.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TemporalGap {
    /// Rule name exhibiting a temporal gap.
    pub rule_name: String,
    /// End date of the earlier version.
    pub previous_end: DateValue,
    /// Start date of the later version.
    pub next_start: DateValue,
    /// Number of uncovered calendar days strictly between versions.
    pub missing_days: i64,
}

/// Unresolved same-tier overlap between two rules in the same logical family.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StaticConflict {
    /// Logical rule family target.
    pub target: String,
    /// First competing rule name.
    pub rule_a: String,
    /// Second competing rule name.
    pub rule_b: String,
    /// Shared authority tier description.
    pub authority: String,
    /// Human-readable description of the effective-date overlap.
    pub overlap_description: String,
}

/// Check if a temporal spec is retroactively enacted (`effective_start < enacted`).
pub fn is_retroactive(t: &TemporalSpec) -> bool {
    match (t.effective_start, t.enacted) {
        (Some(eff), Some(enacted)) => eff < enacted,
        _ => false,
    }
}

/// Check whether a rule, amendment, or repeal is in effect at `(event_date, as_of)`.
pub fn is_active_at(t: &TemporalSpec, event_date: DateValue, as_of: DateValue) -> bool {
    if let Some(enacted) = t.enacted
        && as_of < enacted
    {
        return false;
    }
    if let Some(start) = t.effective_start
        && event_date < start
    {
        return false;
    }
    if let Some(end) = t.effective_end
        && event_date > end
    {
        return false;
    }
    true
}

/// Check if two effective-date windows overlap on at least one calendar day.
pub fn windows_overlap(a: &TemporalSpec, b: &TemporalSpec) -> bool {
    if let (Some(a_end), Some(b_start)) = (a.effective_end, b.effective_start)
        && a_end < b_start
    {
        return false;
    }
    if let (Some(b_end), Some(a_start)) = (b.effective_end, a.effective_start)
        && b_end < a_start
    {
        return false;
    }
    true
}

/// Resolve all candidate rules for a logical rule family (`target_name`) at `(event_date, as_of)`.
pub fn resolve_rule_family(
    program: &CheckedProgram,
    target_name: &str,
    event_date: DateValue,
    as_of: DateValue,
) -> ResolutionResult {
    let mut active_indices: Vec<usize> = Vec::new();
    for (idx, rule) in program.rules.iter().enumerate() {
        let in_family = rule.name == target_name
            || rule.decl.overrides.as_deref() == Some(target_name)
            || rule.decl.amends.as_deref() == Some(target_name);
        if in_family && is_active_at(&rule.temporal, event_date, as_of) {
            active_indices.push(idx);
        }
    }

    // Include transitive amendments/overrides targeting any currently active rule name
    let mut changed = true;
    while changed {
        changed = false;
        let current_names: BTreeSet<String> = active_indices
            .iter()
            .map(|&i| program.rules[i].name.clone())
            .collect();
        for (idx, rule) in program.rules.iter().enumerate() {
            if active_indices.contains(&idx) {
                continue;
            }
            let targets_member = rule
                .decl
                .overrides
                .as_ref()
                .is_some_and(|t| current_names.contains(t))
                || rule
                    .decl
                    .amends
                    .as_ref()
                    .is_some_and(|t| current_names.contains(t));
            if targets_member && is_active_at(&rule.temporal, event_date, as_of) {
                active_indices.push(idx);
                changed = true;
            }
        }
    }

    let mut repealed = Vec::new();
    let mut grandfather_candidates = Vec::new();
    let mut eliminated: BTreeSet<usize> = BTreeSet::new();

    // Step 1: Apply active repeals
    for (r_idx, repeal) in program.repeals.iter().enumerate() {
        if !is_active_at(&repeal.temporal, event_date, as_of) {
            continue;
        }
        for &idx in &active_indices {
            let rule = &program.rules[idx];
            if rule.name == repeal.target {
                if repeal.decl.grandfather_if.is_some() {
                    grandfather_candidates.push(GrandfatherCandidate {
                        original_index: idx,
                        superseding_index: None,
                        repeal_index: Some(r_idx),
                    });
                }
                eliminated.insert(idx);
                repealed.push(RepealedRuleInfo {
                    rule_index: idx,
                    rule_name: rule.name.clone(),
                    repealed_by_cite: repeal.decl.cite.clone(),
                });
            }
        }
    }

    let mut superseded = Vec::new();

    // Step 2: Apply explicit `amends` and `overrides` among remaining active rules
    let remaining: Vec<usize> = active_indices
        .iter()
        .copied()
        .filter(|i| !eliminated.contains(i))
        .collect();

    for &sup_idx in &remaining {
        let sup = &program.rules[sup_idx];
        for &orig_idx in &remaining {
            if sup_idx == orig_idx {
                continue;
            }
            let orig = &program.rules[orig_idx];
            let amends_orig = sup.decl.amends.as_deref() == Some(orig.name.as_str());
            let overrides_orig = sup.decl.overrides.as_deref() == Some(orig.name.as_str());
            if amends_orig || overrides_orig {
                if sup.decl.grandfather_if.is_some() {
                    grandfather_candidates.push(GrandfatherCandidate {
                        original_index: orig_idx,
                        superseding_index: Some(sup_idx),
                        repeal_index: None,
                    });
                }
                eliminated.insert(orig_idx);
                superseded.push(SupersededRule {
                    rule_index: orig_idx,
                    rule_name: orig.name.clone(),
                    superseded_by: sup.name.clone(),
                    reason: if amends_orig {
                        "explicit amendment".to_string()
                    } else {
                        "explicit override".to_string()
                    },
                });
            }
        }
    }

    // Step 3: Authority supremacy
    let post_override: Vec<usize> = remaining
        .into_iter()
        .filter(|i| !eliminated.contains(i))
        .collect();

    let max_rank = post_override
        .iter()
        .map(|&i| program.rules[i].authority.rank())
        .max();

    let mut post_authority = Vec::new();
    if let Some(top_rank) = max_rank {
        let top_name = post_override
            .iter()
            .find(|&&i| program.rules[i].authority.rank() == top_rank)
            .map_or_else(String::new, |&i| program.rules[i].name.clone());

        for idx in post_override {
            let rule = &program.rules[idx];
            if rule.authority.rank() < top_rank {
                superseded.push(SupersededRule {
                    rule_index: idx,
                    rule_name: rule.name.clone(),
                    superseded_by: top_name.clone(),
                    reason: format!("superseded by higher authority rank ({top_rank})"),
                });
            } else {
                post_authority.push(idx);
            }
        }
    }

    // Step 4: Explicit integer `priority` tie-breaking if all remaining specify priority
    let winners = if post_authority
        .iter()
        .all(|&i| program.rules[i].decl.priority.is_some())
    {
        if let Some(max_prio) = post_authority
            .iter()
            .filter_map(|&i| program.rules[i].decl.priority)
            .max()
        {
            let mut out = Vec::new();
            for idx in post_authority {
                if program.rules[idx].decl.priority == Some(max_prio) {
                    out.push(idx);
                } else {
                    superseded.push(SupersededRule {
                        rule_index: idx,
                        rule_name: program.rules[idx].name.clone(),
                        superseded_by: format!("priority {max_prio}"),
                        reason: "lower explicit priority".to_string(),
                    });
                }
            }
            out
        } else {
            post_authority
        }
    } else {
        post_authority
    };

    ResolutionResult {
        winners,
        superseded,
        repealed,
        grandfather_candidates,
    }
}

/// Detect temporal coverage gaps between consecutive effective windows for the same rule name.
pub fn find_temporal_gaps(program: &CheckedProgram) -> Vec<TemporalGap> {
    let mut by_name: BTreeMap<&str, Vec<&CheckedRule>> = BTreeMap::new();
    for rule in &program.rules {
        by_name.entry(&rule.name).or_default().push(rule);
    }
    let mut gaps = Vec::new();
    for (name, mut versions) in by_name {
        versions.sort_by_key(|r| r.temporal.effective_start);
        for pair in versions.windows(2) {
            if let (Some(prev_end), Some(next_start)) = (
                pair[0].temporal.effective_end,
                pair[1].temporal.effective_start,
            ) {
                let gap_days = days_from_civil(next_start) - days_from_civil(prev_end) - 1;
                if gap_days > 0 {
                    gaps.push(TemporalGap {
                        rule_name: name.to_string(),
                        previous_end: prev_end,
                        next_start,
                        missing_days: gap_days,
                    });
                }
            }
        }
    }
    gaps
}

/// Statically find unresolved same-tier overlapping rules.
pub fn find_static_rule_conflicts(program: &CheckedProgram) -> Vec<StaticConflict> {
    let mut conflicts = Vec::new();
    let count = program.rules.len();
    for lhs_idx in 0..count {
        for rhs_idx in (lhs_idx + 1)..count {
            let lhs = &program.rules[lhs_idx];
            let rhs = &program.rules[rhs_idx];

            let same_family = lhs.name == rhs.name
                || (lhs.decl.overrides.is_some() && lhs.decl.overrides == rhs.decl.overrides)
                || (lhs.decl.amends.is_some() && lhs.decl.amends == rhs.decl.amends);
            if !same_family {
                continue;
            }
            if lhs.decl.overrides.as_deref() == Some(rhs.name.as_str())
                || rhs.decl.overrides.as_deref() == Some(lhs.name.as_str())
                || lhs.decl.amends.as_deref() == Some(rhs.name.as_str())
                || rhs.decl.amends.as_deref() == Some(lhs.name.as_str())
            {
                continue;
            }
            if lhs.authority.rank() != rhs.authority.rank() {
                continue;
            }
            if let (Some(pa), Some(pb)) = (lhs.decl.priority, rhs.decl.priority)
                && pa != pb
            {
                continue;
            }
            if !windows_overlap(&lhs.temporal, &rhs.temporal) {
                continue;
            }

            let target = if lhs.name == rhs.name {
                lhs.name.clone()
            } else {
                lhs.decl
                    .overrides
                    .clone()
                    .or_else(|| lhs.decl.amends.clone())
                    .unwrap_or_else(|| lhs.name.clone())
            };

            let overlap_start = match (lhs.temporal.effective_start, rhs.temporal.effective_start) {
                (Some(x), Some(y)) => Some(x.max(y)),
                (Some(x), None) | (None, Some(x)) => Some(x),
                (None, None) => None,
            };
            let overlap_desc = overlap_start.map_or_else(
                || "unbounded effective date overlap".to_string(),
                |d| {
                    format!(
                        "overlapping from {d} (next day: {})",
                        civil_from_days(days_from_civil(d) + 1)
                    )
                },
            );

            conflicts.push(StaticConflict {
                target,
                rule_a: lhs.name.clone(),
                rule_b: rhs.name.clone(),
                authority: lhs.authority.to_string(),
                overlap_description: overlap_desc,
            });
        }
    }
    conflicts
}

/// Find all retroactive rules and repeals (optionally filtered by legal domain).
pub fn find_retroactive_items<'a>(
    program: &'a CheckedProgram,
    domain_filter: Option<&str>,
) -> (Vec<&'a CheckedRule>, Vec<&'a CheckedRepeal>) {
    let rules = program
        .rules
        .iter()
        .filter(|r| {
            r.is_retroactive && domain_filter.is_none_or(|d| r.domain.eq_ignore_ascii_case(d))
        })
        .collect();
    let repeals = if domain_filter.is_none() {
        program
            .repeals
            .iter()
            .filter(|r| r.is_retroactive)
            .collect()
    } else {
        Vec::new()
    };
    (rules, repeals)
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]
mod tests {
    use super::*;
    use crate::check_program;
    use juris_syntax::parse_source;

    const fn d(year: i32, month: u8, day: u8) -> DateValue {
        DateValue { year, month, day }
    }

    #[test]
    fn temporal_predicates_and_window_overlaps_cover_exact_boundaries() {
        let same_day = TemporalSpec {
            effective_start: Some(d(2025, 1, 1)),
            effective_end: Some(d(2025, 12, 31)),
            enacted: Some(d(2025, 1, 1)),
            sunset: None,
        };
        assert!(!is_retroactive(&same_day));
        let retro = TemporalSpec {
            effective_start: Some(d(2024, 12, 31)),
            effective_end: None,
            enacted: Some(d(2025, 1, 1)),
            sunset: None,
        };
        assert!(is_retroactive(&retro));

        // Exact boundary checks on enacted, effective_start, effective_end
        assert!(!is_active_at(&same_day, d(2025, 6, 1), d(2024, 12, 31)));
        assert!(is_active_at(&same_day, d(2025, 6, 1), d(2025, 1, 1)));
        assert!(is_active_at(&same_day, d(2025, 6, 1), d(2025, 6, 1)));

        assert!(!is_active_at(&same_day, d(2024, 12, 31), d(2025, 6, 1)));
        assert!(is_active_at(&same_day, d(2025, 1, 1), d(2025, 6, 1)));
        assert!(is_active_at(&same_day, d(2025, 12, 31), d(2025, 6, 1)));
        assert!(!is_active_at(&same_day, d(2026, 1, 1), d(2025, 6, 1)));

        // windows_overlap exact boundary checks in both directions
        let w1 = TemporalSpec {
            effective_start: Some(d(2024, 1, 1)),
            effective_end: Some(d(2024, 6, 30)),
            enacted: None,
            sunset: None,
        };
        let w2_disjoint = TemporalSpec {
            effective_start: Some(d(2024, 7, 1)),
            effective_end: Some(d(2024, 12, 31)),
            enacted: None,
            sunset: None,
        };
        let w2_touch = TemporalSpec {
            effective_start: Some(d(2024, 6, 30)),
            effective_end: Some(d(2024, 12, 31)),
            enacted: None,
            sunset: None,
        };
        assert!(!windows_overlap(&w1, &w2_disjoint));
        assert!(!windows_overlap(&w2_disjoint, &w1));
        assert!(windows_overlap(&w1, &w2_touch));
        assert!(windows_overlap(&w2_touch, &w1));
    }

    #[test]
    fn resolve_rule_family_handles_transitive_amends_overrides_repeals_authority_and_priority() {
        let src = r"
authority Statute(State);
pure rule base_r(x: Int) -> Int
  effective 2020-01-01..
  enacted 2019-12-01
{ x }

pure rule amend_1(x: Int) -> Int
  amends base_r
  effective 2022-01-01..
  enacted 2021-12-01
  grandfather_if x == 0
{ x + 1 }

pure rule override_2(x: Int) -> Int
  overrides amend_1
  effective 2023-01-01..
  enacted 2022-12-01
{ x + 2 }

pure rule amend_3(x: Int) -> Int
  amends override_2
  effective 2024-01-01..
  enacted 2023-12-01
{ x + 3 }

repeals amend_3
  effective 2025-01-01..
  enacted 2024-12-01
  grandfather_if x < 0;

pure rule direct_ov_target(x: Int) -> Int { x }
pure rule direct_ov(x: Int) -> Int overrides direct_ov_target { x + 10 }

authority Statute(State);
pure rule expired_base(x: Int) -> Int
  effective 2018-01-01..2019-12-31
  enacted 2017-12-01
{ x }
pure rule direct_amend_only(x: Int) -> Int
  amends expired_base
  effective 2020-01-01..
  enacted 2019-12-01
{ x + 7 }

pure rule shared_base(x: Int) -> Int effective 2018-01-01..2018-12-31 { x }
authority Statute(State);
pure rule state_ov(x: Int) -> Int overrides shared_base effective 2020-01-01.. { x + 1 }
authority Statute(Federal);
pure rule fed_ov(x: Int) -> Int overrides shared_base effective 2020-01-01.. { x + 2 }

authority Statute(State);
pure rule prio_r(x: Int) -> Int priority 5 { x }
pure rule prio_r(x: Int) -> Int priority 10 { x + 50 }

pure rule partial_prio(x: Int) -> Int priority 5 { x }
pure rule partial_prio(x: Int) -> Int { x + 1 }
";
        let prog = check_program(&parse_source(src, "bt.law").unwrap()).unwrap();

        // Direct amendment when original base is expired -> found directly via line 138
        let rdir = resolve_rule_family(&prog, "expired_base", d(2025, 1, 1), d(2025, 1, 1));
        assert_eq!(rdir.winners.len(), 1);
        assert_eq!(prog.rules[rdir.winners[0]].name, "direct_amend_only");

        // 2021: only base_r active
        let r2021 = resolve_rule_family(&prog, "base_r", d(2021, 6, 1), d(2021, 6, 1));
        assert_eq!(r2021.winners.len(), 1);
        assert_eq!(prog.rules[r2021.winners[0]].name, "base_r");

        // 2022: amend_1 supersedes base_r and creates grandfather candidate
        let r2022 = resolve_rule_family(&prog, "base_r", d(2022, 6, 1), d(2022, 6, 1));
        assert_eq!(r2022.winners.len(), 1);
        assert_eq!(prog.rules[r2022.winners[0]].name, "amend_1");
        assert_eq!(r2022.grandfather_candidates.len(), 1);
        assert!(
            r2022
                .superseded
                .iter()
                .any(|s| s.reason == "explicit amendment")
        );

        // 2023: transitive override_2 supersedes amend_1
        let r2023 = resolve_rule_family(&prog, "base_r", d(2023, 6, 1), d(2023, 6, 1));
        assert_eq!(r2023.winners.len(), 1);
        assert_eq!(prog.rules[r2023.winners[0]].name, "override_2");
        assert!(
            r2023
                .superseded
                .iter()
                .any(|s| s.reason == "explicit override")
        );

        // 2024: transitive amend_3 active (repeal not yet active!)
        let r2024 = resolve_rule_family(&prog, "base_r", d(2024, 6, 1), d(2024, 6, 1));
        assert_eq!(r2024.winners.len(), 1);
        assert_eq!(prog.rules[r2024.winners[0]].name, "amend_3");
        assert!(r2024.repealed.is_empty());

        // 2025: repeal eliminates amend_3 with grandfather candidate; override_2 remains winner
        let r2025 = resolve_rule_family(&prog, "base_r", d(2025, 6, 1), d(2025, 6, 1));
        assert_eq!(r2025.repealed.len(), 1);
        assert_eq!(r2025.repealed[0].rule_name, "amend_3");
        assert!(
            r2025
                .grandfather_candidates
                .iter()
                .any(|g| g.repeal_index.is_some())
        );

        // Direct override resolution
        let rov = resolve_rule_family(&prog, "direct_ov_target", d(2025, 1, 1), d(2025, 1, 1));
        assert_eq!(rov.winners.len(), 1);
        assert_eq!(prog.rules[rov.winners[0]].name, "direct_ov");

        // Authority supremacy: Federal `fed_ov` beats State `state_ov` (distinct names verify `superseded_by`!)
        let rtier = resolve_rule_family(&prog, "shared_base", d(2025, 1, 1), d(2025, 1, 1));
        assert_eq!(rtier.winners.len(), 1);
        assert_eq!(prog.rules[rtier.winners[0]].name, "fed_ov");
        assert_eq!(rtier.superseded.len(), 1);
        assert_eq!(rtier.superseded[0].superseded_by, "fed_ov");

        // Priority tie-breaking: priority 10 beats priority 5
        let rprio = resolve_rule_family(&prog, "prio_r", d(2025, 1, 1), d(2025, 1, 1));
        assert_eq!(rprio.winners.len(), 1);
        assert_eq!(prog.rules[rprio.winners[0]].decl.priority, Some(10));
        assert_eq!(rprio.superseded.len(), 1);

        // Partial priority does NOT tie-break (both stay winners)
        let rpart = resolve_rule_family(&prog, "partial_prio", d(2025, 1, 1), d(2025, 1, 1));
        assert_eq!(rpart.winners.len(), 2);
    }

    #[test]
    fn find_temporal_gaps_and_static_conflicts_detect_exact_gaps_and_all_conflict_shapes() {
        let src = r"
authority Statute(State);
pure rule solo(x: Int) -> Int effective 2020-01-01..2020-12-31 { x }

pure rule contiguous(x: Int) -> Int effective 2020-01-01..2020-12-31 { x }
pure rule contiguous(x: Int) -> Int effective 2021-01-01..2021-12-31 { x + 1 }

pure rule gapped(x: Int) -> Int effective 2020-01-01..2020-12-31 { x }
pure rule gapped(x: Int) -> Int effective 2021-01-05..2021-12-31 { x + 1 }
pure rule gapped(x: Int) -> Int effective 2022-01-01..2022-12-31 { x + 2 }

pure rule same_ov_fwd(x: Int) -> Int effective 2020-01-01.. { x }
pure rule same_ov_fwd(x: Int) -> Int overrides same_ov_fwd effective 2021-01-01.. { x + 1 }

pure rule same_ov_rev(x: Int) -> Int overrides same_ov_rev effective 2021-01-01.. { x + 1 }
pure rule same_ov_rev(x: Int) -> Int effective 2020-01-01.. { x }

pure rule same_am_fwd(x: Int) -> Int effective 2020-01-01.. { x }
pure rule same_am_fwd(x: Int) -> Int amends same_am_fwd effective 2021-01-01.. { x + 1 }

pure rule same_am_rev(x: Int) -> Int amends same_am_rev effective 2021-01-01.. { x + 1 }
pure rule same_am_rev(x: Int) -> Int effective 2020-01-01.. { x }

pure rule base_ov(x: Int) -> Int effective 2020-01-01.. { x }
pure rule ov_a(x: Int) -> Int overrides base_ov effective 2021-01-01.. { x + 1 }
pure rule ov_b(x: Int) -> Int overrides base_ov effective 2021-01-01.. { x + 2 }

pure rule base_am(x: Int) -> Int effective 2020-01-01.. { x }
pure rule am_a(x: Int) -> Int amends base_am effective 2021-01-01.. { x + 1 }
pure rule am_b(x: Int) -> Int amends base_am effective 2021-01-01.. { x + 2 }

pure rule same_tier_dup(x: Int) -> Int effective 2022-01-01..2023-12-31 { x }
pure rule same_tier_dup(x: Int) -> Int effective 2023-01-01..2024-12-31 { x + 1 }

pure rule resolved_prio(x: Int) -> Int priority 1 effective 2022-01-01.. { x }
pure rule resolved_prio(x: Int) -> Int priority 2 effective 2022-01-01.. { x + 1 }

authority Statute(Federal);
pure rule diff_tier(x: Int) -> Int effective 2022-01-01.. { x }
authority Statute(State);
pure rule diff_tier(x: Int) -> Int effective 2022-01-01.. { x + 1 }
";
        let prog = check_program(&parse_source(src, "gaps.law").unwrap()).unwrap();

        let gaps = find_temporal_gaps(&prog);
        assert_eq!(gaps.len(), 1, "expected exactly 1 gap, got {gaps:?}");
        assert_eq!(gaps[0].rule_name, "gapped");
        assert_eq!(gaps[0].missing_days, 4);

        let conflicts = find_static_rule_conflicts(&prog);
        assert_eq!(
            conflicts.len(),
            3,
            "expected exactly 3 conflicts, got {conflicts:?}"
        );
        let targets: BTreeSet<&str> = conflicts.iter().map(|c| c.target.as_str()).collect();
        assert!(targets.contains("base_ov"));
        assert!(targets.contains("base_am"));
        assert!(targets.contains("same_tier_dup"));
        assert!(!targets.contains("resolved_prio"));
        assert!(!targets.contains("diff_tier"));
        assert!(!targets.contains("contiguous"));
        assert!(!targets.contains("same_ov_fwd"));
        assert!(!targets.contains("same_ov_rev"));
        assert!(!targets.contains("same_am_fwd"));
        assert!(!targets.contains("same_am_rev"));
    }
}
