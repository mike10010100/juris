//! Compact structural U.S. Code index (`juris index`) and cross-title status index.
//!
//! Compresses multi-hundred-megabyte OLRC USLM XML directories into lightweight JSON indexes
//! (either a single file or a per-title sharded directory suitable for static web hosting and
//! sub-second CLI bill linting without keeping 700 MB of raw XML on disk).

use crate::xml_ingest::{
    CfrUscEdgeKind, CrossRef, CrossRefKind, ProvisionNode, ProvisionStatus, StatutoryCorpus,
    SubdivisionKind, XmlSchemaKind, parse_xml_file,
};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

/// Compact single-provision entry inside a [`CorpusIndex`].
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CompactProvision {
    /// Canonical provision URI (e.g., `"/us/usc/t22/s3902/3"`).
    pub id: String,
    /// Immediate parent URI, if any.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub p: Option<String>,
    /// Short subdivision kind code (`"T"`, `"S"`, `"u"`, `"p"`, `"sp"`, `"c"`, `"sc"`, `"i"`, `"si"`).
    pub k: String,
    /// Clean designation (`"3902"`, `"3"`, `"a"`).
    pub n: String,
    /// Status code (`"A"` = `InForce`, `"R"` = `Repealed`, `"V"` = `Reserved`, `"O"` = `Omitted`, `"X"` = `Transferred`).
    #[serde(
        default = "default_status_code",
        skip_serializing_if = "is_active_code"
    )]
    pub st: String,
    /// Optional short heading.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub h: Option<String>,
    /// Short prose snippet (up to 240 chars) for Ramseyer Before/After display.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub sn: String,
    /// Whether this provision carries trailing continuation (`"matter following"`) text.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub cont: bool,
}

fn default_status_code() -> String {
    "A".to_string()
}

fn is_active_code(s: &str) -> bool {
    s == "A"
}

/// Compact explicit cross-reference edge `(site, target_id, display_text)`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CompactRef {
    /// Originating provision URI.
    pub s: String,
    /// Target provision URI.
    pub t: String,
    /// Display text inside `<ref>` or prose.
    pub d: String,
}

/// Compact structural index for one or more statutory titles.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CorpusIndex {
    /// Index schema version (`1`).
    pub v: u32,
    /// Corpus display title.
    pub t: String,
    /// Loaded scope prefixes (e.g., `["/us/usc/t22"]`).
    pub sc: Vec<String>,
    /// Compact indexed provisions in deterministic order.
    pub p: Vec<CompactProvision>,
    /// Outgoing explicit cross-references.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub r: Vec<CompactRef>,
    /// Collapsed repealed/omitted OLRC section ranges `(title_prefix, start, end, node_id)`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub rg: Vec<(String, String, String, String)>,
    /// Duplicate sibling IDs preserved from the source corpus `(parent, dup_id, num)`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub dups: Vec<(String, String, String)>,
}

/// Reverse cross-title citation entry used to detect `L010` silent redirections in titles a bill
/// did not directly amend (e.g., `39 U.S.C. § 1003(b)` citing `5 U.S.C. § 401(1)`).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CrossTitleBackref {
    /// Citing provision URI in a foreign U.S. Code title.
    pub s: String,
    /// Display text inside `<ref>`.
    pub d: String,
    /// Short prose snippet of the citing provision for Ramseyer display.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub sn: String,
}

/// Reverse statutory→regulatory dependency entry indexed in `ecfr_backrefs.jidx.json`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CfrBackref {
    /// Affected eCFR Part or Section URI (e.g., `"/us/cfr/t29/pt541"` or `"/us/cfr/t29/s541.600"`).
    pub cfr_node: String,
    /// Human-readable Part or Section heading.
    #[serde(default, skip_serializing_if = "String::is_empty")]
    pub cfr_heading: String,
    /// Raw citation string in the eCFR `<AUTH>` header or section text.
    pub raw_cite: String,
    /// Authority delegation vs. operative regulatory citation.
    pub kind: CfrUscEdgeKind,
}

#[allow(clippy::trivially_copy_pass_by_ref)]
const fn is_zero_usize(v: &usize) -> bool {
    *v == 0
}

