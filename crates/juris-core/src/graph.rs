use crate::ir::{CheckedProgram, ModuleSummary};
use crate::manifest::PackageSummary;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fmt::Write as _;

/// Directed module import dependency edge in a [`StatuteGraph`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ImportEdge {
    /// Importing module path.
    pub from: String,
    /// Imported module path.
    pub to: String,
    /// Optional local module alias (`import "..." as alias;`).
    pub alias: Option<String>,
}

/// Kind of normative legal relationship between two declarations across a statute graph.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum NormativeEdgeKind {
    /// Explicit defeasible `overrides` relationship.
    Overrides,
    /// Explicit bitemporal `amends` relationship.
    Amends,
    /// Explicit `repeals` directive.
    Repeals,
    /// Higher-authority `non_derogable` statutory floor constraining a lower-authority contract/ordinance.
    NonDerogableFloor,
    /// Judicial holding overruling an earlier holding (`overrules`).
    Overrules,
    /// Holding or statutory/regulatory rule relying on a judicial holding (`follows`).
    Follows,
    /// Judicial holding distinguishing a prior holding (`distinguishes`).
    Distinguishes,
    /// Legislative abrogation overriding a judicial holding (`abrogated_by`).
    Abrogates,
    /// Judicial holding interpreting a statutory rule or citation (`interprets`).
    Interprets,
}

impl NormativeEdgeKind {
    /// Short human-readable label for CLI and graph rendering.
    pub const fn label(self) -> &'static str {
        match self {
            Self::Overrides => "overrides",
            Self::Amends => "amends",
            Self::Repeals => "repeals",
            Self::NonDerogableFloor => "non_derogable floor over",
            Self::Overrules => "overrules",
            Self::Follows => "follows",
            Self::Distinguishes => "distinguishes",
            Self::Abrogates => "abrogates",
            Self::Interprets => "interprets",
        }
    }
}

/// Normative legal edge linking two rules or deontic provisions (possibly across files & authority tiers).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct NormativeEdge {
    /// Relationship kind.
    pub kind: NormativeEdgeKind,
    /// Originating declaration name.
    pub from_item: String,
    /// Originating module path.
    pub from_file: String,
    /// Originating authority tier.
    pub from_authority: String,
    /// Target declaration name.
    pub to_item: String,
    /// Target module path.
    pub to_file: String,
    /// Target authority tier.
    pub to_authority: String,
    /// `true` when the relationship crosses two distinct source files.
    pub cross_file: bool,
}

/// Complete multi-file statutory dependency and normative authority graph.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StatuteGraph {
    /// Root source or package display name.
    pub root_name: String,
    /// Optional `juris.toml` package summary.
    pub package: Option<PackageSummary>,
    /// Modules in topological dependency order.
    pub modules: Vec<ModuleSummary>,
    /// Directed module `import` edges.
    pub import_edges: Vec<ImportEdge>,
    /// Normative `overrides`, `amends`, `repeals`, and `non_derogable` floor edges.
    pub normative_edges: Vec<NormativeEdge>,
}

