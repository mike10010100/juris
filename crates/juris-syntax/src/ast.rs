use crate::span::Span;
use serde::{Deserialize, Serialize};
use std::fmt;

/// Parsed root AST for a `.law` or literate `.law.md` compilation unit.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Program {
    /// Original source filename.
    pub source_name: String,
    /// `true` if parsed from a literate Markdown `.law.md` file.
    pub is_literate: bool,
    /// Top-level legal declarations and verification/test blocks.
    pub items: Vec<Item>,
}

/// Legal supremacy authority tier.
///
/// Follows U.S. Supremacy Clause hierarchy (*Fidelity Federal Savings & Loan Ass'n v. de la Cuesta*,
/// 458 U.S. 141 (1982)): valid federal agency regulations preempt state statutes, while state
/// regulations sit beneath state statutes.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum AuthorityTier {
    /// Private agreement (`rank = 0`).
    Contract,
    /// Municipal or county ordinance (`rank = 1`).
    Local(Option<String>),
    /// State or provincial administrative agency regulation (`rank = 2`).
    RegulationState(Option<String>),
    /// State or provincial statute (`rank = 3`).
    StatuteState(Option<String>),
    /// Federal or national administrative agency regulation (`rank = 4`).
    RegulationFederal(Option<String>),
    /// Federal or national statute (`rank = 5`).
    StatuteFederal,
    /// Constitutional provision (`rank = 6`).
    Constitution,
}

/// 3D legal preemption discipline governing how lower-authority tiers interact with a provision.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default, Serialize, Deserialize)]
pub enum PreemptionMode {
    /// Standard defeasible authority (no preemption lock).
    #[default]
    None,
    /// Hard non-derogable lock (`non_derogable`): lower tiers cannot override, amend, or repeal.
    NonDerogable,
    /// **Floor preemption** (`floor`): lower tiers may impose stricter / greater protections
    /// (`lower(x) >= floor(x)` or `floor(x) => lower(x)`), verified via Z3 `preemption_sound`,
    /// but cannot repeal or drop below the floor.
    Floor,
    /// **Ceiling preemption** (`ceiling`): lower tiers may impose narrower / lesser obligations
    /// (`lower(x) <= ceiling(x)` or `lower(x) => ceiling(x)`), verified via Z3 `preemption_sound`,
    /// but cannot repeal or exceed the ceiling.
    Ceiling,
    /// **Field preemption** (`field`): higher tier occupies the entire legal `domain`; no lower-tier
    /// rule or deontic declaration may exist in that domain (`E0304`).
    Field,
}

impl PreemptionMode {
    /// Return `true` when this mode acts as a non-derogable statutory floor or field lock.
    pub const fn is_non_derogable_floor(self) -> bool {
        matches!(self, Self::NonDerogable | Self::Floor | Self::Field)
    }

    /// Normalize legacy `(preemption, non_derogable)` pairs so deserialized ASTs with
    /// `non_derogable = true` and default `PreemptionMode::None` behave as `NonDerogable`.
    #[must_use]
    pub const fn normalize(self, non_derogable: bool) -> Self {
        if matches!(self, Self::None) && non_derogable {
            Self::NonDerogable
        } else {
            self
        }
    }
}

impl fmt::Display for PreemptionMode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::None => write!(f, "none"),
            Self::NonDerogable => write!(f, "non_derogable"),
            Self::Floor => write!(f, "floor"),
            Self::Ceiling => write!(f, "ceiling"),
            Self::Field => write!(f, "field"),
        }
    }
}

impl AuthorityTier {
    /// Numeric supremacy rank:
    /// `Constitution (6)` > `StatuteFederal (5)` > `RegulationFederal (4)` >
    /// `StatuteState (3)` > `RegulationState (2)` > `Local (1)` > `Contract (0)`.
    pub const fn rank(&self) -> u8 {
        match self {
            Self::Contract => 0,
            Self::Local(_) => 1,
            Self::RegulationState(_) => 2,
            Self::StatuteState(_) => 3,
            Self::RegulationFederal(_) => 4,
            Self::StatuteFederal => 5,
            Self::Constitution => 6,
        }
    }
}

impl fmt::Display for AuthorityTier {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Constitution => write!(f, "Constitution"),
            Self::StatuteFederal => write!(f, "Statute(Federal)"),
            Self::StatuteState(Some(s)) => write!(f, "Statute(State:{s})"),
            Self::StatuteState(None) => write!(f, "Statute(State)"),
            Self::RegulationFederal(Some(a)) => write!(f, "Regulation(Federal:{a})"),
            Self::RegulationFederal(None) => write!(f, "Regulation(Federal)"),
            Self::RegulationState(Some(s)) => write!(f, "Regulation(State:{s})"),
            Self::RegulationState(None) => write!(f, "Regulation(State)"),
            Self::Local(Some(l)) => write!(f, "Local({l})"),
            Self::Local(None) => write!(f, "Local"),
            Self::Contract => write!(f, "Contract"),
        }
    }
}

/// Ordered evidentiary standard lattice used for burden-of-proof subtyping.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum EvidenceStandard {
    /// No evidentiary support (`0`).
    Unproven = 0,
    /// Pleading allegation (`1`).
    Alleged = 1,
    /// Terry-stop investigative threshold (`2`).
    ReasonableSuspicion = 2,
    /// Warrant / arrest threshold (`3`).
    ProbableCause = 3,
    /// Civil >50% standard (`4`).
    Preponderance = 4,
    /// Heightened civil fraud/equity standard (`5`).
    ClearAndConvincing = 5,
    /// Criminal conviction threshold (`6`).
    BeyondReasonableDoubt = 6,
    /// Undisputed or stipulated fact (`7`).
    Stipulated = 7,
}