/// Manifest file (`manifest.json`) describing a sharded per-title U.S. Code index directory.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ShardedIndexManifest {
    /// Index schema version (`1`).
    pub version: u32,
    /// Total titles indexed.
    pub title_count: usize,
    /// Total provisions across all titles.
    pub total_provisions: usize,
    /// Total explicit cross-references indexed.
    pub total_refs: usize,
    /// Map from canonical title key (`"22"`, `"42"`, `"5a"`) to relative shard filename (`"t22.jidx.json"`).
    pub shards: BTreeMap<String, String>,
    /// Optional relative filename for cross-title reverse citation map (`"backrefs.jidx.json"`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub backrefs_file: Option<String>,
    /// Optional relative filename for U.S. Code → eCFR reverse regulatory impact map (`"ecfr_backrefs.jidx.json"`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub ecfr_backrefs_file: Option<String>,
    /// Total U.S. Code → eCFR authority/citation edges indexed.
    #[serde(default, skip_serializing_if = "is_zero_usize")]
    pub ecfr_edges_count: usize,
}

/// Lightweight cross-title status registry used for full-Code cross-title citation checking.
#[derive(Debug, Clone, Default, Serialize, Deserialize)]
pub struct GlobalStatusIndex {
    /// Loaded U.S. Code title scope prefixes (e.g., `"/us/usc/t42"`).
    pub scopes: BTreeSet<String>,
    /// Canonical provision URI → lifecycle status.
    pub statuses: BTreeMap<String, ProvisionStatus>,
    /// Collapsed OLRC section ranges across all titles `(title_prefix, start, end, range_node_id)`.
    pub range_sections: Vec<(String, String, String, String)>,
}

impl GlobalStatusIndex {
    /// Absorb a parsed [`StatutoryCorpus`] into this global status registry.
    pub fn add_corpus(&mut self, corpus: &StatutoryCorpus) {
        self.scopes.extend(corpus.loaded_scopes.iter().cloned());
        for (id, node) in &corpus.provisions {
            self.statuses.insert(id.clone(), node.status);
        }
        self.range_sections
            .extend(corpus.range_sections.iter().cloned());
    }

    /// Return `true` if `target_id` belongs to a U.S. Code title present in `scopes`.
    pub fn is_in_scope(&self, target_id: &str) -> bool {
        self.scopes.iter().any(|scope| {
            target_id == scope
                || target_id
                    .strip_prefix(scope.as_str())
                    .is_some_and(|rest| rest.starts_with('/'))
        })
    }

    /// Resolve `target_id` directly or via OLRC section-range / inline-run-in ancestor fallback.
    pub fn resolve_status(&self, target_id: &str) -> Option<ProvisionStatus> {
        if let Some(&st) = self.statuses.get(target_id) {
            return Some(st);
        }
        // Resolve en-dash / hyphen section range hrefs (including OLRC truncated range hrefs
        // such as `/us/usc/t42/s12112–121` or `/us/usc/t37/s551–558`) when the start section exists.
        let sec_id = crate::xml_ingest::section_prefix(target_id);
        if let Some((title_prefix, sec_num)) = sec_id.rsplit_once("/s") {
            if let Some((start_sec, end_sec)) = sec_num.split_once(['\u{2013}', '-'])
                && !start_sec.is_empty()
                && !end_sec.is_empty()
                && start_sec.bytes().next().is_some_and(|b| b.is_ascii_digit())
                && end_sec.bytes().next().is_some_and(|b| b.is_ascii_digit())
            {
                let start_id = format!("{title_prefix}/s{start_sec}");
                if let Some(&st) = self.statuses.get(&start_id) {
                    return Some(st);
                }
            }
            // Check collapsed OLRC ranges (e.g., `/us/usc/t45/s761...769c`)
            let target_num = sec_num.bytes().take_while(u8::is_ascii_digit).count();
            if target_num > 0
                && let Ok(n) = sec_num[..target_num].parse::<u64>()
            {
                for (tp, start, end, range_id) in &self.range_sections {
                    if tp == title_prefix {
                        let s_digits = start.bytes().take_while(u8::is_ascii_digit).count();
                        let e_digits = end.bytes().take_while(u8::is_ascii_digit).count();
                        if let (Ok(lo), Ok(hi)) = (
                            start[..s_digits].parse::<u64>(),
                            end[..e_digits].parse::<u64>(),
                        ) && n >= lo
                            && n <= hi
                            && let Some(&st) = self.statuses.get(range_id)
                        {
                            return Some(st);
                        }
                    }
                }
            }
        }
        // Check if parent section exists and target is a deeper subdivision (inline run-in or repealed section)
        if sec_id != target_id
            && let Some(&sec_st) = self.statuses.get(sec_id)
            && !sec_st.is_in_force()
        {
            return Some(sec_st);
        }
        None
    }
}