impl StatuteGraph {
    /// Extract a complete [`StatuteGraph`] from a [`CheckedProgram`].
    pub fn from_program(program: &CheckedProgram) -> Self {
        let mut import_edges = Vec::new();
        for m in &program.modules {
            for (target, alias) in &m.imports {
                import_edges.push(ImportEdge {
                    from: m.path.clone(),
                    to: target.clone(),
                    alias: alias.clone(),
                });
            }
        }

        let mut normative_edges = Vec::new();

        // Rule `overrides` and `amends` edges
        for rule in &program.rules {
            if let Some(target_name) = &rule.decl.overrides {
                for target in program.rules.iter().filter(|t| &t.name == target_name) {
                    normative_edges.push(NormativeEdge {
                        kind: NormativeEdgeKind::Overrides,
                        from_item: rule.name.clone(),
                        from_file: rule.source_file.clone(),
                        from_authority: rule.authority.to_string(),
                        to_item: target.name.clone(),
                        to_file: target.source_file.clone(),
                        to_authority: target.authority.to_string(),
                        cross_file: rule.source_file != target.source_file,
                    });
                }
            }
            if let Some(target_name) = &rule.decl.amends {
                for target in program.rules.iter().filter(|t| &t.name == target_name) {
                    normative_edges.push(NormativeEdge {
                        kind: NormativeEdgeKind::Amends,
                        from_item: rule.name.clone(),
                        from_file: rule.source_file.clone(),
                        from_authority: rule.authority.to_string(),
                        to_item: target.name.clone(),
                        to_file: target.source_file.clone(),
                        to_authority: target.authority.to_string(),
                        cross_file: rule.source_file != target.source_file,
                    });
                }
            }
        }

        // Repeal edges
        for rep in &program.repeals {
            for target in program.rules.iter().filter(|t| t.name == rep.target) {
                normative_edges.push(NormativeEdge {
                    kind: NormativeEdgeKind::Repeals,
                    from_item: format!("repeal({})", rep.target),
                    from_file: rep.source_file.clone(),
                    from_authority: rep.authority.to_string(),
                    to_item: target.name.clone(),
                    to_file: target.source_file.clone(),
                    to_authority: target.authority.to_string(),
                    cross_file: rep.source_file != target.source_file,
                });
            }
        }

        // Non-derogable statutory deontic floor edges constraining lower-tier deontics
        for floor in program.deontics.iter().filter(|d| d.non_derogable) {
            for lower in &program.deontics {
                if lower.authority.rank() < floor.authority.rank() {
                    normative_edges.push(NormativeEdge {
                        kind: NormativeEdgeKind::NonDerogableFloor,
                        from_item: floor.name.clone(),
                        from_file: floor.source_file.clone(),
                        from_authority: floor.authority.to_string(),
                        to_item: lower.name.clone(),
                        to_file: lower.source_file.clone(),
                        to_authority: lower.authority.to_string(),
                        cross_file: floor.source_file != lower.source_file,
                    });
                }
            }
        }

        // Case-law precedent edges (`overrules`, `follows`, `distinguishes`, `abrogates`, `interprets`)
        for h in &program.holdings {
            let from_auth = h.court.to_string();
            for ov in &h.overrules {
                if let Some(target) = program.find_holding(ov) {
                    normative_edges.push(NormativeEdge {
                        kind: NormativeEdgeKind::Overrules,
                        from_item: h.name.clone(),
                        from_file: h.source_file.clone(),
                        from_authority: from_auth.clone(),
                        to_item: target.name.clone(),
                        to_file: target.source_file.clone(),
                        to_authority: target.court.to_string(),
                        cross_file: h.source_file != target.source_file,
                    });
                }
            }
            for fol in &h.follows {
                if let Some(target) = program.find_holding(fol) {
                    normative_edges.push(NormativeEdge {
                        kind: NormativeEdgeKind::Follows,
                        from_item: h.name.clone(),
                        from_file: h.source_file.clone(),
                        from_authority: from_auth.clone(),
                        to_item: target.name.clone(),
                        to_file: target.source_file.clone(),
                        to_authority: target.court.to_string(),
                        cross_file: h.source_file != target.source_file,
                    });
                }
            }
            for dist in &h.distinguishes {
                if let Some(target) = program.find_holding(dist) {
                    normative_edges.push(NormativeEdge {
                        kind: NormativeEdgeKind::Distinguishes,
                        from_item: h.name.clone(),
                        from_file: h.source_file.clone(),
                        from_authority: from_auth.clone(),
                        to_item: target.name.clone(),
                        to_file: target.source_file.clone(),
                        to_authority: target.court.to_string(),
                        cross_file: h.source_file != target.source_file,
                    });
                }
            }
            if let Some(ab) = &h.abrogated_by {
                let (by_file, by_auth) =
                    program.rules.iter().find(|r| r.name == ab.by).map_or_else(
                        || (h.source_file.clone(), "Statute".to_string()),
                        |r| (r.source_file.clone(), r.authority.to_string()),
                    );
                normative_edges.push(NormativeEdge {
                    kind: NormativeEdgeKind::Abrogates,
                    from_item: ab.by.clone(),
                    from_file: by_file.clone(),
                    from_authority: by_auth,
                    to_item: h.name.clone(),
                    to_file: h.source_file.clone(),
                    to_authority: from_auth.clone(),
                    cross_file: by_file != h.source_file,
                });
            }
            for interp in &h.interprets {
                if let Some(rule) = program.rules.iter().find(|r| r.name == *interp) {
                    normative_edges.push(NormativeEdge {
                        kind: NormativeEdgeKind::Interprets,
                        from_item: h.name.clone(),
                        from_file: h.source_file.clone(),
                        from_authority: from_auth.clone(),
                        to_item: rule.name.clone(),
                        to_file: rule.source_file.clone(),
                        to_authority: rule.authority.to_string(),
                        cross_file: h.source_file != rule.source_file,
                    });
                }
            }
        }
        // Statutory/regulatory rules relying on judicial holdings (`rule ... follows <holding>`)
        for r in &program.rules {
            for fol in &r.decl.follows {
                if let Some(target) = program.find_holding(fol) {
                    normative_edges.push(NormativeEdge {
                        kind: NormativeEdgeKind::Follows,
                        from_item: r.name.clone(),
                        from_file: r.source_file.clone(),
                        from_authority: r.authority.to_string(),
                        to_item: target.name.clone(),
                        to_file: target.source_file.clone(),
                        to_authority: target.court.to_string(),
                        cross_file: r.source_file != target.source_file,
                    });
                }
            }
        }

        Self {
            root_name: program.source_name.clone(),
            package: program.package.clone(),
            modules: program.modules.clone(),
            import_edges,
            normative_edges,
        }
    }

