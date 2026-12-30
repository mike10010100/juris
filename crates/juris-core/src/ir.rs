use crate::calendar::{ResolvedCalendar, builtin_calendar};
use crate::manifest::PackageSummary;
use crate::types::Ty;
use juris_syntax::ast::{
    AbrogationSpec, AuthorityTier, CourtTier, DateValue, DeonticDecl, EnumDecl, HoldingDecl,
    InterpretationDecl, OptimizeDecl, PreemptionMode, RepealDecl, RuleDecl, StructDecl,
    TemporalSpec, TestDecl, VerifyDecl,
};
use juris_syntax::span::Span;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};

/// Provenance summary of one source module participating in a [`CheckedProgram`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ModuleSummary {
    /// Display source file path (relative to package root when possible).
    pub path: String,
    /// Optional canonical filesystem path used for cross-package module identity comparison.
    #[serde(default)]
    pub canonical_path: Option<String>,
    /// Optional enclosing `juris.toml` package name.
    pub package: Option<String>,
    /// `true` when compiled from a `.law.md` literate file.
    pub is_literate: bool,
    /// Resolved direct imports from this module (`(resolved_module_path, optional_alias)`).
    pub imports: Vec<(String, Option<String>)>,
    /// Distinct authority tiers active across declarations in this module.
    pub authority_tiers: Vec<String>,
    /// Number of rules declared in this module.
    pub rule_count: usize,
    /// Number of deontic blocks declared in this module.
    pub deontic_count: usize,
    /// Number of `discretionary` sites declared in this module.
    pub discretionary_count: usize,
}

/// Unified checked Core IR for a single-file or multi-file `juris` program.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CheckedProgram {
    /// Root source filename or package display name.
    pub source_name: String,
    /// `true` when compiled from a `.law.md` literate entry file.
    pub is_literate: bool,
    /// Optional `juris.toml` package metadata when loaded from a legal package.
    #[serde(default)]
    pub package: Option<PackageSummary>,
    /// Ordered participating source modules in topological dependency order.
    #[serde(default)]
    pub modules: Vec<ModuleSummary>,
    /// Resolved struct declarations keyed by name.
    pub structs: BTreeMap<String, StructInfo>,
    /// Resolved enum declarations keyed by name.
    pub enums: BTreeMap<String, EnumInfo>,
    /// Declared or referenced adjudicator names.
    pub adjudicators: BTreeSet<String>,
    /// Declared legal party constants.
    pub parties: BTreeSet<String>,
    /// Resolved custom business-day calendars declared in this program (built-ins `Weekdays`,
    /// `USFederal`, and `USBanking` are always available via [`CheckedProgram::resolve_calendar`]).
    #[serde(default)]
    pub calendars: BTreeMap<String, ResolvedCalendar>,
    /// Checked statutory and fixpoint rules.
    pub rules: Vec<CheckedRule>,
    /// Checked competing statutory interpretations.
    #[serde(default)]
    pub interpretations: Vec<CheckedInterpretation>,
    /// Checked judicial case-law holdings.
    #[serde(default)]
    pub holdings: Vec<CheckedHolding>,
    /// Checked statutory repeal directives.
    pub repeals: Vec<CheckedRepeal>,
    /// Checked deontic contracts and statutory floors.
    pub deontics: Vec<CheckedDeontic>,
    /// Checked formal verification blocks.
    pub verifies: Vec<VerifyDecl>,
    /// Checked statutory optimization blocks (`optimize "..." { maximize|minimize ... }`).
    #[serde(default)]
    pub optimizes: Vec<OptimizeDecl>,
    /// Checked executable test blocks.
    pub tests: Vec<TestDecl>,
}

/// Resolved struct type metadata.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StructInfo {
    /// Struct name.
    pub name: String,
    /// Source file that declared this struct.
    #[serde(default)]
    pub source_file: String,
    /// Resolved `(field_name, field_type)` pairs.
    pub fields: Vec<(String, Ty)>,
    /// Original syntax declaration.
    pub decl: StructDecl,
}

/// Resolved enum type metadata.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct EnumInfo {
    /// Enum name.
    pub name: String,
    /// Source file that declared this enum.
    #[serde(default)]
    pub source_file: String,
    /// Resolved `(variant_name, optional_payload_type)` pairs.
    pub variants: Vec<(String, Option<Ty>)>,
    /// Original syntax declaration.
    pub decl: EnumDecl,
}

/// Inferred static effect summary for a checked rule.
#[derive(Debug, Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct EffectSummary {
    /// Adjudicators directly or transitively reachable from this rule.
    pub discretionary_adjudicators: BTreeSet<String>,
    /// Whether this rule carries a deontic effect.
    pub has_deontic: bool,
    /// Whether this rule is a bounded monotonic `fixpoint`.
    pub is_fixpoint: bool,
}

