use crate::ir::{CheckedHolding, CheckedProgram, PrecedentStatus};
use juris_syntax::ast::{CourtTier, DateValue};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, VecDeque};

/// A live holding or rule that directly or transitively follows an overruled or abrogated holding.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ZombiePrecedentFinding {
    /// Kind of dependent declaration (`"holding"` or `"rule"`).
    pub dependent_kind: String,
    /// Name of the dependent holding or rule relying on dead precedent.
    pub dependent_name: String,
    /// Source file declaring the dependent item.
    pub source_file: String,
    /// Name of the overruled or statutorily abrogated holding.
    pub dead_holding: String,
    /// Explanation of why `dead_holding` is no longer good law.
    pub dead_status: String,
    /// Full `follows` chain from `dependent_name` down to `dead_holding`.
    pub taint_chain: Vec<String>,
}

/// Pair of live appellate holdings from different circuits interpreting the same statutory target.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CircuitSplitCandidate {
    /// Shared statutory citation or rule name interpreted by both circuits.
    pub target: String,
    /// First appellate holding name.
    pub holding_a: String,
    /// First circuit identifier (e.g., `"CA2"`).
    pub circuit_a: String,
    /// Second appellate holding name.
    pub holding_b: String,
    /// Second circuit identifier (e.g., `"CA9"`).
    pub circuit_b: String,
    /// `true` iff both holdings carry executable bodies with identical signatures for Z3 comparison.
    pub executable_compatible: bool,
}

/// Compute and assign each holding's overall [`PrecedentStatus`] across the loaded corpus.
pub fn compute_holding_statuses(holdings: &mut [CheckedHolding]) {
    // Map holding name -> latest overruling (overruler_name, overruler_date)
    let mut overruled_by: BTreeMap<String, (String, Option<DateValue>)> = BTreeMap::new();
    for h in holdings.iter() {
        for target in &h.overrules {
            let replace = match overruled_by.get(target) {
                None => true,
                Some((_, prev_d)) => h.decided >= *prev_d,
            };
            if replace {
                overruled_by.insert(target.clone(), (h.name.clone(), h.decided));
            }
        }
    }

    for h in holdings.iter_mut() {
        if let Some((by, on)) = overruled_by.get(&h.name) {
            h.status = PrecedentStatus::Overruled {
                by: by.clone(),
                on: *on,
            };
        } else if let Some(ab) = &h.abrogated_by {
            h.status = PrecedentStatus::AbrogatedByStatute {
                by: ab.by.clone(),
                on: ab.on,
            };
        } else {
            h.status = PrecedentStatus::GoodLaw;
        }
    }
}

/// Compute a holding's bitemporal doctrinal status as of `as_of`.
///
/// Returns `None` if the holding had not yet been decided on `as_of`.
pub fn holding_status_as_of(
    program: &CheckedProgram,
    holding: &CheckedHolding,
    as_of: DateValue,
) -> Option<PrecedentStatus> {
    if let Some(dec) = holding.decided
        && dec > as_of
    {
        return None;
    }

    // Check whether an overruling holding had already been decided on or before `as_of`.
    let mut overruler: Option<(&str, Option<DateValue>)> = None;
    for other in &program.holdings {
        if other.overrules.iter().any(|t| t == &holding.name)
            && other.decided.is_none_or(|d| d <= as_of)
            && overruler.is_none_or(|(_, prev_d)| other.decided >= prev_d)
        {
            overruler = Some((other.name.as_str(), other.decided));
        }
    }
    if let Some((by, on)) = overruler {
        return Some(PrecedentStatus::Overruled {
            by: by.to_string(),
            on,
        });
    }

    // Check whether statutory abrogation took effect on or before `as_of`.
    if let Some(ab) = &holding.abrogated_by
        && ab.on.is_none_or(|d| d <= as_of)
    {
        return Some(PrecedentStatus::AbrogatedByStatute {
            by: ab.by.clone(),
            on: ab.on,
        });
    }

    Some(PrecedentStatus::GoodLaw)
}

/// Find every live holding or statutory/regulatory rule that directly or transitively
/// `follows` an overruled or statutorily abrogated holding.
pub fn find_zombie_precedents(program: &CheckedProgram) -> Vec<ZombiePrecedentFinding> {
    let by_name: BTreeMap<&str, &CheckedHolding> = program
        .holdings
        .iter()
        .map(|h| (h.name.as_str(), h))
        .collect();

    let mut findings = Vec::new();

    // 1. Live holdings transitively following dead precedent
    for h in &program.holdings {
        if !h.status.is_good_law() {
            continue;
        }
        for (dead_name, dead_status, chain) in find_dead_ancestors(&h.name, &h.follows, &by_name) {
            findings.push(ZombiePrecedentFinding {
                dependent_kind: "holding".to_string(),
                dependent_name: h.name.clone(),
                source_file: h.source_file.clone(),
                dead_holding: dead_name,
                dead_status,
                taint_chain: chain,
            });
        }
    }

    // 2. Statutory/regulatory rules declaring `follows <holding>` where holding is dead
    for r in &program.rules {
        if r.decl.follows.is_empty() {
            continue;
        }
        for (dead_name, dead_status, chain) in
            find_dead_ancestors(&r.name, &r.decl.follows, &by_name)
        {
            findings.push(ZombiePrecedentFinding {
                dependent_kind: "rule".to_string(),
                dependent_name: r.name.clone(),
                source_file: r.source_file.clone(),
                dead_holding: dead_name,
                dead_status,
                taint_chain: chain,
            });
        }
    }

    findings
}

