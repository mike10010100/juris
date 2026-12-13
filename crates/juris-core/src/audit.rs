use crate::bitemporal::{
    StaticConflict, TemporalGap, find_retroactive_items, find_static_rule_conflicts,
    find_temporal_gaps,
};
use crate::ir::{CheckedProgram, DiscretionarySite, PrecedentStatus};
use crate::precedent::{
    CircuitSplitCandidate, ZombiePrecedentFinding, find_appellate_split_candidates,
    find_zombie_precedents,
};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fmt::Write as _;

/// `cargo-geiger`-style static legal transparency and verification audit report.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AuditReport {
    /// Source filename or package audited.
    pub source_name: String,
    /// Optional `juris.toml` package name when loaded as a package.
    #[serde(default)]
    pub package_name: Option<String>,
    /// Number of source modules in the compiled statute graph.
    #[serde(default)]
    pub module_count: usize,
    /// Ordered module file paths participating in the audit.
    #[serde(default)]
    pub modules: Vec<String>,
    /// Whether the entry source was parsed in literate `.law.md` mode.
    pub is_literate: bool,
    /// Total number of rules in the program.
    pub total_rules: usize,
    /// Number of purely deterministic rules (0 discretionary surfaces).
    pub pure_rules: usize,
    /// Number of rules that may cross a discretionary boundary.
    pub discretionary_rules: usize,
    /// Number of bounded monotonic `fixpoint` rules.
    pub fixpoint_rules: usize,
    /// Percentage of rules that are purely deterministic (`0.0..=100.0`).
    pub formally_verified_pct: f64,
    /// Total number of deontic contracts and statutory floors.
    pub deontic_contracts: usize,
    /// Detailed inventory of every `discretionary` block.
    pub discretionary_sites: Vec<DiscretionarySite>,
    /// Rule and deontic counts grouped by authority tier.
    pub authority_breakdown: BTreeMap<String, usize>,
    /// List of locked `non_derogable` rules and deontic floors.
    pub non_derogable_items: Vec<String>,
    /// Provisions whose `effective_start` precedes their `enacted` date.
    pub retroactive_rules: Vec<RetroactiveFlag>,
    /// Uncovered date gaps between consecutive rule versions.
    pub temporal_gaps: Vec<TemporalGap>,
    /// Unresolved same-tier overlapping rule conflicts.
    pub static_conflicts: Vec<StaticConflict>,
    /// Total judicial case-law holdings declared.
    #[serde(default)]
    pub total_holdings: usize,
    /// Holdings explicitly overruled by higher/en-banc courts.
    #[serde(default)]
    pub overruled_holdings: Vec<String>,
    /// Holdings statutorily abrogated by subsequent legislation.
    #[serde(default)]
    pub abrogated_holdings: Vec<String>,
    /// Live holdings or rules transitively following overruled/abrogated precedent.
    #[serde(default)]
    pub zombie_precedents: Vec<ZombiePrecedentFinding>,
    /// Pairs of live appellate circuits interpreting the same statutory target.
    #[serde(default)]
    pub potential_circuit_splits: Vec<CircuitSplitCandidate>,
    /// Total competing statutory interpretations declared.
    #[serde(default)]
    pub total_interpretations: usize,
    /// Competing statutory interpretations grouped by target (`target -> [name (proponent)]`).
    #[serde(default)]
    pub competing_interpretations: BTreeMap<String, Vec<String>>,
}

/// Audit flag describing a retroactively enacted legal provision (`effective_start < enacted`).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct RetroactiveFlag {
    /// Provision rule name.
    pub name: String,
    /// Governing legal domain.
    pub domain: String,
    /// Effective start date (`YYYY-MM-DD`).
    pub effective_start: String,
    /// Enactment date (`YYYY-MM-DD`).
    pub enacted: String,
    /// Optional statutory citation.
    pub citation: Option<String>,
}