impl EvidenceStandard {
    /// Parse an evidentiary standard identifier into its enum variant.
    pub fn from_name(name: &str) -> Option<Self> {
        Some(match name {
            "Unproven" => Self::Unproven,
            "Alleged" => Self::Alleged,
            "ReasonableSuspicion" => Self::ReasonableSuspicion,
            "ProbableCause" => Self::ProbableCause,
            "Preponderance" => Self::Preponderance,
            "ClearAndConvincing" => Self::ClearAndConvincing,
            "BeyondReasonableDoubt" => Self::BeyondReasonableDoubt,
            "Stipulated" => Self::Stipulated,
            _ => return None,
        })
    }
}

impl fmt::Display for EvidenceStandard {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{self:?}")
    }
}

/// Exact Gregorian calendar date (`YYYY-MM-DD`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct DateValue {
    /// Calendar year.
    pub year: i32,
    /// Calendar month (`1..=12`).
    pub month: u8,
    /// Calendar day (`1..=31`).
    pub day: u8,
}

impl fmt::Display for DateValue {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:04}-{:02}-{:02}", self.year, self.month, self.day)
    }
}

/// ISO-8601 day of week (`Monday = 1` .. `Sunday = 7`).
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum Weekday {
    /// Monday (`1`).
    Monday = 1,
    /// Tuesday (`2`).
    Tuesday = 2,
    /// Wednesday (`3`).
    Wednesday = 3,
    /// Thursday (`4`).
    Thursday = 4,
    /// Friday (`5`).
    Friday = 5,
    /// Saturday (`6`).
    Saturday = 6,
    /// Sunday (`7`).
    Sunday = 7,
}

impl Weekday {
    /// Parse a weekday name (full or 3-letter abbreviation, case-insensitive).
    pub fn from_name(name: &str) -> Option<Self> {
        match name.to_ascii_lowercase().as_str() {
            "monday" | "mon" => Some(Self::Monday),
            "tuesday" | "tue" => Some(Self::Tuesday),
            "wednesday" | "wed" => Some(Self::Wednesday),
            "thursday" | "thu" => Some(Self::Thursday),
            "friday" | "fri" => Some(Self::Friday),
            "saturday" | "sat" => Some(Self::Saturday),
            "sunday" | "sun" => Some(Self::Sunday),
            _ => None,
        }
    }

    /// Return the ISO-8601 weekday number (`1` = Monday .. `7` = Sunday).
    pub const fn iso_number(self) -> u8 {
        self as u8
    }

    /// Convert an ISO-8601 weekday number (`1..=7`) into a [`Weekday`].
    pub const fn from_iso_number(n: u8) -> Option<Self> {
        match n {
            1 => Some(Self::Monday),
            2 => Some(Self::Tuesday),
            3 => Some(Self::Wednesday),
            4 => Some(Self::Thursday),
            5 => Some(Self::Friday),
            6 => Some(Self::Saturday),
            7 => Some(Self::Sunday),
            _ => None,
        }
    }
}

impl fmt::Display for Weekday {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{self:?}")
    }
}

/// Weekend observance convention for fixed-date statutory holidays.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum ObservedPolicy {
    /// Saturday observed on preceding Friday; Sunday observed on following Monday (`5 U.S.C. § 6103(b)`, `ORS 187.010(2)`).
    NearestWeekday,
    /// Sunday observed on following Monday; Saturday stays Saturday (Federal Reserve banking convention).
    MondayIfSunday,
    /// No weekend observance shift; only the exact calendar date is treated as a holiday.
    None,
}

impl ObservedPolicy {
    /// Parse an observed-policy identifier.
    pub fn from_name(name: &str) -> Option<Self> {
        match name {
            "NearestWeekday" | "nearest_weekday" => Some(Self::NearestWeekday),
            "MondayIfSunday" | "monday_if_sunday" => Some(Self::MondayIfSunday),
            "None" | "none" => Some(Self::None),
            _ => None,
        }
    }
}

/// Declarative statutory or contractual holiday specification inside a `calendar` block.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum HolidayRule {
    /// Fixed annual month/day (`fixed(7, 4)`), optionally starting in `since` year (`fixed(6, 19, since: 2021)`).
    Fixed {
        /// Calendar month (`1..=12`).
        month: u8,
        /// Calendar day (`1..=31`).
        day: u8,
        /// Optional first year in which this statutory holiday applies (inclusive).
        #[serde(default)]
        since: Option<i32>,
    },
    /// Nth occurrence of a weekday in a month (`nth_weekday(11, Thursday, 4)`), with optional signed day offset
    /// (e.g., `+ 1` for Day After Thanksgiving) and optional `since` year.
    NthWeekday {
        /// Calendar month (`1..=12`).
        month: u8,
        /// Target day of week.
        weekday: Weekday,
        /// 1-based occurrence (`1..=5`).
        nth: u8,
        /// Optional signed day offset applied after locating the nth weekday (e.g., `+1` for Friday after Thanksgiving).
        #[serde(default)]
        day_offset: i8,
        /// Optional first year in which this statutory holiday applies (inclusive).
        #[serde(default)]
        since: Option<i32>,
    },
    /// Last occurrence of a weekday in a month (`last_weekday(5, Monday)`), with optional signed day offset and `since` year.
    LastWeekday {
        /// Calendar month (`1..=12`).
        month: u8,
        /// Target day of week.
        weekday: Weekday,
        /// Optional signed day offset applied after locating the last weekday.
        #[serde(default)]
        day_offset: i8,
        /// Optional first year in which this statutory holiday applies (inclusive).
        #[serde(default)]
        since: Option<i32>,
    },
    /// Specific one-off or ad-hoc closure date (`date(2026-11-27)`), never shifted by `observed`.
    SpecificDate(DateValue),
}

