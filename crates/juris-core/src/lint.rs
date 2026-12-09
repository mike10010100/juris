// Structural statutory corpus linter, pending-bill amendment simulator, and Lean 4 certificate exporter.
//
// Operates on:
// - Ingested official XML corpora (`StatutoryCorpus` from OLRC USLM, Congress.gov Bills, eCFR)
// - Pending bills applied as structural patches against a base statutory corpus
// - Checked `juris` programs (`CheckedProgram`) for non-`fixpoint` circular definitions and broken chains
//
// Every finding carries an explicit `LintBasis` (`StructuralProof` vs `MechanicalPattern`) so
// provable structural/graph defects are never conflated with heuristic prose checks.

use crate::ir::CheckedProgram;
use crate::xml_ingest::{
    CrossRefKind, ProvisionNode, ProvisionStatus, StatutoryCorpus, SubdivisionKind,
};
use juris_syntax::ast::{Block, Expr, ExprKind, Stmt};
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
    /// Potential drafting issue requiring review.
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
    /// `L010`: Striking and redesignating a provision silently redirects an un-updated external citation.
    SilentCrossReferenceRedirect,
    /// `L011`: Transitional phase-down window overlaps a retroactive repeal/effective-date clause.
    TemporalOverlapConflict,
    /// `L012`: Live holding or rule directly or transitively follows an overruled or abrogated precedent.
    ZombiePrecedent,
}

impl LintKind {
    /// Stable diagnostic code (`L001`..`L012`).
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
        }
    }
}

impl std::fmt::Display for LintKind {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}({:?})", self.code(), self)
    }
}

/// A single structural or drafting defect detected by `juris lint`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LintFinding {
    /// Fault classification (`L001`..`L011`).
    pub kind: LintKind,
    /// Stable diagnostic code (`"L001"`..`"L011"`).
    pub code: String,
    /// Severity level.
    pub severity: LintSeverity,
    /// Epistemic basis (`StructuralProof` vs `MechanicalPattern`).
    pub basis: LintBasis,
    /// Canonical provision or bill site where the fault occurs.
    pub site: String,
    /// Target provision or symbol involved, if applicable.
    pub target: Option<String>,
    /// Concise human-readable explanation of the defect.
    pub message: String,
    /// Optional suggested drafting fix.
    pub suggestion: Option<String>,
}

/// Complete report produced by `juris lint`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LintReport {
    /// Human-readable title of the linted corpus, bill, or program.
    pub title: String,
    /// Total provisions or rules inspected.
    pub provisions_checked: usize,
    /// Total cross-references verified within loaded scope.
    pub references_checked: usize,
    /// Cross-references pointing outside loaded titles (honestly skipped, never false-positived).
    pub external_refs_skipped: usize,
    /// Number of bill amendment instructions applied during patch simulation.
    pub amendments_applied: usize,
    /// All detected defects.
    pub findings: Vec<LintFinding>,
}

impl LintReport {
    /// `true` iff zero error-severity findings were detected.
    pub fn is_clean(&self) -> bool {
        self.findings
            .iter()
            .all(|f| f.severity != LintSeverity::Error)
    }

    /// Count findings established via structural proof.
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
            "Findings: {} total ({} structural-proof, {} mechanical-pattern)",
            self.findings.len(),
            self.structural_proof_count(),
            self.mechanical_pattern_count()
        );
        if self.findings.is_empty() {
            out.push_str("\nOK: 0 structural or drafting defects found.\n");
            return out;
        }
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
            "- **Findings:** {} ({} structural-proof, {} mechanical-pattern)\n",
            self.findings.len(),
            self.structural_proof_count(),
            self.mechanical_pattern_count()
        );
        if self.findings.is_empty() {
            out.push_str("0 structural or drafting defects found.\n");
            return out;
        }
        out.push_str("| # | Code | Basis | Site | Target | Message |\n");
        out.push_str("| ---: | --- | --- | --- | --- | --- |\n");
        for (idx, f) in self.findings.iter().enumerate() {
            let target = f.target.as_deref().unwrap_or("-");
            let msg = f.message.replace('|', "\\|").replace('\n', " ");
            let _ = writeln!(
                out,
                "| {} | `{}` | {} | `{}` | `{}` | {} |",
                idx + 1,
                f.code,
                f.basis,
                f.site,
                target,
                msg
            );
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

",
        );

        out.push_str("def lintFaults : List LintFault := [\n");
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

