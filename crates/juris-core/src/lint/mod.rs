//! Structural statutory corpus linter, bill-amendment IR, and Lean 4 certificate exporter.
//!
//! Organized into clean stages:
//! - `corpus`: standalone USLM/eCFR corpus checks (`L001`–`L004`, `L008`) and `.law` AST checks (`L009`, `L012`).
//! - `amendment_ir`: pure English-to-IR bill instruction parser (`parse_bill_amendments`) with intra-bill
//!   topological dependency ordering for `"as amended by section X"` clauses.
//! - `patch_engine`: side-effect-isolated structural patch executor applying [`AmendmentOp`] plans to a
//!   base [`StatutoryCorpus`], checking `L004`–`L007`, `L010`, `L011`, and baseline-diffed post-patch defects.
//! - `semantic`: zero-hand-encoding semantic and drafting lints (`L013`–`L017`) over raw XML and `.docx`.

/// Pure bill-amendment English-to-IR parser and intra-bill dependency scheduler.
pub mod amendment_ir;
mod corpus;
/// Act-name to U.S. Code crosswalk engine for non-positive-law federal bills.
pub mod crosswalk;
/// Compact structural U.S. Code index (`juris index`) and cross-title status registry.
pub mod index;
mod patch_engine;
/// Zero-hand-encoding semantic & drafting lints (`L013`–`L017`) over raw XML and `.docx` corpora.
mod semantic;
/// Automated Congress CI dashboard and RSS feed builder (`juris watch`).
pub mod watch;

pub use amendment_ir::{
    AmendmentOp, BillAmendmentPlan, InsertMode, ParsedBillOp, parse_bill_amendments,
    parse_bill_amendments_with_crosswalk,
};
pub use corpus::{
    lint_checked_program, lint_corpus, lint_corpus_structural_only, lint_corpus_with_global_index,
    lint_ecfr_against_usc_index,
};
pub use crosswalk::{ActCrosswalk, ActSectionRule};
pub use index::{
    CfrBackref, CompactProvision, CompactRef, CorpusIndex, CrossTitleBackref, GlobalStatusIndex,
    ShardedIndexManifest, build_usc_and_ecfr_index, build_usc_index, load_backrefs_from_index,
    load_corpus_from_index, load_ecfr_backrefs_from_index,
};
pub use patch_engine::{
    lint_bill_against_corpus, lint_bill_against_corpus_full,
    lint_bill_against_corpus_with_backrefs, lint_bill_against_corpus_with_baseline,
    lint_bill_against_corpus_with_crosswalk,
};
pub use watch::{WatchBillEntry, WatchReport};

use crate::xml_ingest::{CfrUscEdgeKind, StatutoryCorpus};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::path::{Path, PathBuf};

/// Epistemic basis describing how a lint finding was established.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum LintBasis {
    /// Mechanically proved from the XML subdivision/reference graph or AST call graph.
    StructuralProof,
    /// Detected by a deterministic textual/temporal pattern check over statutory wording.
    MechanicalPattern,
}

impl std::fmt::Display for LintBasis {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::StructuralProof => write!(f, "structural-proof"),
            Self::MechanicalPattern => write!(f, "mechanical-pattern"),
        }
    }
}

/// Severity of a statutory lint finding.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum LintSeverity {
    /// Structural error or contradiction that breaks statutory integrity.
    Error,
    /// Potential drafting or editorial recodification issue requiring review (e.g., `L002` `Transferred`).
    Warning,
}

impl std::fmt::Display for LintSeverity {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Error => write!(f, "error"),
            Self::Warning => write!(f, "warning"),
        }
    }
}

