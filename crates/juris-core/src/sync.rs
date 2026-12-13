//! Statutory drift & bill-impact synchronization (`juris sync`).
//!
//! Compares every rule, deontic block, and competing interpretation carrying `#[usc("...")]` or
//! `#[cfr("...")]` (and optional `#[provision_hash("...")]`) against a live OLRC U.S. Code / eCFR
//! [`StatutoryCorpus`], sharded index, or pending Congress.gov bill amendment plan.

use crate::ir::CheckedProgram;
use crate::lint::{ActCrosswalk, AmendmentOp, parse_bill_amendments_with_crosswalk};
use crate::xml_ingest::{ProvisionNode, ProvisionStatus, StatutoryCorpus};
use juris_syntax::ast::SourceBinding;
use serde::{Deserialize, Serialize};
use std::fmt::Write as _;

/// Deterministic 64-bit FNV-1a hex digest of normalized statutory provision text, heading,
/// and continuation ("matter following") prose.
///
/// Pure Rust, `#![forbid(unsafe_code)]`, zero external dependencies, and identical across native
/// CLI and browser WebAssembly builds.
pub fn compute_provision_hash(
    text: &str,
    heading: Option<&str>,
    continuation: Option<&str>,
) -> String {
    const FNV_OFFSET: u64 = 0xcbf2_9ce4_8422_2325;
    const FNV_PRIME: u64 = 0x0100_0000_01b3;

    fn feed_norm(hash: &mut u64, s: &str) {
        let mut prev_ws = true;
        for ch in s.chars() {
            if ch.is_whitespace() {
                if !prev_ws {
                    *hash ^= u64::from(b' ');
                    *hash = hash.wrapping_mul(FNV_PRIME);
                    prev_ws = true;
                }
            } else {
                let mut buf = [0u8; 4];
                for &b in ch.encode_utf8(&mut buf).as_bytes() {
                    *hash ^= u64::from(b);
                    *hash = hash.wrapping_mul(FNV_PRIME);
                }
                prev_ws = false;
            }
        }
    }

    let mut hash = FNV_OFFSET;
    if let Some(h) = heading {
        feed_norm(&mut hash, h);
        hash ^= u64::from(b'|');
        hash = hash.wrapping_mul(FNV_PRIME);
    }
    feed_norm(&mut hash, text);
    if let Some(c) = continuation
        && !c.is_empty()
    {
        hash ^= u64::from(b'|');
        hash = hash.wrapping_mul(FNV_PRIME);
        feed_norm(&mut hash, c);
    }
    format!("{hash:016x}")
}

/// Compute the canonical provision hash directly from a [`ProvisionNode`].
pub fn provision_node_hash(node: &ProvisionNode) -> String {
    let cont = if node.continuation_text.is_empty() {
        None
    } else {
        Some(node.continuation_text.as_str())
    };
    compute_provision_hash(&node.text, node.heading.as_deref(), cont)
}

/// Synchronization status for one clause-bound `.law` / `.law.md` declaration.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum SyncStatus {
    /// Provision exists, is `InForce`, and matches the pinned `#[provision_hash(...)]`.
    InSync,
    /// Provision exists and is `InForce`, but no `#[provision_hash(...)]` was pinned yet.
    Unpinned,
    /// Provision exists and is `InForce`, but its live statutory text hash differs from the pinned hash.
    TextDrifted,
    /// Provision is no longer `InForce` (`Repealed`, `Reserved`, `Omitted`, or `Transferred`).
    StatusChanged,
    /// Pending bill directly strikes, replaces, inserts into, or redesignates this bound provision.
    BillImpacted,
    /// Bound canonical URI was not found in the supplied XML corpus or index.
    MissingUri,
}

impl std::fmt::Display for SyncStatus {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::InSync => write!(f, "IN_SYNC"),
            Self::Unpinned => write!(f, "UNPINNED"),
            Self::TextDrifted => write!(f, "TEXT_DRIFTED"),
            Self::StatusChanged => write!(f, "STATUS_CHANGED"),
            Self::BillImpacted => write!(f, "BILL_IMPACTED"),
            Self::MissingUri => write!(f, "MISSING_URI"),
        }
    }
}