/// Lint a standalone ingested [`StatutoryCorpus`] for structural and drafting defects.
pub fn lint_corpus(corpus: &StatutoryCorpus) -> LintReport {
    let mut findings = Vec::new();
    let mut references_checked = 0usize;
    let mut external_refs_skipped = 0usize;

    // 1. Duplicate IDs recorded directly during XML ingestion.
    // Suppress cascading duplicate errors on descendants whose parent is already duplicated
    // (e.g., when a section contains two paragraphs `(4)`, both carry identical child IDs `(4)/(A)`).
    let dup_node_ids: BTreeSet<&str> = corpus
        .duplicate_ids
        .iter()
        .map(|(_, dup_id, _)| dup_id.as_str())
        .collect();
    for (parent_id, dup_id, num) in &corpus.duplicate_ids {
        if has_duplicated_ancestor(parent_id, &dup_node_ids) {
            continue;
        }
        push_finding(
            &mut findings,
            LintFinding {
                kind: LintKind::DuplicateDesignation,
                code: LintKind::DuplicateDesignation.code().to_string(),
                severity: LintSeverity::Error,
                basis: LintBasis::StructuralProof,
                site: if parent_id.is_empty() {
                    dup_id.clone()
                } else {
                    parent_id.clone()
                },
                target: Some(dup_id.clone()),
                message: format!(
                    "duplicate sibling designation `({num})` under `{}`",
                    if parent_id.is_empty() {
                        "document root"
                    } else {
                        parent_id.as_str()
                    }
                ),
                suggestion: Some(format!(
                    "assign the next unused designation instead of repeating `({num})`"
                )),
            },
        );
    }

    // 2. Per-provision structural checks
    for node in corpus.provisions.values() {
        // Duplicate sibling designations on child_designations
        let mut seen_desigs: BTreeSet<(SubdivisionKind, String)> = BTreeSet::new();
        for (ckind, cnum, cid) in &node.child_designations {
            if !cnum.is_empty()
                && !seen_desigs.insert((*ckind, cnum.clone()))
                && !has_duplicated_ancestor(&node.id, &dup_node_ids)
            {
                push_finding(
                    &mut findings,
                    LintFinding {
                        kind: LintKind::DuplicateDesignation,
                        code: LintKind::DuplicateDesignation.code().to_string(),
                        severity: LintSeverity::Error,
                        basis: LintBasis::StructuralProof,
                        site: node.id.clone(),
                        target: Some(cid.clone()),
                        message: format!(
                            "duplicate {} designation `({cnum})` under `{}`",
                            ckind.level_word(),
                            node.id
                        ),
                        suggestion: Some(format!(
                            "renumber duplicate {} `({cnum})` to the next unused designation",
                            ckind.level_word()
                        )),
                    },
                );
            }
        }

        // Skip reference checks for already-repealed/reserved provisions
        if !node.status.is_in_force() {
            continue;
        }

        // Cross-reference integrity checks
        for xref in &node.cross_refs {
            match xref.kind {
                CrossRefKind::ExplicitHref => {
                    if !xref.target_id.starts_with("/us/usc/")
                        && !xref.target_id.starts_with("/us/cfr/")
                    {
                        external_refs_skipped += 1;
                        continue;
                    }
                    if xref.target_id == node.id {
                        references_checked += 1;
                        if !is_benign_self_ref(&node.text, &xref.display_text) {
                            push_finding(
                                &mut findings,
                                LintFinding {
                                    kind: LintKind::SelfReference,
                                    code: LintKind::SelfReference.code().to_string(),
                                    severity: LintSeverity::Error,
                                    basis: LintBasis::StructuralProof,
                                    site: node.id.clone(),
                                    target: Some(xref.target_id.clone()),
                                    message: format!(
                                        "provision `{}` cites itself (`{}`)",
                                        node.id, xref.display_text
                                    ),
                                    suggestion: Some(
                                        "replace self-referential citation with intended target provision"
                                            .to_string(),
                                    ),
                                },
                            );
                        }
                        continue;
                    }
                    if let Some(target_node) = corpus
                        .provisions
                        .get(&xref.target_id)
                        .or_else(|| corpus.resolve_section_range(&xref.target_id))
                        .or_else(|| resolve_dash_section_range(corpus, &xref.target_id))
                        .or_else(|| resolve_inline_run_in_ancestor(corpus, &xref.target_id))
                    {
                        references_checked += 1;
                        if !target_node.status.is_in_force()
                            && !is_historical_grandfather_ref(&node.text, &xref.display_text)
                        {
                            push_finding(
                                &mut findings,
                                LintFinding {
                                    kind: LintKind::RepealedOrReservedReference,
                                    code: LintKind::RepealedOrReservedReference.code().to_string(),
                                    severity: LintSeverity::Error,
                                    basis: LintBasis::StructuralProof,
                                    site: node.id.clone(),
                                    target: Some(xref.target_id.clone()),
                                    message: format!(
                                        "in-force provision `{}` cites `{}` ({}) whose status is `{}`",
                                        node.id,
                                        xref.target_id,
                                        xref.display_text,
                                        target_node.status
                                    ),
                                    suggestion: Some(
                                        "update citation to successor provision or remove obsolete cross-reference"
                                            .to_string(),
                                    ),
                                },
                            );
                        }
                    } else if corpus.is_in_loaded_scope(&xref.target_id) {
                        references_checked += 1;
                        push_finding(
                            &mut findings,
                            LintFinding {
                                kind: LintKind::DanglingReference,
                                code: LintKind::DanglingReference.code().to_string(),
                                severity: LintSeverity::Error,
                                basis: LintBasis::StructuralProof,
                                site: node.id.clone(),
                                target: Some(xref.target_id.clone()),
                                message: format!(
                                    "provision `{}` cites non-existent `{}` (`{}`)",
                                    node.id, xref.target_id, xref.display_text
                                ),
                                suggestion: Some(
                                    "verify target subdivision identifier or amend citation"
                                        .to_string(),
                                ),
                            },
                        );
                    } else {
                        external_refs_skipped += 1;
                    }
                }
                CrossRefKind::RelativeInternal => {
                    references_checked += 1;
                    if !corpus.provisions.contains_key(&xref.target_id)
                        && resolve_inline_run_in_ancestor(corpus, &xref.target_id).is_none()
                    {
                        push_finding(
                            &mut findings,
                            LintFinding {
                                kind: LintKind::DanglingReference,
                                code: LintKind::DanglingReference.code().to_string(),
                                severity: LintSeverity::Error,
                                basis: LintBasis::StructuralProof,
                                site: node.id.clone(),
                                target: Some(xref.target_id.clone()),
                                message: format!(
                                    "provision `{}` contains dangling internal reference `{}` -> `{}`",
                                    node.id, xref.display_text, xref.target_id
                                ),
                                suggestion: Some(
                                    "update internal reference to match existing subdivisions or name the value directly"
                                        .to_string(),
                                ),
                            },
                        );
                    }
                }
            }
        }

        // Mechanical drafting typo check (e.g., `"Section 226 the Social Security Act"`)
        check_drafting_typos(&node.id, &node.text, &mut findings);
    }

    LintReport {
        title: corpus.title.clone(),
        provisions_checked: corpus.provisions.len(),
        references_checked,
        external_refs_skipped,
        amendments_applied: 0,
        findings,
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

    /// Format a concise terminal summary of the batch sweep.
    pub fn render_text(&self) -> String {
        let mut out = String::new();
        let _ = writeln!(out, "=== JURIS BATCH STRUCTURAL LINT ({}) ===", self.mode);
        let _ = writeln!(
            out,
            "Items checked: {} ({} with findings) | Provisions: {} | Refs: {} | Amendments: {} | Total findings: {}",
            self.items_checked,
            self.items_with_findings,
            self.total_provisions_checked,
            self.total_references_checked,
            self.total_amendments_applied,
            self.total_findings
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
        let _ = writeln!(out, "- **Total findings:** {}\n", self.total_findings);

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
                        "- **`{}`** ({}) at `{}` -> `{}`: {}",
                        f.code, f.basis, f.site, target, f.message
                    );
                }
                if entry.findings.len() > 50 {
                    let _ = writeln!(
                        out,
                        "- *... and {} additional finding(s) omitted from Markdown summary (use `--json` for full output).* ",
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
/// referenced anywhere in `bill` via `<external-xref>` or USLM `<ref>` citations.
pub fn referenced_usc_titles(bill: &StatutoryCorpus) -> BTreeSet<String> {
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
    }
    titles
}

/// Apply a pending Congress.gov Bill XML corpus structurally against a base US Code/eCFR
/// [`StatutoryCorpus`] and lint both the bill's instructions and the resulting amended corpus.
///
/// Catches dangling internal references after strikes, orphaned `"matter following ..."` clauses
/// after redesignation, silent external cross-reference redirection when a struck designation is
/// reassigned (such as H.R. 930 breaking `45 U.S.C. § 231b(f)(2)`), duplicate designations,
/// designation gaps, wrong subdivision level words, drafting typos, and phase-down/effective-date
/// temporal overlaps.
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
    let mut patched = base.clone();
    let mut bill_findings = Vec::new();
    let mut amendments_applied = 0usize;

    // Track struck IDs, redesignation remaps, semantic rebinds, and conforming-updated targets
    let mut struck_ids: BTreeSet<String> = BTreeSet::new();
    let mut redesignated_away: BTreeMap<String, String> = BTreeMap::new(); // old_id -> moved_to_id
    let mut rebound_ids: BTreeMap<String, (String, String)> = BTreeMap::new(); // new_id -> (desc, source)
    let mut conforming_updated_sites: BTreeSet<String> = BTreeSet::new();

    // Inherit active target statute path per bill provision ID
    let mut target_context: BTreeMap<String, String> = BTreeMap::new();

    // Walk bill provisions in deterministic document order (depth-first from section_order)
    let ordered_bill_ids = collect_dfs_order(bill);

    // Track transitional phase-down years vs retroactive effective-date start year
    let mut phasedown_years: Vec<(String, i32, String)> = Vec::new();
    let mut repeal_apply_years: Vec<(String, i32, i32)> = Vec::new(); // (site, effective_year, applies_from_year)

    for bid in &ordered_bill_ids {
        let Some(bnode) = bill.provisions.get(bid) else {
            continue;
        };

        // Mechanical drafting typos in every bill provision
        check_drafting_typos(&bnode.id, &bnode.text, &mut bill_findings);

        // Temporal phase-down vs effective-date extraction
        extract_temporal_clauses(bnode, &mut phasedown_years, &mut repeal_apply_years);

        // Compute inherited target statute context (or new target statute introduced by `<external-xref>` + `"amended"`
        // or a child multi-section switch like `"in section 12311 (33 U.S.C. 3610)—"` inside an active amendment block)
        let parent_target = bnode
            .parent_id
            .as_deref()
            .and_then(|pid| target_context.get(pid))
            .cloned();
        let lower_trim = bnode.text.trim_start().to_ascii_lowercase();
        let is_section_switch = parent_target.is_some()
            && (lower_trim.starts_with("in section ") || lower_trim.starts_with("section "));
        let mut active_target =
            if let Some(xref) = bnode.cross_refs.iter().find(|r| {
                r.kind == CrossRefKind::ExplicitHref && r.target_id.starts_with("/us/usc/")
            }) && (lower_trim.contains("amended") || is_section_switch)
            {
                if is_note_xref(&bnode.text, &xref.display_text) {
                    // Amending an uncodified statutory note (`"(33 U.S.C. 652 note)"`) targets
                    // the freestanding Act in the note, not the codified section itself.
                    None
                } else {
                    let refined = refine_bare_section_from_act_cite(
                        &patched,
                        &xref.target_id,
                        &bnode.text,
                        &xref.display_text,
                    );
                    Some(refined)
                }
            } else {
                parent_target
            };

        // Refine target path if this provision opens with `"in subsection (a)"` / `"in paragraph (2)"`
        if let Some(cur) = active_target.clone()
            && let Some(refined) = refine_target_from_lead(&cur, &bnode.text)
        {
            active_target = Some(refined);
        }

        if let Some(t) = &active_target {
            target_context.insert(bnode.id.clone(), t.clone());
        }

        let Some(target_id) = active_target else {
            continue;
        };

        let lower = bnode.text.to_ascii_lowercase();

        // Record conforming updates explicitly touching a provision's cross-references
        // and rewrite matching cross-references on the target provision (e.g., `"223(c)(1)"` -> `"223(c)"`).
        if lower.contains("by striking") && lower.contains("and inserting") {
            let parent_sec = crate::xml_ingest::section_prefix(&target_id).to_string();
            conforming_updated_sites.insert(target_id.clone());
            conforming_updated_sites.insert(parent_sec);
            apply_conforming_ref_rewrite(&mut patched, &target_id, &bnode.text);
        }

        // 1. Check `"at the end of paragraph (N)"` -> verify target actually has `<paragraph>` `(N)`
        if let Some((lvl, desig)) = parse_at_end_of_level(&bnode.text) {
            amendments_applied += 1;
            if let Some(tnode) = patched.provisions.get(&target_id) {
                let has_level = tnode
                    .child_designations
                    .iter()
                    .any(|(k, n, _)| *k == lvl && n == &desig);
                if !has_level {
                    push_finding(
                        &mut bill_findings,
                        LintFinding {
                            kind: LintKind::WrongLevelWord,
                            code: LintKind::WrongLevelWord.code().to_string(),
                            severity: LintSeverity::Error,
                            basis: LintBasis::StructuralProof,
                            site: bnode.id.clone(),
                            target: Some(target_id.clone()),
                            message: format!(
                                "bill amends `{} ({desig})` of `{target_id}`, which has no `{}` subdivisions ({} total children)",
                                lvl.level_word(),
                                lvl.level_word(),
                                tnode.children.len()
                            ),
                            suggestion: Some(format!(
                                "amend the prose sentence of `{target_id}` directly rather than referencing non-existent `{} ({desig})`",
                                lvl.level_word()
                            )),
                        },
                    );
                }
            }
        }

        // 2. Check span strike that wipes out leaf child subdivisions
        // (e.g., H.R. 930 §2(a)(1)(B) striking across 42 U.S.C. §423(a)(2)(A)-(B),
        // without mistakenly deleting container children like §423(c)(1) when the ending phrase
        // sits in §423(c)(1)'s chapeau before its own subparagraphs).
        if lower.contains("by striking")
            && lower.contains("and all that follows through")
            && let Some(tnode) = patched.provisions.get(&target_id).cloned()
            && !tnode.children.is_empty()
            && let Some((start_phrase, end_phrase)) = extract_through_phrases(&bnode.text)
            && tnode.text.contains(&start_phrase)
        {
            let last_leaf_hit = tnode.children.iter().rposition(|cid| {
                patched
                    .provisions
                    .get(cid)
                    .is_some_and(|cn| cn.children.is_empty() && cn.text.contains(&end_phrase))
            });
            if let Some(hit_idx) = last_leaf_hit {
                amendments_applied += 1;
                let victims: Vec<String> = tnode.children[..=hit_idx].to_vec();
                if let Some(mut_node) = patched.provisions.get_mut(&target_id) {
                    mut_node.children.retain(|c| !victims.contains(c));
                    mut_node
                        .child_designations
                        .retain(|(_, _, id)| !victims.contains(id));
                }
                for cid in victims {
                    remove_subtree(&mut patched, &cid, &mut struck_ids);
                }
            }
        }

        // 2b. Check explicit strike of a dangling relative phrase (e.g., revised bill fixing §423(a)(2) continuation!)
        if lower.contains("by striking")
            && lower.contains("subparagraph (a) or (b)")
            && let Some(mut_node) = patched.provisions.get_mut(&target_id)
        {
            amendments_applied += 1;
            mut_node
                .cross_refs
                .retain(|r| r.kind != CrossRefKind::RelativeInternal);
        }

        // 3. Explicit `"by striking paragraph (2)"` / `"by striking subsections (a) and (b)"` /
        //    `"by striking subsections (a) through (e)"`
        //    Skip inline prose find-and-replace updates like `by striking "subparagraphs (J) and (K)" and inserting "subparagraphs (K) and (L)"`
        //    which have no `<quoted-block>` and replace text rather than deleting subdivisions.
        let is_text_only_replace = bnode.quoted_insertions.is_empty()
            && lower.contains(" and inserting ")
            && !lower.contains("inserting the following");
        if !is_text_only_replace && let Some((lvl, desigs)) = parse_strike_subdivisions(&bnode.text)
        {
            amendments_applied += 1;
            for desig in desigs {
                let victim_id = format!("{target_id}/{desig}");
                if patched.provisions.contains_key(&victim_id) {
                    let direct_parent = victim_id
                        .rsplit_once('/')
                        .map_or(target_id.as_str(), |(p, _)| p);
                    let leaf_desig = desig.rsplit('/').next().unwrap_or(&desig);
                    if let Some(parent) = patched.provisions.get_mut(direct_parent) {
                        parent.children.retain(|c| c != &victim_id);
                        parent.child_designations.retain(|(k, n, id)| {
                            !(id == &victim_id
                                && (desig.contains('/') || (*k == lvl && n == leaf_desig)))
                        });
                    }
                    remove_subtree(&mut patched, &victim_id, &mut struck_ids);
                }
            }
        }

        // 4. Redesignations (`"by redesignating subparagraphs (A) and (B) as paragraphs (1) and (2)"` etc.)
        if let Some(red) = parse_redesignation(&bnode.text) {
            amendments_applied += 1;
            apply_redesignation(
                &mut patched,
                &target_id,
                &red,
                &struck_ids,
                &mut redesignated_away,
                &mut rebound_ids,
            );
        }

        // 5. `"in the matter following subparagraph (C)"` / `"following paragraph (2)"`
        if let Some((lvl, desig)) = parse_matter_following(&bnode.text) {
            amendments_applied += 1;
            let has_matter = patched.provisions.get(&target_id).is_some_and(|tnode| {
                let has_child = tnode
                    .child_designations
                    .iter()
                    .any(|(k, n, _)| *k == lvl && n == &desig);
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
                        site: bnode.id.clone(),
                        target: Some(target_id.clone()),
                        message: format!(
                            "bill edits `the matter following {} ({desig})` under `{target_id}`, which has no continuation prose after redesignation",
                            lvl.level_word()
                        ),
                        suggestion: Some(format!(
                            "target the parent provision holding the continuation prose (e.g., `following paragraph (2)` under `{}`)",
                            patched
                                .provisions
                                .get(&target_id)
                                .and_then(|n| n.parent_id.as_deref())
                                .unwrap_or(&target_id)
                        )),
                    },
                );
            }
        }

        // 6. Adding new subdivision via `<quoted-block>` (`"by adding at the end ..."`,
        //    `"by inserting after/before ... the following:"`, or `"by striking ... and inserting the following:"`).
        let is_add_at_end = lower.contains("adding at the end");
        let is_positional_insert = !is_add_at_end
            && (lower.contains("inserting after ") || lower.contains("inserting before "))
            && lower.contains("the following");
        let is_inline_insert =
            !is_add_at_end && !is_positional_insert && lower.contains("inserting the following");
        let depends_on_other_bill_section = lower.contains("as amended by section ")
            || lower.contains("as amended by title ")
            || bnode.parent_id.as_deref().is_some_and(|pid| {
                bill.provisions.get(pid).is_some_and(|pn| {
                    let pl = pn.text.to_ascii_lowercase();
                    pl.contains("as amended by section ") || pl.contains("as amended by title ")
                })
            });
        if !bnode.quoted_insertions.is_empty()
            && (is_add_at_end || is_positional_insert || is_inline_insert)
        {
            let target_is_section = patched
                .provisions
                .get(&target_id)
                .is_some_and(|n| n.kind == SubdivisionKind::Section);
            for ins in &bnode.quoted_insertions {
                // Adding a new `<section>` to a Title/Part/Act (`"Title V (15 U.S.C. 695 et seq.) is amended by adding at the end: SEC. 511."`)
                // adds a sibling section to the Title, NOT a child subdivision of `s695`.
                if ins.kind == SubdivisionKind::Section && target_is_section {
                    continue;
                }
                amendments_applied += 1;
                let new_id = format!("{target_id}/{}", ins.num);
                if is_add_at_end && let Some(tnode) = patched.provisions.get(&target_id) {
                    // Check duplicate designation (ignoring vacated repealed/reserved slots)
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
                        push_finding(
                            &mut bill_findings,
                            LintFinding {
                                kind: LintKind::DuplicateDesignation,
                                code: LintKind::DuplicateDesignation.code().to_string(),
                                severity: LintSeverity::Error,
                                basis: LintBasis::StructuralProof,
                                site: bnode.id.clone(),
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
                            },
                        );
                    }

                    // Check designation gap on newly inserted numeric subdivision (skipping clauses that
                    // explicitly depend on another out-of-order section of the same bill via `"as amended by section X"`).
                    if !depends_on_other_bill_section && let Ok(added_n) = ins.num.parse::<u32>() {
                        let existing_max = tnode
                            .child_designations
                            .iter()
                            .filter(|(k, _, _)| *k == ins.kind)
                            .filter_map(|(_, n, _)| n.parse::<u32>().ok())
                            .max()
                            .unwrap_or(0);
                        if added_n > existing_max + 1 {
                            push_finding(
                                &mut bill_findings,
                                LintFinding {
                                    kind: LintKind::DesignationGap,
                                    code: LintKind::DesignationGap.code().to_string(),
                                    severity: LintSeverity::Error,
                                    basis: LintBasis::StructuralProof,
                                    site: bnode.id.clone(),
                                    target: Some(new_id.clone()),
                                    message: format!(
                                        "bill adds {} `({added_n})` to `{target_id}`, skipping from highest existing {} `({existing_max})`",
                                        ins.kind.level_word(),
                                        ins.kind.level_word()
                                    ),
                                    suggestion: Some(format!(
                                        "insert inline wording or designate as `({})` matching `{target_id}`'s actual structure",
                                        existing_max + 1
                                    )),
                                },
                            );
                        }
                    }
                }

                // If a new provision is inserted into a slot vacated by an earlier redesignation
                // (e.g., H.R. 9086 shifting `22 U.S.C. § 3902(3)` -> `(4)` and inserting a new `(3)`),
                // record a semantic rebind so un-updated external citations trigger `L010`!
                if (is_positional_insert || is_inline_insert)
                    && let Some(moved_to) = redesignated_away.get(&new_id)
                {
                    rebound_ids.entry(new_id.clone()).or_insert_with(|| {
                        (
                            format!("redesignated to `{moved_to}`"),
                            format!("newly inserted {} `({})`", ins.kind.level_word(), ins.num),
                        )
                    });
                }

                // Insert into patched corpus (for inline/positional inserts, only add if absent)
                if is_add_at_end || !patched.provisions.contains_key(&new_id) {
                    let new_node = ProvisionNode {
                        id: new_id.clone(),
                        parent_id: Some(target_id.clone()),
                        kind: ins.kind,
                        num: ins.num.clone(),
                        heading: ins.heading.clone(),
                        status: ProvisionStatus::InForce,
                        text: ins.text.clone(),
                        continuation_text: String::new(),
                        children: Vec::new(),
                        child_designations: Vec::new(),
                        cross_refs: Vec::new(),
                        quoted_insertions: Vec::new(),
                        source_file: bnode.source_file.clone(),
                    };
                    if let Some(tnode) = patched.provisions.get_mut(&target_id) {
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
                }
            }
        }
    }

    // 7. Check for silent external cross-reference redirection on rebound IDs!
    // (e.g., 45 U.S.C. § 231b(f)(2) citing /us/usc/t42/s423/c/2 after § 423(c)(2) was struck & reassigned!)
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
                        },
                    );
                }
            }
        }
    }

    // 8. Check for temporal phase-down vs effective-date overlap conflicts!
    for (pd_site, pd_year, pd_desc) in &phasedown_years {
        for (eff_site, eff_year, apply_year) in &repeal_apply_years {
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
                    },
                );
            }
        }
    }

    // 9. Run full structural corpus lint over the patched post-bill corpus!
    // Filter out pre-existing baseline findings so large real U.S. Code titles surface only
    // bill-specific and newly-introduced defects, keeping more specific bill-site findings first.
    let post_report = lint_corpus(&patched);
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

    LintReport {
        title: format!("{} applied to {}", bill.title, base.title),
        provisions_checked: post_report.provisions_checked + bill.provisions.len(),
        references_checked: post_report.references_checked,
        external_refs_skipped: post_report.external_refs_skipped,
        amendments_applied,
        findings: combined,
    }
}