/// Compute a static [`AuditReport`] for a checked `juris` program.
#[allow(clippy::cast_precision_loss)]
pub fn audit_program(program: &CheckedProgram) -> AuditReport {
    let total_rules = program.rules.len();
    let pure_rules = program
        .rules
        .iter()
        .filter(|r| r.inferred_effects.is_pure())
        .count();
    let discretionary_rules = total_rules.saturating_sub(pure_rules);
    let fixpoint_rules = program
        .rules
        .iter()
        .filter(|r| r.inferred_effects.is_fixpoint)
        .count();

    let formally_verified_pct = if total_rules == 0 {
        100.0
    } else {
        ((pure_rules as f64) / (total_rules as f64)) * 100.0
    };

    let mut authority_breakdown: BTreeMap<String, usize> = BTreeMap::new();
    let mut non_derogable_items = Vec::new();

    for r in &program.rules {
        *authority_breakdown
            .entry(r.authority.to_string())
            .or_insert(0) += 1;
        if r.non_derogable {
            non_derogable_items.push(format!("rule {} ({})", r.name, r.authority));
        }
    }
    for d in &program.deontics {
        *authority_breakdown
            .entry(d.authority.to_string())
            .or_insert(0) += 1;
        if d.non_derogable {
            non_derogable_items.push(format!("deontic {} ({})", d.name, d.authority));
        }
    }

    let discretionary_sites: Vec<DiscretionarySite> = program
        .all_discretionary_sites()
        .into_iter()
        .cloned()
        .collect();

    let (retro_rules, _) = find_retroactive_items(program, None);
    let retroactive_rules = retro_rules
        .into_iter()
        .map(|r| RetroactiveFlag {
            name: r.name.clone(),
            domain: r.domain.clone(),
            effective_start: r
                .temporal
                .effective_start
                .map_or_else(String::new, |d| d.to_string()),
            enacted: r
                .temporal
                .enacted
                .map_or_else(String::new, |d| d.to_string()),
            citation: r.decl.cite.clone(),
        })
        .collect();

    let temporal_gaps = find_temporal_gaps(program);
    let static_conflicts = find_static_rule_conflicts(program);

    let total_holdings = program.holdings.len();
    let overruled_holdings: Vec<String> = program
        .holdings
        .iter()
        .filter_map(|h| match &h.status {
            PrecedentStatus::Overruled { by, on } => Some(on.as_ref().map_or_else(
                || format!("`{}` ({}) overruled by `{by}`", h.name, h.court),
                |d| format!("`{}` ({}) overruled by `{by}` on {d}", h.name, h.court),
            )),
            _ => None,
        })
        .collect();
    let abrogated_holdings: Vec<String> = program
        .holdings
        .iter()
        .filter_map(|h| match &h.status {
            PrecedentStatus::AbrogatedByStatute { by, on } => Some(on.as_ref().map_or_else(
                || format!("`{}` ({}) abrogated by `{by}`", h.name, h.court),
                |d| format!("`{}` ({}) abrogated by `{by}` on {d}", h.name, h.court),
            )),
            _ => None,
        })
        .collect();
    let zombie_precedents = find_zombie_precedents(program);
    let potential_circuit_splits = find_appellate_split_candidates(program, None);
    let total_interpretations = program.interpretations.len();
    let mut competing_interpretations: BTreeMap<String, Vec<String>> = BTreeMap::new();
    for interp in &program.interpretations {
        let label = interp.proponent.as_ref().map_or_else(
            || interp.name.clone(),
            |p| format!("{} (by {p})", interp.name),
        );
        competing_interpretations
            .entry(interp.target.clone())
            .or_default()
            .push(label);
    }

    AuditReport {
        source_name: program.source_name.clone(),
        package_name: program.package.as_ref().map(|p| p.name.clone()),
        module_count: program.modules.len().max(1),
        modules: program.modules.iter().map(|m| m.path.clone()).collect(),
        is_literate: program.is_literate,
        total_rules,
        pure_rules,
        discretionary_rules,
        fixpoint_rules,
        formally_verified_pct,
        deontic_contracts: program.deontics.len(),
        discretionary_sites,
        authority_breakdown,
        non_derogable_items,
        retroactive_rules,
        temporal_gaps,
        static_conflicts,
        total_holdings,
        overruled_holdings,
        abrogated_holdings,
        zombie_precedents,
        potential_circuit_splits,
        total_interpretations,
        competing_interpretations,
    }
}