/// Single clause-bound declaration audited by [`sync_program_with_corpus`] or [`sync_program_with_bill`].
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SyncItem {
    /// Declaration kind (`"rule"`, `"deontic"`, or `"interpretation"`).
    pub kind: String,
    /// Declaration identifier.
    pub name: String,
    /// Source `.law` / `.law.md` file declaring this item.
    pub source_file: String,
    /// Canonical bound URI (`#[usc("...")]` or `#[cfr("...")]`).
    pub bound_uri: String,
    /// Pinned `#[provision_hash("...")]` from the `.law` file, if present.
    pub recorded_hash: Option<String>,
    /// Live computed hash from the XML corpus, if the URI was found.
    pub live_hash: Option<String>,
    /// Live statutory lifecycle status (`InForce`, `Repealed`, etc.), if found.
    pub live_status: Option<String>,
    /// Live provision heading, if present.
    pub live_heading: Option<String>,
    /// Short verbatim excerpt of the live provision text.
    pub live_excerpt: Option<String>,
    /// Pending bill amendment operations touching this bound URI (or an ancestor/descendant).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub bill_ops: Vec<String>,
    /// Overall drift status.
    pub status: SyncStatus,
    /// Human-readable explanation and remediation guidance.
    pub summary: String,
}

/// Complete statutory synchronization & drift audit report (`juris sync`).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SyncReport {
    /// Checked `.law` / `.law.md` program name.
    pub source_name: String,
    /// Statutory corpus title / filename synced against.
    pub corpus_title: String,
    /// Optional pending bill title when syncing against a bill amendment plan.
    pub bill_title: Option<String>,
    /// Total bound declarations found in the program.
    pub bound_declarations: usize,
    /// Total unbound declarations (informational coverage metric).
    pub unbound_declarations: usize,
    /// Count of `InSync` declarations.
    pub in_sync: usize,
    /// Count of `Unpinned` declarations (URI valid & in-force, no hash pinned yet).
    pub unpinned: usize,
    /// Count of `TextDrifted` declarations.
    pub drifted: usize,
    /// Count of `StatusChanged` declarations (`Repealed`/`Reserved`/`Transferred`/`Omitted`).
    pub status_changed: usize,
    /// Count of `BillImpacted` declarations touched by a pending bill.
    pub bill_impacted: usize,
    /// Count of `MissingUri` declarations.
    pub missing: usize,
    /// Per-declaration sync audit entries.
    pub items: Vec<SyncItem>,
}

impl SyncReport {
    /// Return `true` iff zero drift, status changes, bill impacts, or missing URIs were found.
    pub const fn is_clean(&self) -> bool {
        self.drifted == 0
            && self.status_changed == 0
            && self.bill_impacted == 0
            && self.missing == 0
    }

    /// Render a human-readable CLI synchronization report.
    pub fn render_pretty(&self) -> String {
        let mut out = String::new();
        let _ = writeln!(
            out,
            "=== JURIS STATUTORY SYNC & DRIFT AUDIT: {} ===",
            self.source_name
        );
        let _ = writeln!(out, "Corpus: {}", self.corpus_title);
        if let Some(bill) = &self.bill_title {
            let _ = writeln!(out, "Pending Bill: {bill}");
        }
        let _ = writeln!(
            out,
            "Bound Declarations: {} ({} unbound) | {} in-sync, {} unpinned, {} drifted, {} status-changed, {} bill-impacted, {} missing\n",
            self.bound_declarations,
            self.unbound_declarations,
            self.in_sync,
            self.unpinned,
            self.drifted,
            self.status_changed,
            self.bill_impacted,
            self.missing
        );

        if self.items.is_empty() {
            out.push_str(
                "No declarations carry `#[usc(\"...\")]` or `#[cfr(\"...\")]` clause bindings.\n",
            );
            return out;
        }

        for item in &self.items {
            let _ = writeln!(
                out,
                "  [{}] {} `{}` -> {}",
                item.status, item.kind, item.name, item.bound_uri
            );
            let _ = writeln!(out, "    {}", item.summary);
            if let Some(ex) = &item.live_excerpt {
                let _ = writeln!(out, "    Live prose: \"{ex}\"");
            }
            for op in &item.bill_ops {
                let _ = writeln!(out, "    Bill op: {op}");
            }
            if matches!(item.status, SyncStatus::Unpinned | SyncStatus::TextDrifted)
                && let Some(lh) = &item.live_hash
            {
                let _ = writeln!(out, "    Pin with: #[provision_hash(\"{lh}\")]");
            }
        }
        out
    }
}

struct BoundDecl<'a> {
    kind: &'static str,
    name: &'a str,
    source_file: &'a str,
    binding: &'a SourceBinding,
}