/// Declarative business-day & legal-holiday calendar (`calendar OregonLegal { ... }`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CalendarDecl {
    /// Unique calendar identifier (e.g., `OregonLegal`, `CourtClosures2026`).
    pub name: String,
    /// Optional parent calendar to extend (`extends USFederal;`).
    #[serde(default)]
    pub extends: Option<String>,
    /// Optional explicit weekend day list (overrides parent's weekends when set).
    #[serde(default)]
    pub weekends: Option<Vec<Weekday>>,
    /// Optional weekend observance policy override for fixed-date holidays.
    #[serde(default)]
    pub observed: Option<ObservedPolicy>,
    /// Holiday rules and ad-hoc closure dates added by this calendar.
    #[serde(default)]
    pub holidays: Vec<HolidayRule>,
    /// Inherited holiday rules explicitly removed from the parent calendar.
    #[serde(default)]
    pub exclude: Vec<HolidayRule>,
    /// Optional statutory or contractual citation.
    #[serde(default)]
    pub cite: Option<String>,
    /// Optional clause-level XML URI & text-hash linkage.
    #[serde(default)]
    pub source_binding: SourceBinding,
    /// Source span.
    pub span: Span,
}

/// Calendar duration unit.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum DurationUnit {
    /// Clock hours (`.hours`, `.hour`; 24 hours = 1 day).
    Hours,
    /// Calendar days.
    Days,
    /// Calendar months.
    Months,
    /// Calendar years.
    Years,
}

/// Dimensional physical measurement unit (used in zoning, traffic, and land-use statutes).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum PhysicalUnit {
    /// Linear feet (`.ft`).
    Feet,
    /// Square feet (`.sqft`).
    SqFt,
    /// Miles per hour (`.mph`).
    Mph,
    /// Acres (`.acres`).
    Acres,
}

impl fmt::Display for PhysicalUnit {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Feet => write!(f, "ft"),
            Self::SqFt => write!(f, "sqft"),
            Self::Mph => write!(f, "mph"),
            Self::Acres => write!(f, "acres"),
        }
    }
}

/// Bitemporal validity metadata attached to a rule, repeal, or deontic declaration.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
pub struct TemporalSpec {
    /// Start of valid/event-time applicability.
    pub effective_start: Option<DateValue>,
    /// Inclusive end of valid/event-time applicability.
    pub effective_end: Option<DateValue>,
    /// Date on which the provision was enacted (knowledge/law time).
    pub enacted: Option<DateValue>,
    /// Explicit statutory sunset expiration date.
    pub sunset: Option<DateValue>,
}

/// Metadata attribute such as `#[cite("26 U.S.C. § 121(a)")]`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Attribute {
    /// Attribute identifier.
    pub name: String,
    /// Positional string or identifier arguments.
    pub args: Vec<String>,
    /// Source span of the attribute.
    pub span: Span,
}

/// Clause-level cryptographic linkage binding a `.law` / `.law.md` declaration to an official
/// OLRC USLM U.S. Code, eCFR, or Akoma Ntoso XML provision (`#[usc(...)]`, `#[cfr(...)]`, `#[provision_hash(...)]`).
#[derive(Debug, Clone, PartialEq, Eq, Default, Serialize, Deserialize)]
pub struct SourceBinding {
    /// Canonical provision URI (e.g., `"/us/usc/t42/s423/a"` or `"/us/cfr/t16/s436.1"`).
    pub uri: Option<String>,
    /// Pinned 64-bit FNV-1a hex digest of the normalized verbatim statutory text.
    pub provision_hash: Option<String>,
}

impl SourceBinding {
    /// Return `true` when this declaration is bound to an official statutory/regulatory URI.
    pub const fn is_bound(&self) -> bool {
        self.uri.is_some()
    }
}

/// Judicial court hierarchy tier governing stare decisis, binding scope, and overruling authority.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum CourtTier {
    /// Trial / District court (`rank = 0`; e.g., `Trial(SDNY)`).
    Trial(Option<String>),
    /// Intermediate appellate court / Circuit (`rank = 1`; e.g., `Appellate(CA2)`, `Appellate(CA9)`).
    Appellate(Option<String>),
    /// Court of last resort (`rank = 2`; nationwide binding authority).
    SupremeCourt,
}

impl CourtTier {
    /// Numeric hierarchy rank: `SupremeCourt` (2) > `Appellate` (1) > `Trial` (0).
    pub const fn rank(&self) -> u8 {
        match self {
            Self::Trial(_) => 0,
            Self::Appellate(_) => 1,
            Self::SupremeCourt => 2,
        }
    }

    /// Circuit or district identifier when specified (e.g., `Some("CA2")`).
    pub fn jurisdiction_label(&self) -> Option<&str> {
        match self {
            Self::Trial(j) | Self::Appellate(j) => j.as_deref(),
            Self::SupremeCourt => None,
        }
    }

    /// Return `true` iff a holding from `self` has judicial authority to `overrule` a holding from `other`.
    ///
    /// - `SupremeCourt` may overrule any prior holding (including earlier `SupremeCourt` holdings).
    /// - `Appellate(C)` may overrule `Trial` holdings or prior holdings of the **same** circuit `C`
    ///   (never `SupremeCourt` and never a sibling circuit `C2 != C`).
    /// - `Trial(D)` may only revisit prior holdings of the same trial court `D`.
    pub fn can_overrule(&self, other: &Self) -> bool {
        match (self, other) {
            (Self::SupremeCourt, _)
            | (Self::Appellate(_), Self::Trial(_))
            | (Self::Appellate(None), Self::Appellate(None))
            | (Self::Trial(None), Self::Trial(None)) => true,
            (Self::Appellate(Some(c1)), Self::Appellate(Some(c2))) => c1 == c2,
            (Self::Trial(Some(d1)), Self::Trial(Some(d2))) => d1 == d2,
            _ => false,
        }
    }
}

impl fmt::Display for CourtTier {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::SupremeCourt => write!(f, "SupremeCourt"),
            Self::Appellate(Some(c)) => write!(f, "Appellate({c})"),
            Self::Appellate(None) => write!(f, "Appellate"),
            Self::Trial(Some(d)) => write!(f, "Trial({d})"),
            Self::Trial(None) => write!(f, "Trial"),
        }
    }
}