/// Lint a checked `juris` `.law` / `.law.md` program for structural issues such as unguarded
/// circular call cycles among non-`fixpoint` rules.
pub fn lint_checked_program(program: &CheckedProgram) -> LintReport {
    let mut findings = Vec::new();
    let non_fixpoint_names: BTreeSet<&str> = program
        .rules
        .iter()
        .filter(|r| !r.decl.is_fixpoint)
        .map(|r| r.name.as_str())
        .collect();

    let mut edges: BTreeMap<&str, BTreeSet<String>> = BTreeMap::new();
    let mut references_checked = 0usize;
    for rule in &program.rules {
        if rule.decl.is_fixpoint {
            continue;
        }
        let mut calls = BTreeSet::new();
        collect_block_callees(&rule.decl.body, &mut calls);
        references_checked += calls.len();
        edges.insert(rule.name.as_str(), calls);
    }

    // Detect cycles among non-fixpoint rules via DFS
    let mut visited = BTreeSet::new();
    let mut in_stack = BTreeSet::new();
    for &start in &non_fixpoint_names {
        if !visited.contains(start) {
            detect_cycle_dfs(
                start,
                &edges,
                &non_fixpoint_names,
                &mut visited,
                &mut in_stack,
                &mut findings,
            );
        }
    }

    // Detect zombie precedent citations (`L012`): live holdings or rules following overruled/abrogated holdings
    let zombies = crate::precedent::find_zombie_precedents(program);
    for z in zombies {
        references_checked += 1;
        push_finding(
            &mut findings,
            LintFinding {
                kind: LintKind::ZombiePrecedent,
                code: LintKind::ZombiePrecedent.code().to_string(),
                severity: LintSeverity::Error,
                basis: LintBasis::StructuralProof,
                site: format!("{} `{}`", z.dependent_kind, z.dependent_name),
                target: Some(z.dead_holding.clone()),
                message: format!(
                    "{} `{}` transitively follows dead precedent `{}` ({}) via chain: {}",
                    z.dependent_kind,
                    z.dependent_name,
                    z.dead_holding,
                    z.dead_status,
                    z.taint_chain.join(" -> ")
                ),
                suggestion: Some(format!(
                    "update `{}` to follow controlling precedent or overrule/repeal it",
                    z.dependent_name
                )),
            },
        );
    }

    LintReport {
        title: program.source_name.clone(),
        provisions_checked: program.rules.len() + program.deontics.len() + program.holdings.len(),
        references_checked,
        external_refs_skipped: 0,
        amendments_applied: 0,
        findings,
    }
}