    /// Render a readable CLI statutory graph report.
    pub fn render_pretty(&self) -> String {
        let mut out = String::new();
        let _ = writeln!(out, "=== JURIS STATUTE GRAPH: {} ===", self.root_name);
        if let Some(pkg) = &self.package {
            let _ = write!(out, "Package: {} v{}", pkg.name, pkg.version);
            if let Some(j) = &pkg.jurisdiction {
                let _ = write!(out, " [jurisdiction: {j}]");
            }
            out.push('\n');
            if let Some(desc) = &pkg.description {
                let _ = writeln!(out, "Description: {desc}");
            }
        }
        let _ = writeln!(
            out,
            "Modules: {} | Import Edges: {} | Normative Edges: {}\n",
            self.modules.len(),
            self.import_edges.len(),
            self.normative_edges.len()
        );

        out.push_str("Modules (topological dependency order):\n");
        for m in &self.modules {
            let mode = if m.is_literate { ".law.md" } else { ".law" };
            let tiers = if m.authority_tiers.is_empty() {
                "types/declarations only".to_string()
            } else {
                m.authority_tiers.join(", ")
            };
            let _ = writeln!(
                out,
                "  - {} ({mode}) [{}] — {} rule(s), {} deontic(s), {} discretionary site(s)",
                m.path, tiers, m.rule_count, m.deontic_count, m.discretionary_count
            );
            for (imp, alias) in &m.imports {
                if let Some(a) = alias {
                    let _ = writeln!(out, "      imports `{imp}` as `{a}`");
                } else {
                    let _ = writeln!(out, "      imports `{imp}`");
                }
            }
        }

        if !self.normative_edges.is_empty() {
            out.push_str("\nNormative Authority & Amendment Edges:\n");
            for e in &self.normative_edges {
                let scope = if e.cross_file {
                    "CROSS-FILE"
                } else {
                    "same-file"
                };
                let _ = writeln!(
                    out,
                    "  - [{scope}] `{}` ({}, {}) --[{}]--> `{}` ({}, {})",
                    e.from_item,
                    e.from_authority,
                    e.from_file,
                    e.kind.label(),
                    e.to_item,
                    e.to_authority,
                    e.to_file
                );
            }
        }
        out
    }