/// Statutory or legislative abrogation of a judicial holding (`abrogated_by <statute> [on YYYY-MM-DD]`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AbrogationSpec {
    /// Name or citation of the abrogating statute or rule.
    pub by: String,
    /// Optional effective date on which statutory abrogation took effect.
    pub on: Option<DateValue>,
}

/// Case-law judicial holding declaration with court hierarchy, precedent links, and optional executable ruling.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct HoldingDecl {
    /// Unique holding identifier (e.g., `loper_bright_2024`, `ca2_strict_ordinary`).
    pub name: String,
    /// Deciding court hierarchy tier.
    pub court: CourtTier,
    /// Decision date (`YYYY-MM-DD`).
    pub decided: Option<DateValue>,
    /// Statutory citations or rule names interpreted by this holding.
    pub interprets: Vec<String>,
    /// Prior holdings explicitly overruled by this decision.
    pub overrules: Vec<String>,
    /// Prior holdings relied upon (`follows`) by this decision.
    pub follows: Vec<String>,
    /// Prior holdings distinguished (narrowed without overruling).
    pub distinguishes: Vec<String>,
    /// Optional legislative abrogation overriding this judicial holding.
    pub abrogated_by: Option<AbrogationSpec>,
    /// Formal parameters when the holding carries an executable judicial test/rule.
    pub params: Vec<Param>,
    /// Return type when executable.
    pub return_type: Option<TypeExpr>,
    /// Executable judicial interpretation body (used for Z3 circuit-split proofs and precedent-aware `eval`).
    pub body: Option<Block>,
    /// Case reporter citation (e.g., `"603 U.S. 369 (2024)"`).
    pub cite: Option<String>,
    /// Verbatim opinion prose captured from literate `.law.md`.
    pub prose: Option<String>,
    /// Source span.
    pub span: Span,
}

/// Top-level AST item.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Item {
    /// Module or package import directive.
    Import(ImportDecl),
    /// Active authority-tier directive.
    Authority(AuthorityDecl),
    /// Active legal domain directive.
    Domain(DomainDecl),
    /// Named judicial or agency adjudicator declaration.
    Adjudicator(AdjudicatorDecl),
    /// Named legal party constants.
    Party(PartyDecl),
    /// Business-day & legal-holiday calendar declaration (`calendar OregonLegal { ... }`).
    Calendar(CalendarDecl),
    /// Record type declaration.
    Struct(StructDecl),
    /// Tagged union enum declaration.
    Enum(EnumDecl),
    /// Statutory or fixpoint rule declaration.
    Rule(Box<RuleDecl>),
    /// Competing statutory interpretation declaration (`interpretation <name> of <target> ...`).
    Interpretation(Box<InterpretationDecl>),
    /// Judicial case-law holding declaration.
    Holding(Box<HoldingDecl>),
    /// Explicit statutory repeal directive.
    Repeal(RepealDecl),
    /// Event-driven deontic contract or normative floor.
    Deontic(DeonticDecl),
    /// Formal verification property block.
    Verify(VerifyDecl),
    /// Statutory optimization objective block (`optimize "..." { maximize|minimize ... }`).
    Optimize(OptimizeDecl),
    /// Executable in-file legal regression test block.
    Test(TestDecl),
}

/// Module or package import directive (`import "./state_housing.law.md" as state;`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ImportDecl {
    /// Target file path, manifest module alias, or package specifier.
    pub path: String,
    /// Optional local module alias (`import "..." as alias;`).
    pub alias: Option<String>,
    /// Source span.
    pub span: Span,
}

/// Module-level authority directive (`authority Statute(Federal) non_derogable|floor|ceiling|field;`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AuthorityDecl {
    /// Declared supremacy tier.
    pub tier: AuthorityTier,
    /// Whether lower tiers are forbidden from derogating from these provisions.
    pub non_derogable: bool,
    /// 3D preemption mode (`None`, `NonDerogable`, `Floor`, `Ceiling`, or `Field`).
    #[serde(default)]
    pub preemption: PreemptionMode,
    /// Source span.
    pub span: Span,
}

/// Module-level legal domain tag (`domain Tax;`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DomainDecl {
    /// Domain name (e.g., `"Tax"`, `"Criminal"`, `"Zoning"`).
    pub domain: String,
    /// Source span.
    pub span: Span,
}

/// Named adjudicator declaration (`adjudicator TaxCourt;`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct AdjudicatorDecl {
    /// Adjudicator identifier.
    pub name: String,
    /// Source span.
    pub span: Span,
}

/// Named party constants (`party Landlord, Tenant;`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PartyDecl {
    /// Declared party identifiers.
    pub names: Vec<String>,
    /// Source span.
    pub span: Span,
}

/// Struct record declaration.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct StructDecl {
    /// Struct name.
    pub name: String,
    /// Ordered struct fields.
    pub fields: Vec<FieldDef>,
    /// Statutory citation (from attribute or enclosing Markdown heading).
    pub cite: Option<String>,
    /// Verbatim statutory prose (when parsed from `.law.md`).
    pub prose: Option<String>,
    /// Source span.
    pub span: Span,
}

/// Struct field definition.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FieldDef {
    /// Field name.
    pub name: String,
    /// Declared field type.
    pub ty: TypeExpr,
    /// Source span.
    pub span: Span,
}

/// Enum type declaration.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EnumDecl {
    /// Enum name.
    pub name: String,
    /// Declared enum variants.
    pub variants: Vec<EnumVariant>,
    /// Statutory citation.
    pub cite: Option<String>,
    /// Verbatim statutory prose.
    pub prose: Option<String>,
    /// Source span.
    pub span: Span,
}

/// Single enum variant definition.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct EnumVariant {
    /// Variant name.
    pub name: String,
    /// Optional variant payload type.
    pub payload: Option<TypeExpr>,
    /// Source span.
    pub span: Span,
}

