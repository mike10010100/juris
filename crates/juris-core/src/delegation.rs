use crate::ir::CheckedProgram;
use juris_syntax::ast::NormKind;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::fmt::Write as _;

/// Single downstream legal provision invalidated when an upstream delegation, statutory power,
/// rule, or judicial holding is vacated (e.g., under *Loper Bright* / Major Questions vacatur).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CascadeImpact {
    /// Kind of invalidated declaration (`"power"`, `"rule"`, `"deontic"`, `"interpretation"`, `"holding"`).
    pub kind: String,
    /// Declaration name (or `Deontic::power_id` for a Hohfeldian power clause).
    pub name: String,
    /// Governing authority tier or court label.
    pub authority: String,
    /// Source file declaring this provision.
    pub source_file: String,
    /// Optional statutory/regulatory/case citation.
    pub citation: Option<String>,
    /// Shortest invalidation chain from a vacated root down to this provision.
    pub invalidation_chain: Vec<String>,
    /// Number of delegation/reliance hops from the vacated root (`1` = direct dependent).
    pub depth: usize,
}

/// Aggregate transitive invalidation report returned by [`analyze_delegation_cascade`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DelegationCascadeReport {
    /// Source filename or package analyzed.
    pub source_name: String,
    /// Vacated root authorities, powers, rules, or holdings supplied as input.
    pub vacated_roots: Vec<String>,
    /// Vacated roots that did not match any known declaration in the program.
    pub unknown_roots: Vec<String>,
    /// Total count of invalidated downstream provisions (excluding the vacated roots themselves).
    pub total_invalidated: usize,
    /// Count of invalidated statutory/regulatory rules.
    pub invalidated_rules: usize,
    /// Count of invalidated deontic contracts or regulatory delegations.
    pub invalidated_deontics: usize,
    /// Count of invalidated Hohfeldian `power` clauses.
    pub invalidated_powers: usize,
    /// Count of invalidated statutory `interpretation`s.
    pub invalidated_interpretations: usize,
    /// Count of invalidated judicial `holding`s.
    pub invalidated_holdings: usize,
    /// Ordered list of all downstream cascade impacts (sorted by hop depth, then name).
    pub impacts: Vec<CascadeImpact>,
}

impl DelegationCascadeReport {
    /// Render a human-readable CLI delegation cascade report.
    pub fn render_pretty(&self) -> String {
        let mut out = String::new();
        let _ = writeln!(
            out,
            "=== JURIS DELEGATION INVALIDATION CASCADE: {} ===",
            self.source_name
        );
        let _ = writeln!(out, "Vacated Root(s): {}", self.vacated_roots.join(", "));
        if !self.unknown_roots.is_empty() {
            let _ = writeln!(
                out,
                "Warning: unknown root target(s) not declared in corpus: {}",
                self.unknown_roots.join(", ")
            );
        }
        let _ = writeln!(
            out,
            "Blast Radius: {} downstream provision(s) invalidated ({} rule(s), {} deontic(s), {} power(s), {} interpretation(s), {} holding(s))",
            self.total_invalidated,
            self.invalidated_rules,
            self.invalidated_deontics,
            self.invalidated_powers,
            self.invalidated_interpretations,
            self.invalidated_holdings,
        );
        if self.impacts.is_empty() {
            out.push_str("\nNo downstream provisions depend on the vacated root(s).\n");
            return out;
        }
        out.push_str("\nInvalidated Downstream Provisions:\n");
        for imp in &self.impacts {
            let cite_suffix = imp
                .citation
                .as_ref()
                .map_or_else(String::new, |c| format!(" [{c}]"));
            let _ = writeln!(
                out,
                "  - [depth {}] ({}) `{}` ({}){cite_suffix}",
                imp.depth, imp.kind, imp.name, imp.authority
            );
            let _ = writeln!(out, "      chain: {}", imp.invalidation_chain.join(" -> "));
        }
        out
    }
}

#[derive(Debug, Clone)]
struct NodeMeta {
    kind: &'static str,
    name: String,
    authority: String,
    source_file: String,
    citation: Option<String>,
}