fn collect_bound_decls(program: &CheckedProgram) -> (Vec<BoundDecl<'_>>, usize) {
    let mut bound = Vec::new();
    let mut unbound = 0usize;

    for r in &program.rules {
        if r.decl.source_binding.is_bound() {
            bound.push(BoundDecl {
                kind: "rule",
                name: &r.name,
                source_file: &r.source_file,
                binding: &r.decl.source_binding,
            });
        } else {
            unbound += 1;
        }
    }
    for d in &program.deontics {
        if d.decl.source_binding.is_bound() {
            bound.push(BoundDecl {
                kind: "deontic",
                name: &d.name,
                source_file: &d.source_file,
                binding: &d.decl.source_binding,
            });
        } else {
            unbound += 1;
        }
    }
    for i in &program.interpretations {
        if i.decl.source_binding.is_bound() {
            bound.push(BoundDecl {
                kind: "interpretation",
                name: &i.name,
                source_file: &i.source_file,
                binding: &i.decl.source_binding,
            });
        } else {
            unbound += 1;
        }
    }
    (bound, unbound)
}

/// Extract all distinct canonical U.S. Code title keys (`"t42"`, `"t26"`, etc.) referenced by
/// `#[usc(...)]` attributes in `program` (used for lazy `--usc-dir` / `--index` loading).
pub fn bound_usc_title_keys(program: &CheckedProgram) -> Vec<String> {
    let mut keys = std::collections::BTreeSet::new();
    let (bound, _) = collect_bound_decls(program);
    for decl in bound {
        if let Some(uri) = &decl.binding.uri
            && let Some(rest) = uri.strip_prefix("/us/usc/")
            && let Some(title_seg) = rest.split('/').next()
            && !title_seg.is_empty()
        {
            keys.insert(title_seg.to_string());
        }
    }
    keys.into_iter().collect()
}

/// Audit every clause-bound declaration in `program` against an ingested [`StatutoryCorpus`].
pub fn sync_program_with_corpus(program: &CheckedProgram, corpus: &StatutoryCorpus) -> SyncReport {
    sync_program_inner(program, corpus, None, &ActCrosswalk::builtin_federal())
}

/// Audit every clause-bound declaration in `program` against `base_corpus` AND check whether
/// a pending `bill_corpus` amends, strikes, replaces, or redesignates any bound statutory clause.
pub fn sync_program_with_bill(
    program: &CheckedProgram,
    base_corpus: &StatutoryCorpus,
    bill_corpus: &StatutoryCorpus,
    crosswalk: &ActCrosswalk,
) -> SyncReport {
    sync_program_inner(program, base_corpus, Some(bill_corpus), crosswalk)
}

fn sync_program_inner(
    program: &CheckedProgram,
    corpus: &StatutoryCorpus,
    pending_bill: Option<&StatutoryCorpus>,
    crosswalk: &ActCrosswalk,
) -> SyncReport {
    let (bound_decls, unbound_declarations) = collect_bound_decls(program);

    let bill_ops =
        pending_bill.map(|bill| parse_bill_amendments_with_crosswalk(corpus, bill, crosswalk).ops);

    let mut items = Vec::with_capacity(bound_decls.len());
    for decl in bound_decls {
        let uri = decl.binding.uri.as_deref().unwrap_or_default();
        let recorded_hash = decl.binding.provision_hash.clone();

        // Check whether any pending bill operation touches this bound URI (exact, ancestor, or child)
        let mut touching_ops: Vec<String> = Vec::new();
        if let Some(ops) = &bill_ops {
            for op in ops {
                if uri_overlaps(uri, &op.target_id) {
                    touching_ops.push(format!(
                        "Bill § {} ({}) -> {} on `{}`",
                        op.bill_section,
                        op.site,
                        describe_amendment_op(&op.op),
                        op.target_id
                    ));
                }
            }
        }

        let Some(node) = corpus.provisions.get(uri) else {
            let status = if touching_ops.is_empty() {
                SyncStatus::MissingUri
            } else {
                SyncStatus::BillImpacted
            };
            let summary = if touching_ops.is_empty() {
                format!(
                    "bound provision `{uri}` was not found in corpus `{}`",
                    corpus.title
                )
            } else {
                format!(
                    "bound provision `{uri}` is missing from base corpus and targeted by {} pending bill operation(s)",
                    touching_ops.len()
                )
            };
            items.push(SyncItem {
                kind: decl.kind.to_string(),
                name: decl.name.to_string(),
                source_file: decl.source_file.to_string(),
                bound_uri: uri.to_string(),
                recorded_hash,
                live_hash: None,
                live_status: None,
                live_heading: None,
                live_excerpt: None,
                bill_ops: touching_ops,
                status,
                summary,
            });
            continue;
        };

        let live_hash = provision_node_hash(node);
        let excerpt = make_excerpt(&node.text, 160);

        let (status, summary) = if !touching_ops.is_empty() {
            (
                SyncStatus::BillImpacted,
                format!(
                    "PENDING BILL IMPACT: `{}` is directly affected by {} amendment operation(s); re-verify encoded rule logic before enactment!",
                    uri,
                    touching_ops.len()
                ),
            )
        } else if node.status != ProvisionStatus::InForce {
            (
                SyncStatus::StatusChanged,
                format!(
                    "STATUTORY LIFECYCLE DRIFT: `{uri}` is now `{}` (no longer InForce)!",
                    node.status
                ),
            )
        } else if let Some(ref rec) = recorded_hash {
            if rec.eq_ignore_ascii_case(&live_hash) {
                (
                    SyncStatus::InSync,
                    format!("in sync with `{uri}` (hash `{live_hash}` matches verbatim XML)"),
                )
            } else {
                (
                    SyncStatus::TextDrifted,
                    format!(
                        "STATUTORY TEXT DRIFT: `{uri}` hash changed from `{rec}` to `{live_hash}` — review live prose and re-attest rule `{}`!",
                        decl.name
                    ),
                )
            }
        } else {
            (
                SyncStatus::Unpinned,
                format!(
                    "URI `{uri}` exists and is InForce, but no `#[provision_hash(...)]` is pinned yet (live hash: `{live_hash}`)"
                ),
            )
        };

        items.push(SyncItem {
            kind: decl.kind.to_string(),
            name: decl.name.to_string(),
            source_file: decl.source_file.to_string(),
            bound_uri: uri.to_string(),
            recorded_hash,
            live_hash: Some(live_hash),
            live_status: Some(node.status.to_string()),
            live_heading: node.heading.clone(),
            live_excerpt: excerpt,
            bill_ops: touching_ops,
            status,
            summary,
        });
    }

    let in_sync = items
        .iter()
        .filter(|i| i.status == SyncStatus::InSync)
        .count();
    let unpinned = items
        .iter()
        .filter(|i| i.status == SyncStatus::Unpinned)
        .count();
    let drifted = items
        .iter()
        .filter(|i| i.status == SyncStatus::TextDrifted)
        .count();
    let status_changed = items
        .iter()
        .filter(|i| i.status == SyncStatus::StatusChanged)
        .count();
    let bill_impacted = items
        .iter()
        .filter(|i| i.status == SyncStatus::BillImpacted)
        .count();
    let missing = items
        .iter()
        .filter(|i| i.status == SyncStatus::MissingUri)
        .count();

    SyncReport {
        source_name: program.source_name.clone(),
        corpus_title: corpus.title.clone(),
        bill_title: pending_bill.map(|b| b.title.clone()),
        bound_declarations: items.len(),
        unbound_declarations,
        in_sync,
        unpinned,
        drifted,
        status_changed,
        bill_impacted,
        missing,
        items,
    }
}