/// Classification of statutory structural and drafting defects.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum LintKind {
    /// `L001`: Citation points to a provision or subdivision that does not exist.
    DanglingReference,
    /// `L002`: Active provision cites a repealed, reserved, omitted, or transferred provision.
    RepealedOrReservedReference,
    /// `L003`: Provision cites its own canonical identifier directly.
    SelfReference,
    /// `L004`: Two sibling subdivisions under the same parent share a designation.
    DuplicateDesignation,
    /// `L005`: Sibling sequence skips or jumps past missing designations.
    DesignationGap,
    /// `L006`: Amendment or text names a subdivision level that does not exist on the target.
    WrongLevelWord,
    /// `L007`: Amendment targets `"the matter following ..."` where no continuation text exists.
    OrphanedMatterReference,
    /// `L008`: Mechanical drafting slip (e.g., missing `"of"` in `"Section 226 the ... Act"`).
    DraftingTypo,
    /// `L009`: Unguarded circular call/definition cycle in non-`fixpoint` rules.
    CircularDefinition,
    /// `L010`: Striking or redesignating-and-replacing a provision silently redirects an un-updated external citation.
    SilentCrossReferenceRedirect,
    /// `L011`: Transitional phase-down window overlaps a retroactive repeal/effective-date clause.
    TemporalOverlapConflict,
    /// `L012`: Live holding or rule directly or transitively follows an overruled or abrogated precedent.
    ZombiePrecedent,
    /// `L013`: Provision incorporates a defined term by reference (`"has the meaning given in ..."`)
    /// from an in-force target provision that does not define or mention that term.
    BrokenDefinedTermRef,
    /// `L014`: Duplicate conflicting definitions of the same term within the same scope, or circular definition cycle.
    ConflictingOrCircularDefinition,
    /// `L015`: Locally scoped defined term (`"In this section..."` or `.docx` draft) never used outside its definition.
    OrphanDefinedTerm,
    /// `L016`: Sibling list subdivisions mix `; and` and `; or` connectors at the same nesting level without grouping.
    MixedConjunctiveDisjunctiveList,
    /// `L017`: Effective date falls after sunset/termination date, or sibling numeric thresholds leave an unhandled boundary hole or double-inclusive overlap.
    NumericBoundaryGapOrDateInversion,
}

impl LintKind {
    /// Stable diagnostic code (`L001`..`L017`).
    pub const fn code(self) -> &'static str {
        match self {
            Self::DanglingReference => "L001",
            Self::RepealedOrReservedReference => "L002",
            Self::SelfReference => "L003",
            Self::DuplicateDesignation => "L004",
            Self::DesignationGap => "L005",
            Self::WrongLevelWord => "L006",
            Self::OrphanedMatterReference => "L007",
            Self::DraftingTypo => "L008",
            Self::CircularDefinition => "L009",
            Self::SilentCrossReferenceRedirect => "L010",
            Self::TemporalOverlapConflict => "L011",
            Self::ZombiePrecedent => "L012",
            Self::BrokenDefinedTermRef => "L013",
            Self::ConflictingOrCircularDefinition => "L014",
            Self::OrphanDefinedTerm => "L015",
            Self::MixedConjunctiveDisjunctiveList => "L016",
            Self::NumericBoundaryGapOrDateInversion => "L017",
        }
    }

    /// Lean 4 constructor name for [`LintReport::to_lean4_certificate`].
    pub const fn lean_ctor(self) -> &'static str {
        match self {
            Self::DanglingReference => "danglingRef",
            Self::RepealedOrReservedReference => "repealedOrReservedRef",
            Self::SelfReference => "selfRef",
            Self::DuplicateDesignation => "duplicateDesignation",
            Self::DesignationGap => "designationGap",
            Self::WrongLevelWord => "wrongLevelWord",
            Self::OrphanedMatterReference => "orphanedMatterRef",
            Self::DraftingTypo => "draftingTypo",
            Self::CircularDefinition => "circularDefinition",
            Self::SilentCrossReferenceRedirect => "silentCrossRefRedirect",
            Self::TemporalOverlapConflict => "temporalOverlapConflict",
            Self::ZombiePrecedent => "zombiePrecedent",
            Self::BrokenDefinedTermRef => "brokenDefinedTermRef",
            Self::ConflictingOrCircularDefinition => "conflictingOrCircularDefinition",
            Self::OrphanDefinedTerm => "orphanDefinedTerm",
            Self::MixedConjunctiveDisjunctiveList => "mixedConjunctiveDisjunctiveList",
            Self::NumericBoundaryGapOrDateInversion => "numericBoundaryGapOrDateInversion",
        }
    }
}

impl std::fmt::Display for LintKind {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}({:?})", self.code(), self)
    }
}

/// Ramseyer-style before/after statutory context attached to bill-amendment lint findings
/// (such as `L010` silent cross-reference redirections and `L004` duplicate designation collisions).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct RamseyerContext {
    /// Affected provision identifier or label.
    pub provision: String,
    /// Existing law excerpt or heading before the bill's edit.
    pub before: String,
    /// Resulting law excerpt or heading after the bill's edit.
    pub after: String,
}