    /// Render a Mermaid `flowchart TD` diagram of module imports and cross-file authority links.
    pub fn render_mermaid(&self) -> String {
        let mut out = String::from("flowchart TD\n");
        let mut ids: BTreeMap<String, String> = BTreeMap::new();
        for (idx, m) in self.modules.iter().enumerate() {
            let id = format!("m{idx}");
            let tiers = if m.authority_tiers.is_empty() {
                "Shared Types".to_string()
            } else {
                m.authority_tiers.join(", ")
            };
            let label = escape_graph_label(&format!(
                "{} | {} ({} rules, {} disc)",
                m.path, tiers, m.rule_count, m.discretionary_count
            ));
            let _ = writeln!(out, "    {id}[\"{label}\"]");
            ids.insert(m.path.clone(), id);
        }
        for edge in &self.import_edges {
            if let (Some(from_id), Some(to_id)) = (ids.get(&edge.from), ids.get(&edge.to)) {
                let lbl = edge
                    .alias
                    .as_ref()
                    .map_or_else(|| "imports".to_string(), |a| format!("imports as {a}"));
                let _ = writeln!(out, "    {from_id} -->|\"{lbl}\"| {to_id}");
            }
        }
        for edge in &self.normative_edges {
            if edge.cross_file
                && let (Some(from_id), Some(to_id)) =
                    (ids.get(&edge.from_file), ids.get(&edge.to_file))
            {
                let lbl = escape_graph_label(&format!(
                    "{}: {} -> {}",
                    edge.kind.label(),
                    edge.from_item,
                    edge.to_item
                ));
                let _ = writeln!(out, "    {from_id} -.->|\"{lbl}\"| {to_id}");
            }
        }
        out
    }

    /// Render a Graphviz DOT digraph of module imports and cross-file authority links.
    pub fn render_dot(&self) -> String {
        let mut out =
            String::from("digraph juris_statutes {\n  rankdir=TB;\n  node [shape=box];\n");
        let mut ids: BTreeMap<String, String> = BTreeMap::new();
        for (idx, m) in self.modules.iter().enumerate() {
            let id = format!("m{idx}");
            let tiers = if m.authority_tiers.is_empty() {
                "Shared Types".to_string()
            } else {
                m.authority_tiers.join(", ")
            };
            let label = escape_graph_label(&format!(
                "{}\\n[{}]\\n{} rules | {} deontics | {} disc",
                m.path, tiers, m.rule_count, m.deontic_count, m.discretionary_count
            ));
            let _ = writeln!(out, "  {id} [label=\"{label}\"];");
            ids.insert(m.path.clone(), id);
        }
        for edge in &self.import_edges {
            if let (Some(from_id), Some(to_id)) = (ids.get(&edge.from), ids.get(&edge.to)) {
                let lbl = edge
                    .alias
                    .as_ref()
                    .map_or_else(|| "imports".to_string(), |a| format!("imports as {a}"));
                let _ = writeln!(out, "  {from_id} -> {to_id} [label=\"{lbl}\"];");
            }
        }
        for edge in &self.normative_edges {
            if edge.cross_file
                && let (Some(from_id), Some(to_id)) =
                    (ids.get(&edge.from_file), ids.get(&edge.to_file))
            {
                let lbl = escape_graph_label(&format!(
                    "{}: {} -> {}",
                    edge.kind.label(),
                    edge.from_item,
                    edge.to_item
                ));
                let _ = writeln!(
                    out,
                    "  {from_id} -> {to_id} [style=dashed, label=\"{lbl}\"];"
                );
            }
        }
        out.push_str("}\n");
        out
    }
}

fn escape_graph_label(s: &str) -> String {
    s.replace('"', "'")
}