fn detect_cycle_dfs<'a>(
    node: &'a str,
    edges: &BTreeMap<&'a str, BTreeSet<String>>,
    allowed: &BTreeSet<&'a str>,
    visited: &mut BTreeSet<&'a str>,
    in_stack: &mut BTreeSet<&'a str>,
    findings: &mut Vec<LintFinding>,
) {
    visited.insert(node);
    in_stack.insert(node);
    if let Some(neighbors) = edges.get(node) {
        for next in neighbors {
            let Some(&next_ref) = allowed.get(next.as_str()) else {
                continue;
            };
            if in_stack.contains(next_ref) {
                push_finding(
                    findings,
                    LintFinding {
                        kind: LintKind::CircularDefinition,
                        code: LintKind::CircularDefinition.code().to_string(),
                        severity: LintSeverity::Error,
                        basis: LintBasis::StructuralProof,
                        site: node.to_string(),
                        target: Some(next_ref.to_string()),
                        message: format!(
                            "unguarded circular call cycle `{node}` -> `{next_ref}` in non-`fixpoint` rule"
                        ),
                        suggestion: Some(
                            "declare cyclic statutory definitions as `fixpoint` with explicit `max_iters`"
                                .to_string(),
                        ),
                    },
                );
            } else if !visited.contains(next_ref) {
                detect_cycle_dfs(next_ref, edges, allowed, visited, in_stack, findings);
            }
        }
    }
    in_stack.remove(node);
}

fn collect_block_callees(block: &Block, out: &mut BTreeSet<String>) {
    for stmt in &block.stmts {
        match stmt {
            Stmt::Let { value, .. } | Stmt::Return { value, .. } => {
                collect_expr_callees(value, out);
            }
            Stmt::Require {
                cond, else_expr, ..
            } => {
                collect_expr_callees(cond, out);
                collect_expr_callees(else_expr, out);
            }
            Stmt::Expr { expr, .. } => collect_expr_callees(expr, out),
        }
    }
    if let Some(tail) = &block.tail {
        collect_expr_callees(tail, out);
    }
}

fn collect_expr_callees(expr: &Expr, out: &mut BTreeSet<String>) {
    match &expr.kind {
        ExprKind::Call { callee, args } => {
            if let ExprKind::Ident(n) = &callee.kind {
                out.insert(n.clone());
            } else {
                collect_expr_callees(callee, out);
            }
            for a in args {
                collect_expr_callees(a, out);
            }
        }
        ExprKind::ListLit(xs) => {
            for x in xs {
                collect_expr_callees(x, out);
            }
        }
        ExprKind::MapLit(entries) => {
            for (k, v) in entries {
                collect_expr_callees(k, out);
                collect_expr_callees(v, out);
            }
        }
        ExprKind::StructLit { fields, .. } => {
            for (_, v) in fields {
                collect_expr_callees(v, out);
            }
        }
        ExprKind::FieldAccess { target, .. } | ExprKind::Unary { expr: target, .. } => {
            collect_expr_callees(target, out);
        }
        ExprKind::Index { target, index } => {
            collect_expr_callees(target, out);
            collect_expr_callees(index, out);
        }
        ExprKind::Binary { left, right, .. }
        | ExprKind::InList {
            item: left,
            list: right,
        } => {
            collect_expr_callees(left, out);
            collect_expr_callees(right, out);
        }
        ExprKind::If {
            cond,
            then_branch,
            else_branch,
        } => {
            collect_expr_callees(cond, out);
            collect_block_callees(then_branch, out);
            if let Some(eb) = else_branch {
                collect_expr_callees(eb, out);
            }
        }
        ExprKind::Match { scrutinee, arms } => {
            collect_expr_callees(scrutinee, out);
            for a in arms {
                collect_expr_callees(&a.body, out);
            }
        }
        ExprKind::Block(b) => collect_block_callees(b, out),
        ExprKind::Lambda { body, .. } => collect_expr_callees(body, out),
        ExprKind::Discretionary(d) => {
            for sh in &d.safe_harbors {
                collect_expr_callees(&sh.condition, out);
                collect_expr_callees(&sh.result, out);
            }
        }
        ExprKind::Presumed {
            default_expr,
            rebuttal,
            ..
        } => {
            collect_expr_callees(default_expr, out);
            collect_expr_callees(rebuttal, out);
        }
        _ => {}
    }
}