/// A single structural or drafting defect detected by `juris lint`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LintFinding {
    /// Fault classification (`L001`..`L012`).
    pub kind: LintKind,
    /// Stable diagnostic code (`"L001"`..`"L012"`).
    pub code: String,
    /// Severity level (`Error` vs `Warning`).
    pub severity: LintSeverity,
    /// Epistemic basis (`StructuralProof` vs `MechanicalPattern`).
    pub basis: LintBasis,
    /// Canonical provision or bill site where the fault occurs.
    pub site: String,
    /// Target provision or designation implicated by the fault, if any.
    pub target: Option<String>,
    /// Concise explanation of the defect.
    pub message: String,
    /// Suggested drafting repair, if available.
    pub suggestion: Option<String>,
    /// Optional Ramseyer-style before/after statutory context.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ramseyer: Option<RamseyerContext>,
}

/// Downstream federal regulation affected when a bill amends or strikes a U.S. Code provision.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CfrImpact {
    /// Affected eCFR Part or Section URI (e.g., `"/us/cfr/t29/pt541"` or `"/us/cfr/t29/s541.600"`).
    pub cfr_node: String,
    /// Human-readable Part or Section heading.
    pub cfr_heading: String,
    /// U.S. Code URI touched by the bill.
    pub usc_target: String,
    /// Raw citation appearing in the regulation's `<AUTH>` header or text.
    pub raw_cite: String,
    /// Whether this link is an `<AUTH>` statutory authority delegation or operative citation.
    pub edge_kind: CfrUscEdgeKind,
    /// Concise explanation of why this regulation is impacted.
    pub reason: String,
}

/// Complete structural lint report produced by `juris lint`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LintReport {
    /// Human-readable title of the audited corpus or bill-vs-corpus run.
    pub title: String,
    /// Number of provisions inspected.
    pub provisions_checked: usize,
    /// Number of in-scope cross-references checked.
    pub references_checked: usize,
    /// Number of cross-references skipped because their target title was outside loaded scope.
    pub external_refs_skipped: usize,
    /// Number of bill amendment instructions applied (0 for standalone corpus lint).
    pub amendments_applied: usize,
    /// All findings in deterministic discovery order.
    pub findings: Vec<LintFinding>,
    /// Downstream eCFR regulations referencing or deriving authority from amended U.S.C. sections.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub downstream_cfr_impacts: Vec<CfrImpact>,
}

impl LintReport {
    /// Returns `true` if zero findings were detected.
    pub const fn is_clean(&self) -> bool {
        self.findings.is_empty()
    }

    /// Count findings with [`LintSeverity::Error`].
    pub fn error_count(&self) -> usize {
        self.findings
            .iter()
            .filter(|f| f.severity == LintSeverity::Error)
            .count()
    }

    /// Count findings with [`LintSeverity::Warning`].
    pub fn warning_count(&self) -> usize {
        self.findings
            .iter()
            .filter(|f| f.severity == LintSeverity::Warning)
            .count()
    }

    /// Count findings established via structural/graph proof.
    pub fn structural_proof_count(&self) -> usize {
        self.findings
            .iter()
            .filter(|f| f.basis == LintBasis::StructuralProof)
            .count()
    }

    /// Count findings established via mechanical pattern checks.
    pub fn mechanical_pattern_count(&self) -> usize {
        self.findings
            .iter()
            .filter(|f| f.basis == LintBasis::MechanicalPattern)
            .count()
    }