impl CorpusIndex {
    /// Build a compact [`CorpusIndex`] from an ingested [`StatutoryCorpus`].
    pub fn from_corpus(corpus: &StatutoryCorpus) -> Self {
        let mut provisions = Vec::with_capacity(corpus.provisions.len());
        let mut refs = Vec::new();
        for node in corpus.provisions.values() {
            provisions.push(CompactProvision {
                id: node.id.clone(),
                p: node.parent_id.clone(),
                k: kind_to_code(node.kind).to_string(),
                n: node.num.clone(),
                st: status_to_code(node.status).to_string(),
                h: node.heading.clone(),
                sn: truncate_snippet(&node.text, 240),
                cont: !node.continuation_text.trim().is_empty(),
            });
            for xref in &node.cross_refs {
                if xref.kind == CrossRefKind::ExplicitHref
                    && (xref.target_id.starts_with("/us/usc/")
                        || xref.target_id.starts_with("/us/cfr/"))
                {
                    refs.push(CompactRef {
                        s: node.id.clone(),
                        t: xref.target_id.clone(),
                        d: xref.display_text.clone(),
                    });
                }
            }
        }
        Self {
            v: 1,
            t: corpus.title.clone(),
            sc: corpus.loaded_scopes.iter().cloned().collect(),
            p: provisions,
            r: refs,
            rg: corpus.range_sections.clone(),
            dups: corpus.duplicate_ids.clone(),
        }
    }

    /// Reconstruct a [`StatutoryCorpus`] ready for bill-amendment simulation and Ramseyer diffs.
    pub fn to_corpus(&self) -> StatutoryCorpus {
        let mut corpus = StatutoryCorpus::new(&self.t, XmlSchemaKind::Uslm);
        corpus.loaded_scopes = self.sc.iter().cloned().collect();
        corpus.range_sections.clone_from(&self.rg);
        corpus.duplicate_ids.clone_from(&self.dups);

        for cp in &self.p {
            let kind = code_to_kind(&cp.k);
            let status = code_to_status(&cp.st);
            if kind == SubdivisionKind::Section {
                corpus.section_order.push(cp.id.clone());
            }
            corpus.provisions.insert(
                cp.id.clone(),
                ProvisionNode {
                    id: cp.id.clone(),
                    parent_id: cp.p.clone(),
                    kind,
                    num: cp.n.clone(),
                    heading: cp.h.clone(),
                    status,
                    text: cp.sn.clone(),
                    continuation_text: if cp.cont {
                        "[continuation prose present]".to_string()
                    } else {
                        String::new()
                    },
                    children: Vec::new(),
                    child_designations: Vec::new(),
                    cross_refs: Vec::new(),
                    quoted_insertions: Vec::new(),
                    source_file: self.t.clone(),
                },
            );
        }

        // Rebuild parent -> child links in deterministic order
        for cp in &self.p {
            if let Some(pid) = &cp.p
                && let Some(parent) = corpus.provisions.get_mut(pid)
            {
                let kind = code_to_kind(&cp.k);
                parent.children.push(cp.id.clone());
                parent
                    .child_designations
                    .push((kind, cp.n.clone(), cp.id.clone()));
            }
        }

        // Reattach outgoing explicit cross-references
        for cr in &self.r {
            if let Some(node) = corpus.provisions.get_mut(&cr.s) {
                node.cross_refs.push(CrossRef {
                    raw_href: cr.t.clone(),
                    target_id: cr.t.clone(),
                    display_text: cr.d.clone(),
                    kind: CrossRefKind::ExplicitHref,
                });
            }
        }

        corpus
    }
}

/// Build a compact index from an OLRC U.S. Code directory (`usc01.xml`..`usc54.xml`).
///
/// When `sharded == true`, writes `manifest.json` + one `t<key>.jidx.json` shard per title
/// inside `out_path` (creating the directory). Otherwise writes a single combined JSON file.
pub fn build_usc_index(
    usc_dir: &Path,
    out_path: &Path,
    sharded: bool,
) -> Result<ShardedIndexManifest, String> {
    build_usc_and_ecfr_index(usc_dir, None, out_path, sharded)
}