#[derive(Debug, Clone)]
struct RedesignationOp {
    from_kind: SubdivisionKind,
    from_nums: Vec<String>,
    to_kind: SubdivisionKind,
    to_nums: Vec<String>,
    /// True when disambiguating an already-duplicated designation (e.g. `"the second paragraph designated as paragraph (10)"`),
    /// so the remaining copy at `old_id` stays in place while the duplicate moves to `new_id`.
    keep_duplicate_source: bool,
}

fn apply_redesignation(
    corpus: &mut StatutoryCorpus,
    target_id: &str,
    op: &RedesignationOp,
    struck_ids: &BTreeSet<String>,
    redesignated_away: &mut BTreeMap<String, String>,
    rebound_ids: &mut BTreeMap<String, (String, String)>,
) {
    // Locate the container node whose children match `from_nums` (either `target_id` directly
    // or a single child such as `target_id/1` when promoting subparagraphs (A),(B) to paragraphs (1),(2)).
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

    // If promoting children out of a wrapper paragraph (e.g., `(c)(1)(A),(B)` -> `(c)(1),(2)`),
    // preserve the wrapper's continuation_text on `target_id` (NOT on the newly promoted child!),
    // which accurately models why `"matter following subparagraph (C)"` inside `(c)(2)` is empty!
    let wrapper_continuation = if source_parent_id == target_id {
        String::new()
    } else {
        corpus
            .provisions
            .get(&source_parent_id)
            .map_or_default(|n| n.continuation_text.clone())
    };

    // Extract moved subtrees first so we never collide while rekeying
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

            // Rekey immediate children under the new ID (updating their RelativeInternal prefixes too)
            let mut new_children = Vec::new();
            let mut new_child_desigs = Vec::new();
            for ocid in old_children {
                let child_taken = if op.keep_duplicate_source {
                    corpus.provisions.get(&ocid).cloned()
                } else {
                    corpus.provisions.remove(&ocid)
                };
                if let Some(mut cnode) = child_taken {
                    let cnum = cnode.num.clone();
                    let ckind = cnode.kind;
                    let ncid = format!("{new_id}/{cnum}");
                    cnode.id.clone_from(&ncid);
                    cnode.parent_id = Some(new_id.clone());
                    for xref in &mut cnode.cross_refs {
                        if xref.kind == CrossRefKind::RelativeInternal
                            && let Some(suffix) = xref.target_id.strip_prefix(&old_prefix)
                        {
                            xref.target_id = format!("{new_id}/{suffix}");
                        }
                    }
                    new_children.push(ncid.clone());
                    new_child_desigs.push((ckind, cnum, ncid.clone()));
                    corpus.provisions.insert(ncid, cnode);
                }
            }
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
        // If `new_id` was previously a vacated `[Repealed]` / `[Reserved]` slot (e.g., `16 U.S.C. § 1532(11)`),
        // replace the vacated slot cleanly rather than leaving a stale duplicate designation.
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

fn remove_subtree(corpus: &mut StatutoryCorpus, root_id: &str, struck_ids: &mut BTreeSet<String>) {
    let mut stack = vec![root_id.to_string()];
    while let Some(id) = stack.pop() {
        struck_ids.insert(id.clone());
        if let Some(node) = corpus.provisions.remove(&id) {
            stack.extend(node.children);
        }
    }
}

fn collect_dfs_order(corpus: &StatutoryCorpus) -> Vec<String> {
    fn visit(corpus: &StatutoryCorpus, id: &str, out: &mut Vec<String>) {
        out.push(id.to_string());
        if let Some(node) = corpus.provisions.get(id) {
            for cid in &node.children {
                visit(corpus, cid, out);
            }
        }
    }
    let mut out = Vec::with_capacity(corpus.provisions.len());
    for sec_id in &corpus.section_order {
        visit(corpus, sec_id, &mut out);
    }
    out
}

fn has_duplicated_ancestor(node_id: &str, dup_node_ids: &BTreeSet<&str>) -> bool {
    if node_id.is_empty() {
        return false;
    }
    let mut cur = node_id;
    loop {
        if dup_node_ids.contains(cur) {
            return true;
        }
        let Some((parent, _)) = cur.rsplit_once('/') else {
            return false;
        };
        if parent.is_empty() {
            return false;
        }
        cur = parent;
    }
}

/// Detect OLRC run-in inline subdivisions (e.g., `8 U.S.C. § 1101(a)(42)(A)` where `<paragraph (42)>`
/// Resolve OLRC en-dash section range `<ref>` targets like `/us/usc/t16/s528–531` or
/// `/us/usc/t16/s1–4` when the exact hyphenated ID is not a single section and both endpoints
/// are numeric with `end > start` (resolving against the start section so live ranges pass and
/// repealed ranges report `L002` instead of `L001`).
fn resolve_dash_section_range<'a>(
    corpus: &'a StatutoryCorpus,
    target_id: &str,
) -> Option<&'a ProvisionNode> {
    if target_id.bytes().filter(|&b| b == b'/').count() != 4 {
        return None;
    }
    let (tp, sec_seg) = target_id.rsplit_once("/s")?;
    let (start_s, end_s) = sec_seg
        .split_once('\u{2013}')
        .or_else(|| sec_seg.split_once('-'))?;
    let start_n = start_s.parse::<u64>().ok()?;
    let end_n = end_s.parse::<u64>().ok()?;
    if end_n <= start_n {
        return None;
    }
    let start_id = format!("{tp}/s{start_s}");
    corpus
        .provisions
        .get(&start_id)
        .or_else(|| corpus.resolve_section_range(&start_id))
}

/// Resolve OLRC run-in inline subdivisions (where an ancestor has inline `(A)` / `(2)` text
/// rather than separate XML elements):
/// 1. Leaf run-in: ancestor has no XML children and defines all remaining segments inline
///    (e.g., `8 U.S.C. § 1101(a)(42)(A)`).
/// 2. Chapeau run-in skipped segment: ancestor defines an inline segment `(2)` in `<chapeau>`
///    and skipping that segment lands on an existing XML child (e.g., NEPA `42 U.S.C. § 4332(2)(C)`
///    -> `/us/usc/t42/s4332/C`).
/// 3. Single-child run-in: OLRC puts `(B)`, `(C)`, `(D)` run-in inside a single child `(A)`
///    (e.g., Medicaid `42 U.S.C. § 1396d(a)(4)(B)–(E)` inside `/s1396d/a/4/A`).
fn resolve_inline_run_in_ancestor<'a>(
    corpus: &'a StatutoryCorpus,
    target_id: &str,
) -> Option<&'a ProvisionNode> {
    let mut rem_segs: Vec<&str> = Vec::new();
    let mut cur = target_id;
    while let Some((parent, seg)) = cur.rsplit_once('/') {
        if seg.is_empty() || parent.bytes().filter(|&b| b == b'/').count() < 4 {
            return None;
        }
        rem_segs.push(seg);
        if let Some(anc) = corpus.provisions.get(parent) {
            if anc.children.is_empty()
                && rem_segs.iter().all(|s| has_inline_definition(&anc.text, s))
            {
                return Some(anc);
            }
            // Case 2: Chapeau inline segment skipped in XML child identifier (e.g. s4332/2/C -> s4332/C)
            if rem_segs.len() >= 2 {
                let first_missing = rem_segs[rem_segs.len() - 1];
                if has_inline_definition(&anc.text, first_missing) {
                    let mut skipped = parent.to_string();
                    for s in rem_segs[..rem_segs.len() - 1].iter().rev() {
                        skipped.push('/');
                        skipped.push_str(s);
                    }
                    if let Some(real_node) = corpus.provisions.get(&skipped) {
                        return Some(real_node);
                    }
                }
            }
            // Case 3: Single-child run-in siblings (e.g. (B)..(E) inside single child (A))
            if anc.children.len() == 1
                && let Some(only_child) = corpus.provisions.get(&anc.children[0])
                && rem_segs
                    .iter()
                    .all(|s| has_inline_definition(&only_child.text, s))
            {
                return Some(only_child);
            }
            return None;
        }
        cur = parent;
    }
    None
}