    /// Format a concise human-readable terminal report.
    pub fn render_text(&self) -> String {
        let mut out = String::new();
        let _ = writeln!(out, "=== JURIS STRUCTURAL LINT: {} ===", self.title);
        let _ = writeln!(
            out,
            "Provisions checked: {} | In-scope refs checked: {} | External refs skipped: {} | Amendments applied: {}",
            self.provisions_checked,
            self.references_checked,
            self.external_refs_skipped,
            self.amendments_applied
        );
        let _ = writeln!(
            out,
            "Findings: {} total ({} error(s), {} warning(s) | {} structural-proof, {} mechanical-pattern)",
            self.findings.len(),
            self.error_count(),
            self.warning_count(),
            self.structural_proof_count(),
            self.mechanical_pattern_count()
        );
        if self.findings.is_empty() {
            out.push_str("\nOK: 0 structural or drafting defects found.\n");
        } else {
            out.push('\n');
            for (idx, f) in self.findings.iter().enumerate() {
                let _ = writeln!(
                    out,
                    "  {}. [{} | {} | {}] @ {}",
                    idx + 1,
                    f.code,
                    f.basis,
                    f.severity,
                    f.site
                );
                let _ = writeln!(out, "     {}", f.message);
                if let Some(t) = &f.target {
                    let _ = writeln!(out, "     target: {t}");
                }
                if let Some(s) = &f.suggestion {
                    let _ = writeln!(out, "     fix: {s}");
                }
                if let Some(ram) = &f.ramseyer {
                    let _ = writeln!(out, "     ramseyer ({}):", ram.provision);
                    let _ = writeln!(out, "       - BEFORE: {}", ram.before);
                    let _ = writeln!(out, "       + AFTER:  {}", ram.after);
                }
            }
        }
        if !self.downstream_cfr_impacts.is_empty() {
            let _ = writeln!(
                out,
                "\nDownstream eCFR Regulatory Impacts: {} link(s)",
                self.downstream_cfr_impacts.len()
            );
            for (idx, imp) in self.downstream_cfr_impacts.iter().take(25).enumerate() {
                let _ = writeln!(
                    out,
                    "  {}. [{}] {} ({}) <- {} ({}) — {}",
                    idx + 1,
                    imp.edge_kind,
                    imp.cfr_node,
                    imp.cfr_heading,
                    imp.usc_target,
                    imp.raw_cite,
                    imp.reason
                );
            }
            if self.downstream_cfr_impacts.len() > 25 {
                let _ = writeln!(
                    out,
                    "  ... and {} additional CFR impact(s) (use --json for full list)",
                    self.downstream_cfr_impacts.len() - 25
                );
            }
        }
        out
    }

    /// Format a Markdown audit report summarizing this single lint run.
    pub fn render_markdown(&self) -> String {
        let mut out = String::new();
        let _ = writeln!(out, "# Juris Structural Lint Report: {}\n", self.title);
        let _ = writeln!(out, "- **Provisions checked:** {}", self.provisions_checked);
        let _ = writeln!(
            out,
            "- **In-scope references checked:** {}",
            self.references_checked
        );
        let _ = writeln!(
            out,
            "- **External references skipped:** {}",
            self.external_refs_skipped
        );
        let _ = writeln!(out, "- **Amendments applied:** {}", self.amendments_applied);
        let _ = writeln!(
            out,
            "- **Findings:** {} ({} error(s), {} warning(s); {} structural-proof, {} mechanical-pattern)\n",
            self.findings.len(),
            self.error_count(),
            self.warning_count(),
            self.structural_proof_count(),
            self.mechanical_pattern_count()
        );
        if self.findings.is_empty() {
            out.push_str("0 structural or drafting defects found.\n");
            return out;
        }
        out.push_str("| # | Code | Severity | Basis | Site | Target | Message |\n");
        out.push_str("| ---: | --- | --- | --- | --- | --- | --- |\n");
        for (idx, f) in self.findings.iter().enumerate() {
            let target = f.target.as_deref().unwrap_or("-");
            let msg = f.message.replace('|', "\\|").replace('\n', " ");
            let _ = writeln!(
                out,
                "| {} | `{}` | {} | {} | `{}` | `{}` | {} |",
                idx + 1,
                f.code,
                f.severity,
                f.basis,
                f.site,
                target,
                msg
            );
        }
        let ramseyer_items: Vec<&LintFinding> = self
            .findings
            .iter()
            .filter(|f| f.ramseyer.is_some())
            .collect();
        if !ramseyer_items.is_empty() {
            out.push_str("\n## Ramseyer Before / After Context\n");
            for f in ramseyer_items {
                if let Some(ram) = &f.ramseyer {
                    let _ = writeln!(
                        out,
                        "\n### `[{}]` `{}` ({})\n",
                        f.code, f.site, ram.provision
                    );
                    let _ = writeln!(out, "- **Before:** {}", ram.before);
                    let _ = writeln!(out, "- **After:** {}", ram.after);
                }
            }
        }
        out
    }