/// Formal parameter on a rule or deontic declaration.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Param {
    /// Parameter name.
    pub name: String,
    /// Parameter type expression.
    pub ty: TypeExpr,
    /// Optional burden-of-proof ownership annotation.
    pub burden: Option<BurdenSpec>,
    /// Source span.
    pub span: Span,
}

/// Burden-of-proof ownership annotation (`burden(Plaintiff at Preponderance)`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct BurdenSpec {
    /// Party bearing the burden of proof.
    pub party: String,
    /// Required evidentiary standard.
    pub standard: EvidenceStandard,
}

/// Convergence parameters for bounded monotonic `fixpoint` rules.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct FixpointSpec {
    /// Maximum Jacobi iterations permitted.
    pub max_iters: usize,
    /// Optional numeric convergence tolerance string.
    pub tolerance: Option<String>,
}

/// Statutory rule or bounded fixpoint declaration.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RuleDecl {
    /// Rule identifier.
    pub name: String,
    /// Whether declared via `fixpoint`.
    pub is_fixpoint: bool,
    /// Convergence specification for `fixpoint` rules.
    pub fixpoint: Option<FixpointSpec>,
    /// Formal parameters.
    pub params: Vec<Param>,
    /// Declared return type.
    pub return_type: TypeExpr,
    /// Declared effect row (`! Discretionary<...>` / `! Deontic`).
    pub declared_effects: Vec<EffectSpec>,
    /// Whether explicitly marked `pure`.
    pub explicitly_pure: bool,
    /// Optional per-rule authority tier and `non_derogable` flag.
    pub authority: Option<(AuthorityTier, bool)>,
    /// Optional per-rule 3D preemption mode override.
    #[serde(default)]
    pub preemption: Option<PreemptionMode>,
    /// Optional per-rule legal domain override.
    pub domain: Option<String>,
    /// Bitemporal effective/enacted/sunset dates.
    pub temporal: TemporalSpec,
    /// Optional rule overridden by this exception.
    pub overrides: Option<String>,
    /// Optional rule amended by this revision.
    pub amends: Option<String>,
    /// Case-law holdings relied upon (`follows`) by this statutory or regulatory rule.
    #[serde(default)]
    pub follows: Vec<String>,
    /// Statutory delegations or Hohfeldian `power` clauses authorizing this rule (`delegated_by`).
    #[serde(default)]
    pub delegated_by: Vec<String>,
    /// Optional runtime predicate preserving the pre-amendment rule.
    pub grandfather_if: Option<Expr>,
    /// Optional explicit integer tie-breaking priority.
    pub priority: Option<i64>,
    /// Rule implementation body.
    pub body: Block,
    /// Statutory citation.
    pub cite: Option<String>,
    /// Optional clause-level XML URI & text-hash linkage (`#[usc(...)]`, `#[cfr(...)]`, `#[provision_hash(...)]`).
    #[serde(default)]
    pub source_binding: SourceBinding,
    /// Verbatim statutory prose.
    pub prose: Option<String>,
    /// Source span.
    pub span: Span,
}

/// Declared effect item in a rule's effect row.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum EffectSpec {
    /// Discretionary human adjudication by one or more named adjudicators.
    Discretionary(Vec<String>),
    /// Deontic normative emission effect.
    Deontic,
}

/// Competing formal interpretation of an ambiguous statutory rule or citation.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct InterpretationDecl {
    /// Unique interpretation identifier (e.g., `epa_broad_reading`).
    pub name: String,
    /// Target rule name or statutory citation being interpreted (`of <target>`).
    pub target: String,
    /// Proponent, agency, party, or interpretive school (`by "EPA"`).
    pub proponent: Option<String>,
    /// Judicial holdings relied upon (`follows`).
    #[serde(default)]
    pub follows: Vec<String>,
    /// Statutory delegations authorizing this interpretation (`delegated_by`).
    #[serde(default)]
    pub delegated_by: Vec<String>,
    /// Optional authority override.
    pub authority: Option<(AuthorityTier, bool)>,
    /// Optional 3D preemption mode override.
    #[serde(default)]
    pub preemption: Option<PreemptionMode>,
    /// Optional legal domain override.
    pub domain: Option<String>,
    /// Formal parameters.
    pub params: Vec<Param>,
    /// Declared return type.
    pub return_type: TypeExpr,
    /// Executable interpretation body.
    pub body: Block,
    /// Statutory or regulatory citation.
    pub cite: Option<String>,
    /// Optional clause-level XML URI & text-hash linkage.
    #[serde(default)]
    pub source_binding: SourceBinding,
    /// Verbatim prose captured from literate `.law.md`.
    pub prose: Option<String>,
    /// Source span.
    pub span: Span,
}

/// Explicit repeal declaration (`repeals <target> ...;`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RepealDecl {
    /// Name of the repealed rule.
    pub target: String,
    /// Bitemporal dates for the repeal.
    pub temporal: TemporalSpec,
    /// Optional grandfather predicate keeping the repealed rule alive for qualifying cases.
    pub grandfather_if: Option<Expr>,
    /// Optional authority override for the repeal.
    pub authority: Option<(AuthorityTier, bool)>,
    /// Optional 3D preemption mode override.
    #[serde(default)]
    pub preemption: Option<PreemptionMode>,
    /// Statutory citation.
    pub cite: Option<String>,
    /// Source span.
    pub span: Span,
}