/// Return `true` when `({seg})` appears in `text` as an inline run-in subdivision definition
/// (e.g., `"means (A) any person"`, `"an alien (i) ... (b) subject to"`) rather than as a
/// citation such as `"subparagraph (A)"` or `"subparagraph (A) or (B)"`.
fn has_inline_definition(text: &str, seg: &str) -> bool {
    let needle = format!("({seg})");
    let lower = text.to_ascii_lowercase();
    let mut start = 0usize;
    while let Some(rel) = text[start..].find(&needle) {
        let pos = start + rel;
        let before = lower[..pos].trim_end();
        let preceded_by_level = [
            "subparagraph",
            "subparagraphs",
            "paragraph",
            "paragraphs",
            "subsection",
            "subsections",
            "clause",
            "clauses",
            "subclause",
            "subclauses",
            "item",
            "items",
        ]
        .iter()
        .any(|w| before.ends_with(w));
        // Also exclude the second item of `"subparagraph (A) or (B)"` / `"subparagraph (A), (B)"`
        let preceded_by_cite_list = (before.ends_with(") or")
            || before.ends_with(") and")
            || before.ends_with("),")
            || before.ends_with(") through"))
            && {
                let win_start = pos.saturating_sub(48);
                let mut ws = win_start;
                while ws < lower.len() && !lower.is_char_boundary(ws) {
                    ws += 1;
                }
                let win = &lower[ws..pos];
                win.contains("subparagraph (")
                    || win.contains("subparagraphs (")
                    || win.contains("paragraph (")
                    || win.contains("paragraphs (")
                    || win.contains("clause (")
                    || win.contains("clauses (")
            };
        // Chained parenthetical sub-citations like `paragraph (1)(A)` are never inline definitions.
        let chained_subcite = before.ends_with(')');
        if !preceded_by_level && !preceded_by_cite_list && !chained_subcite {
            return true;
        }
        start = pos + needle.len();
    }
    false
}

/// Return `true` when a self-citation is a benign Act short-title (`"7 U.S.C. 361a et seq."`)
/// or historical pre-amendment reference (`"section 7702(f) of this title as such section was in effect..."`).
fn is_benign_self_ref(node_text: &str, display_text: &str) -> bool {
    let lower = node_text.to_ascii_lowercase();
    if is_historical_grandfather_ref(node_text, display_text) {
        return true;
    }
    if display_text.is_empty() {
        return false;
    }
    let disp_lower = display_text.to_ascii_lowercase();
    if let Some(pos) = lower.find(&disp_lower) {
        let after = lower[pos + disp_lower.len()..].trim_start();
        if after.starts_with("et seq") || after.starts_with("] et seq") {
            return true;
        }
    }
    false
}

/// Return `true` when a provision explicitly cites a repealed/omitted statute as historical law
/// (e.g., `"as such sections were in effect before September 30, 1996"` or `"prior to its repeal"`).
fn is_historical_grandfather_ref(node_text: &str, display_text: &str) -> bool {
    let lower = node_text.to_ascii_lowercase();
    let window = if !display_text.is_empty()
        && let Some(pos) = lower.find(&display_text.to_ascii_lowercase())
    {
        let start = pos.saturating_sub(40);
        let mut s = start;
        while s < lower.len() && !lower.is_char_boundary(s) {
            s += 1;
        }
        let end = (pos + display_text.len() + 140).min(lower.len());
        let mut e = end;
        while e > s && !lower.is_char_boundary(e) {
            e -= 1;
        }
        &lower[s..e]
    } else {
        lower.as_str()
    };
    window.contains("as in effect")
        || window.contains("was in effect")
        || window.contains("were in effect")
        || window.contains("in effect before")
        || window.contains("in effect on the day before")
        || window.contains("prior to repeal")
        || window.contains("prior to its repeal")
        || window.contains("before its repeal")
        || window.contains("before the date of repeal")
        || window.contains("formerly ")
}

/// Return `true` when an `<external-xref>` in a bill cites an uncodified statutory note
/// (e.g. `"Section 8219 of WRDA 2022 (33 U.S.C. 652 note) is amended"`).
fn is_note_xref(text: &str, display_text: &str) -> bool {
    if display_text.is_empty() {
        return false;
    }
    if let Some(pos) = text.find(display_text) {
        let after = text[pos + display_text.len()..].trim_start();
        if after.to_ascii_lowercase().starts_with("note") {
            return true;
        }
    }
    false
}

/// When a bill cites a popular Act subdivision paired with a bare U.S. Code section parenthetical
/// (e.g. `"Section 487(a) of the Higher Education Act of 1965 (20 U.S.C. 1094) is amended"`),
/// append the Act subdivision path `(a)` onto `/us/usc/t20/s1094` if `/us/usc/t20/s1094/a` exists.
fn refine_bare_section_from_act_cite(
    corpus: &StatutoryCorpus,
    target_id: &str,
    bill_text: &str,
    display_text: &str,
) -> String {
    if target_id.bytes().filter(|&b| b == b'/').count() != 4 {
        return target_id.to_string();
    }
    let before_xref = if !display_text.is_empty()
        && let Some(pos) = bill_text.find(display_text)
    {
        &bill_text[..pos]
    } else {
        bill_text
    };
    let lower = before_xref.to_ascii_lowercase();
    let Some(sec_pos) = lower.find("section ") else {
        return target_id.to_string();
    };
    let after_sec = before_xref[sec_pos + "section ".len()..].trim_start();
    let tok = after_sec
        .split_whitespace()
        .next()
        .unwrap_or_default()
        .trim_end_matches([',', ';', '.']);
    let Some(open) = tok.find('(') else {
        return target_id.to_string();
    };
    let mut candidate = target_id.to_string();
    let mut rem = &tok[open..];
    while let Some(after_open) = rem.strip_prefix('(') {
        let Some(close) = after_open.find(')') else {
            break;
        };
        let seg = after_open[..close].trim();
        if !seg.is_empty() && seg.len() <= 5 && seg.chars().all(|c| c.is_ascii_alphanumeric()) {
            candidate.push('/');
            candidate.push_str(seg);
            rem = &after_open[close + 1..];
        } else {
            break;
        }
    }
    if candidate != target_id && corpus.provisions.contains_key(&candidate) {
        candidate
    } else {
        target_id.to_string()
    }
}

fn refine_target_from_lead(current: &str, text: &str) -> Option<String> {
    let trimmed = text.trim_start();
    let lower = trimmed.to_ascii_lowercase();
    for (prefix, kind) in [
        ("in subsection (", SubdivisionKind::Subsection),
        ("in paragraph (", SubdivisionKind::Paragraph),
        ("in subparagraph (", SubdivisionKind::Subparagraph),
        ("in clause (", SubdivisionKind::Clause),
    ] {
        if lower.starts_with(prefix) {
            // Walk one or more chained parentheticals: `"in subsection (a)(2)—"` -> `/a/2`,
            // `"in subparagraph (D)(iii),"` -> `/D/iii`.
            let mut rem = &trimmed[prefix.len() - 1..];
            let mut segs: Vec<&str> = Vec::new();
            while let Some(after_open) = rem.strip_prefix('(') {
                let Some(close) = after_open.find(')') else {
                    break;
                };
                let seg = after_open[..close].trim();
                if seg.is_empty() || seg.len() > 5 || !seg.chars().all(char::is_alphanumeric) {
                    break;
                }
                segs.push(seg);
                rem = &after_open[close + 1..];
            }
            if !segs.is_empty() {
                // Anchor `"in subsection (X)"` to the section prefix so an overly deep
                // `<external-xref>` (like `16 U.S.C. 6542(g)(4)(B)` followed by `in subsection (a)`)
                // resolves cleanly to `/us/usc/t16/s6542/a`.
                let base = if kind == SubdivisionKind::Subsection {
                    crate::xml_ingest::section_prefix(current)
                } else {
                    current
                };
                let mut out = base.to_string();
                for seg in segs {
                    out.push('/');
                    out.push_str(seg);
                }
                return Some(out);
            }
        }
    }
    None
}

fn parse_at_end_of_level(text: &str) -> Option<(SubdivisionKind, String)> {
    let lower = text.to_ascii_lowercase();
    for (pat, kind) in [
        ("at the end of subsection (", SubdivisionKind::Subsection),
        ("at the end of paragraph (", SubdivisionKind::Paragraph),
        (
            "at the end of subparagraph (",
            SubdivisionKind::Subparagraph,
        ),
    ] {
        if let Some(idx) = lower.find(pat) {
            let start = idx + pat.len();
            if let Some(close) = text[start..].find(')') {
                let desig = text[start..start + close].trim();
                if !desig.is_empty() {
                    return Some((kind, desig.to_string()));
                }
            }
        }
    }
    None
}

fn parse_strike_subdivisions(text: &str) -> Option<(SubdivisionKind, Vec<String>)> {
    let lower = text.to_ascii_lowercase();
    let idx = lower.find("by striking ")?;
    let rest = &text[idx + "by striking ".len()..];
    // Stop before `"and inserting"`, `"and redesignating"`, `"and by"`, or clause punctuation.
    let rest_lower = rest.to_ascii_lowercase();
    let mut end = rest.len();
    for stop in [
        " and all that follows",
        " and inserting",
        " and redesignating",
        " and by ",
        ", and inserting",
        ", and by ",
        ";",
        ".",
    ] {
        if let Some(pos) = rest_lower.find(stop) {
            end = end.min(pos);
        }
    }
    let phrase = rest[..end].trim();
    let (kind, nums) = parse_level_and_desig_list(phrase)?;
    if nums.is_empty() {
        None
    } else {
        Some((kind, nums))
    }
}