    /// Export a self-contained, zero-`sorry` Lean 4.36 structural lint certificate.
    ///
    /// Encodes every finding and emits a kernel-checked theorem certifying the exact fault count
    /// (or `= []` when the bill or corpus passes cleanly).
    pub fn to_lean4_certificate(&self, module_name: &str) -> String {
        let clean_mod: String = module_name
            .chars()
            .map(|c| if c.is_ascii_alphanumeric() { c } else { '_' })
            .collect();
        let clean_mod = if clean_mod.is_empty()
            || clean_mod.chars().next().is_some_and(|c| c.is_ascii_digit())
        {
            format!("Lint_{clean_mod}")
        } else {
            clean_mod
        };

        let mut out = String::new();
        out.push_str("/-!\n");
        let _ = writeln!(
            out,
            "  Auto-generated by `juris lint --export-lean` (complete Lean 4.36 structural certificate)."
        );
        let _ = writeln!(out, "  Subject: {}", self.title);
        let _ = writeln!(
            out,
            "  Provisions: {}, In-scope refs: {}, Amendments: {}, Findings: {}",
            self.provisions_checked,
            self.references_checked,
            self.amendments_applied,
            self.findings.len()
        );
        out.push_str("-/\n\n");
        let _ = writeln!(out, "namespace Juris.Lint.{clean_mod}\n");
        out.push_str(
            "inductive FaultKind where
  | danglingRef
  | repealedOrReservedRef
  | selfRef
  | duplicateDesignation
  | designationGap
  | wrongLevelWord
  | orphanedMatterRef
  | draftingTypo
  | circularDefinition
  | silentCrossRefRedirect
  | temporalOverlapConflict
  | zombiePrecedent
  | brokenDefinedTermRef
  | conflictingOrCircularDefinition
  | orphanDefinedTerm
  | mixedConjunctiveDisjunctiveList
  | numericBoundaryGapOrDateInversion
  deriving DecidableEq, Repr

inductive FaultBasis where
  | structuralProof
  | mechanicalPattern
  deriving DecidableEq, Repr

structure LintFault where
  kind : FaultKind
  basis : FaultBasis
  site : String
  target : String
  deriving DecidableEq, Repr

def lintFaults : List LintFault := [
",
        );
        for (i, f) in self.findings.iter().enumerate() {
            let basis = match f.basis {
                LintBasis::StructuralProof => "FaultBasis.structuralProof",
                LintBasis::MechanicalPattern => "FaultBasis.mechanicalPattern",
            };
            let comma = if i + 1 < self.findings.len() { "," } else { "" };
            let site_esc = escape_lean_str(&f.site);
            let target_esc = escape_lean_str(f.target.as_deref().unwrap_or(""));
            let _ = writeln!(
                out,
                "  {{ kind := FaultKind.{}, basis := {basis}, site := \"{site_esc}\", target := \"{target_esc}\" }}{comma}",
                f.kind.lean_ctor()
            );
        }
        out.push_str("]\n\n");

        if self.findings.is_empty() {
            out.push_str("theorem structural_lint_clean : lintFaults = [] := by\n  rfl\n\n");
        } else {
            let _ = writeln!(
                out,
                "theorem structural_lint_fault_count : lintFaults.length = {} := by\n  rfl\n",
                self.findings.len()
            );
            let proof_count = self.structural_proof_count();
            let _ = writeln!(
                out,
                "theorem structural_proof_fault_count :\n    (lintFaults.filter (fun f => f.basis == FaultBasis.structuralProof)).length = {proof_count} := by\n  rfl\n"
            );
        }

        let _ = writeln!(out, "end Juris.Lint.{clean_mod}");
        out
    }
}

/// Canonical finding key used for baseline-diff filtering when simulating bills against a full U.S. Code corpus.
pub type BaselineKey = (LintKind, String, Option<String>);

/// Extract the set of baseline finding keys from a [`LintReport`] so repeated bill sweeps
/// against the same base corpus can reuse precomputed baseline sets.
pub fn baseline_finding_keys(report: &LintReport) -> BTreeSet<BaselineKey> {
    report
        .findings
        .iter()
        .map(|f| (f.kind, f.site.clone(), f.target.clone()))
        .collect()
}

/// Summary entry for a single title or bill inside a [`BatchLintReport`].
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BatchLintEntry {
    /// File or bill identifier.
    pub name: String,
    /// Canonical U.S. Code title keys loaded for this item (e.g., `["42", "45"]`).
    pub titles_loaded: Vec<String>,
    /// Number of provisions checked.
    pub provisions_checked: usize,
    /// Number of in-scope cross-references checked.
    pub references_checked: usize,
    /// Number of bill amendment instructions applied (0 for standalone corpus sweeps).
    pub amendments_applied: usize,
    /// Findings discovered for this entry.
    pub findings: Vec<LintFinding>,
}

/// Aggregated report produced by directory-level `juris lint --usc-dir` and `--bills-dir` sweeps.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BatchLintReport {
    /// Sweep mode (`"usc-dir"` or `"bills-against-usc-dir"`).
    pub mode: String,
    /// Total number of titles or bills audited.
    pub items_checked: usize,
    /// Number of titles or bills with at least one finding.
    pub items_with_findings: usize,
    /// Sum of provisions checked across all entries.
    pub total_provisions_checked: usize,
    /// Sum of in-scope cross-references checked across all entries.
    pub total_references_checked: usize,
    /// Sum of bill amendment instructions applied across all entries.
    pub total_amendments_applied: usize,
    /// Total number of findings across all entries.
    pub total_findings: usize,
    /// Finding counts grouped by diagnostic code (`L001`..`L012`).
    pub counts_by_code: BTreeMap<String, usize>,
    /// Per-item entries in deterministic order.
    pub entries: Vec<BatchLintEntry>,
}