impl AuditReport {
    /// Render a human-readable CLI audit report.
    pub fn render_pretty(&self) -> String {
        let mut out = String::new();
        let _ = writeln!(out, "=== JURIS STATUTORY AUDIT: {} ===", self.source_name);
        if let Some(pkg) = &self.package_name {
            let _ = writeln!(out, "Package: {pkg} ({} module(s))", self.module_count);
        } else if self.module_count > 1 {
            let _ = writeln!(out, "Modules: {} linked files", self.module_count);
        }
        let _ = writeln!(
            out,
            "Mode: {}",
            if self.is_literate {
                "Literate Markdown (.law.md)"
            } else {
                "Standard (.law)"
            }
        );
        let _ = writeln!(
            out,
            "Deterministic Coverage: {:.1}% pure ({}/{} rules pure, {} discretionary, {} fixpoint, {} deontic)",
            self.formally_verified_pct,
            self.pure_rules,
            self.total_rules,
            self.discretionary_rules,
            self.fixpoint_rules,
            self.deontic_contracts
        );

        if !self.authority_breakdown.is_empty() {
            out.push_str("\nAuthority Tiers:\n");
            for (tier, count) in &self.authority_breakdown {
                let _ = writeln!(out, "  - {tier}: {count}");
            }
        }

        if !self.non_derogable_items.is_empty() {
            out.push_str("\nNon-Derogable Floors:\n");
            for item in &self.non_derogable_items {
                let _ = writeln!(out, "  - [LOCKED] {item}");
            }
        }

        let _ = writeln!(
            out,
            "\nDiscretionary Boundaries (`unsafe` surfaces): {}",
            self.discretionary_sites.len()
        );
        for site in &self.discretionary_sites {
            let file_suffix = if self.module_count > 1 && !site.source_file.is_empty() {
                format!(" @ {}", site.source_file)
            } else {
                String::new()
            };
            let _ = writeln!(
                out,
                "  - [{}] in rule `{}`{file_suffix} -> adjudicator: {} | returns: {} | safe harbors: {} ({})",
                site.citation,
                site.rule_name,
                site.adjudicator,
                site.return_type,
                site.safe_harbor_count,
                if site.safe_harbor_names.is_empty() {
                    "none".to_string()
                } else {
                    site.safe_harbor_names.join(", ")
                }
            );
            let _ = writeln!(out, "      question: \"{}\"", site.prompt);
        }

        if !self.retroactive_rules.is_empty() {
            let _ = writeln!(
                out,
                "\nRetroactive Provisions (effective < enacted): {}",
                self.retroactive_rules.len()
            );
            for rf in &self.retroactive_rules {
                let _ = writeln!(
                    out,
                    "  - [RETROACTIVE] `{}` (domain: {}): effective {} < enacted {}",
                    rf.name, rf.domain, rf.effective_start, rf.enacted
                );
            }
        }

        if !self.temporal_gaps.is_empty() {
            let _ = writeln!(
                out,
                "\nTemporal Coverage Gaps: {}",
                self.temporal_gaps.len()
            );
            for g in &self.temporal_gaps {
                let _ = writeln!(
                    out,
                    "  - [GAP] `{}`: {} day(s) uncovered between {} and {}",
                    g.rule_name, g.missing_days, g.previous_end, g.next_start
                );
            }
        }

        if self.static_conflicts.is_empty() {
            out.push_str("\nStatic Same-Tier Conflicts: 0\n");
        } else {
            let _ = writeln!(
                out,
                "\nStatic Same-Tier Conflicts: {}",
                self.static_conflicts.len()
            );
            for c in &self.static_conflicts {
                let _ = writeln!(
                    out,
                    "  - [CONFLICT] target `{}`: `{}` vs `{}` at {} ({})",
                    c.target, c.rule_a, c.rule_b, c.authority, c.overlap_description
                );
            }
        }

        if self.total_holdings > 0 {
            let good_law = self
                .total_holdings
                .saturating_sub(self.overruled_holdings.len() + self.abrogated_holdings.len());
            let _ = writeln!(
                out,
                "\nCase-Law Precedent Holdings: {} total ({good_law} GoodLaw, {} overruled, {} abrogated)",
                self.total_holdings,
                self.overruled_holdings.len(),
                self.abrogated_holdings.len()
            );
            for ov in &self.overruled_holdings {
                let _ = writeln!(out, "  - [OVERRULED] {ov}");
            }
            for ab in &self.abrogated_holdings {
                let _ = writeln!(out, "  - [ABROGATED] {ab}");
            }
            if !self.zombie_precedents.is_empty() {
                let _ = writeln!(
                    out,
                    "  Zombie Precedent Citations: {}",
                    self.zombie_precedents.len()
                );
                for z in &self.zombie_precedents {
                    let _ = writeln!(
                        out,
                        "    - [ZOMBIE] {} `{}` relies on dead precedent `{}` ({}) via {}",
                        z.dependent_kind,
                        z.dependent_name,
                        z.dead_holding,
                        z.dead_status,
                        z.taint_chain.join(" -> ")
                    );
                }
            }
            if !self.potential_circuit_splits.is_empty() {
                let _ = writeln!(
                    out,
                    "  Potential Appellate Circuit Splits: {}",
                    self.potential_circuit_splits.len()
                );
                for cs in &self.potential_circuit_splits {
                    let sym = if cs.executable_compatible {
                        "Z3-verifiable via `verify { no_circuit_split }`"
                    } else {
                        "doctrinal / non-executable"
                    };
                    let _ = writeln!(
                        out,
                        "    - [SPLIT CANDIDATE] `{}` ({}) vs `{}` ({}) on `{}` ({sym})",
                        cs.holding_a, cs.circuit_a, cs.holding_b, cs.circuit_b, cs.target
                    );
                }
            }
        }

        if self.total_interpretations > 0 {
            let _ = writeln!(
                out,
                "\nCompeting Statutory Interpretations: {} across {} target(s)",
                self.total_interpretations,
                self.competing_interpretations.len()
            );
            for (target, list) in &self.competing_interpretations {
                let _ = writeln!(out, "  - `{target}`: {}", list.join(" vs "));
            }
        }

        out
    }
}