/// Event-driven deontic contract or normative statutory floor declaration.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeonticDecl {
    /// Contract or normative floor identifier.
    pub name: String,
    /// Contract parameters (parties, rent, principal, etc.).
    pub params: Vec<Param>,
    /// Optional authority override.
    pub authority: Option<(AuthorityTier, bool)>,
    /// Optional 3D preemption mode override.
    #[serde(default)]
    pub preemption: Option<PreemptionMode>,
    /// Optional domain override.
    pub domain: Option<String>,
    /// Statutory delegations or Hohfeldian `power` clauses authorizing this deontic block (`delegated_by`).
    #[serde(default)]
    pub delegated_by: Vec<String>,
    /// Bitemporal effective/enacted dates.
    pub temporal: TemporalSpec,
    /// Top-level normative clauses.
    pub clauses: Vec<DeonticClause>,
    /// Statutory citation.
    pub cite: Option<String>,
    /// Optional clause-level XML URI & text-hash linkage.
    #[serde(default)]
    pub source_binding: SourceBinding,
    /// Verbatim prose.
    pub prose: Option<String>,
    /// Source span.
    pub span: Span,
}

/// Single obligation, prohibition, or permission clause inside a `deontic` block.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeonticClause {
    /// Clause identifier.
    pub id: String,
    /// Normative modality (`Obligation`, `Prohibition`, or `Permission`).
    pub kind: NormKind,
    /// Party bound by or holding the norm.
    pub bearer: Expr,
    /// Optional counterparty benefiting from the norm.
    pub beneficiary: Option<Expr>,
    /// Action pattern governed by the norm.
    pub action: ActionPattern,
    /// Optional activation guard expression.
    pub condition: Option<Expr>,
    /// Optional deadline triggered by a timeline event.
    pub deadline: Option<DeadlineSpec>,
    /// Optional contrary-to-duty handler triggered upon breach.
    pub on_breach: Option<Box<BreachHandler>>,
    /// Source span.
    pub span: Span,
}

/// Deontic and Hohfeldian normative modality.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum NormKind {
    /// Mandatory duty (`must`).
    Obligation,
    /// Forbidden action (`must_not`).
    Prohibition,
    /// Permitted right/privilege (`may`).
    Permission,
    /// Hohfeldian second-order legal power (`power`: competence to create/alter legal relations via `delegates`/`may`).
    Power,
    /// Hohfeldian second-order legal immunity (`immunity`: shield against another party's `power` via `immune_from`).
    Immunity,
}

/// Action name and arguments (e.g., `Pay(rent)` or `WaiveHabitability`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct ActionPattern {
    /// Action identifier.
    pub name: String,
    /// Action argument expressions.
    pub args: Vec<Expr>,
    /// Source span.
    pub span: Span,
}

/// Rollover convention when a deontic deadline lands on a weekend or legal holiday.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub enum DeadlineRollover {
    /// Advance to the next business day (`FRCP 6(a)(1)(C)`, `ORS 174.120(2)`, `26 U.S.C. § 7503`).
    NextBusinessDay,
    /// Move backward to the preceding business day (financial/payment preceding convention).
    PrevBusinessDay,
}

/// Deadline specification (`within 5.days of MonthStart [rollover USFederal]`,
/// or `within 5.business_days[(USFederal)] of NoticeReceived`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DeadlineSpec {
    /// Duration allowed after the triggering event (or integer count when `business_days_calendar` is `Some`).
    pub duration: Expr,
    /// Name of the timeline event that starts the deadline clock.
    pub trigger_event: String,
    /// When `Some(cal)`, counts business days directly under calendar `cal` instead of calendar duration.
    #[serde(default)]
    pub business_days_calendar: Option<String>,
    /// Optional weekend/holiday rollover rule applied after computing a calendar-day deadline.
    #[serde(default)]
    pub rollover: Option<(DeadlineRollover, String)>,
    /// Source span.
    pub span: Span,
}

/// Contrary-to-duty handler executed when an obligation or prohibition is breached.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum BreachHandler {
    /// Named statutory/contractual remedies (`remedy VoidClause + StatutoryDamages($1000)`).
    Remedy(Vec<ActionPattern>),
    /// Single nested contrary-to-duty norm clause.
    Clause(Box<DeonticClause>),
    /// Block of nested contrary-to-duty norm clauses.
    Block(Vec<DeonticClause>),
}

/// Formal verification property block (`verify "..." { ... }`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct VerifyDecl {
    /// Human-readable property description.
    pub name: String,
    /// Verification check specification.
    pub kind: VerifyKind,
    /// Statutory citation.
    pub cite: Option<String>,
    /// Source span.
    pub span: Span,
}

/// Supported formal verification checks.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum VerifyKind {
    /// Universal quantification checked via SMT-LIB2 (`forall x: T where guard { body }`).
    Forall {
        /// Quantified variables and their (optionally bounded) types.
        vars: Vec<QuantVar>,
        /// Optional precondition predicate.
        guard: Option<Box<Expr>>,
        /// Invariant body that must hold universally.
        body: Box<Expr>,
    },
    /// Bitemporal *ex post facto* check forbidding retroactive provisions (`effective_start < enacted`).
    ForbidRetroactive {
        /// Optional domain filter (e.g., `Some("Criminal")`).
        domain: Option<String>,
    },
    /// Static authority/override conflict-freedom check.
    NoConflicts,
    /// Deontic consistency check for a named contract.
    DeonticConsistent {
        /// Name of the deontic contract to verify.
        target: String,
    },
    /// Verify that zero live holdings or rules transitively follow an overruled or abrogated precedent.
    NoZombiePrecedent,
    /// Verify via Z3 that no two live appellate circuits disagree on the same interpreted statutory target.
    NoCircuitSplit {
        /// Optional citation or rule name filter (`on "IRC §162(a)"`).
        target: Option<String>,
    },
    /// Verify via Z3 that every lower-authority override/amendment of a higher-authority `floor`
    /// or `ceiling` rule respects the preemption bound across all valid inputs.
    PreemptionSound {
        /// Optional target rule name filter (`on min_wage`).
        target: Option<String>,
    },
}

/// Optimization goal direction for an `optimize` block or CLI query.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum OptimizeDirection {
    /// Maximize the numeric objective expression (e.g., worst-case cliff drop or marriage penalty).
    Maximize,
    /// Minimize the numeric objective expression (e.g., minimum after-tax income or maximum bonus).
    Minimize,
}