impl BatchLintReport {
    /// Create an empty batch report for a sweep mode.
    pub fn new(mode: impl Into<String>) -> Self {
        Self {
            mode: mode.into(),
            items_checked: 0,
            items_with_findings: 0,
            total_provisions_checked: 0,
            total_references_checked: 0,
            total_amendments_applied: 0,
            total_findings: 0,
            counts_by_code: BTreeMap::new(),
            entries: Vec::new(),
        }
    }

    /// Record a completed [`LintReport`] entry into this batch report.
    pub fn push_report(
        &mut self,
        name: impl Into<String>,
        titles_loaded: Vec<String>,
        report: LintReport,
    ) {
        self.items_checked += 1;
        if !report.findings.is_empty() {
            self.items_with_findings += 1;
        }
        self.total_provisions_checked += report.provisions_checked;
        self.total_references_checked += report.references_checked;
        self.total_amendments_applied += report.amendments_applied;
        self.total_findings += report.findings.len();
        for f in &report.findings {
            *self.counts_by_code.entry(f.code.clone()).or_insert(0) += 1;
        }
        self.entries.push(BatchLintEntry {
            name: name.into(),
            titles_loaded,
            provisions_checked: report.provisions_checked,
            references_checked: report.references_checked,
            amendments_applied: report.amendments_applied,
            findings: report.findings,
        });
    }

    /// Returns `true` when zero findings were discovered across the entire sweep.
    pub const fn is_clean(&self) -> bool {
        self.total_findings == 0
    }

    /// Count error-severity findings across all batch entries.
    pub fn total_errors(&self) -> usize {
        self.entries
            .iter()
            .flat_map(|e| &e.findings)
            .filter(|f| f.severity == LintSeverity::Error)
            .count()
    }

    /// Count warning-severity findings across all batch entries (e.g., `L002` editorial `Transferred`).
    pub fn total_warnings(&self) -> usize {
        self.entries
            .iter()
            .flat_map(|e| &e.findings)
            .filter(|f| f.severity == LintSeverity::Warning)
            .count()
    }