/// Build a compact U.S. Code index optionally enriched with an eCFR regulatory impact layer.
///
/// When `ecfr_dir` is provided alongside `sharded == true`, streams all `*.xml` files in `ecfr_dir`,
/// extracts `<AUTH>` statutory authority grants and operative CFR→U.S.C. citations, and writes
/// `ecfr_backrefs.jidx.json` alongside `manifest.json`.
pub fn build_usc_and_ecfr_index(
    usc_dir: &Path,
    ecfr_dir: Option<&Path>,
    out_path: &Path,
    sharded: bool,
) -> Result<ShardedIndexManifest, String> {
    let title_files = super::discover_usc_title_files(usc_dir).map_err(|e| {
        format!(
            "failed to discover U.S. Code XML files in `{}`: {e}",
            usc_dir.display()
        )
    })?;
    if title_files.is_empty() {
        return Err(format!(
            "no OLRC U.S. Code XML files found in `{}`",
            usc_dir.display()
        ));
    }

    if sharded {
        std::fs::create_dir_all(out_path)
            .map_err(|e| format!("failed to create `{}`: {e}", out_path.display()))?;
        let mut shards = BTreeMap::new();
        let mut backrefs: BTreeMap<String, Vec<CrossTitleBackref>> = BTreeMap::new();
        let mut total_provisions = 0usize;
        let mut total_refs = 0usize;
        for (key, xml_path) in &title_files {
            let corpus = parse_xml_file(xml_path, &[]).map_err(|e| e.to_string())?;
            for node in corpus.provisions.values() {
                if !node.status.is_in_force() {
                    continue;
                }
                let src_title = title_scope_of(&node.id);
                for xref in &node.cross_refs {
                    if xref.kind == CrossRefKind::ExplicitHref
                        && xref.target_id.starts_with("/us/usc/t")
                    {
                        let tgt_title = title_scope_of(&xref.target_id);
                        if !src_title.is_empty() && !tgt_title.is_empty() && src_title != tgt_title
                        {
                            backrefs.entry(xref.target_id.clone()).or_default().push(
                                CrossTitleBackref {
                                    s: node.id.clone(),
                                    d: xref.display_text.clone(),
                                    sn: truncate_snippet(&node.text, 180),
                                },
                            );
                        }
                    }
                }
            }
            let idx = CorpusIndex::from_corpus(&corpus);
            total_provisions += idx.p.len();
            total_refs += idx.r.len();
            let shard_name = format!("t{key}.jidx.json");
            let shard_path = out_path.join(&shard_name);
            let json = serde_json::to_string(&idx).map_err(|e| e.to_string())?;
            std::fs::write(&shard_path, json)
                .map_err(|e| format!("failed to write `{}`: {e}", shard_path.display()))?;
            shards.insert(key.clone(), shard_name);
        }
        let backrefs_name = "backrefs.jidx.json".to_string();
        let bpath = out_path.join(&backrefs_name);
        let bjson = serde_json::to_string(&backrefs).map_err(|e| e.to_string())?;
        std::fs::write(&bpath, bjson)
            .map_err(|e| format!("failed to write `{}`: {e}", bpath.display()))?;

        // Optional 3-layer eCFR statutory-authority & citation reverse index
        let mut ecfr_backrefs_file = None;
        let mut ecfr_edges_count = 0usize;
        if let Some(edir) = ecfr_dir {
            let mut ecfr_map: BTreeMap<String, Vec<CfrBackref>> = BTreeMap::new();
            let mut ecfr_xmls = Vec::new();
            let rd = std::fs::read_dir(edir)
                .map_err(|e| format!("failed to read eCFR dir `{}`: {e}", edir.display()))?;
            for entry in rd.flatten() {
                let p = entry.path();
                if p.is_file() && p.extension().is_some_and(|e| e.eq_ignore_ascii_case("xml")) {
                    ecfr_xmls.push(p);
                }
            }
            ecfr_xmls.sort();
            for xml_path in &ecfr_xmls {
                let corpus = parse_xml_file(xml_path, &[]).map_err(|e| e.to_string())?;
                for edge in &corpus.cfr_usc_edges {
                    ecfr_edges_count += 1;
                    let entry = CfrBackref {
                        cfr_node: edge.cfr_node.clone(),
                        cfr_heading: edge.cfr_heading.clone(),
                        raw_cite: edge.raw_cite.clone(),
                        kind: edge.kind,
                    };
                    ecfr_map
                        .entry(edge.usc_target.clone())
                        .or_default()
                        .push(entry.clone());
                    let sec_uri = crate::xml_ingest::section_prefix(&edge.usc_target);
                    if sec_uri != edge.usc_target {
                        let list = ecfr_map.entry(sec_uri.to_string()).or_default();
                        if !list
                            .iter()
                            .any(|x| x.cfr_node == entry.cfr_node && x.kind == entry.kind)
                        {
                            list.push(entry);
                        }
                    }
                }
            }
            let ename = "ecfr_backrefs.jidx.json".to_string();
            let epath = out_path.join(&ename);
            let ejson = serde_json::to_string(&ecfr_map).map_err(|e| e.to_string())?;
            std::fs::write(&epath, ejson)
                .map_err(|e| format!("failed to write `{}`: {e}", epath.display()))?;
            ecfr_backrefs_file = Some(ename);
        }

        let manifest = ShardedIndexManifest {
            version: 1,
            title_count: shards.len(),
            total_provisions,
            total_refs,
            shards,
            backrefs_file: Some(backrefs_name),
            ecfr_backrefs_file,
            ecfr_edges_count,
        };
        let mpath = out_path.join("manifest.json");
        let mjson = serde_json::to_string_pretty(&manifest).map_err(|e| e.to_string())?;
        std::fs::write(&mpath, mjson)
            .map_err(|e| format!("failed to write `{}`: {e}", mpath.display()))?;
        Ok(manifest)
    } else {
        let mut combined = StatutoryCorpus::new("U.S. Code Compact Index", XmlSchemaKind::Uslm);
        for xml_path in title_files.values() {
            let corpus = parse_xml_file(xml_path, &[]).map_err(|e| e.to_string())?;
            combined.merge(corpus);
        }
        let idx = CorpusIndex::from_corpus(&combined);
        let manifest = ShardedIndexManifest {
            version: 1,
            title_count: title_files.len(),
            total_provisions: idx.p.len(),
            total_refs: idx.r.len(),
            shards: BTreeMap::new(),
            backrefs_file: None,
            ecfr_backrefs_file: None,
            ecfr_edges_count: 0,
        };
        let json = serde_json::to_string(&idx).map_err(|e| e.to_string())?;
        std::fs::write(out_path, json)
            .map_err(|e| format!("failed to write `{}`: {e}", out_path.display()))?;
        Ok(manifest)
    }
}