/// Trace the exact transitive invalidation blast radius when one or more statutory delegations,
/// Hohfeldian `power` clauses (`Deontic::clause_id`), rules, or judicial holdings are vacated.
pub fn analyze_delegation_cascade(
    program: &CheckedProgram,
    vacated_roots: &[String],
) -> DelegationCascadeReport {
    let mut nodes: BTreeMap<String, NodeMeta> = BTreeMap::new();
    // Directed dependency edges: parent_authority -> Vec<dependent_node_key>
    let mut dependents: BTreeMap<String, Vec<String>> = BTreeMap::new();

    for d in &program.deontics {
        nodes.insert(
            d.name.clone(),
            NodeMeta {
                kind: "deontic",
                name: d.name.clone(),
                authority: d.authority.to_string(),
                source_file: d.source_file.clone(),
                citation: d.decl.cite.clone(),
            },
        );
        for parent in &d.decl.delegated_by {
            dependents
                .entry(parent.clone())
                .or_default()
                .push(d.name.clone());
        }
        for c in &d.decl.clauses {
            if c.kind == NormKind::Power {
                let power_key = format!("{}::{}", d.name, c.id);
                nodes.insert(
                    power_key.clone(),
                    NodeMeta {
                        kind: "power",
                        name: power_key.clone(),
                        authority: d.authority.to_string(),
                        source_file: d.source_file.clone(),
                        citation: d.decl.cite.clone(),
                    },
                );
                // Vacating the enclosing deontic statute vacates all powers it confers.
                dependents
                    .entry(d.name.clone())
                    .or_default()
                    .push(power_key);
            }
        }
    }

    for r in &program.rules {
        nodes.insert(
            r.name.clone(),
            NodeMeta {
                kind: "rule",
                name: r.name.clone(),
                authority: r.authority.to_string(),
                source_file: r.source_file.clone(),
                citation: r.decl.cite.clone(),
            },
        );
        for parent in &r.decl.delegated_by {
            dependents
                .entry(parent.clone())
                .or_default()
                .push(r.name.clone());
        }
        for h in &r.decl.follows {
            dependents
                .entry(h.clone())
                .or_default()
                .push(r.name.clone());
        }
        if let Some(base) = &r.decl.amends {
            dependents
                .entry(base.clone())
                .or_default()
                .push(r.name.clone());
        }
        if let Some(base) = &r.decl.overrides {
            dependents
                .entry(base.clone())
                .or_default()
                .push(r.name.clone());
        }
    }

    for interp in &program.interpretations {
        nodes.insert(
            interp.name.clone(),
            NodeMeta {
                kind: "interpretation",
                name: interp.name.clone(),
                authority: interp.authority.to_string(),
                source_file: interp.source_file.clone(),
                citation: interp.decl.cite.clone(),
            },
        );
        for parent in &interp.delegated_by {
            dependents
                .entry(parent.clone())
                .or_default()
                .push(interp.name.clone());
        }
        for h in &interp.follows {
            dependents
                .entry(h.clone())
                .or_default()
                .push(interp.name.clone());
        }
        if nodes.contains_key(&interp.target) {
            dependents
                .entry(interp.target.clone())
                .or_default()
                .push(interp.name.clone());
        }
    }

    for h in &program.holdings {
        nodes.insert(
            h.name.clone(),
            NodeMeta {
                kind: "holding",
                name: h.name.clone(),
                authority: h.court.to_string(),
                source_file: h.source_file.clone(),
                citation: h.decl.cite.clone(),
            },
        );
        for parent in &h.follows {
            dependents
                .entry(parent.clone())
                .or_default()
                .push(h.name.clone());
        }
    }

    let mut unknown_roots = Vec::new();
    let mut visited: BTreeSet<String> = BTreeSet::new();
    let mut queue: VecDeque<Vec<String>> = VecDeque::new();

    for root in vacated_roots {
        if !nodes.contains_key(root) && !dependents.contains_key(root) {
            unknown_roots.push(root.clone());
        }
        if visited.insert(root.clone()) {
            queue.push_back(vec![root.clone()]);
        }
    }

    let mut impacts: Vec<CascadeImpact> = Vec::new();
    while let Some(chain) = queue.pop_front() {
        let Some(curr) = chain.last() else {
            continue;
        };
        let Some(children) = dependents.get(curr) else {
            continue;
        };
        for child in children {
            if !visited.insert(child.clone()) {
                continue;
            }
            let mut next_chain = chain.clone();
            next_chain.push(child.clone());
            if let Some(meta) = nodes.get(child) {
                impacts.push(CascadeImpact {
                    kind: meta.kind.to_string(),
                    name: meta.name.clone(),
                    authority: meta.authority.clone(),
                    source_file: meta.source_file.clone(),
                    citation: meta.citation.clone(),
                    depth: next_chain.len().saturating_sub(1),
                    invalidation_chain: next_chain.clone(),
                });
            }
            queue.push_back(next_chain);
        }
    }

    impacts.sort_by(|a, b| a.depth.cmp(&b.depth).then_with(|| a.name.cmp(&b.name)));

    let invalidated_rules = impacts.iter().filter(|i| i.kind == "rule").count();
    let invalidated_deontics = impacts.iter().filter(|i| i.kind == "deontic").count();
    let invalidated_powers = impacts.iter().filter(|i| i.kind == "power").count();
    let invalidated_interpretations = impacts
        .iter()
        .filter(|i| i.kind == "interpretation")
        .count();
    let invalidated_holdings = impacts.iter().filter(|i| i.kind == "holding").count();

    DelegationCascadeReport {
        source_name: program.source_name.clone(),
        vacated_roots: vacated_roots.to_vec(),
        unknown_roots,
        total_invalidated: impacts.len(),
        invalidated_rules,
        invalidated_deontics,
        invalidated_powers,
        invalidated_interpretations,
        invalidated_holdings,
        impacts,
    }
}

/// Return `true` when `raw` looks like an internal `juris` identifier or `Deontic::power` reference
/// (as opposed to an external statutory citation string like `"42 U.S.C. § 7411"`).
pub fn is_internal_delegation_ref(raw: &str) -> bool {
    !raw.is_empty()
        && raw
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || c == '_' || c == ':')
}