    /// Format a concise terminal summary of the batch sweep.
    pub fn render_text(&self) -> String {
        let mut out = String::new();
        let _ = writeln!(out, "=== JURIS BATCH STRUCTURAL LINT ({}) ===", self.mode);
        let _ = writeln!(
            out,
            "Items checked: {} ({} with findings) | Provisions: {} | Refs: {} | Amendments: {} | Total findings: {} ({} error(s), {} warning(s))",
            self.items_checked,
            self.items_with_findings,
            self.total_provisions_checked,
            self.total_references_checked,
            self.total_amendments_applied,
            self.total_findings,
            self.total_errors(),
            self.total_warnings()
        );
        if !self.counts_by_code.is_empty() {
            let summary: Vec<String> = self
                .counts_by_code
                .iter()
                .map(|(k, v)| format!("{k}={v}"))
                .collect();
            let _ = writeln!(out, "By code: {}", summary.join(", "));
        }
        out.push('\n');
        for entry in &self.entries {
            let mut by_code: BTreeMap<&str, usize> = BTreeMap::new();
            for f in &entry.findings {
                *by_code.entry(f.code.as_str()).or_insert(0) += 1;
            }
            let code_str = if by_code.is_empty() {
                "clean".to_string()
            } else {
                by_code
                    .iter()
                    .map(|(k, v)| format!("{k}:{v}"))
                    .collect::<Vec<_>>()
                    .join(" ")
            };
            let titles = if entry.titles_loaded.is_empty() {
                String::new()
            } else {
                format!(" [USC {}]", entry.titles_loaded.join(","))
            };
            let _ = writeln!(
                out,
                "  - {}{} | prov={} refs={} amends={} findings={} ({})",
                entry.name,
                titles,
                entry.provisions_checked,
                entry.references_checked,
                entry.amendments_applied,
                entry.findings.len(),
                code_str
            );
        }
        out
    }

    /// Format a structured Markdown audit summary table plus detailed findings for entries with defects.
    pub fn render_markdown(&self) -> String {
        let mut out = String::new();
        let _ = writeln!(
            out,
            "# Juris Batch Structural Lint Report (`{}`)\n",
            self.mode
        );
        let _ = writeln!(
            out,
            "- **Items checked:** {} ({} with findings)",
            self.items_checked, self.items_with_findings
        );
        let _ = writeln!(
            out,
            "- **Total provisions checked:** {}",
            self.total_provisions_checked
        );
        let _ = writeln!(
            out,
            "- **Total in-scope references checked:** {}",
            self.total_references_checked
        );
        let _ = writeln!(
            out,
            "- **Total amendments applied:** {}",
            self.total_amendments_applied
        );
        let _ = writeln!(
            out,
            "- **Total findings:** {} ({} error(s), {} warning(s))\n",
            self.total_findings,
            self.total_errors(),
            self.total_warnings()
        );

        if !self.counts_by_code.is_empty() {
            out.push_str("## Findings by Code\n\n| Code | Count |\n| --- | ---: |\n");
            for (code, count) in &self.counts_by_code {
                let _ = writeln!(out, "| `{code}` | {count} |");
            }
            out.push('\n');
        }

        out.push_str("## Per-Item Summary\n\n");
        out.push_str(
            "| Item | USC Titles | Provisions | Refs | Amendments | Findings | Breakdown |\n",
        );
        out.push_str("| --- | --- | ---: | ---: | ---: | ---: | --- |\n");
        for entry in &self.entries {
            let mut by_code: BTreeMap<&str, usize> = BTreeMap::new();
            for f in &entry.findings {
                *by_code.entry(f.code.as_str()).or_insert(0) += 1;
            }
            let breakdown = if by_code.is_empty() {
                "clean".to_string()
            } else {
                by_code
                    .iter()
                    .map(|(k, v)| format!("{k}:{v}"))
                    .collect::<Vec<_>>()
                    .join(", ")
            };
            let titles = if entry.titles_loaded.is_empty() {
                "-".to_string()
            } else {
                entry.titles_loaded.join(", ")
            };
            let _ = writeln!(
                out,
                "| `{}` | {} | {} | {} | {} | {} | {} |",
                entry.name,
                titles,
                entry.provisions_checked,
                entry.references_checked,
                entry.amendments_applied,
                entry.findings.len(),
                breakdown
            );
        }

        let flagged: Vec<&BatchLintEntry> = self
            .entries
            .iter()
            .filter(|e| !e.findings.is_empty())
            .collect();
        if !flagged.is_empty() {
            out.push_str("\n## Detailed Findings\n");
            for entry in flagged {
                let _ = writeln!(
                    out,
                    "\n### `{}` ({} finding(s))\n",
                    entry.name,
                    entry.findings.len()
                );
                for f in entry.findings.iter().take(50) {
                    let target = f.target.as_deref().unwrap_or("-");
                    let _ = writeln!(
                        out,
                        "- **`{}`** ({}, {}) at `{}` -> `{}`: {}",
                        f.code, f.severity, f.basis, f.site, target, f.message
                    );
                    if let Some(ram) = &f.ramseyer {
                        let _ = writeln!(out, "  - *Before:* {}", ram.before);
                        let _ = writeln!(out, "  - *After:* {}", ram.after);
                    }
                }
                if entry.findings.len() > 50 {
                    let _ = writeln!(
                        out,
                        "- *... and {} additional finding(s) omitted from Markdown summary (use `--json` for full output).*",
                        entry.findings.len() - 50
                    );
                }
            }
        }
        out
    }
}