/// Load a [`StatutoryCorpus`] from either a single `.jidx.json` file or a sharded index directory
/// (loading only titles in `title_filter` when sharded and `Some`).
pub fn load_corpus_from_index(
    index_path: &Path,
    title_filter: Option<&BTreeSet<String>>,
) -> Result<(Vec<String>, StatutoryCorpus), String> {
    if index_path.is_dir() {
        let mpath = index_path.join("manifest.json");
        let raw = std::fs::read_to_string(&mpath)
            .map_err(|e| format!("failed to read `{}`: {e}", mpath.display()))?;
        let manifest: ShardedIndexManifest = serde_json::from_str(&raw)
            .map_err(|e| format!("invalid sharded index manifest `{}`: {e}", mpath.display()))?;
        let mut combined = StatutoryCorpus::new("", XmlSchemaKind::Uslm);
        let mut loaded = Vec::new();
        for (key, shard_file) in &manifest.shards {
            if let Some(filter) = title_filter
                && !filter.contains(key)
            {
                continue;
            }
            let spath = index_path.join(shard_file);
            let sraw = std::fs::read_to_string(&spath)
                .map_err(|e| format!("failed to read shard `{}`: {e}", spath.display()))?;
            let idx: CorpusIndex = serde_json::from_str(&sraw)
                .map_err(|e| format!("invalid shard JSON `{}`: {e}", spath.display()))?;
            let corpus = idx.to_corpus();
            if loaded.is_empty() {
                combined = corpus;
            } else {
                combined.merge(corpus);
            }
            loaded.push(key.clone());
        }
        Ok((loaded, combined))
    } else {
        let raw = std::fs::read_to_string(index_path)
            .map_err(|e| format!("failed to read index `{}`: {e}", index_path.display()))?;
        let idx: CorpusIndex = serde_json::from_str(&raw)
            .map_err(|e| format!("invalid index JSON `{}`: {e}", index_path.display()))?;
        let loaded: Vec<String> = idx
            .sc
            .iter()
            .filter_map(|s| s.strip_prefix("/us/usc/t").map(ToString::to_string))
            .collect();
        Ok((loaded, idx.to_corpus()))
    }
}