fn parse_redesignation(text: &str) -> Option<RedesignationOp> {
    let lower = text.to_ascii_lowercase();
    let idx = lower.find("by redesignating ")?;
    let rest = &text[idx + "by redesignating ".len()..];
    let rest_lower = rest.to_ascii_lowercase();
    // Handle `"the second paragraph designated as paragraph (10) as paragraph (11)"` by finding
    // the `" as "` that follows any `"designated as"` clause.
    let search_from = rest_lower
        .find("designated as ")
        .map_or(0, |p| p + "designated as ".len());
    let rel_as = rest_lower[search_from..].find(" as ")?;
    let as_idx = search_from + rel_as;
    let lhs = &rest[..as_idx];
    let keep_duplicate_source = lhs.to_ascii_lowercase().contains("designated as ");
    let rhs_full = &rest[as_idx + " as ".len()..];
    let rhs_lower = rhs_full.to_ascii_lowercase();
    // Preserve comma-separated target lists like `"paragraphs (7), (8), (10), and (16), respectively;"`
    // by stopping only at clause boundaries rather than the first comma.
    let mut rhs_end = rhs_full.len();
    for stop in [
        ", respectively",
        " respectively",
        ", and by ",
        ", and inserting",
        " and inserting",
        ", and adding",
        " and adding",
        ", and indenting",
        " and indenting",
        ", and striking",
        " and striking",
        ", and moving",
        ", by ",
        ";",
        ".",
    ] {
        if let Some(pos) = rhs_lower.find(stop) {
            rhs_end = rhs_end.min(pos);
        }
    }
    let rhs = rhs_full[..rhs_end].trim();

    let (from_kind, from_nums) = parse_level_and_desig_list(lhs)?;
    let (to_kind, to_nums) = parse_level_and_desig_list(rhs)?;
    if from_nums.is_empty() || from_nums.len() != to_nums.len() {
        return None;
    }
    Some(RedesignationOp {
        from_kind,
        from_nums,
        to_kind,
        to_nums,
        keep_duplicate_source,
    })
}

fn parse_level_and_desig_list(phrase: &str) -> Option<(SubdivisionKind, Vec<String>)> {
    let trimmed = phrase.trim();
    let effective = trimmed
        .to_ascii_lowercase()
        .find("designated as ")
        .map_or(trimmed, |pos| &trimmed[pos + "designated as ".len()..]);
    let (level_word, rest) = effective.trim().split_once(char::is_whitespace)?;
    let kind = SubdivisionKind::from_level_word(level_word)?;
    let mut nums: Vec<String> = Vec::new();
    let mut rem = rest;
    let mut first = true;
    while let Some(open) = rem.find('(') {
        let between = rem[..open].to_ascii_lowercase();
        let is_through = between.contains("through");
        let is_chained = !first && open == 0;
        first = false;
        let after = &rem[open + 1..];
        let Some(close) = after.find(')') else {
            break;
        };
        let d = after[..close].trim();
        if !d.is_empty() && d.len() <= 5 {
            if is_chained && let Some(last) = nums.last_mut() {
                last.push('/');
                last.push_str(d);
            } else if is_through
                && let Some(start) = nums.last().cloned()
                && let Some(expanded) = expand_desig_range(&start, d)
            {
                nums.extend(expanded);
            } else {
                nums.push(d.to_string());
            }
        }
        rem = &after[close + 1..];
    }
    Some((kind, nums))
}

/// Expand consecutive statutory designation ranges such as `("1", "7")` -> `["2", ..., "7"]`,
/// `("a", "e")` -> `["b", ..., "e"]`, `("A", "D")` -> `["B", ..., "D"]`, or Roman numerals
/// `("i", "iv")` -> `["ii", "iii", "iv"]`.
fn expand_desig_range(start: &str, end: &str) -> Option<Vec<String>> {
    const ROMAN_LOWER: [&str; 20] = [
        "i", "ii", "iii", "iv", "v", "vi", "vii", "viii", "ix", "x", "xi", "xii", "xiii", "xiv",
        "xv", "xvi", "xvii", "xviii", "xix", "xx",
    ];
    const ROMAN_UPPER: [&str; 20] = [
        "I", "II", "III", "IV", "V", "VI", "VII", "VIII", "IX", "X", "XI", "XII", "XIII", "XIV",
        "XV", "XVI", "XVII", "XVIII", "XIX", "XX",
    ];
    if let (Ok(s), Ok(e)) = (start.parse::<u32>(), end.parse::<u32>())
        && e > s
        && e - s <= 64
    {
        return Some(((s + 1)..=e).map(|n| n.to_string()).collect());
    }
    // Check Roman numerals BEFORE single-letter ASCII when `end` is multi-char (e.g. `i` through `iii`)
    if (start.len() > 1 || end.len() > 1)
        && let (Some(si), Some(ei)) = (
            ROMAN_LOWER.iter().position(|&r| r == start),
            ROMAN_LOWER.iter().position(|&r| r == end),
        )
        && ei > si
    {
        return Some(
            ROMAN_LOWER[(si + 1)..=ei]
                .iter()
                .map(|&s| s.to_string())
                .collect(),
        );
    }
    if (start.len() > 1 || end.len() > 1)
        && let (Some(si), Some(ei)) = (
            ROMAN_UPPER.iter().position(|&r| r == start),
            ROMAN_UPPER.iter().position(|&r| r == end),
        )
        && ei > si
    {
        return Some(
            ROMAN_UPPER[(si + 1)..=ei]
                .iter()
                .map(|&s| s.to_string())
                .collect(),
        );
    }
    if start.len() == 1 && end.len() == 1 {
        let sb = start.as_bytes()[0];
        let eb = end.as_bytes()[0];
        if ((sb.is_ascii_lowercase() && eb.is_ascii_lowercase())
            || (sb.is_ascii_uppercase() && eb.is_ascii_uppercase()))
            && eb > sb
        {
            return Some(((sb + 1)..=eb).map(|b| (b as char).to_string()).collect());
        }
    }
    None
}

fn parse_matter_following(text: &str) -> Option<(SubdivisionKind, String)> {
    let lower = text.to_ascii_lowercase();
    for (pat, kind) in [
        (
            "the matter following subsection (",
            SubdivisionKind::Subsection,
        ),
        (
            "the matter following paragraph (",
            SubdivisionKind::Paragraph,
        ),
        (
            "the matter following subparagraph (",
            SubdivisionKind::Subparagraph,
        ),
        ("the matter following clause (", SubdivisionKind::Clause),
    ] {
        if let Some(idx) = lower.find(pat) {
            let start = idx + pat.len();
            if let Some(close) = text[start..].find(')') {
                let desig = text[start..start + close].trim();
                if !desig.is_empty() {
                    return Some((kind, desig.to_string()));
                }
            }
        }
    }
    None
}

fn extract_through_phrases(text: &str) -> Option<(String, String)> {
    let lower = text.to_ascii_lowercase();
    let s = lower.find("by striking ")?;
    let rest = &text[s + "by striking ".len()..];
    let rest_lower = rest.to_ascii_lowercase();
    let mid = rest_lower.find(" and all that follows through ")?;
    let start_phrase = rest[..mid]
        .trim()
        .trim_matches(['"', '\u{201c}', '\u{201d}'])
        .trim()
        .to_string();
    let after_through = &rest[mid + " and all that follows through ".len()..];
    let after_lower = after_through.to_ascii_lowercase();
    let end_raw = after_lower
        .find(" and inserting ")
        .map_or(after_through, |idx| &after_through[..idx]);
    let end_phrase = end_raw
        .trim()
        .trim_end_matches([';', '.'])
        .trim()
        .trim_matches(['"', '\u{201c}', '\u{201d}'])
        .trim()
        .to_string();
    if start_phrase.is_empty() || end_phrase.is_empty() {
        None
    } else {
        Some((start_phrase, end_phrase))
    }
}

fn apply_conforming_ref_rewrite(corpus: &mut StatutoryCorpus, target_id: &str, bill_text: &str) {
    // Parse `"by striking <old> and inserting <new>"` for subsection-path updates like `(c)(1)` -> `(c)`
    let lower = bill_text.to_ascii_lowercase();
    let Some(s) = lower.find("by striking ") else {
        return;
    };
    let rest = &bill_text[s + "by striking ".len()..];
    let Some(ins_idx) = rest.to_ascii_lowercase().find(" and inserting ") else {
        return;
    };
    let old_tok = rest[..ins_idx]
        .trim()
        .trim_matches(['"', '\u{201c}', '\u{201d}'])
        .trim();
    let new_tok = rest[ins_idx + " and inserting ".len()..]
        .trim()
        .trim_end_matches([';', '.'])
        .trim()
        .trim_matches(['"', '\u{201c}', '\u{201d}'])
        .trim();

    // Only rewrite short statutory citation tokens (e.g., `"section 223(c)(1)"` -> `"section 223(c)"`),
    // never multi-clause prose replacements that happen to mention unrelated parentheticals.
    if old_tok.len() > 48
        || new_tok.len() > 48
        || old_tok.split_whitespace().count() > 6
        || new_tok.split_whitespace().count() > 6
        || old_tok.to_ascii_lowercase().contains(" through ")
        || new_tok.to_ascii_lowercase().contains(" through ")
    {
        return;
    }
    let old_suffix = paren_cite_to_path_suffix(old_tok);
    let new_suffix = paren_cite_to_path_suffix(new_tok);
    if old_suffix.is_empty() || new_suffix.is_empty() {
        return;
    }

    // Rewrite cross-refs on `target_id` and any descendants under `target_id`
    let prefix_slash = format!("{target_id}/");
    for (id, node) in &mut corpus.provisions {
        if id == target_id || id.starts_with(&prefix_slash) {
            for xref in &mut node.cross_refs {
                if let Some(stem) = xref.target_id.strip_suffix(&old_suffix) {
                    xref.target_id = format!("{stem}{new_suffix}");
                }
            }
        }
    }
}