impl EffectSummary {
    /// Return `true` if this rule invokes zero discretionary adjudicators or deontic effects.
    // BTreeSet::is_empty became const in Rust 1.101; allow so Rust 1.100 builds stay clean.
    #[allow(clippy::missing_const_for_fn)]
    pub fn is_pure(&self) -> bool {
        self.discretionary_adjudicators.is_empty() && !self.has_deontic
    }
}

/// Static inventory record for a single `discretionary` block (`unsafe` legal surface).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DiscretionarySite {
    /// Enclosing rule name.
    pub rule_name: String,
    /// Source file where this discretionary boundary was written.
    #[serde(default)]
    pub source_file: String,
    /// Statutory or contractual citation.
    pub citation: String,
    /// Owning adjudicator (`TaxCourt`, `ZoningBoard`, `Jury`, etc.).
    pub adjudicator: String,
    /// Formatted bounded return type contract.
    pub return_type: String,
    /// Count of deterministic `safe_harbor` fast paths shielding this site.
    pub safe_harbor_count: usize,
    /// Names of all `safe_harbor` branches.
    pub safe_harbor_names: Vec<String>,
    /// Structured guiding factors for human adjudication.
    pub factors: Vec<String>,
    /// Prompt question posed to the human adjudicator.
    pub prompt: String,
    /// Original source span.
    pub span: Span,
}

/// Checked rule or fixpoint entry in [`CheckedProgram`].
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CheckedRule {
    /// Rule name.
    pub name: String,
    /// Source file that declared this rule.
    #[serde(default)]
    pub source_file: String,
    /// Resolved `(param_name, param_type)` pairs.
    pub param_types: Vec<(String, Ty)>,
    /// Resolved return type.
    pub return_type: Ty,
    /// Governing authority supremacy tier.
    pub authority: AuthorityTier,
    /// Whether lower tiers are forbidden from overriding or amending this rule.
    pub non_derogable: bool,
    /// 3D legal preemption mode (`None`, `NonDerogable`, `Floor`, `Ceiling`, or `Field`).
    #[serde(default)]
    pub preemption: PreemptionMode,
    /// Governing legal domain (e.g., `"Tax"`, `"Criminal"`, `"Zoning"`).
    pub domain: String,
    /// Bitemporal effective/enacted/sunset dates.
    pub temporal: TemporalSpec,
    /// `true` when `effective_start < enacted`.
    pub is_retroactive: bool,
    /// Statically inferred effect summary.
    pub inferred_effects: EffectSummary,
    /// All `discretionary` sites directly inside this rule's body.
    pub discretionary_sites: Vec<DiscretionarySite>,
    /// Original syntax declaration.
    pub decl: RuleDecl,
}

/// Checked competing statutory interpretation in [`CheckedProgram`].
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CheckedInterpretation {
    /// Interpretation identifier.
    pub name: String,
    /// Target statutory rule name or citation being interpreted.
    pub target: String,
    /// Proponent, agency, party, or interpretive school.
    pub proponent: Option<String>,
    /// Source file that declared this interpretation.
    #[serde(default)]
    pub source_file: String,
    /// Governing authority tier.
    pub authority: AuthorityTier,
    /// 3D preemption mode.
    #[serde(default)]
    pub preemption: PreemptionMode,
    /// Legal domain tag.
    pub domain: String,
    /// Judicial holdings relied upon (`follows`).
    #[serde(default)]
    pub follows: Vec<String>,
    /// Statutory delegations relied upon (`delegated_by`).
    #[serde(default)]
    pub delegated_by: Vec<String>,
    /// Resolved `(param_name, param_type)` pairs.
    pub param_types: Vec<(String, Ty)>,
    /// Resolved return type.
    pub return_type: Ty,
    /// Original syntax declaration.
    pub decl: InterpretationDecl,
}

/// Effective doctrinal status of a judicial [`CheckedHolding`] in the current corpus.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum PrecedentStatus {
    /// Controlling / live precedent (neither overruled nor statutorily abrogated).
    GoodLaw,
    /// Explicitly overruled by a higher or en-banc court holding.
    Overruled {
        /// Overruling holding identifier.
        by: String,
        /// Date on which the overruling holding was decided, if recorded.
        on: Option<DateValue>,
    },
    /// Superseded by subsequent legislation (`abrogated_by`).
    AbrogatedByStatute {
        /// Name or citation of the abrogating statute or rule.
        by: String,
        /// Effective date of legislative abrogation, if recorded.
        on: Option<DateValue>,
    },
}

impl PrecedentStatus {
    /// Return `true` iff this holding is still live (`GoodLaw`).
    pub const fn is_good_law(&self) -> bool {
        matches!(self, Self::GoodLaw)
    }
}

impl std::fmt::Display for PrecedentStatus {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::GoodLaw => write!(f, "GoodLaw"),
            Self::Overruled { by, on } => match on {
                Some(d) => write!(f, "Overruled by `{by}` on {d}"),
                None => write!(f, "Overruled by `{by}`"),
            },
            Self::AbrogatedByStatute { by, on } => match on {
                Some(d) => write!(f, "Abrogated by `{by}` on {d}"),
                None => write!(f, "Abrogated by `{by}`"),
            },
        }
    }
}