impl fmt::Display for OptimizeDirection {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Maximize => write!(f, "maximize"),
            Self::Minimize => write!(f, "minimize"),
        }
    }
}

/// Declarative statutory optimization block (`optimize "..." { maximize|minimize forall ... { ... } }`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct OptimizeDecl {
    /// Human-readable objective description.
    pub name: String,
    /// Whether to maximize or minimize the objective.
    pub direction: OptimizeDirection,
    /// Decision variables and their (optionally bounded) types.
    pub vars: Vec<QuantVar>,
    /// Optional domain/feasibility precondition predicate.
    pub guard: Option<Box<Expr>>,
    /// Numeric objective expression (may be a block with `let` bindings).
    pub objective: Box<Expr>,
    /// Statutory citation.
    pub cite: Option<String>,
    /// Source span.
    pub span: Span,
}

/// Quantified variable in a `verify { forall ... }` or `optimize` block.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct QuantVar {
    /// Variable identifier.
    pub name: String,
    /// Declared type (optionally bounded via `in lo..=hi`).
    pub ty: TypeExpr,
    /// Source span.
    pub span: Span,
}

/// In-file executable legal test block (`test "..." { ... }`).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct TestDecl {
    /// Test case description.
    pub name: String,
    /// Test statements and assertions.
    pub body: Block,
    /// Statutory citation.
    pub cite: Option<String>,
    /// Source span.
    pub span: Span,
}

/// Syntactic type expression.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum TypeExpr {
    /// Named primitive, unit, struct, or enum type.
    Named(String, Span),
    /// Currency-parameterized exact money type (`Money<USD>`).
    Money {
        /// Currency code.
        currency: String,
        /// Source span.
        span: Span,
    },
    /// Lattice-indexed evidentiary type (`Proven<T, Standard>`).
    Proven {
        /// Underlying value type.
        inner: Box<Self>,
        /// Evidentiary standard.
        standard: EvidenceStandard,
        /// Source span.
        span: Span,
    },
    /// Rebuttable presumption type (`Presumed<T, default = ..., rebuttable_by = ... at Standard>`).
    Presumed {
        /// Underlying value type.
        inner: Box<Self>,
        /// Optional default expression.
        default_expr: Option<Box<Expr>>,
        /// Optional party authorized to rebut the presumption.
        rebuttable_by: Option<String>,
        /// Evidentiary standard required to rebut.
        standard: EvidenceStandard,
        /// Source span.
        span: Span,
    },
    /// Homogeneous list type (`List<T>`).
    List(Box<Self>, Span),
    /// Key-value map type (`Map<K, V>`).
    Map(Box<Self>, Box<Self>, Span),
    /// Range-bounded refinement type (`Money<USD> in $0.00..=$10_000.00`).
    Bounded {
        /// Base numeric/unit type.
        inner: Box<Self>,
        /// Lower bound expression.
        min: Box<Expr>,
        /// Upper bound expression.
        max: Box<Expr>,
        /// `true` for `..=`, `false` for `..`.
        inclusive: bool,
        /// Source span.
        span: Span,
    },
}

impl TypeExpr {
    /// Return the source span of this type expression.
    pub const fn span(&self) -> &Span {
        match self {
            Self::Named(_, s)
            | Self::Money { span: s, .. }
            | Self::Proven { span: s, .. }
            | Self::Presumed { span: s, .. }
            | Self::List(_, s)
            | Self::Map(_, _, s)
            | Self::Bounded { span: s, .. } => s,
        }
    }
}

/// Lexical statement block `{ stmt*; tail? }`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Block {
    /// Sequential statements.
    pub stmts: Vec<Stmt>,
    /// Optional trailing result expression.
    pub tail: Option<Box<Expr>>,
    /// Source span.
    pub span: Span,
}

/// Statement inside a [`Block`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Stmt {
    /// Immutable local binding (`let x [: T] = expr;`).
    Let {
        /// Variable name.
        name: String,
        /// Optional type annotation.
        ty: Option<TypeExpr>,
        /// Initializer expression.
        value: Expr,
        /// Source span.
        span: Span,
    },
    /// Early-exit guard (`require cond else return expr;`).
    Require {
        /// Guard condition.
        cond: Expr,
        /// Value returned when `cond` is false.
        else_expr: Expr,
        /// Source span.
        span: Span,
    },
    /// Explicit early return (`return expr;`).
    Return {
        /// Returned value expression.
        value: Expr,
        /// Source span.
        span: Span,
    },
    /// Expression statement.
    Expr {
        /// Evaluated expression.
        expr: Expr,
        /// Source span.
        span: Span,
    },
}

/// AST expression node paired with its source [`Span`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Expr {
    /// Expression variant.
    pub kind: ExprKind,
    /// Source span.
    pub span: Span,
}