fn find_dead_ancestors(
    root_name: &str,
    direct_follows: &[String],
    by_name: &BTreeMap<&str, &CheckedHolding>,
) -> Vec<(String, String, Vec<String>)> {
    let mut results = Vec::new();
    let mut reported_dead: BTreeSet<String> = BTreeSet::new();
    let mut visited: BTreeSet<String> = BTreeSet::new();
    let mut queue: VecDeque<Vec<String>> = VecDeque::new();

    for dep in direct_follows {
        queue.push_back(vec![root_name.to_string(), dep.clone()]);
    }

    while let Some(path) = queue.pop_front() {
        let Some(curr) = path.last() else {
            continue;
        };
        let Some(holding) = by_name.get(curr.as_str()) else {
            continue;
        };
        if !holding.status.is_good_law() {
            if reported_dead.insert(holding.name.clone()) {
                results.push((holding.name.clone(), holding.status.to_string(), path));
            }
            continue;
        }
        if !visited.insert(holding.name.clone()) {
            continue;
        }
        for next in &holding.follows {
            let mut next_path = path.clone();
            next_path.push(next.clone());
            queue.push_back(next_path);
        }
    }

    results
}

/// Discover all pairs of live (`GoodLaw`) appellate holdings from distinct circuits
/// that interpret the same statutory citation or rule target.
pub fn find_appellate_split_candidates(
    program: &CheckedProgram,
    target_filter: Option<&str>,
) -> Vec<CircuitSplitCandidate> {
    let mut by_target: BTreeMap<&str, Vec<(&CheckedHolding, &str)>> = BTreeMap::new();

    for h in &program.holdings {
        if !h.status.is_good_law() {
            continue;
        }
        let CourtTier::Appellate(Some(circuit)) = &h.court else {
            continue;
        };
        for target in &h.interprets {
            if target_filter.is_some_and(|f| f != target) {
                continue;
            }
            by_target
                .entry(target.as_str())
                .or_default()
                .push((h, circuit.as_str()));
        }
    }

    let mut pairs = Vec::new();
    for (target, list) in by_target {
        for i in 0..list.len() {
            for j in (i + 1)..list.len() {
                let (ha, ca) = list[i];
                let (hb, cb) = list[j];
                if ca == cb {
                    continue;
                }
                let executable_compatible = ha.decl.body.is_some()
                    && hb.decl.body.is_some()
                    && ha.return_type == hb.return_type
                    && ha.param_types.len() == hb.param_types.len()
                    && ha
                        .param_types
                        .iter()
                        .zip(&hb.param_types)
                        .all(|((_, ta), (_, tb))| ta == tb);
                pairs.push(CircuitSplitCandidate {
                    target: target.to_string(),
                    holding_a: ha.name.clone(),
                    circuit_a: ca.to_string(),
                    holding_b: hb.name.clone(),
                    circuit_b: cb.to_string(),
                    executable_compatible,
                });
            }
        }
    }
    pairs
}

/// Return `true` iff a holding from `holding_court` is legally binding inside `forum_court`.
///
/// - `SupremeCourt` binds every forum (`SupremeCourt`, `CA2`, `Appellate(CA2)`, `SDNY`, etc.).
/// - `Appellate(C)` binds forum `C` or `Appellate(C)`.
/// - `Trial(D)` binds only forum `D` or `Trial(D)`.
pub fn court_binds_forum(holding_court: &CourtTier, forum_court: &str) -> bool {
    let norm = forum_court.trim();
    match holding_court {
        CourtTier::SupremeCourt => true,
        CourtTier::Appellate(Some(c)) => {
            norm.eq_ignore_ascii_case(c) || norm.eq_ignore_ascii_case(&format!("Appellate({c})"))
        }
        CourtTier::Appellate(None) => norm.eq_ignore_ascii_case("Appellate"),
        CourtTier::Trial(Some(d)) => {
            norm.eq_ignore_ascii_case(d) || norm.eq_ignore_ascii_case(&format!("Trial({d})"))
        }
        CourtTier::Trial(None) => norm.eq_ignore_ascii_case("Trial"),
    }
}

/// Resolve the highest-authority, most recent live (`GoodLaw`) executable holding that binds
/// `forum_court` on `citation` as of `as_of`.
///
/// Overruled and statutorily abrogated holdings are NEVER returned.
pub fn resolve_binding_holding_for_court<'a>(
    program: &'a CheckedProgram,
    citation: &str,
    forum_court: &str,
    as_of: DateValue,
) -> Option<&'a CheckedHolding> {
    program
        .holdings
        .iter()
        .filter(|h| {
            h.decl.body.is_some()
                && h.interprets.iter().any(|t| t == citation)
                && court_binds_forum(&h.court, forum_court)
                && holding_status_as_of(program, h, as_of).is_some_and(|st| st.is_good_law())
        })
        .max_by(|a, b| {
            a.court
                .rank()
                .cmp(&b.court.rank())
                .then_with(|| a.decided.cmp(&b.decided))
        })
}