/// Checked judicial case-law holding in [`CheckedProgram`].
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CheckedHolding {
    /// Holding identifier.
    pub name: String,
    /// Source file that declared this holding.
    #[serde(default)]
    pub source_file: String,
    /// Deciding court hierarchy tier.
    pub court: CourtTier,
    /// Decision date, if specified.
    pub decided: Option<DateValue>,
    /// Citations or rule names interpreted by this holding.
    pub interprets: Vec<String>,
    /// Prior holdings explicitly overruled.
    pub overrules: Vec<String>,
    /// Prior holdings followed (`follows`).
    pub follows: Vec<String>,
    /// Prior holdings distinguished.
    pub distinguishes: Vec<String>,
    /// Optional statutory abrogation metadata.
    pub abrogated_by: Option<AbrogationSpec>,
    /// Computed overall doctrinal status (`GoodLaw`, `Overruled`, or `AbrogatedByStatute`).
    pub status: PrecedentStatus,
    /// Resolved `(param_name, param_type)` pairs when executable.
    pub param_types: Vec<(String, Ty)>,
    /// Resolved return type when executable.
    pub return_type: Option<Ty>,
    /// Original syntax declaration.
    pub decl: HoldingDecl,
}

/// Checked statutory repeal entry in [`CheckedProgram`].
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CheckedRepeal {
    /// Target rule name being repealed.
    pub target: String,
    /// Source file that declared this repeal.
    #[serde(default)]
    pub source_file: String,
    /// Authority tier enacting the repeal.
    pub authority: AuthorityTier,
    /// Whether the repeal itself is marked `non_derogable`.
    pub non_derogable: bool,
    /// 3D preemption mode on the repeal.
    #[serde(default)]
    pub preemption: PreemptionMode,
    /// Bitemporal effective/enacted dates of the repeal.
    pub temporal: TemporalSpec,
    /// `true` when `effective_start < enacted`.
    pub is_retroactive: bool,
    /// Original syntax declaration.
    pub decl: RepealDecl,
}

/// Checked deontic contract or statutory floor in [`CheckedProgram`].
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CheckedDeontic {
    /// Contract or floor identifier.
    pub name: String,
    /// Source file that declared this deontic block.
    #[serde(default)]
    pub source_file: String,
    /// Resolved `(param_name, param_type)` pairs.
    pub param_types: Vec<(String, Ty)>,
    /// Governing authority tier.
    pub authority: AuthorityTier,
    /// Whether lower-authority contracts cannot derogate from these prohibitions.
    pub non_derogable: bool,
    /// 3D legal preemption mode (`None`, `NonDerogable`, `Floor`, `Ceiling`, or `Field`).
    #[serde(default)]
    pub preemption: PreemptionMode,
    /// Legal domain tag.
    pub domain: String,
    /// Bitemporal effective/enacted dates.
    pub temporal: TemporalSpec,
    /// `true` when `effective_start < enacted`.
    pub is_retroactive: bool,
    /// Original syntax declaration.
    pub decl: DeonticDecl,
}

impl CheckedProgram {
    /// Return all rules matching `name`.
    pub fn find_rules_by_name(&self, name: &str) -> Vec<&CheckedRule> {
        self.rules.iter().filter(|r| r.name == name).collect()
    }

    /// Look up a deontic contract or statutory floor by name.
    pub fn find_deontic(&self, name: &str) -> Option<&CheckedDeontic> {
        self.deontics.iter().find(|d| d.name == name)
    }

    /// Look up a judicial case-law holding by name.
    pub fn find_holding(&self, name: &str) -> Option<&CheckedHolding> {
        self.holdings.iter().find(|h| h.name == name)
    }

    /// Look up a competing statutory interpretation by name.
    pub fn find_interpretation(&self, name: &str) -> Option<&CheckedInterpretation> {
        self.interpretations.iter().find(|i| i.name == name)
    }

    /// Return all competing interpretations targeting `target`.
    pub fn interpretations_for(&self, target: &str) -> Vec<&CheckedInterpretation> {
        self.interpretations
            .iter()
            .filter(|i| i.target == target)
            .collect()
    }

    /// Return a flat list of every `discretionary` site across all rules in the program.
    pub fn all_discretionary_sites(&self) -> Vec<&DiscretionarySite> {
        self.rules
            .iter()
            .flat_map(|r| r.discretionary_sites.iter())
            .collect()
    }

    /// Resolve a business-day calendar by name (checking declared `calendar` blocks first,
    /// then built-in presets `Weekdays`, `USFederal`, and `USBanking`).
    pub fn resolve_calendar(&self, name: &str) -> Option<ResolvedCalendar> {
        self.calendars
            .get(name)
            .cloned()
            .or_else(|| builtin_calendar(name))
    }
}