/// Expression variants in `juris`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum ExprKind {
    /// Integer literal.
    IntLit(i128),
    /// Exact decimal literal.
    DecimalLit(String),
    /// Exact currency literal.
    MoneyLit {
        /// Currency code.
        currency: String,
        /// Exact decimal string.
        amount: String,
    },
    /// Exact percentage literal.
    PercentLit(String),
    /// ISO calendar date literal.
    DateLit(DateValue),
    /// Calendar duration literal (`5.days`, `2.years`).
    DurationLit {
        /// Whole unit count.
        amount: i128,
        /// Calendar duration unit.
        unit: DurationUnit,
    },
    /// Dimensional physical literal (`16.ft`, `800.sqft`).
    PhysicalLit {
        /// Exact decimal magnitude string.
        amount: String,
        /// Physical unit.
        unit: PhysicalUnit,
    },
    /// Boolean literal.
    BoolLit(bool),
    /// Kleene 3-valued `unknown` literal.
    UnknownLit,
    /// String literal.
    StringLit(String),
    /// Local variable or rule reference.
    Ident(String),
    /// Qualified path (e.g., `FilingStatus::MarriedFilingJointly`).
    Path(Vec<String>),
    /// List literal `[e1, e2, ...]`.
    ListLit(Vec<Expr>),
    /// Map lookup-table literal `map { k1 => v1, k2 => v2, ... }`.
    MapLit(Vec<(Expr, Expr)>),
    /// Struct construction literal `Name { field: expr, ... }`.
    StructLit {
        /// Struct type name.
        name: String,
        /// Field initializers.
        fields: Vec<(String, Expr)>,
    },
    /// Prefix unary operation.
    Unary {
        /// Unary operator.
        op: UnaryOp,
        /// Operand expression.
        expr: Box<Expr>,
    },
    /// Infix binary operation.
    Binary {
        /// Binary operator.
        op: BinaryOp,
        /// Left operand.
        left: Box<Expr>,
        /// Right operand.
        right: Box<Expr>,
    },
    /// List membership test (`item in list`).
    InList {
        /// Element expression.
        item: Box<Expr>,
        /// Collection expression.
        list: Box<Expr>,
    },
    /// Function or rule invocation.
    Call {
        /// Callee expression.
        callee: Box<Expr>,
        /// Positional arguments.
        args: Vec<Expr>,
    },
    /// Struct or date field projection (`target.field`).
    FieldAccess {
        /// Receiver expression.
        target: Box<Expr>,
        /// Field name.
        field: String,
    },
    /// Collection indexing (`target[index]`).
    Index {
        /// Target list expression.
        target: Box<Expr>,
        /// Zero-based index expression.
        index: Box<Expr>,
    },
    /// Conditional expression (`if cond { ... } else { ... }`).
    If {
        /// Boolean condition.
        cond: Box<Expr>,
        /// Consequent block.
        then_branch: Block,
        /// Optional alternative expression.
        else_branch: Option<Box<Expr>>,
    },
    /// Pattern matching expression.
    Match {
        /// Scrutinee expression.
        scrutinee: Box<Expr>,
        /// Ordered match arms.
        arms: Vec<MatchArm>,
    },
    /// Nested block expression.
    Block(Block),
    /// Inline closure expression (`|x| body` or `|| body`).
    Lambda {
        /// Parameter names.
        params: Vec<String>,
        /// Closure body.
        body: Box<Expr>,
    },
    /// Rust-`unsafe`-inspired discretionary legal judgment boundary.
    Discretionary(DiscretionaryExpr),
    /// Runtime rebuttable presumption evaluation (`presumed(default, rebuttable_by P at S, ev)`).
    Presumed {
        /// Default value when unrebutted.
        default_expr: Box<Expr>,
        /// Party who may rebut the presumption.
        rebuttable_by: String,
        /// Evidentiary standard required for rebuttal.
        standard: EvidenceStandard,
        /// Rebuttal evidence expression.
        rebuttal: Box<Expr>,
    },
}

/// First-class `discretionary` human-adjudication boundary expression.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct DiscretionaryExpr {
    /// Statutory or contractual citation identifying this boundary.
    pub citation: String,
    /// Adjudicator owning this judgment (e.g., `TaxCourt`, `ZoningBoard`, `Jury`).
    pub adjudicator: String,
    /// Bounded return type contract.
    pub return_type: TypeExpr,
    /// Structured guiding factors for human adjudicators.
    pub factors: Vec<String>,
    /// Deterministic fast-path safe harbors that bypass adjudication when matched.
    pub safe_harbors: Vec<SafeHarbor>,
    /// Plain-language question posed to the adjudicator when no safe harbor matches.
    pub prompt: String,
}

/// Deterministic safe-harbor branch inside a [`DiscretionaryExpr`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct SafeHarbor {
    /// Human-readable safe-harbor title.
    pub name: String,
    /// Deterministic condition guarding this fast path.
    pub condition: Expr,
    /// Result returned purely when `condition` holds.
    pub result: Expr,
    /// Source span.
    pub span: Span,
}

/// Single arm in a `match` expression.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct MatchArm {
    /// Pattern matched against scrutinee.
    pub pattern: Pattern,
    /// Arm body expression.
    pub body: Expr,
    /// Source span.
    pub span: Span,
}

/// Supported `match` patterns.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum Pattern {
    /// Catch-all wildcard `_`.
    Wildcard,
    /// Variable binding pattern.
    Ident(String),
    /// Qualified enum variant path with optional payload binding (e.g., `Status::Married` or `Fine::Tier1(cap)`).
    Variant {
        /// Qualified enum and variant path segments (`[Enum, Variant]` or `[alias, Enum, Variant]`).
        path: Vec<String>,
        /// Optional payload destructuring binder (`Some("x")` or `Some("_")` when written `Enum::Var(x)`).
        binding: Option<String>,
    },
    /// Boolean literal pattern.
    BoolLit(bool),
    /// Integer literal pattern.
    IntLit(i128),
    /// String literal pattern.
    StringLit(String),
}

/// Prefix unary operators.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum UnaryOp {
    /// Arithmetic negation `-`.
    Neg,
    /// Logical negation `!`.
    Not,
}

/// Infix binary operators.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum BinaryOp {
    /// Addition `+`.
    Add,
    /// Subtraction `-`.
    Sub,
    /// Multiplication `*`.
    Mul,
    /// Division `/`.
    Div,
    /// Equality `==`.
    Eq,
    /// Inequality `!=`.
    Ne,
    /// Less-than `<`.
    Lt,
    /// Less-than-or-equal `<=`.
    Le,
    /// Greater-than `>`.
    Gt,
    /// Greater-than-or-equal `>=`.
    Ge,
    /// Strong Kleene conjunction `&&`.
    And,
    /// Strong Kleene disjunction `||`.
    Or,
}