/// Normalize a U.S. Code title identifier (such as `"07"`, `"05A"`, `"42"`, `"5a"`) into its
/// canonical lowercase unpadded key (`"7"`, `"5a"`, `"42"`).
pub fn canonical_usc_title_key(raw: &str) -> Option<String> {
    let trimmed = raw.trim().to_ascii_lowercase();
    if trimmed.is_empty() {
        return None;
    }
    let digits_len = trimmed.bytes().take_while(u8::is_ascii_digit).count();
    if digits_len == 0 {
        return None;
    }
    let num_part = trimmed[..digits_len].trim_start_matches('0');
    let suffix = &trimmed[digits_len..];
    if num_part.is_empty() || (!suffix.is_empty() && suffix != "a") {
        return None;
    }
    Some(format!("{num_part}{suffix}"))
}

/// Discover OLRC U.S. Code XML files (`usc01.xml`..`usc54.xml`, including appendix titles like
/// `usc05A.xml` or `usc11a.xml`) inside `dir`, keyed by canonical title key (`"1"`, `"5a"`, `"42"`).
pub fn discover_usc_title_files(dir: &Path) -> std::io::Result<BTreeMap<String, PathBuf>> {
    let mut map = BTreeMap::new();
    for entry in std::fs::read_dir(dir)? {
        let entry = entry?;
        let path = entry.path();
        if !path.is_file()
            || !path
                .extension()
                .is_some_and(|e| e.eq_ignore_ascii_case("xml"))
        {
            continue;
        }
        let Some(stem) = path.file_stem().and_then(|s| s.to_str()) else {
            continue;
        };
        let lower_stem = stem.to_ascii_lowercase();
        let raw_title = lower_stem
            .strip_prefix("usc")
            .unwrap_or(lower_stem.as_str())
            .split('@')
            .next()
            .unwrap_or("");
        if let Some(key) = canonical_usc_title_key(raw_title) {
            map.insert(key, path);
        }
    }
    Ok(map)
}

/// Return the sorted set of canonical U.S. Code title keys (`"26"`, `"42"`, `"45"`, `"5a"`, etc.)
/// referenced anywhere in `bill` via `<external-xref>`, USLM `<ref>`, or built-in Act-name crosswalk.
pub fn referenced_usc_titles(bill: &StatutoryCorpus) -> BTreeSet<String> {
    let cw = ActCrosswalk::builtin_federal();
    referenced_usc_titles_with_crosswalk(bill, &cw)
}

/// Like [`referenced_usc_titles`], using a caller-supplied [`ActCrosswalk`] to resolve
/// non-parenthetical Act-name citations (e.g., `"Section 223 of the Social Security Act"`).
pub fn referenced_usc_titles_with_crosswalk(
    bill: &StatutoryCorpus,
    crosswalk: &ActCrosswalk,
) -> BTreeSet<String> {
    let mut titles = BTreeSet::new();
    for node in bill.provisions.values() {
        for xref in &node.cross_refs {
            if let Some(rest) = xref.target_id.strip_prefix("/us/usc/t") {
                let raw = rest.split('/').next().unwrap_or("");
                if let Some(key) = canonical_usc_title_key(raw) {
                    titles.insert(key);
                }
            }
        }
        titles.extend(crosswalk.referenced_titles_in_text(&node.text));
    }
    titles
}

pub(crate) fn push_finding(findings: &mut Vec<LintFinding>, f: LintFinding) {
    if !findings
        .iter()
        .any(|e| e.kind == f.kind && e.site == f.site && e.target == f.target)
    {
        findings.push(f);
    }
}

fn escape_lean_str(s: &str) -> String {
    s.replace('\\', "\\\\").replace('"', "\\\"")
}
