use serde::{Deserialize, Serialize};
use std::fmt::Write as _;

/// A single auditable step in a legal justification and citation proof trace.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct TraceEntry {
    /// Call-stack nesting depth.
    pub depth: usize,
    /// Classification of this reasoning step.
    pub kind: TraceKind,
    /// Rule, safe harbor, or adjudicator identifier.
    pub rule: String,
    /// Statutory or contractual citation applied at this step.
    pub citation: Option<String>,
    /// Human-readable explanation detail.
    pub detail: String,
}

/// Classification of auditable reasoning events in [`ProofTrace`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum TraceKind {
    /// Entered evaluation of a rule.
    RuleEntered,
    /// Rule resolution superseded a competing version.
    RuleResolved,
    /// Deterministic `safe_harbor` matched and bypassed human adjudication.
    SafeHarborMatched,
    /// Supplied human/agency Oracle ruling resolved a `discretionary` block.
    DiscretionaryOracleUsed,
    /// Binding live case-law holding resolved a `discretionary` block for the active forum court.
    PrecedentApplied,
    /// Evaluation suspended at a `discretionary` block awaiting human adjudication.
    DiscretionarySuspended,
    /// Rebuttable presumption held by default.
    PresumptionApplied,
    /// Rebuttable presumption was overcome at the required evidentiary standard.
    PresumptionRebutted,
    /// Grandfather predicate preserved a pre-amendment/pre-repeal rule.
    Grandfathered,
    /// Bounded monotonic `fixpoint` converged across cyclic dependencies.
    FixpointConverged,
    /// Evaluation terminated as `Unknown` with minimal missing facts.
    MissingFacts,
    /// Unresolved same-tier rule conflict encountered.
    Conflict,
}

/// Complete auditable reasoning and citation trace produced during rule evaluation.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct ProofTrace {
    /// Ordered reasoning events.
    pub entries: Vec<TraceEntry>,
    /// `true` if execution crossed a `discretionary` boundary without a matching `safe_harbor`.
    pub used_discretion: bool,
    /// Names of deterministic safe harbors that bypassed adjudication.
    pub safe_harbors_used: Vec<String>,
    /// Deduplicated citations touched during evaluation.
    pub citations_touched: Vec<String>,
}

impl ProofTrace {
    /// Record a new reasoning step and track its statutory citation.
    pub fn push(
        &mut self,
        depth: usize,
        kind: TraceKind,
        rule: impl Into<String>,
        citation: Option<String>,
        detail: impl Into<String>,
    ) {
        if let Some(c) = &citation
            && !self.citations_touched.contains(c)
        {
            self.citations_touched.push(c.clone());
        }
        self.entries.push(TraceEntry {
            depth,
            kind,
            rule: rule.into(),
            citation,
            detail: detail.into(),
        });
    }

    /// Render a human-readable legal justification tree for `juris eval --explain`.
    pub fn render_pretty(&self) -> String {
        let mut out = String::new();
        out.push_str("=== JURIS PROOF & CITATION TRACE ===\n");
        let _ = writeln!(
            out,
            "Execution Status: {}",
            if self.used_discretion {
                "DISCRETIONARY (involved human adjudication)"
            } else {
                "PURE / DETERMINISTIC (0 human judgments needed)"
            }
        );
        if !self.safe_harbors_used.is_empty() {
            let _ = writeln!(
                out,
                "Safe Harbors Bypassed Discretion: {}",
                self.safe_harbors_used.join(", ")
            );
        }
        let precedents_used: Vec<&str> = self
            .entries
            .iter()
            .filter(|e| e.kind == TraceKind::PrecedentApplied)
            .map(|e| e.rule.as_str())
            .collect();
        if !precedents_used.is_empty() {
            let _ = writeln!(
                out,
                "Binding Precedent Applied: {}",
                precedents_used.join(", ")
            );
        }
        if !self.citations_touched.is_empty() {
            out.push_str("Citations Applied:\n");
            for c in &self.citations_touched {
                let _ = writeln!(out, "  * {c}");
            }
        }
        out.push_str("\nReasoning Steps:\n");
        for e in &self.entries {
            let indent = "  ".repeat(e.depth + 1);
            let cite_tag = e
                .citation
                .as_ref()
                .map_or_else(String::new, |c| format!(" [{c}]"));
            let _ = writeln!(
                out,
                "{indent}- ({:?}) `{}`{cite_tag}: {}",
                e.kind, e.rule, e.detail
            );
        }
        out
    }
}