fn uri_overlaps(bound_uri: &str, op_target: &str) -> bool {
    if bound_uri == op_target {
        return true;
    }
    let a = bound_uri.trim_end_matches('/');
    let b = op_target.trim_end_matches('/');
    if a.is_empty() || b.is_empty() {
        return false;
    }
    a.starts_with(b) && a.as_bytes().get(b.len()) == Some(&b'/')
        || b.starts_with(a) && b.as_bytes().get(a.len()) == Some(&b'/')
}

fn describe_amendment_op(op: &AmendmentOp) -> String {
    match op {
        AmendmentOp::ConformingRefRewrite {
            old_suffix,
            new_suffix,
        } => {
            if old_suffix.is_empty() {
                "conforming update".to_string()
            } else {
                format!("rewrite ref `{old_suffix}` -> `{new_suffix}`")
            }
        }
        AmendmentOp::CheckAtEndOfLevel { level, desig } => {
            format!("amend at end of {level} ({desig})")
        }
        AmendmentOp::SpanStrike {
            start_phrase,
            end_phrase,
        } => format!("span strike \"{start_phrase}\" through \"{end_phrase}\""),
        AmendmentOp::StrikeRelativeInternal => "strike relative cross-reference".to_string(),
        AmendmentOp::StrikeSubdivisions { desigs, .. } => {
            format!("strike {} subdivision(s)", desigs.len())
        }
        AmendmentOp::Redesignate { from_nums, .. } => {
            format!("redesignate {} subdivision(s)", from_nums.len())
        }
        AmendmentOp::CheckMatterFollowing { level, desig } => {
            format!("amend matter following {level} ({desig})")
        }
        AmendmentOp::InsertSubdivisions { .. } => "insert new subdivision(s)".to_string(),
        AmendmentOp::ReplaceSubtree { .. } => {
            "replace full text (`amended to read as follows`)".to_string()
        }
    }
}

fn make_excerpt(text: &str, max_chars: usize) -> Option<String> {
    let compact: String = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if compact.is_empty() {
        return None;
    }
    if compact.chars().count() <= max_chars {
        Some(compact)
    } else {
        let mut s: String = compact.chars().take(max_chars).collect();
        s.push_str("...");
        Some(s)
    }
}