/// Load the optional cross-title reverse citation table (`backrefs.jidx.json`) from a sharded
/// index directory. Returns an empty map for single-file indexes or older sharded manifests.
pub fn load_backrefs_from_index(
    index_path: &Path,
) -> Result<BTreeMap<String, Vec<CrossTitleBackref>>, String> {
    if !index_path.is_dir() {
        return Ok(BTreeMap::new());
    }
    let mpath = index_path.join("manifest.json");
    let raw = std::fs::read_to_string(&mpath)
        .map_err(|e| format!("failed to read `{}`: {e}", mpath.display()))?;
    let manifest: ShardedIndexManifest = serde_json::from_str(&raw)
        .map_err(|e| format!("invalid sharded index manifest `{}`: {e}", mpath.display()))?;
    let Some(bf) = manifest.backrefs_file else {
        return Ok(BTreeMap::new());
    };
    let bpath = index_path.join(bf);
    if !bpath.exists() {
        return Ok(BTreeMap::new());
    }
    let braw = std::fs::read_to_string(&bpath)
        .map_err(|e| format!("failed to read `{}`: {e}", bpath.display()))?;
    serde_json::from_str(&braw)
        .map_err(|e| format!("invalid backrefs JSON `{}`: {e}", bpath.display()))
}

/// Load the optional U.S. Code → eCFR reverse impact table (`ecfr_backrefs.jidx.json`) from a
/// sharded index directory. Returns an empty map if not present.
pub fn load_ecfr_backrefs_from_index(
    index_path: &Path,
) -> Result<BTreeMap<String, Vec<CfrBackref>>, String> {
    if !index_path.is_dir() {
        return Ok(BTreeMap::new());
    }
    let mpath = index_path.join("manifest.json");
    let raw = std::fs::read_to_string(&mpath)
        .map_err(|e| format!("failed to read `{}`: {e}", mpath.display()))?;
    let manifest: ShardedIndexManifest = serde_json::from_str(&raw)
        .map_err(|e| format!("invalid sharded index manifest `{}`: {e}", mpath.display()))?;
    let Some(ef) = manifest.ecfr_backrefs_file else {
        return Ok(BTreeMap::new());
    };
    let epath = index_path.join(ef);
    if !epath.exists() {
        return Ok(BTreeMap::new());
    }
    let eraw = std::fs::read_to_string(&epath)
        .map_err(|e| format!("failed to read `{}`: {e}", epath.display()))?;
    serde_json::from_str(&eraw)
        .map_err(|e| format!("invalid eCFR backrefs JSON `{}`: {e}", epath.display()))
}

fn title_scope_of(uri: &str) -> &str {
    let Some(rest) = uri.strip_prefix("/us/usc/t") else {
        return "";
    };
    rest.split('/').next().unwrap_or("")
}

fn truncate_snippet(text: &str, max_chars: usize) -> String {
    let normalized: String = text.split_whitespace().collect::<Vec<_>>().join(" ");
    if normalized.chars().count() <= max_chars {
        normalized
    } else {
        let mut out: String = normalized
            .chars()
            .take(max_chars.saturating_sub(1))
            .collect();
        out.push('…');
        out
    }
}

const fn kind_to_code(k: SubdivisionKind) -> &'static str {
    match k {
        SubdivisionKind::Title => "T",
        SubdivisionKind::Section => "S",
        SubdivisionKind::Subsection => "u",
        SubdivisionKind::Paragraph => "p",
        SubdivisionKind::Subparagraph => "sp",
        SubdivisionKind::Clause => "c",
        SubdivisionKind::Subclause => "sc",
        SubdivisionKind::Item => "i",
        SubdivisionKind::Subitem => "si",
    }
}

fn code_to_kind(code: &str) -> SubdivisionKind {
    match code {
        "T" => SubdivisionKind::Title,
        "S" => SubdivisionKind::Section,
        "u" => SubdivisionKind::Subsection,
        "sp" => SubdivisionKind::Subparagraph,
        "c" => SubdivisionKind::Clause,
        "sc" => SubdivisionKind::Subclause,
        "i" => SubdivisionKind::Item,
        "si" => SubdivisionKind::Subitem,
        _ => SubdivisionKind::Paragraph,
    }
}

const fn status_to_code(st: ProvisionStatus) -> &'static str {
    match st {
        ProvisionStatus::InForce => "A",
        ProvisionStatus::Repealed => "R",
        ProvisionStatus::Reserved => "V",
        ProvisionStatus::Omitted => "O",
        ProvisionStatus::Transferred => "X",
    }
}

fn code_to_status(code: &str) -> ProvisionStatus {
    match code {
        "R" => ProvisionStatus::Repealed,
        "V" => ProvisionStatus::Reserved,
        "O" => ProvisionStatus::Omitted,
        "X" => ProvisionStatus::Transferred,
        _ => ProvisionStatus::InForce,
    }
}