fn paren_cite_to_path_suffix(tok: &str) -> String {
    let trimmed = tok.trim();
    // Unwrap enclosing parenthetical citation such as `"(34 U.S.C. 12592(b)(3))"`
    let inner = if trimmed.starts_with('(') && trimmed.ends_with(')') && trimmed.contains(' ') {
        &trimmed[1..trimmed.len() - 1]
    } else {
        trimmed
    };
    let Some(first_open) = inner.find('(') else {
        return String::new();
    };
    let mut suffix = String::new();
    let mut rem = &inner[first_open..];
    while let Some(after) = rem.strip_prefix('(') {
        let Some(close) = after.find(')') else {
            break;
        };
        let seg = after[..close].trim();
        if seg.is_empty() || seg.len() > 5 || !seg.chars().all(char::is_alphanumeric) {
            break;
        }
        suffix.push('/');
        suffix.push_str(seg);
        rem = &after[close + 1..];
    }
    suffix
}

fn check_drafting_typos(site: &str, text: &str, findings: &mut Vec<LintFinding>) {
    // 1. Detect missing word `of` before an Act/Code title (e.g., `"Section 226 the Social Security Act"`,
    //    `"section 8 the Act"`), while avoiding valid prose (`"after section 223 the following"`,
    //    `"section 6.” The employee"`, `"Under section 6(b)(5) the Commission"`).
    // 2. Detect missing space before `of` (e.g., `"section 24(c)of the"` in 16 CFR).
    let words: Vec<&str> = text.split_whitespace().collect();
    for i in 0..words.len() {
        if !words[i].eq_ignore_ascii_case("section") || i + 2 >= words.len() {
            continue;
        }
        let num_tok = words[i + 1];
        if !num_tok.chars().next().is_some_and(|c| c.is_ascii_digit()) {
            continue;
        }
        let next_tok = words[i + 2];

        // Pattern A: Missing space before `of`, e.g. `section 24(c)of the`
        if let Some(stem) = num_tok.strip_suffix("of")
            && !stem.is_empty()
            && next_tok.eq_ignore_ascii_case("the")
        {
            push_finding(
                findings,
                LintFinding {
                    kind: LintKind::DraftingTypo,
                    code: LintKind::DraftingTypo.code().to_string(),
                    severity: LintSeverity::Error,
                    basis: LintBasis::MechanicalPattern,
                    site: site.to_string(),
                    target: None,
                    message: format!(
                        "missing space before `of` in statutory citation: `{} {num_tok} {next_tok}`",
                        words[i]
                    ),
                    suggestion: Some(format!("change to `{} {stem} of {next_tok}`", words[i])),
                },
            );
            continue;
        }

        // Pattern B: Missing `of` before an Act/Code name, e.g. `Section 226 the Social Security Act`
        // Pattern C: Missing `of the` before a multi-word Act name, e.g. `Section 3(2) Endangered Species Act of 1973`
        if num_tok.ends_with([',', ';', '.', ':', '"', '\u{201d}', '\'', '?', '!']) {
            continue;
        }
        let is_missing_of_only = next_tok.eq_ignore_ascii_case("the");
        let is_missing_of_the = !is_missing_of_only
            && next_tok
                .trim_matches(|c: char| !c.is_ascii_alphanumeric())
                .chars()
                .next()
                .is_some_and(char::is_uppercase)
            && next_tok.trim_matches(|c: char| !c.is_ascii_alphanumeric()) != "Act";
        if !is_missing_of_only && !is_missing_of_the {
            continue;
        }
        let scan_start = if is_missing_of_only { i + 3 } else { i + 2 };
        let mut head_idx: Option<usize> = None;
        let max_look = (scan_start + 6).min(words.len());
        for (j, raw_w) in words.iter().enumerate().take(max_look).skip(scan_start) {
            let clean = raw_w.trim_matches(|c: char| !c.is_ascii_alphanumeric());
            if clean == "Act" || (is_missing_of_only && clean == "Code") {
                head_idx = Some(j);
                break;
            }
            let is_cap = clean.chars().next().is_some_and(char::is_uppercase);
            let is_conn = matches!(clean, "of" | "and" | "for" | "on" | "in" | "to" | "the");
            if !(is_cap || (j > scan_start && is_conn)) {
                break;
            }
        }
        let Some(end_j) = head_idx else {
            continue;
        };
        if is_missing_of_the && end_j <= i + 2 {
            continue;
        }
        // Avoid false positives when `"Section 502 ... Act"` is an Act/program short title
        // (e.g., `the “Doug Bereuter Section 502 Single Family Housing Loan Guarantee Act”`).
        if is_missing_of_the {
            let starts_quoted = words[i].starts_with(['"', '\u{201c}']);
            let ends_quoted = words[end_j].contains(['"', '\u{201d}']);
            let prev_is_title_word = i > 0
                && !words[i - 1].starts_with('(')
                && !words[i - 1].ends_with(['.', ';', ':', '!', '?'])
                && words[i - 1]
                    .trim_matches(|c: char| !c.is_ascii_alphanumeric())
                    .chars()
                    .next()
                    .is_some_and(char::is_uppercase);
            if starts_quoted || ends_quoted || prev_is_title_word {
                continue;
            }
        }
        // Avoid false positives when `"the Act"` is the grammatical subject of a clause introduced
        // by a preposition (`"Under section 8 the Act requires..."`).
        let prev_is_prep = i > 0
            && matches!(
                words[i - 1].to_ascii_lowercase().as_str(),
                "under" | "after" | "before" | "by"
            );
        let followed_by_subject_verb = words.get(end_j + 1).is_some_and(|w| {
            matches!(
                w.trim_matches(|c: char| !c.is_ascii_alphabetic())
                    .to_ascii_lowercase()
                    .as_str(),
                "shall"
                    | "may"
                    | "must"
                    | "does"
                    | "do"
                    | "provides"
                    | "requires"
                    | "applies"
                    | "authorizes"
                    | "prohibits"
                    | "establishes"
                    | "allows"
                    | "permits"
                    | "imposes"
            )
        });
        if prev_is_prep && followed_by_subject_verb {
            continue;
        }

        let phrase = words[i..=end_j].join(" ");
        let (missing_desc, suggestion) = if is_missing_of_only {
            (
                "missing word `of`",
                format!("change to `{} {num_tok} of {next_tok}`", words[i]),
            )
        } else {
            (
                "missing words `of the`",
                format!("change to `{} {num_tok} of the {next_tok}`", words[i]),
            )
        };
        push_finding(
            findings,
            LintFinding {
                kind: LintKind::DraftingTypo,
                code: LintKind::DraftingTypo.code().to_string(),
                severity: LintSeverity::Error,
                basis: LintBasis::MechanicalPattern,
                site: site.to_string(),
                target: None,
                message: format!("{missing_desc} in statutory citation: `{phrase}`"),
                suggestion: Some(suggestion),
            },
        );
    }
}

fn extract_temporal_clauses(
    node: &ProvisionNode,
    phasedown_years: &mut Vec<(String, i32, String)>,
    repeal_apply_years: &mut Vec<(String, i32, i32)>,
) {
    let lower = node.text.to_ascii_lowercase();
    if let Some(idx) = lower.find("calendar year ")
        && let Some(yr) = parse_leading_year(&node.text[idx + "calendar year ".len()..])
        && (lower.contains("substitute") || lower.contains("waiting period"))
    {
        phasedown_years.push((node.id.clone(), yr, node.text.clone()));
    }
    if let Some(eff_idx) = lower.find("take effect on january 1, ")
        && let Some(eff_yr) =
            parse_leading_year(&node.text[eff_idx + "take effect on january 1, ".len()..])
        && let Some(app_idx) = lower.find("filed on or after january 1, ")
        && let Some(app_yr) =
            parse_leading_year(&node.text[app_idx + "filed on or after january 1, ".len()..])
    {
        repeal_apply_years.push((node.id.clone(), eff_yr, app_yr));
    }
}

fn parse_leading_year(s: &str) -> Option<i32> {
    let digits: String = s.chars().take_while(char::is_ascii_digit).collect();
    if digits.len() == 4 {
        digits.parse::<i32>().ok()
    } else {
        None
    }
}

fn push_finding(findings: &mut Vec<LintFinding>, f: LintFinding) {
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
