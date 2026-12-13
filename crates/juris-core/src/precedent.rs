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

    // 3. Competing statutory interpretations declaring `follows <holding>` where holding is dead
    for interp in &program.interpretations {
        if interp.follows.is_empty() {
            continue;
        }
        for (dead_name, dead_status, chain) in
            find_dead_ancestors(&interp.name, &interp.follows, &by_name)
        {
            findings.push(ZombiePrecedentFinding {
                dependent_kind: "interpretation".to_string(),
                dependent_name: interp.name.clone(),
                source_file: interp.source_file.clone(),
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
        let mut rest = list.as_slice();
        while let Some((&(ha, ca), tail)) = rest.split_first() {
            rest = tail;
            for &(hb, cb) in tail {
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
    fn holding_status_boundaries_multiple_overrulers_and_abrogation_dates() {
        let src = r#"
holding base_h court SupremeCourt decided 1984-06-25;
holding first_over court SupremeCourt decided 2010-01-01 overrules base_h;
holding second_over court SupremeCourt decided 2024-06-28 overrules base_h;
holding ab_h court SupremeCourt decided 1990-04-17 abrogated_by "RFRA" on 1993-11-16;
"#;
        let prog = check_program(&parse_source(src, "p.law").unwrap()).unwrap();
        let base_h = prog.find_holding("base_h").unwrap();
        // Latest overruler wins in compute_holding_statuses
        assert_eq!(
            base_h.status,
            PrecedentStatus::Overruled {
                by: "second_over".to_string(),
                on: Some(d(2024, 6, 28)),
            }
        );

        // Before decided -> None; ON exact decided date -> GoodLaw; after -> GoodLaw
        assert_eq!(holding_status_as_of(&prog, base_h, d(1984, 6, 24)), None);
        assert_eq!(
            holding_status_as_of(&prog, base_h, d(1984, 6, 25)),
            Some(PrecedentStatus::GoodLaw)
        );
        assert_eq!(
            holding_status_as_of(&prog, base_h, d(2000, 1, 1)),
            Some(PrecedentStatus::GoodLaw)
        );
        // After first_over, before second_over -> first_over
        assert_eq!(
            holding_status_as_of(&prog, base_h, d(2015, 1, 1)),
            Some(PrecedentStatus::Overruled {
                by: "first_over".to_string(),
                on: Some(d(2010, 1, 1)),
            })
        );
        // After second_over -> second_over (latest wins)
        assert_eq!(
            holding_status_as_of(&prog, base_h, d(2025, 1, 1)),
            Some(PrecedentStatus::Overruled {
                by: "second_over".to_string(),
                on: Some(d(2024, 6, 28)),
            })
        );

        // Statutory abrogation boundary: day before -> GoodLaw; exact day -> Abrogated
        let ab_h = prog.find_holding("ab_h").unwrap();
        assert_eq!(
            holding_status_as_of(&prog, ab_h, d(1993, 11, 15)),
            Some(PrecedentStatus::GoodLaw)
        );
        assert_eq!(
            holding_status_as_of(&prog, ab_h, d(1993, 11, 16)),
            Some(PrecedentStatus::AbrogatedByStatute {
                by: "RFRA".to_string(),
                on: Some(d(1993, 11, 16)),
            })
        );
    }

    #[test]
    fn find_appellate_split_candidates_checks_circuits_filters_status_and_signatures() {
        let src = r#"
holding ca2_dead court Appellate(CA2) decided 2010-01-01 interprets "IRC §162" (x: Int) -> Bool { x > 0 }
holding scotus_kill court SupremeCourt decided 2015-01-01 overrules ca2_dead;

holding ca2_live court Appellate(CA2) decided 2020-01-01 interprets "IRC §162" (x: Int) -> Bool { x > 5 }
holding ca2_same court Appellate(CA2) decided 2021-01-01 interprets "IRC §162" (x: Int) -> Bool { x > 6 }
holding ca9_live court Appellate(CA9) decided 2022-01-01 interprets "IRC §162" (x: Int) -> Bool { x > 10 }
holding ca5_decl court Appellate(CA5) decided 2022-02-01 interprets "IRC §162";
holding ca7_ret  court Appellate(CA7) decided 2022-03-01 interprets "IRC §162" (x: Int) -> Int { x }
holding ca8_arity court Appellate(CA8) decided 2022-04-01 interprets "IRC §162" (x: Int, y: Int) -> Bool { x > y }
holding ca11_pty court Appellate(CA11) decided 2022-05-01 interprets "IRC §162" (x: Bool) -> Bool { x }

holding ca2_other court Appellate(CA2) decided 2022-06-01 interprets "IRC §999" (x: Int) -> Bool { x == 0 }
holding ca9_other court Appellate(CA9) decided 2022-07-01 interprets "IRC §999" (x: Int) -> Bool { x != 0 }
"#;
        let prog = check_program(&parse_source(src, "splits.law").unwrap()).unwrap();

        // Filter isolates only IRC §999
        let filtered = find_appellate_split_candidates(&prog, Some("IRC §999"));
        assert_eq!(filtered.len(), 1);
        assert_eq!(filtered[0].target, "IRC §999");
        assert!(filtered[0].executable_compatible);

        // Unfiltered on IRC §162 excludes dead ca2_dead and same-circuit (ca2_live, ca2_same)
        let irc162 = find_appellate_split_candidates(&prog, Some("IRC §162"));
        assert!(
            !irc162
                .iter()
                .any(|c| c.holding_a == "ca2_dead" || c.holding_b == "ca2_dead")
        );
        assert!(!irc162.iter().any(|c| c.circuit_a == c.circuit_b));

        let find_pair = |a: &str, b: &str| {
            irc162
                .iter()
                .find(|c| {
                    (c.holding_a == a && c.holding_b == b) || (c.holding_a == b && c.holding_b == a)
                })
                .expect("pair must exist")
        };

        // Compatible executable pair
        assert!(find_pair("ca2_live", "ca9_live").executable_compatible);
        // Missing body on either side -> false
        assert!(!find_pair("ca2_live", "ca5_decl").executable_compatible);
        assert!(!find_pair("ca5_decl", "ca9_live").executable_compatible);
        // Mismatched return type -> false
        assert!(!find_pair("ca2_live", "ca7_ret").executable_compatible);
        // Mismatched arity -> false
        assert!(!find_pair("ca2_live", "ca8_arity").executable_compatible);
        // Mismatched param type (same arity & return type) -> false
        assert!(!find_pair("ca2_live", "ca11_pty").executable_compatible);
    }

    #[test]
    fn court_binds_forum_and_resolve_binding_holding_cover_all_tiers() {
        assert!(court_binds_forum(&CourtTier::SupremeCourt, "CA2"));
        assert!(court_binds_forum(&CourtTier::SupremeCourt, "SDNY"));

        assert!(court_binds_forum(
            &CourtTier::Appellate(Some("CA2".to_string())),
            "CA2"
        ));
        assert!(court_binds_forum(
            &CourtTier::Appellate(Some("CA2".to_string())),
            "Appellate(CA2)"
        ));
        assert!(!court_binds_forum(
            &CourtTier::Appellate(Some("CA2".to_string())),
            "CA9"
        ));

        assert!(court_binds_forum(&CourtTier::Appellate(None), "Appellate"));
        assert!(!court_binds_forum(&CourtTier::Appellate(None), "CA2"));

        assert!(court_binds_forum(
            &CourtTier::Trial(Some("SDNY".to_string())),
            "SDNY"
        ));
        assert!(court_binds_forum(
            &CourtTier::Trial(Some("SDNY".to_string())),
            "Trial(SDNY)"
        ));
        assert!(!court_binds_forum(
            &CourtTier::Trial(Some("SDNY".to_string())),
            "EDNY"
        ));

        assert!(court_binds_forum(&CourtTier::Trial(None), "Trial"));
        assert!(!court_binds_forum(&CourtTier::Trial(None), "SDNY"));

        let src = r#"
holding ca2_decl court Appellate(CA2) decided 2024-01-01 interprets "IRC §162";
holding ca2_exec court Appellate(CA2) decided 2021-01-01 interprets "IRC §162" (x: Int) -> Bool { x > 0 }
holding ca9_exec court Appellate(CA9) decided 2023-01-01 interprets "IRC §162" (x: Int) -> Bool { x > 10 }
holding other_cite court SupremeCourt decided 2024-01-01 interprets "IRC §999" (x: Int) -> Bool { true }
holding dead_scotus court SupremeCourt decided 2010-01-01 interprets "IRC §162" (x: Int) -> Bool { false }
holding kill_scotus court SupremeCourt decided 2022-01-01 overrules dead_scotus;
"#;
        let prog = check_program(&parse_source(src, "bind.law").unwrap()).unwrap();

        // In 2020: dead_scotus is still live SupremeCourt and binds CA2
        let h_2020 = resolve_binding_holding_for_court(&prog, "IRC §162", "CA2", d(2020, 1, 1))
            .expect("should resolve dead_scotus in 2020");
        assert_eq!(h_2020.name, "dead_scotus");

        // In 2025: dead_scotus is overruled, ca2_decl has no body, other_cite is wrong citation -> ca2_exec binds CA2
        let h_2025 = resolve_binding_holding_for_court(&prog, "IRC §162", "CA2", d(2025, 1, 1))
            .expect("should resolve ca2_exec in 2025");
        assert_eq!(h_2025.name, "ca2_exec");

        // CA5 has no live binding holding on IRC §162 in 2025
        assert!(
            resolve_binding_holding_for_court(&prog, "IRC §162", "CA5", d(2025, 1, 1)).is_none()
        );
    }
}
