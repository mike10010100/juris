// Streaming ingester for official legislative XML (OLRC USLM, Congress.gov Bill DTD, and eCFR).
//
// Parses real U.S. government XML files into a canonical `StatutoryCorpus` preserving
// subdivision hierarchy, verbatim text, continuation ("matter following") clauses, status
// (`in_force` / `repealed` / `reserved` / `omitted` / `transferred`), explicit and relative
// cross-references, and `<quoted-block>` insertion payloads for bill amendment simulation.
//
// Can also scaffold valid Literate Markdown (`.law.md`) files bound directly to canonical
// statutory headings and citations via `corpus_to_law_md`.

use quick_xml::Reader;
use quick_xml::events::{BytesStart, Event};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::fs::File;
use std::io::BufReader;
use std::path::Path;

/// Errors raised while ingesting legislative XML files.
#[derive(Debug, thiserror::Error)]
pub enum XmlIngestError {
    /// Failed to read an XML file from disk.
    #[error("failed to read XML file `{path}`: {source}")]
    Io {
        /// File path that could not be read.
        path: String,
        /// Underlying I/O error.
        source: std::io::Error,
    },
    /// Malformed XML stream encountered by `quick-xml`.
    #[error("XML parse error in `{source_name}`: {message}")]
    Xml {
        /// Logical name or file path of the XML source.
        source_name: String,
        /// Parser diagnostic message.
        message: String,
    },
}

/// Detected legislative document/XML schema dialect.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum XmlSchemaKind {
    /// Office of the Law Revision Counsel United States Legislative Markup (USLM 1.0/2.0).
    Uslm,
    /// U.S. Congress / GPO Bill DTD XML (`<bill>` / `<legis-body>`).
    CongressBill,
    /// Electronic Code of Federal Regulations XML (`<ECFRBRWS>` / `<DIV8>`).
    Ecfr,
    /// OASIS `LegalDocML` Akoma Ntoso XML (`<akomaNtoso>` — EU, UK, UN, and state legislatures).
    AkomaNtoso,
    /// Microsoft Word OOXML legislative/contract draft (`.docx` / `word/document.xml`).
    Docx,
}

impl std::fmt::Display for XmlSchemaKind {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Uslm => write!(f, "USLM"),
            Self::CongressBill => write!(f, "CongressBill"),
            Self::Ecfr => write!(f, "eCFR"),
            Self::AkomaNtoso => write!(f, "AkomaNtoso"),
            Self::Docx => write!(f, "DOCX"),
        }
    }
}

/// Structural subdivision level in federal statutory hierarchy.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum SubdivisionKind {
    /// Top-level title (`<title>`).
    Title,
    /// Section (`<section>` / `<DIV8>`).
    Section,
    /// Subsection (`<subsection>`, e.g., `(a)`).
    Subsection,
    /// Paragraph (`<paragraph>`, e.g., `(1)`).
    Paragraph,
    /// Subparagraph (`<subparagraph>`, e.g., `(A)`).
    Subparagraph,
    /// Clause (`<clause>`, e.g., `(i)`).
    Clause,
    /// Subclause (`<subclause>`, e.g., `(I)`).
    Subclause,
    /// Item (`<item>`).
    Item,
    /// Subitem (`<subitem>`).
    Subitem,
}

impl SubdivisionKind {
    /// Canonical lowercase legal level word (e.g., `"subsection"`, `"paragraph"`).
    pub const fn level_word(self) -> &'static str {
        match self {
            Self::Title => "title",
            Self::Section => "section",
            Self::Subsection => "subsection",
            Self::Paragraph => "paragraph",
            Self::Subparagraph => "subparagraph",
            Self::Clause => "clause",
            Self::Subclause => "subclause",
            Self::Item => "item",
            Self::Subitem => "subitem",
        }
    }

    /// Map an XML local tag name to a [`SubdivisionKind`], if structural.
    pub fn from_xml_tag(tag: &str) -> Option<Self> {
        match tag {
            "section" | "article" => Some(Self::Section),
            "subsection" => Some(Self::Subsection),
            "paragraph" | "alinea" => Some(Self::Paragraph),
            "subparagraph" | "point" => Some(Self::Subparagraph),
            "clause" => Some(Self::Clause),
            "subclause" => Some(Self::Subclause),
            "item" => Some(Self::Item),
            "subitem" => Some(Self::Subitem),
            _ => None,
        }
    }

    /// Parse a legal level word (singular or plural) from statutory prose.
    pub fn from_level_word(word: &str) -> Option<Self> {
        match word.trim().to_ascii_lowercase().as_str() {
            "section" | "sections" => Some(Self::Section),
            "subsection" | "subsections" => Some(Self::Subsection),
            "paragraph" | "paragraphs" => Some(Self::Paragraph),
            "subparagraph" | "subparagraphs" => Some(Self::Subparagraph),
            "clause" | "clauses" => Some(Self::Clause),
            "subclause" | "subclauses" => Some(Self::Subclause),
            "item" | "items" => Some(Self::Item),
            "subitem" | "subitems" => Some(Self::Subitem),
            _ => None,
        }
    }
}

impl std::fmt::Display for SubdivisionKind {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(self.level_word())
    }
}

/// Lifecycle status of a statutory provision.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum ProvisionStatus {
    /// Active law currently in force.
    InForce,
    /// Explicitly repealed by subsequent Act of Congress.
    Repealed,
    /// Reserved placeholder with no operative text.
    Reserved,
    /// Omitted by the Office of the Law Revision Counsel.
    Omitted,
    /// Transferred or renumbered to another title/section.
    Transferred,
}

impl ProvisionStatus {
    /// Parse a USLM `status="..."` attribute string.
    pub fn from_attr(raw: &str) -> Self {
        match raw.trim().to_ascii_lowercase().as_str() {
            "repealed" => Self::Repealed,
            "reserved" => Self::Reserved,
            "omitted" => Self::Omitted,
            "transferred" | "renumbered" | "codified" => Self::Transferred,
            _ => Self::InForce,
        }
    }

    /// Whether this provision is actively in force.
    pub const fn is_in_force(self) -> bool {
        matches!(self, Self::InForce)
    }
}

impl std::fmt::Display for ProvisionStatus {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::InForce => write!(f, "in_force"),
            Self::Repealed => write!(f, "repealed"),
            Self::Reserved => write!(f, "reserved"),
            Self::Omitted => write!(f, "omitted"),
            Self::Transferred => write!(f, "transferred"),
        }
    }
}

/// Kind of cross-reference extracted from statutory XML.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize)]
pub enum CrossRefKind {
    /// Explicit XML link (`<ref href="/us/usc/...">` or `<external-xref parsable-cite="...">`).
    ExplicitHref,
    /// Relative subdivision reference extracted from prose (e.g., `"subparagraph (A)"`).
    RelativeInternal,
}

/// A cross-reference from one statutory provision to another.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CrossRef {
    /// Original `href` or `parsable-cite` attribute value (or matched phrase).
    pub raw_href: String,
    /// Canonical target URI (e.g., `"/us/usc/t42/s423/c/2"`).
    pub target_id: String,
    /// Human-readable display text inside the `<ref>` tag or prose.
    pub display_text: String,
    /// Whether the reference came from explicit XML markup or relative prose.
    pub kind: CrossRefKind,
}

/// A subdivision payload found inside a Congress Bill `<quoted-block>` insertion.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct QuotedInsertion {
    /// Subdivision level being inserted (e.g., `Subsection`, `Paragraph`).
    pub kind: SubdivisionKind,
    /// Raw designation inside `<enum>` (cleaned, e.g., `"o"`, `"4"`, `"j"`).
    pub num: String,
    /// Optional `<header>` of the inserted subdivision.
    pub heading: Option<String>,
    /// Verbatim text inside the inserted subdivision.
    pub text: String,
    /// Immediate nested child subdivisions (level, designation) declared inside the same `<quoted-block>`.
    #[serde(default)]
    pub children: Vec<(SubdivisionKind, String)>,
}

/// A single indexed statutory provision (section, subsection, paragraph, subparagraph, etc.).
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProvisionNode {
    /// Canonical URI identifier (e.g., `"/us/usc/t42/s423/c/2"`).
    pub id: String,
    /// Immediate parent provision identifier, if nested.
    pub parent_id: Option<String>,
    /// Subdivision kind (`Section`, `Subsection`, `Paragraph`, ...).
    pub kind: SubdivisionKind,
    /// Clean designation without surrounding punctuation/parentheses (e.g., `"423"`, `"c"`, `"2"`).
    pub num: String,
    /// Optional heading/header text.
    pub heading: Option<String>,
    /// Lifecycle status (`InForce`, `Repealed`, `Reserved`, `Omitted`, `Transferred`).
    pub status: ProvisionStatus,
    /// Verbatim normalized prose (excluding nested child subdivision prose).
    pub text: String,
    /// Trailing `<continuation>` ("matter following ...") prose directly under this node, if any.
    pub continuation_text: String,
    /// Ordered child provision identifiers.
    pub children: Vec<String>,
    /// Ordered child `(kind, num, child_id)` entries preserving duplicate sibling designations.
    pub child_designations: Vec<(SubdivisionKind, String, String)>,
    /// Cross-references originating directly in this provision's own text.
    pub cross_refs: Vec<CrossRef>,
    /// Subdivisions contained in any `<quoted-block>` inside this provision (for bills).
    pub quoted_insertions: Vec<QuotedInsertion>,
    /// Source XML filename.
    pub source_file: String,
}

/// Kind of statutory dependency connecting an eCFR regulation to the U.S. Code.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub enum CfrUscEdgeKind {
    /// Delegated statutory authority declared in an eCFR `<AUTH>` header (e.g., `Authority: 29 U.S.C. 201-219`).
    AuthorityGrant,
    /// Operative statutory cross-reference inside a `<DIV8>` CFR section's regulatory text.
    RegulatoryCitation,
}

impl std::fmt::Display for CfrUscEdgeKind {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::AuthorityGrant => write!(f, "authority-grant"),
            Self::RegulatoryCitation => write!(f, "regulatory-citation"),
        }
    }
}

/// Directed statutory → regulatory dependency edge linking an eCFR Part or Section to a U.S. Code URI.
#[derive(Debug, Clone, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct CfrUscEdge {
    /// Canonical eCFR Part or Section URI (e.g., `"/us/cfr/t16/pt1"` or `"/us/cfr/t29/s541.600"`).
    pub cfr_node: String,
    /// Human-readable Part/Section heading (e.g., `"PART 1—GENERAL PROCEDURES"`).
    pub cfr_heading: String,
    /// Canonical U.S. Code URI (e.g., `"/us/usc/t15/s46"` or `"/us/usc/t29/s207/a"`).
    pub usc_target: String,
    /// Raw citation phrase extracted from eCFR XML (e.g., `"15 U.S.C. 46"`).
    pub raw_cite: String,
    /// Whether this edge comes from an `<AUTH>` delegation grant or operative regulatory text.
    pub kind: CfrUscEdgeKind,
}

/// An indexed statutory corpus loaded from one or more official XML files.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct StatutoryCorpus {
    /// Document or corpus title.
    pub title: String,
    /// Detected primary XML schema dialect.
    pub schema: XmlSchemaKind,
    /// Loaded source files.
    pub source_files: Vec<String>,
    /// Set of top-level US Code title prefixes present in this corpus (e.g., `"/us/usc/t42"`),
    /// used to distinguish genuinely broken references from unloaded external titles.
    pub loaded_scopes: BTreeSet<String>,
    /// All indexed provisions keyed by canonical URI identifier.
    pub provisions: BTreeMap<String, ProvisionNode>,
    /// Ordered top-level section identifiers.
    pub section_order: Vec<String>,
    /// Duplicate identifiers detected directly during ingestion: `(parent_id, duplicate_id, num)`.
    pub duplicate_ids: Vec<(String, String, String)>,
    /// OLRC section-range entries `(title_prefix, start_sec, end_sec, range_node_id)` for
    /// collapsed repealed/omitted ranges such as `/us/usc/t45/s761...769c`.
    #[serde(default)]
    pub range_sections: Vec<(String, String, String, String)>,
    /// Extracted eCFR `<AUTH>` authority grants and CFR→U.S.C. citations (empty for non-eCFR corpora).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub cfr_usc_edges: Vec<CfrUscEdge>,
}

impl StatutoryCorpus {
    /// Create an empty statutory corpus.
    pub fn new(title: impl Into<String>, schema: XmlSchemaKind) -> Self {
        Self {
            title: title.into(),
            schema,
            source_files: Vec::new(),
            loaded_scopes: BTreeSet::new(),
            provisions: BTreeMap::new(),
            section_order: Vec::new(),
            duplicate_ids: Vec::new(),
            range_sections: Vec::new(),
            cfr_usc_edges: Vec::new(),
        }
    }

    /// Merge another parsed [`StatutoryCorpus`] into `self` (e.g., combining Title 42 and Title 45).
    pub fn merge(&mut self, other: Self) {
        if self.title.is_empty() {
            self.title = other.title;
        } else if !other.title.is_empty() && !self.title.contains(&other.title) {
            self.title = format!("{} + {}", self.title, other.title);
        }
        for sf in other.source_files {
            if !self.source_files.contains(&sf) {
                self.source_files.push(sf);
            }
        }
        self.loaded_scopes.extend(other.loaded_scopes);
        for sec in other.section_order {
            if !self.section_order.contains(&sec) {
                self.section_order.push(sec);
            }
        }
        self.duplicate_ids.extend(other.duplicate_ids);
        self.range_sections.extend(other.range_sections);
        self.cfr_usc_edges.extend(other.cfr_usc_edges);
        for (id, node) in other.provisions {
            self.provisions.insert(id, node);
        }
    }

    /// Resolve a section or subdivision URI (e.g., `"/us/usc/t45/s761"`) against OLRC
    /// collapsed section ranges (e.g., `"/us/usc/t45/s761...769c"`).
    pub fn resolve_section_range(&self, target_id: &str) -> Option<&ProvisionNode> {
        let sec_uri = section_prefix(target_id);
        let (title_prefix, sec_seg) = sec_uri.rsplit_once("/s")?;
        if sec_seg.is_empty() || sec_seg.contains("...") {
            return None;
        }
        for (tp, start_sec, end_sec, range_id) in &self.range_sections {
            if tp == title_prefix
                && compare_usc_sec(sec_seg, start_sec) != std::cmp::Ordering::Less
                && compare_usc_sec(sec_seg, end_sec) != std::cmp::Ordering::Greater
            {
                return self.provisions.get(range_id);
            }
        }
        None
    }

    /// Total number of sections indexed in this corpus.
    pub fn section_count(&self) -> usize {
        self.provisions
            .values()
            .filter(|p| p.kind == SubdivisionKind::Section)
            .count()
    }

    /// Total number of cross-references indexed across all provisions.
    pub fn cross_ref_count(&self) -> usize {
        self.provisions.values().map(|p| p.cross_refs.len()).sum()
    }

    /// Return `true` when `target_id` belongs to a section or title scope loaded in this corpus.
    pub fn is_in_loaded_scope(&self, target_id: &str) -> bool {
        let sec = section_prefix(target_id);
        if self.provisions.contains_key(sec) {
            return true;
        }
        self.loaded_scopes.iter().any(|scope| {
            target_id == scope
                || target_id
                    .strip_prefix(scope.as_str())
                    .is_some_and(|rest| rest.starts_with('/'))
        })
    }
}

/// Options controlling `.law.md` Literate Markdown generation from an ingested [`StatutoryCorpus`].
#[derive(Debug, Clone)]
pub struct IngestOptions {
    /// Legal domain emitted in the generated `domain ...;` declaration (default: `"Statutory"`).
    pub domain: String,
    /// Optional list of section filters (either full URI like `"/us/usc/t42/s423"` or section number `"423"`).
    pub section_filter: Vec<String>,
    /// Maximum subdivision depth to render as Markdown headings (default: `3`).
    pub max_heading_depth: usize,
    /// Whether to mark the generated statute header `non_derogable` (default: `false`).
    pub non_derogable: bool,
}

impl Default for IngestOptions {
    fn default() -> Self {
        Self {
            domain: "Statutory".to_string(),
            section_filter: Vec::new(),
            max_heading_depth: 3,
            non_derogable: false,
        }
    }
}

/// Parse an official legislative XML file (OLRC USLM, Congress.gov Bill DTD, or eCFR) using a
/// streaming reader so multi-hundred-megabyte titles ingest with low memory overhead.
pub fn parse_xml_file(
    path: &Path,
    section_filter: &[String],
) -> Result<StatutoryCorpus, XmlIngestError> {
    let file = File::open(path).map_err(|source| XmlIngestError::Io {
        path: path.display().to_string(),
        source,
    })?;
    let reader = BufReader::new(file);
    let source_name = path
        .file_name()
        .and_then(|n| n.to_str())
        .map_or_else(|| path.display().to_string(), ToString::to_string);
    parse_xml_reader(reader, &source_name, section_filter)
}

/// Parse an official legislative XML document from an in-memory string.
pub fn parse_xml_str(
    xml: &str,
    source_name: &str,
    section_filter: &[String],
) -> Result<StatutoryCorpus, XmlIngestError> {
    parse_xml_reader(xml.as_bytes(), source_name, section_filter)
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum NodeCapture {
    None,
    Num,
    Heading,
    Text,
    Continuation,
}

#[derive(Debug, Clone)]
struct OpenNode {
    node: ProvisionNode,
    capture: NodeCapture,
    num_buf: String,
    heading_buf: String,
    active_ref: Option<(String, String)>,
    /// Byte offsets in `node.text` right after each `ExplicitHref` closed (`(cross_refs_idx, text_len)`).
    ref_end_offsets: Vec<(usize, usize)>,
}

#[derive(Debug, Clone)]
struct OpenQuotedSub {
    kind: SubdivisionKind,
    num: String,
    heading: String,
    text: String,
    in_enum: bool,
    in_header: bool,
    nested_subdivs: Vec<SubdivisionKind>,
    child_enum_kind: Option<SubdivisionKind>,
    child_enum_buf: String,
    in_child_enum: bool,
    children: Vec<(SubdivisionKind, String)>,
}

fn parse_xml_reader<R: std::io::BufRead>(
    reader: R,
    source_name: &str,
    section_filter: &[String],
) -> Result<StatutoryCorpus, XmlIngestError> {
    let mut xml_reader = Reader::from_reader(reader);
    xml_reader.config_mut().trim_text(false);

    let mut corpus = StatutoryCorpus::new("", XmlSchemaKind::Uslm);
    corpus.source_files.push(source_name.to_string());

    let mut buf = Vec::with_capacity(8192);
    let mut stack: Vec<OpenNode> = Vec::new();
    let mut quoted_depth: usize = 0;
    let mut skip_stack: Vec<String> = Vec::new();
    let mut active_quoted: Option<OpenQuotedSub> = None;

    // Document-level metadata for Congress bills & eCFR
    let mut bill_slug = String::new();
    let mut in_legis_num = false;
    let mut in_dc_title = false;
    let mut in_official_title = false;
    let mut dc_title_buf = String::new();
    let mut ecfr_title_num = String::new();
    let mut in_ecfr_title_idno = false;
    let mut in_ecfr_div8 = false;
    let mut ecfr_part_id = String::new();
    let mut ecfr_part_head = String::new();
    let mut in_ecfr_part_head = false;
    let mut in_ecfr_auth = false;
    let mut ecfr_auth_buf = String::new();
    let mut ecfr_auth_owner = String::new();
    let mut ecfr_auth_heading = String::new();
    let mut is_public_law = false;
    let mut full_title_loaded = false;
    let mut title_scope: Option<String> = None;
    let mut unnumbered_seq: usize = 0;

    loop {
        match xml_reader.read_event_into(&mut buf) {
            Ok(Event::Start(e)) => {
                let tag = local_tag_name(e.name().as_ref()).to_string();

                if tag == "bill" && corpus.schema != XmlSchemaKind::AkomaNtoso {
                    corpus.schema = XmlSchemaKind::CongressBill;
                } else if tag == "akomaNtoso" {
                    corpus.schema = XmlSchemaKind::AkomaNtoso;
                    corpus.loaded_scopes.insert("/akn".to_string());
                } else if tag == "ECFRBRWS"
                    || tag == "DLPSTEXTCLASS"
                    || tag == "DIV1"
                    || tag == "DIV8"
                    || tag == "DIV5"
                {
                    corpus.schema = XmlSchemaKind::Ecfr;
                } else if tag == "uscDoc" {
                    corpus.schema = XmlSchemaKind::Uslm;
                } else if tag == "pLaw" {
                    corpus.schema = XmlSchemaKind::Uslm;
                    is_public_law = true;
                }

                if tag == "IDNO"
                    && corpus.schema == XmlSchemaKind::Ecfr
                    && attr_value(&e, "TYPE").is_some_and(|v| v.eq_ignore_ascii_case("title"))
                {
                    in_ecfr_title_idno = true;
                }

                // Track full-title USLM scope when no section filter is active and not marked `partial="true"`
                if tag == "title"
                    && !is_public_law
                    && let Some(id) = attr_value(&e, "identifier")
                {
                    let is_partial =
                        attr_value(&e, "partial").is_some_and(|v| v.eq_ignore_ascii_case("true"));
                    if !is_partial {
                        title_scope = Some(id);
                        if section_filter.is_empty() {
                            full_title_loaded = true;
                        }
                    }
                }

                if tag == "DIV1" && corpus.schema == XmlSchemaKind::Ecfr {
                    if ecfr_title_num.is_empty() {
                        // Bulk eCFR multi-volume files use `N="1"`, `N="2"` for volume numbers
                        // while `NODE="29:1"` (or `<IDNO TYPE="title">29</IDNO>`) carries the true
                        // CFR title number. Prefer `<IDNO>`, then `NODE` prefix, then `N`.
                        let from_node = attr_value(&e, "NODE")
                            .and_then(|node| node.split(':').next().map(clean_num))
                            .filter(|s| !s.is_empty());
                        let from_n = attr_value(&e, "N")
                            .map(|n| clean_num(&n))
                            .filter(|s| !s.is_empty());
                        if let Some(title) = from_node.or(from_n) {
                            ecfr_title_num = title;
                        }
                    }
                    if section_filter.is_empty() && !ecfr_title_num.is_empty() {
                        corpus
                            .loaded_scopes
                            .insert(format!("/us/cfr/t{ecfr_title_num}"));
                    }
                }

                if tag == "legis-num" {
                    in_legis_num = true;
                } else if (tag == "title" && corpus.schema == XmlSchemaKind::CongressBill)
                    || (tag == "docTitle" && corpus.schema == XmlSchemaKind::AkomaNtoso)
                {
                    in_dc_title = true;
                } else if tag == "official-title" {
                    in_official_title = true;
                }

                // If currently skipping an irrelevant subtree (notes, sourceCredit, toc, or filtered-out section),
                // balance nested occurrences of the same tag name cleanly.
                if let Some(skip_tag) = skip_stack.last() {
                    if skip_tag == &tag {
                        skip_stack.push(tag);
                    }
                    buf.clear();
                    continue;
                }

                // Skip notes, sourceCredit, toc, footnotes when indexing operative provisions
                if is_skip_meta_tag(&tag) {
                    skip_stack.push(tag);
                    buf.clear();
                    continue;
                }

                // Handle quotedContent (USLM) and quoted-block (Congress Bill)
                if tag == "quotedContent" || tag == "quoted-block" {
                    quoted_depth += 1;
                    buf.clear();
                    continue;
                }
                if quoted_depth > 0 {
                    if corpus.schema == XmlSchemaKind::CongressBill || is_public_law {
                        handle_quoted_start(&tag, &mut active_quoted);
                    }
                    buf.clear();
                    continue;
                }

                // eCFR Part (<DIV5 N="1" TYPE="PART">) and <AUTH> statutory authority header
                if corpus.schema == XmlSchemaKind::Ecfr {
                    if tag == "DIV5" {
                        let part_n = attr_value(&e, "N").map_or_default(|n| clean_num(&n));
                        let tnum = if ecfr_title_num.is_empty() {
                            "0"
                        } else {
                            ecfr_title_num.as_str()
                        };
                        ecfr_part_id = if part_n.is_empty() {
                            format!("/us/cfr/t{tnum}")
                        } else {
                            format!("/us/cfr/t{tnum}/pt{part_n}")
                        };
                        ecfr_part_head.clear();
                        in_ecfr_part_head = false;
                        buf.clear();
                        continue;
                    }
                    if tag == "HEAD"
                        && !in_ecfr_div8
                        && !ecfr_part_id.is_empty()
                        && ecfr_part_head.is_empty()
                    {
                        in_ecfr_part_head = true;
                        buf.clear();
                        continue;
                    }
                    if tag == "AUTH" {
                        in_ecfr_auth = true;
                        ecfr_auth_buf.clear();
                        if in_ecfr_div8 && let Some(top) = stack.last() {
                            ecfr_auth_owner.clone_from(&top.node.id);
                            ecfr_auth_heading = top
                                .node
                                .heading
                                .clone()
                                .unwrap_or_else(|| format!("§ {}", top.node.num));
                        } else if !ecfr_part_id.is_empty() {
                            ecfr_auth_owner.clone_from(&ecfr_part_id);
                            ecfr_auth_heading = normalize_ws(&ecfr_part_head);
                        } else {
                            let tnum = if ecfr_title_num.is_empty() {
                                "0"
                            } else {
                                ecfr_title_num.as_str()
                            };
                            ecfr_auth_owner = format!("/us/cfr/t{tnum}");
                            ecfr_auth_heading = format!("Title {tnum} CFR");
                        }
                        buf.clear();
                        continue;
                    }
                }

                // eCFR section (<DIV8 N="§ 123.4" TYPE="SECTION">)
                if corpus.schema == XmlSchemaKind::Ecfr && tag == "DIV8" {
                    let raw_n = attr_value(&e, "N").unwrap_or_default();
                    let num = clean_num(&raw_n);
                    let tnum = if ecfr_title_num.is_empty() {
                        "0"
                    } else {
                        ecfr_title_num.as_str()
                    };
                    let id = format!("/us/cfr/t{tnum}/s{num}");
                    if matches_section_filter(&id, &num, section_filter) {
                        in_ecfr_div8 = true;
                        stack.push(OpenNode {
                            node: ProvisionNode {
                                id,
                                parent_id: None,
                                kind: SubdivisionKind::Section,
                                num,
                                heading: None,
                                status: ProvisionStatus::InForce,
                                text: String::new(),
                                continuation_text: String::new(),
                                children: Vec::new(),
                                child_designations: Vec::new(),
                                cross_refs: Vec::new(),
                                quoted_insertions: Vec::new(),
                                source_file: source_name.to_string(),
                            },
                            capture: NodeCapture::None,
                            num_buf: String::new(),
                            heading_buf: String::new(),
                            active_ref: None,
                            ref_end_offsets: Vec::new(),
                        });
                    }
                    buf.clear();
                    continue;
                }

                if corpus.schema == XmlSchemaKind::Ecfr {
                    if tag == "HEAD" && in_ecfr_part_head {
                        in_ecfr_part_head = false;
                        ecfr_part_head = normalize_ws(&ecfr_part_head);
                        buf.clear();
                        continue;
                    }
                    if tag == "AUTH" && in_ecfr_auth {
                        in_ecfr_auth = false;
                        let auth_text = normalize_ws(&ecfr_auth_buf);
                        if !ecfr_auth_owner.is_empty() {
                            let mut seen = BTreeSet::new();
                            for (usc_target, raw_cite) in extract_usc_cites_from_prose(&auth_text) {
                                if seen.insert(usc_target.clone()) {
                                    corpus.cfr_usc_edges.push(CfrUscEdge {
                                        cfr_node: ecfr_auth_owner.clone(),
                                        cfr_heading: ecfr_auth_heading.clone(),
                                        usc_target,
                                        raw_cite,
                                        kind: CfrUscEdgeKind::AuthorityGrant,
                                    });
                                }
                            }
                        }
                        ecfr_auth_buf.clear();
                        buf.clear();
                        continue;
                    }
                    if tag == "DIV5" {
                        ecfr_part_id.clear();
                        ecfr_part_head.clear();
                        in_ecfr_part_head = false;
                    }
                }

                if in_ecfr_div8 {
                    if let Some(top) = stack.last_mut() {
                        if tag == "HEAD" {
                            top.capture = NodeCapture::Heading;
                        } else if tag == "P" {
                            top.capture = NodeCapture::Text;
                        }
                    }
                    buf.clear();
                    continue;
                }

                // Structural subdivisions (USLM and Congress Bill)
                if let Some(kind) = SubdivisionKind::from_xml_tag(&tag) {
                    if stack.is_empty() {
                        let explicit_id = attr_value(&e, "identifier");
                        // In OLRC/GPO USLM XML, every live codified section or top-level subdivision
                        // carries an `identifier="/us/..."`; un-identified root-level `<section>`
                        // or `<paragraph>` tags belong to notes, appropriations provisos, or appendices.
                        if corpus.schema == XmlSchemaKind::Uslm && explicit_id.is_none() {
                            skip_stack.push(tag);
                            buf.clear();
                            continue;
                        }
                        if kind == SubdivisionKind::Section {
                            let raw_num = explicit_id
                                .as_deref()
                                .and_then(|s| s.rsplit('/').next())
                                .map_or_default(|s| s.trim_start_matches('s').to_string());
                            if !section_filter.is_empty()
                                && let Some(eid) = explicit_id.as_deref()
                                && !matches_section_filter(eid, &raw_num, section_filter)
                            {
                                skip_stack.push(tag);
                                buf.clear();
                                continue;
                            }
                        }
                    }

                    let status = attr_value(&e, "status")
                        .map_or(ProvisionStatus::InForce, |s| ProvisionStatus::from_attr(&s));
                    let parent_id = stack.last().map(|o| o.node.id.clone());
                    let explicit_id = if corpus.schema == XmlSchemaKind::AkomaNtoso {
                        attr_value(&e, "eId")
                            .or_else(|| attr_value(&e, "wId"))
                            .map(|eid| format!("/akn/{}", eid.trim_start_matches('/')))
                    } else {
                        attr_value(&e, "identifier")
                    };
                    let derived_num = explicit_id
                        .as_deref()
                        .and_then(|s| s.rsplit('/').next())
                        .map_or_default(|seg| {
                            if kind == SubdivisionKind::Section {
                                seg.trim_start_matches('s').to_string()
                            } else {
                                seg.to_string()
                            }
                        });
                    let initial_id = explicit_id.unwrap_or_else(|| {
                        parent_id.as_ref().map_or_else(
                            || {
                                if bill_slug.is_empty() {
                                    "/us/doc/__pending__".to_string()
                                } else {
                                    format!("/us/bill/{bill_slug}/__pending__")
                                }
                            },
                            |pid| format!("{pid}/__pending__"),
                        )
                    });

                    stack.push(OpenNode {
                        node: ProvisionNode {
                            id: initial_id,
                            parent_id,
                            kind,
                            num: derived_num,
                            heading: None,
                            status,
                            text: String::new(),
                            continuation_text: String::new(),
                            children: Vec::new(),
                            child_designations: Vec::new(),
                            cross_refs: Vec::new(),
                            quoted_insertions: Vec::new(),
                            source_file: source_name.to_string(),
                        },
                        capture: NodeCapture::None,
                        num_buf: String::new(),
                        heading_buf: String::new(),
                        active_ref: None,
                        ref_end_offsets: Vec::new(),
                    });
                    buf.clear();
                    continue;
                }

                // Child tags inside an active provision node
                if let Some(top) = stack.last_mut() {
                    match tag.as_str() {
                        "num" | "enum" => {
                            top.capture = NodeCapture::Num;
                            top.num_buf.clear();
                            if let Some(v) = attr_value(&e, "value") {
                                top.num_buf = clean_num(&v);
                            }
                        }
                        "heading" | "header" => {
                            top.capture = NodeCapture::Heading;
                            top.heading_buf.clear();
                        }
                        "continuation" | "wrapUp" => {
                            top.capture = NodeCapture::Continuation;
                        }
                        "chapeau" | "intro" | "content" | "p" | "text" | "proviso" => {
                            if top.capture != NodeCapture::Continuation {
                                top.capture = NodeCapture::Text;
                            }
                        }
                        "ref" => {
                            if let Some(raw_href) = attr_value(&e, "href") {
                                let href = if corpus.schema == XmlSchemaKind::AkomaNtoso {
                                    raw_href.strip_prefix('#').map_or_else(
                                        || raw_href.clone(),
                                        |frag| format!("/akn/{}", frag.trim_start_matches('/')),
                                    )
                                } else {
                                    raw_href
                                };
                                top.active_ref = Some((href, String::new()));
                            }
                        }
                        "external-xref" => {
                            if let Some(cite) = attr_value(&e, "parsable-cite") {
                                let href = normalize_parsable_cite(&cite);
                                top.active_ref = Some((href, String::new()));
                            }
                        }
                        _ => {}
                    }
                }
            }
            Ok(Event::Empty(e)) => {
                let tag = local_tag_name(e.name().as_ref()).to_string();
                if !skip_stack.is_empty() || quoted_depth > 0 {
                    buf.clear();
                    continue;
                }
                if let Some(kind) = SubdivisionKind::from_xml_tag(&tag)
                    && let Some(id) = attr_value(&e, "identifier")
                {
                    let status = attr_value(&e, "status")
                        .map_or(ProvisionStatus::InForce, |s| ProvisionStatus::from_attr(&s));
                    let num = id.rsplit('/').next().map_or_default(|seg| {
                        if kind == SubdivisionKind::Section {
                            seg.trim_start_matches('s').to_string()
                        } else {
                            seg.to_string()
                        }
                    });
                    if kind == SubdivisionKind::Section
                        && !matches_section_filter(&id, &num, section_filter)
                    {
                        buf.clear();
                        continue;
                    }
                    let parent_id = stack.last().map(|o| o.node.id.clone());
                    let node = ProvisionNode {
                        id: id.clone(),
                        parent_id,
                        kind,
                        num: num.clone(),
                        heading: None,
                        status,
                        text: String::new(),
                        continuation_text: String::new(),
                        children: Vec::new(),
                        child_designations: Vec::new(),
                        cross_refs: Vec::new(),
                        quoted_insertions: Vec::new(),
                        source_file: source_name.to_string(),
                    };
                    if let Some(parent) = stack.last_mut() {
                        parent.node.children.push(id.clone());
                        parent.node.child_designations.push((kind, num, id.clone()));
                    } else if kind == SubdivisionKind::Section {
                        corpus.section_order.push(id.clone());
                    }
                    corpus.provisions.insert(id, node);
                }
            }
            Ok(Event::Text(e)) => {
                let raw: &str = e.as_ref();
                let text = quick_xml::escape::unescape(raw)
                    .map_or_else(|_| raw.to_string(), std::borrow::Cow::into_owned);
                if in_legis_num {
                    bill_slug.push_str(&text);
                }
                if in_ecfr_title_idno {
                    let cleaned = clean_num(&text);
                    if !cleaned.is_empty() {
                        ecfr_title_num = cleaned;
                        if section_filter.is_empty() {
                            corpus
                                .loaded_scopes
                                .insert(format!("/us/cfr/t{ecfr_title_num}"));
                        }
                    }
                }
                if in_ecfr_part_head {
                    ecfr_part_head.push_str(&text);
                }
                if in_ecfr_auth {
                    ecfr_auth_buf.push_str(&text);
                    buf.clear();
                    continue;
                }
                if in_dc_title || in_official_title {
                    dc_title_buf.push_str(&text);
                }
                if !skip_stack.is_empty() {
                    buf.clear();
                    continue;
                }
                if quoted_depth > 0 {
                    if let Some(qs) = active_quoted.as_mut() {
                        if qs.in_enum {
                            qs.num.push_str(&text);
                        } else if qs.in_child_enum {
                            qs.child_enum_buf.push_str(&text);
                        } else if qs.in_header {
                            qs.heading.push_str(&text);
                        } else {
                            qs.text.push_str(&text);
                        }
                    }
                    buf.clear();
                    continue;
                }
                if let Some(top) = stack.last_mut() {
                    match top.capture {
                        NodeCapture::Num if top.num_buf.is_empty() => {
                            top.num_buf.push_str(&text);
                        }
                        NodeCapture::Heading => {
                            top.heading_buf.push_str(&text);
                        }
                        NodeCapture::Text => {
                            if let Some((_, disp)) = top.active_ref.as_mut() {
                                disp.push_str(&text);
                            }
                            top.node.text.push_str(&text);
                        }
                        NodeCapture::Continuation => {
                            if let Some((_, disp)) = top.active_ref.as_mut() {
                                disp.push_str(&text);
                            }
                            top.node.continuation_text.push_str(&text);
                            top.node.text.push_str(&text);
                        }
                        NodeCapture::None | NodeCapture::Num => {}
                    }
                }
            }
            Ok(Event::End(e)) => {
                let tag = local_tag_name(e.name().as_ref()).to_string();

                if tag == "legis-num" {
                    in_legis_num = false;
                    bill_slug = normalize_bill_slug(&bill_slug);
                } else if tag == "IDNO" && in_ecfr_title_idno {
                    in_ecfr_title_idno = false;
                } else if tag == "title" && corpus.schema == XmlSchemaKind::CongressBill {
                    in_dc_title = false;
                    if corpus.title.is_empty() {
                        corpus.title = normalize_ws(&dc_title_buf);
                    }
                    dc_title_buf.clear();
                } else if tag == "official-title" {
                    in_official_title = false;
                    if corpus.title.is_empty() {
                        corpus.title = normalize_ws(&dc_title_buf);
                    }
                    dc_title_buf.clear();
                }

                if let Some(skip_tag) = skip_stack.last() {
                    if skip_tag == &tag {
                        skip_stack.pop();
                    }
                    buf.clear();
                    continue;
                }

                if tag == "quotedContent" || tag == "quoted-block" {
                    quoted_depth = quoted_depth.saturating_sub(1);
                    if quoted_depth == 0
                        && let Some(qs) = active_quoted.take()
                        && let Some(top) = stack.last_mut()
                    {
                        let cleaned = clean_num(&qs.num);
                        if !cleaned.is_empty() {
                            top.node.quoted_insertions.push(QuotedInsertion {
                                kind: qs.kind,
                                num: cleaned,
                                heading: non_empty_ws(&qs.heading),
                                text: normalize_ws(&qs.text),
                                children: qs.children,
                            });
                        }
                    }
                    buf.clear();
                    continue;
                }
                if quoted_depth > 0 {
                    let mut flush_quoted = false;
                    if let Some(qs) = active_quoted.as_mut() {
                        if tag == "enum" || tag == "num" {
                            qs.in_enum = false;
                            if qs.in_child_enum {
                                qs.in_child_enum = false;
                                if let Some(ckind) = qs.child_enum_kind.take() {
                                    let cnum = clean_num(&qs.child_enum_buf);
                                    if !cnum.is_empty() {
                                        qs.children.push((ckind, cnum));
                                    }
                                }
                                qs.child_enum_buf.clear();
                            }
                        } else if tag == "header" || tag == "heading" {
                            qs.in_header = false;
                        } else if qs
                            .nested_subdivs
                            .last()
                            .is_some_and(|k| k.level_word() == tag)
                        {
                            qs.nested_subdivs.pop();
                            if qs.nested_subdivs.is_empty() {
                                qs.child_enum_kind = None;
                                qs.in_child_enum = false;
                            }
                        } else if qs.nested_subdivs.is_empty() && tag == qs.kind.level_word() {
                            flush_quoted = true;
                        }
                    }
                    if flush_quoted
                        && let Some(qs) = active_quoted.take()
                        && let Some(top) = stack.last_mut()
                    {
                        let cleaned = clean_num(&qs.num);
                        if !cleaned.is_empty() {
                            top.node.quoted_insertions.push(QuotedInsertion {
                                kind: qs.kind,
                                num: cleaned,
                                heading: non_empty_ws(&qs.heading),
                                text: normalize_ws(&qs.text),
                                children: qs.children,
                            });
                        }
                    }
                    buf.clear();
                    continue;
                }

                if corpus.schema == XmlSchemaKind::Ecfr {
                    if tag == "HEAD" && in_ecfr_part_head {
                        in_ecfr_part_head = false;
                        ecfr_part_head = normalize_ws(&ecfr_part_head);
                        buf.clear();
                        continue;
                    }
                    if tag == "AUTH" && in_ecfr_auth {
                        in_ecfr_auth = false;
                        let auth_text = normalize_ws(&ecfr_auth_buf);
                        if !ecfr_auth_owner.is_empty() {
                            let mut seen = BTreeSet::new();
                            for (usc_target, raw_cite) in extract_usc_cites_from_prose(&auth_text) {
                                if seen.insert(usc_target.clone()) {
                                    corpus.cfr_usc_edges.push(CfrUscEdge {
                                        cfr_node: ecfr_auth_owner.clone(),
                                        cfr_heading: ecfr_auth_heading.clone(),
                                        usc_target,
                                        raw_cite,
                                        kind: CfrUscEdgeKind::AuthorityGrant,
                                    });
                                }
                            }
                        }
                        ecfr_auth_buf.clear();
                        buf.clear();
                        continue;
                    }
                    if tag == "DIV5" {
                        ecfr_part_id.clear();
                        ecfr_part_head.clear();
                        in_ecfr_part_head = false;
                    }
                }

                if in_ecfr_div8 {
                    if tag == "DIV8" {
                        in_ecfr_div8 = false;
                        if let Some(mut open) = stack.pop() {
                            finalize_node(
                                &mut open,
                                &mut corpus,
                                is_public_law,
                                &ecfr_title_num,
                                None,
                                &mut unnumbered_seq,
                            );
                        }
                    } else if let Some(top) = stack.last_mut() {
                        if tag == "HEAD" {
                            top.capture = NodeCapture::None;
                            top.node.heading = non_empty_ws(&top.heading_buf);
                            if top
                                .node
                                .heading
                                .as_deref()
                                .is_some_and(|h| h.to_ascii_lowercase().contains("[reserved]"))
                            {
                                top.node.status = ProvisionStatus::Reserved;
                            }
                        } else if tag == "P" {
                            top.capture = NodeCapture::None;
                            top.node.text.push('\n');
                        }
                    }
                    buf.clear();
                    continue;
                }

                if let Some(top) = stack.last_mut() {
                    match tag.as_str() {
                        "num" | "enum" => {
                            top.capture = NodeCapture::None;
                            let cleaned = clean_num(&top.num_buf);
                            if !cleaned.is_empty() {
                                top.node.num = cleaned;
                                resolve_pending_id(top, &bill_slug);
                            }
                        }
                        "heading" | "header" => {
                            top.capture = NodeCapture::None;
                            top.node.heading = non_empty_ws(&top.heading_buf);
                            if let Some(h) = &top.node.heading
                                && top.node.status == ProvisionStatus::InForce
                            {
                                top.node.status = detect_status_from_heading(h);
                            }
                        }
                        "continuation" | "wrapUp" => {
                            top.capture = NodeCapture::None;
                        }
                        "chapeau" | "intro" | "content" | "p" | "text" | "proviso" => {
                            if top.capture == NodeCapture::Text {
                                top.capture = NodeCapture::None;
                            }
                            if !top.node.text.ends_with(' ') && !top.node.text.is_empty() {
                                top.node.text.push(' ');
                            }
                        }
                        "ref" | "external-xref" => {
                            if let Some((href, disp)) = top.active_ref.take() {
                                let disp_clean = normalize_ws(&disp);
                                let mut target_id = normalize_href(&href);
                                if tag == "external-xref" && !target_id.is_empty() {
                                    target_id =
                                        append_display_subdivisions(&target_id, &disp_clean);
                                }
                                if !target_id.is_empty() {
                                    let idx = top.node.cross_refs.len();
                                    top.ref_end_offsets.push((idx, top.node.text.len()));
                                    top.node.cross_refs.push(CrossRef {
                                        raw_href: href,
                                        target_id,
                                        display_text: disp_clean,
                                        kind: CrossRefKind::ExplicitHref,
                                    });
                                }
                            }
                        }
                        _ => {}
                    }
                }

                if let Some(end_kind) = SubdivisionKind::from_xml_tag(&tag)
                    && stack.last().is_some_and(|o| o.node.kind == end_kind)
                    && let Some(mut open) = stack.pop()
                {
                    resolve_pending_id(&mut open, &bill_slug);
                    if let Some(parent) = stack.last_mut() {
                        // Ensure child ID incorporates finalized parent ID
                        if open.node.id.contains("__pending__") {
                            open.node.id = format!("{}/{}", parent.node.id, open.node.num);
                        }
                        open.node.parent_id = Some(parent.node.id.clone());
                        parent.node.children.push(open.node.id.clone());
                        parent.node.child_designations.push((
                            open.node.kind,
                            open.node.num.clone(),
                            open.node.id.clone(),
                        ));
                    }
                    let parent_text = stack.last().map(|p| p.node.text.clone());
                    finalize_node(
                        &mut open,
                        &mut corpus,
                        is_public_law,
                        &ecfr_title_num,
                        parent_text.as_deref(),
                        &mut unnumbered_seq,
                    );
                }
            }
            Ok(Event::Eof) => break,
            Err(err) => {
                return Err(XmlIngestError::Xml {
                    source_name: source_name.to_string(),
                    message: err.to_string(),
                });
            }
            _ => {}
        }
        buf.clear();
    }

    if full_title_loaded && let Some(scope) = title_scope {
        corpus.loaded_scopes.insert(scope);
    }
    if corpus.title.is_empty() {
        corpus.title = if bill_slug.is_empty() {
            source_name.to_string()
        } else {
            bill_slug
        };
    }

    Ok(corpus)
}

fn handle_quoted_start(tag: &str, active_quoted: &mut Option<OpenQuotedSub>) {
    if active_quoted.is_none()
        && let Some(kind) = SubdivisionKind::from_xml_tag(tag)
    {
        *active_quoted = Some(OpenQuotedSub {
            kind,
            num: String::new(),
            heading: String::new(),
            text: String::new(),
            in_enum: false,
            in_header: false,
            nested_subdivs: Vec::new(),
            child_enum_kind: None,
            child_enum_buf: String::new(),
            in_child_enum: false,
            children: Vec::new(),
        });
        return;
    }
    if let Some(qs) = active_quoted.as_mut() {
        if let Some(nested_kind) = SubdivisionKind::from_xml_tag(tag) {
            if qs.nested_subdivs.is_empty() {
                qs.child_enum_kind = Some(nested_kind);
                qs.child_enum_buf.clear();
            }
            qs.nested_subdivs.push(nested_kind);
        } else if tag == "enum" || tag == "num" {
            if qs.nested_subdivs.is_empty() && qs.num.is_empty() {
                qs.in_enum = true;
            } else if qs.nested_subdivs.len() == 1 && qs.child_enum_kind.is_some() {
                qs.in_child_enum = true;
            }
        } else if (tag == "header" || tag == "heading")
            && qs.nested_subdivs.is_empty()
            && qs.heading.is_empty()
        {
            qs.in_header = true;
        }
    }
}

fn detect_status_from_heading(heading: &str) -> ProvisionStatus {
    let hl = heading.trim().to_ascii_lowercase();
    if hl.ends_with("[repealed]") || hl.ends_with("[repealed].") {
        return ProvisionStatus::Repealed;
    }
    if hl.ends_with("[reserved]") || hl.ends_with("[reserved].") {
        return ProvisionStatus::Reserved;
    }
    if hl.ends_with("[omitted]") || hl.ends_with("[omitted].") {
        return ProvisionStatus::Omitted;
    }
    if hl.ends_with("[transferred]") || hl.ends_with("[transferred].") {
        return ProvisionStatus::Transferred;
    }
    let core = hl
        .strip_prefix('§')
        .map_or(hl.as_str(), |rest| {
            let trimmed = rest.trim_start();
            trimmed
                .split_once(char::is_whitespace)
                .map_or(trimmed, |(_, after)| after.trim_start())
        })
        .trim_start_matches(['[', '(']);
    for (kw, st) in [
        ("repealed", ProvisionStatus::Repealed),
        ("reserved", ProvisionStatus::Reserved),
        ("omitted", ProvisionStatus::Omitted),
        ("transferred", ProvisionStatus::Transferred),
    ] {
        if let Some(after) = core.strip_prefix(kw) {
            let a = after.trim_start();
            if a.is_empty()
                || a.starts_with(['.', ']', ')', ';', ','])
                || a.starts_with("by ")
                || a.starts_with("to ")
            {
                return st;
            }
        }
    }
    ProvisionStatus::InForce
}

fn resolve_pending_id(open: &mut OpenNode, bill_slug: &str) {
    if !open.node.id.contains("__pending__") || open.node.num.is_empty() {
        return;
    }
    let seg = if open.node.kind == SubdivisionKind::Section {
        format!("s{}", open.node.num)
    } else {
        open.node.num.clone()
    };
    open.node.id = open.node.parent_id.as_ref().map_or_else(
        || {
            if bill_slug.is_empty() {
                format!("/us/doc/{seg}")
            } else {
                format!("/us/bill/{bill_slug}/{seg}")
            }
        },
        |pid| format!("{pid}/{seg}"),
    );
}

fn finalize_node(
    open: &mut OpenNode,
    corpus: &mut StatutoryCorpus,
    is_public_law: bool,
    ecfr_title_num: &str,
    parent_text: Option<&str>,
    unnumbered_seq: &mut usize,
) {
    // Reconcile OLRC USLM `<ref>` boundary artifacts using exact post-`</ref>` text offsets
    // before whitespace normalization:
    // 1. Reassemble italicized single-letter section suffixes (`<ref href="/us/usc/t15/s78">15 U.S.C. 78</ref><i>o</i>` -> `s78o`).
    // 2. Skip statutory `note` references (`<ref href="/us/usc/t10/s2304">10 U.S.C. 2304</ref> note`),
    //    which remain live even when the underlying section is repealed.
    // 3. Skip District of Columbia Code citations mis-linked as federal U.S. Code titles.
    if corpus.schema == XmlSchemaKind::Uslm && !open.ref_end_offsets.is_empty() {
        let mut drop_indices: BTreeSet<usize> = BTreeSet::new();
        for &(ref_idx, end_off) in &open.ref_end_offsets {
            if let Some(xref) = open.node.cross_refs.get_mut(ref_idx)
                && xref.kind == CrossRefKind::ExplicitHref
                && xref.target_id.starts_with("/us/usc/t")
                && let Some(after) = open.node.text.get(end_off..)
            {
                let mut chars = after.chars();
                if let Some(first_ch) = chars.next()
                    && first_ch.is_ascii_lowercase()
                    && chars.next().is_none_or(|c| !c.is_ascii_alphabetic())
                    && let Some((_, sec_part)) = xref.target_id.rsplit_once("/s")
                    && !sec_part.contains('/')
                    && sec_part.bytes().all(|b| b.is_ascii_digit())
                {
                    xref.target_id.push(first_ch);
                    xref.display_text.push(first_ch);
                }
                let after_trim = after.trim_start();
                let after_lower = after_trim.to_ascii_lowercase();
                let is_trailing_note = after_lower
                    .strip_prefix("notes")
                    .or_else(|| after_lower.strip_prefix("note"))
                    .is_some_and(|rest| {
                        rest.is_empty()
                            || rest
                                .chars()
                                .next()
                                .is_some_and(|c| !c.is_ascii_alphanumeric())
                    });
                let is_dc_code = after_lower.starts_with(", district of columbia code")
                    || after_lower.starts_with("district of columbia code");
                if is_trailing_note || is_dc_code {
                    drop_indices.insert(ref_idx);
                }
            }
        }
        if !drop_indices.is_empty() {
            let mut idx = 0usize;
            open.node.cross_refs.retain(|_| {
                let keep = !drop_indices.contains(&idx);
                idx += 1;
                keep
            });
        }
    }

    open.node.text = normalize_ws(&open.node.text);
    open.node.continuation_text = normalize_ws(&open.node.continuation_text);

    // Detect OLRC inline-content repealed/omitted/reserved/transferred markers on childless
    // subdivisions lacking a `<heading>` (e.g., `16 U.S.C. § 1532(11): "Repealed. Pub. L. 97-304..."`).
    if open.node.status == ProvisionStatus::InForce
        && open.node.heading.is_none()
        && open.node.children.is_empty()
    {
        let tl = open.node.text.trim_start_matches('[').to_ascii_lowercase();
        if tl.starts_with("repealed.") || tl.starts_with("repealed]") || tl == "repealed" {
            open.node.status = ProvisionStatus::Repealed;
        } else if tl.starts_with("omitted.") || tl.starts_with("omitted]") || tl == "omitted" {
            open.node.status = ProvisionStatus::Omitted;
        } else if tl.starts_with("reserved.") || tl.starts_with("reserved]") || tl == "reserved" {
            open.node.status = ProvisionStatus::Reserved;
        } else if tl.starts_with("transferred.")
            || tl.starts_with("transferred]")
            || tl == "transferred"
        {
            open.node.status = ProvisionStatus::Transferred;
        }
    }

    // Assign a distinct ID to unnumbered sections/provisions (e.g., appropriations headings)
    // so they never collide with each other as false-positive `L004` duplicates.
    if open.node.id.contains("__pending__") {
        *unnumbered_seq += 1;
        open.node.id = open
            .node
            .id
            .replace("__pending__", &format!("__unnumbered_{unnumbered_seq}"));
    }

    // Extract relative internal cross-references from codified U.S. Code provisions
    // (skipping amendment/modification instructions targeting external provisions).
    let is_amending_doc = corpus.schema == XmlSchemaKind::CongressBill || is_public_law;
    let parent_is_modification = parent_text.is_some_and(|pt| {
        let pl = pt.to_ascii_lowercase();
        pl.contains("shall be applied")
            || pl.contains("is amended")
            || pl.contains("are amended")
            || pl.contains("treated as reading")
    });
    if !parent_is_modification {
        extract_relative_refs(
            &open.node.id,
            open.node.parent_id.as_deref(),
            open.node.kind,
            &open.node.text,
            is_amending_doc,
            &mut open.node.cross_refs,
        );
    }

    // Extract intra-title `§ <part>.<section>` and U.S.C. cross-references from eCFR regulatory prose.
    if corpus.schema == XmlSchemaKind::Ecfr && !ecfr_title_num.is_empty() {
        extract_ecfr_section_refs(
            ecfr_title_num,
            &open.node.id,
            &open.node.text,
            &mut open.node.cross_refs,
        );
        let heading = open
            .node
            .heading
            .clone()
            .unwrap_or_else(|| format!("§ {}", open.node.num));
        let mut seen_usc = BTreeSet::new();
        for (usc_target, raw_cite) in extract_usc_cites_from_prose(&open.node.text) {
            if seen_usc.insert(usc_target.clone()) {
                corpus.cfr_usc_edges.push(CfrUscEdge {
                    cfr_node: open.node.id.clone(),
                    cfr_heading: heading.clone(),
                    usc_target: usc_target.clone(),
                    raw_cite: raw_cite.clone(),
                    kind: CfrUscEdgeKind::RegulatoryCitation,
                });
                // Skip expanded section ranges (e.g., `42 U.S.C. 4151-4157`) when checking
                // individual repealed status in `lint_corpus`, while keeping them in `cfr_usc_edges`
                // for downstream bill-impact tracking.
                if !raw_cite.contains('-') && !raw_cite.contains('\u{2013}') {
                    open.node.cross_refs.push(CrossRef {
                        raw_href: raw_cite.clone(),
                        target_id: usc_target,
                        display_text: raw_cite,
                        kind: CrossRefKind::ExplicitHref,
                    });
                }
            }
        }
    }

    let id = open.node.id.clone();
    if open.node.kind == SubdivisionKind::Section {
        if !corpus.section_order.contains(&id) {
            corpus.section_order.push(id.clone());
        }
        if let Some((tp, sec_seg)) = id.rsplit_once("/s")
            && let Some((start_sec, end_sec)) = sec_seg.split_once("...")
            && !start_sec.is_empty()
            && !end_sec.is_empty()
        {
            corpus.range_sections.push((
                tp.to_string(),
                start_sec.to_string(),
                end_sec.to_string(),
                id.clone(),
            ));
        }
    }
    match corpus.provisions.entry(id) {
        std::collections::btree_map::Entry::Occupied(entry) => {
            if !open.node.num.is_empty() {
                corpus.duplicate_ids.push((
                    open.node.parent_id.clone().unwrap_or_default(),
                    entry.key().clone(),
                    open.node.num.clone(),
                ));
            }
        }
        std::collections::btree_map::Entry::Vacant(slot) => {
            slot.insert(open.node.clone());
        }
    }
}

/// Extract relative internal subdivision citations such as `"subparagraph (A) or (B)"`
/// resolving against the enclosing paragraph (child when inside a `Paragraph`, sibling when inside
/// a `Subparagraph`).
fn extract_relative_refs(
    node_id: &str,
    parent_id: Option<&str>,
    node_kind: SubdivisionKind,
    text: &str,
    is_amending_doc: bool,
    out: &mut Vec<CrossRef>,
) {
    let base_prefix = match node_kind {
        SubdivisionKind::Paragraph => node_id,
        SubdivisionKind::Subparagraph => match parent_id {
            Some(pid) => pid,
            None => return,
        },
        _ => return,
    };
    let lower = text.to_ascii_lowercase();
    // In pending bills and Public Laws, clauses instructing amendments to an external Act
    // (e.g. `"in subparagraph (A), by striking..."` or `"by redesignating subparagraph (B)..."`)
    // refer to the target statute being amended, NOT children of the bill's own paragraph.
    if is_amending_doc && is_external_amendment_clause(&lower) {
        return;
    }
    let patterns = [
        ("subparagraph (", SubdivisionKind::Subparagraph),
        ("subparagraphs (", SubdivisionKind::Subparagraph),
    ];
    // First pass: collect designations explicitly qualified elsewhere in the same provision
    // (e.g. `"In applying subparagraph (C) of section 318(a)(2), ... used in subparagraph (C)"`
    // or `"under subparagraph (F), (J), (M), or (Q) of section 101(a)(15) ... in subparagraph (F), (J), (M), or (Q)"`)
    // so anaphoric back-references in the same prose are not treated as local children.
    let mut external_anaphora: BTreeSet<String> = BTreeSet::new();
    for (pat, _) in patterns {
        let mut s = 0usize;
        while let Some(rel) = lower[s..].find(pat) {
            let idx = s + rel;
            let after = &text[idx + pat.len()..];
            if let Some(close) = after.find(')') {
                let first_desig = after[..close].trim();
                let post_first = &after[close + 1..];
                let list_tail = tail_after_desig_list(post_first);
                if is_simple_desig(first_desig)
                    && (is_external_qualifier(post_first) || is_external_qualifier(list_tail))
                {
                    external_anaphora.insert(first_desig.to_string());
                    for extra in collect_list_desigs(post_first) {
                        external_anaphora.insert(extra);
                    }
                }
            }
            s = idx + pat.len();
        }
    }

    for (pat, _kind) in patterns {
        let mut search_start = 0usize;
        while let Some(rel) = lower[search_start..].find(pat) {
            let idx = search_start + rel;
            let before_clause = lower[..idx].trim_end();
            // Skip parenthetical exceptions directly qualifying another paragraph/subsection
            // (e.g. `"Paragraph (4) (other than subparagraph (B)(i))"`).
            let in_other_than_external = before_clause.ends_with("other than")
                && (before_clause.contains("paragraph (")
                    || before_clause.contains("subsection (")
                    || before_clause.contains("section "));
            let after = &text[idx + pat.len()..];
            if !in_other_than_external && let Some(close) = after.find(')') {
                let first_desig = after[..close].trim();
                let post_first = &after[close + 1..];
                let list_tail = tail_after_desig_list(post_first);
                // Skip references explicitly qualified by another paragraph/subsection/section/Act
                // (e.g., `"subparagraph (A) of paragraph (2)"`, `"subparagraph (B) or (C) of paragraph (1)"`,
                // `"subparagraph (B) or (A), as the case may be, of paragraph (1)"`,
                // or `"subparagraph (A) through (E) of paragraph (1)"`), while keeping local phrases
                // like `"subparagraph (A) or (B) of such sentence"`.
                let qualified_elsewhere = is_external_qualifier(post_first)
                    || is_external_qualifier(list_tail)
                    || external_anaphora.contains(first_desig);
                if is_simple_desig(first_desig) && !qualified_elsewhere {
                    let target = format!("{base_prefix}/{first_desig}");
                    if target != node_id {
                        push_unique_rel_ref(
                            out,
                            format!("subparagraph ({first_desig})"),
                            target,
                            format!("subparagraph ({first_desig})"),
                        );
                    }
                    // Handle `"subparagraph (A) or (B)"` / `"subparagraphs (A) and (B)"`
                    let tail = post_first.trim_start();
                    for conj in ["or (", "and ("] {
                        if let Some(rest) = tail.strip_prefix(conj)
                            && let Some(c2) = rest.find(')')
                        {
                            let second_desig = rest[..c2].trim();
                            let t2 = &rest[c2 + 1..];
                            let qual2 = is_external_qualifier(t2)
                                || is_external_qualifier(tail_after_desig_list(t2))
                                || external_anaphora.contains(second_desig);
                            if is_simple_desig(second_desig) && !qual2 {
                                let target2 = format!("{base_prefix}/{second_desig}");
                                if target2 != node_id {
                                    push_unique_rel_ref(
                                        out,
                                        format!("subparagraph ({second_desig})"),
                                        target2,
                                        format!(
                                            "subparagraph ({first_desig}) {} ({second_desig})",
                                            conj.trim_end_matches(" (")
                                        ),
                                    );
                                }
                            }
                        }
                    }
                }
            }
            search_start = idx + pat.len();
        }
    }
}

fn strip_prefix_ci<'a>(s: &'a str, prefixes: &[&str]) -> Option<&'a str> {
    let lower = s.to_ascii_lowercase();
    for p in prefixes {
        if let Some(rest) = lower.strip_prefix(p) {
            return Some(&s[s.len() - rest.len()..]);
        }
    }
    None
}

fn collect_list_desigs(mut s: &str) -> Vec<String> {
    let mut out = Vec::new();
    loop {
        let trimmed = s.trim_start_matches(|c: char| c.is_whitespace() || c == ',');
        let after_conj =
            strip_prefix_ci(trimmed, &["through", "and", "or", "to"]).unwrap_or(trimmed);
        let after_lvl = strip_optional_subpara_word(after_conj.trim_start());
        if let Some(in_paren) = after_lvl.strip_prefix('(')
            && let Some(close) = in_paren.find(')')
        {
            let d = in_paren[..close].trim();
            if is_simple_desig(d) {
                out.push(d.to_string());
                s = &in_paren[close + 1..];
                continue;
            }
        }
        break;
    }
    out
}

fn strip_optional_subpara_word(s: &str) -> &str {
    strip_prefix_ci(s, &["subparagraphs ", "subparagraph "]).map_or(s, str::trim_start)
}

fn tail_after_desig_list(mut s: &str) -> &str {
    loop {
        let trimmed = s.trim_start_matches(|c: char| c.is_whitespace() || c == ',');
        // Handle chained parenthetical subdivisions such as `(B)(i)` or comma-lists `(A), (B), (C)`.
        if let Some(in_paren) = trimmed.strip_prefix('(')
            && let Some(close) = in_paren.find(')')
            && is_simple_desig(in_paren[..close].trim())
        {
            s = &in_paren[close + 1..];
            continue;
        }
        if let Some(rest) = strip_prefix_ci(trimmed, &["as the case may be"]) {
            s = rest;
            continue;
        }
        let Some(after_conj) = strip_prefix_ci(trimmed, &["through", "and", "or", "to"]) else {
            return trimmed;
        };
        let after_ws = strip_optional_subpara_word(after_conj.trim_start());
        if let Some(in_paren) = after_ws.strip_prefix('(')
            && let Some(close) = in_paren.find(')')
            && is_simple_desig(in_paren[..close].trim())
        {
            s = &in_paren[close + 1..];
            continue;
        }
        return trimmed;
    }
}

fn is_external_qualifier(s: &str) -> bool {
    let trailing = s.trim_start().to_ascii_lowercase();
    trailing.starts_with("of paragraph")
        || trailing.starts_with("of subsection")
        || trailing.starts_with("of section")
        || trailing.starts_with("of clause")
        || trailing.starts_with("of title")
        || trailing.starts_with("of part")
        || trailing.starts_with("of chapter")
        || trailing.starts_with("of such section")
        || trailing.starts_with("of such subsection")
        || trailing.starts_with("of such paragraph")
        || trailing.starts_with("of such clause")
        || trailing.starts_with("of such title")
        || trailing.starts_with("of such act")
        || trailing.starts_with("of such program")
        || trailing.starts_with("of this title")
        || trailing.starts_with("of this act")
        || trailing.starts_with("of the ")
        || trailing.starts_with("thereof")
}

fn is_external_amendment_clause(lower: &str) -> bool {
    lower.contains("by striking")
        || lower.contains("by inserting")
        || lower.contains("by adding")
        || lower.contains("by redesignating")
        || lower.contains("by transferring")
        || lower.contains("by moving")
        || lower.contains("by amending")
        || lower.contains("by repealing")
        || lower.contains("is amended")
        || lower.contains("are amended")
        || lower.contains("is repealed")
        || lower.contains("in the matter preceding")
        || lower.contains("in the matter following")
        || lower.starts_with("in subparagraph (")
        || lower.starts_with("in paragraph (")
        || lower.starts_with("in subsection (")
        || lower.starts_with("in clause (")
}

/// Extract explicit U.S. Code citations (`<title> U.S.C. <sec>[(sub)...]`, ranges like
/// `15 U.S.C. 41-58`, and lists like `41 U.S.C. 38 and 39`) from eCFR `<AUTH>` headers or prose.
///
/// Skips statutory notes (`5 U.S.C. 601 note`) and appendix titles (`5 U.S.C. appendix`).
pub fn extract_usc_cites_from_prose(text: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let bytes = text.as_bytes();
    let mut search_from = 0usize;

    while let Some(rel) = text[search_from..].find("U.S.C.") {
        let marker_pos = search_from + rel;
        search_from = marker_pos + "U.S.C.".len();

        // Walk backward before "U.S.C." to capture the title number (1..=54)
        let before = text[..marker_pos].trim_end();
        let title_digits: String = before
            .chars()
            .rev()
            .take_while(char::is_ascii_digit)
            .collect::<String>()
            .chars()
            .rev()
            .collect();
        let Ok(title_num) = title_digits.parse::<u16>() else {
            continue;
        };
        if title_num == 0 || title_num > 54 {
            continue;
        }

        // Scan forward after "U.S.C." for one or more section references (comma/`and`-separated)
        let mut cur = marker_pos + "U.S.C.".len();
        // Skip optional whitespace and section symbol (`§`, `§§`, `sec.`, `secs.`)
        loop {
            while cur < bytes.len() && bytes[cur].is_ascii_whitespace() {
                cur += 1;
            }
            if let Some(rest) = text[cur..].strip_prefix("§§") {
                cur = text.len() - rest.len();
            } else if let Some(rest) = text[cur..].strip_prefix('§') {
                cur = text.len() - rest.len();
            } else {
                break;
            }
        }

        let mut list_items = 0usize;
        while cur < bytes.len() && list_items < 16 {
            while cur < bytes.len() && bytes[cur].is_ascii_whitespace() {
                cur += 1;
            }
            if cur >= bytes.len() {
                break;
            }
            let rem = &text[cur..];
            let rem_lower = rem.to_ascii_lowercase();
            // Skip `appendix` / `app.` / `ch.` / `chapter`
            if rem_lower.starts_with("app")
                || rem_lower.starts_with("chapter")
                || rem_lower.starts_with("ch.")
                || rem_lower.starts_with("et seq")
                || rem_lower.starts_with("note")
            {
                break;
            }
            if !rem.as_bytes()[0].is_ascii_digit() {
                break;
            }

            // Parse section number token (e.g., `46`, `57a`, `207`, `41-58`, `201–219`, `300c-9`)
            let tok_start = cur;
            let mut tok_end = cur;
            while tok_end < bytes.len() {
                let ch = text[tok_end..].chars().next().unwrap_or(' ');
                if ch.is_ascii_alphanumeric() || ch == '-' || ch == '\u{2013}' {
                    tok_end += ch.len_utf8();
                } else {
                    break;
                }
            }
            let sec_tok = text[tok_start..tok_end].trim_end_matches(['-', '\u{2013}']);
            if sec_tok.is_empty() {
                break;
            }
            cur = tok_end;

            // Capture optional immediate parenthetical subdivisions like `(a)(1)`
            let mut subs: Vec<String> = Vec::new();
            let sub_start = cur;
            while let Some(after_open) = text[cur..].strip_prefix('(') {
                let Some(close) = after_open.find(')') else {
                    break;
                };
                let seg = after_open[..close].trim();
                if seg.is_empty()
                    || seg.len() > 5
                    || !seg.chars().all(|c| c.is_ascii_alphanumeric())
                    || (seg.len() == 4 && seg.bytes().all(|b| b.is_ascii_digit()))
                {
                    // Do not capture parenthetical years like `(1988)` as subdivisions!
                    break;
                }
                subs.push(seg.to_string());
                cur += 1 + close + 1;
            }
            let sub_text = &text[sub_start..cur];

            // Skip statutory `note` immediately following the section (e.g., `5 U.S.C. 601 note`)
            let after_ws = text[cur..].trim_start();
            let after_lower = after_ws.to_ascii_lowercase();
            let is_note = after_lower
                .strip_prefix("notes")
                .or_else(|| after_lower.strip_prefix("note"))
                .is_some_and(|r| {
                    r.is_empty() || r.chars().next().is_some_and(|c| !c.is_ascii_alphanumeric())
                });
            if !is_note {
                // Check if `sec_tok` is a pure numeric range (e.g., `41-58` or `201–219`)
                if subs.is_empty()
                    && let Some((lo_s, hi_s)) = sec_tok.split_once(['-', '\u{2013}'])
                    && !lo_s.is_empty()
                    && !hi_s.is_empty()
                    && lo_s.bytes().all(|b| b.is_ascii_digit())
                    && hi_s.bytes().all(|b| b.is_ascii_digit())
                    && let (Ok(lo), Ok(hi)) = (lo_s.parse::<u64>(), hi_s.parse::<u64>())
                    && hi > lo
                {
                    let raw_cite = format!("{title_num} U.S.C. {sec_tok}");
                    if hi - lo <= 64 {
                        for n in lo..=hi {
                            out.push((format!("/us/usc/t{title_num}/s{n}"), raw_cite.clone()));
                        }
                    } else {
                        out.push((format!("/us/usc/t{title_num}/s{lo}"), raw_cite.clone()));
                        out.push((format!("/us/usc/t{title_num}/s{hi}"), raw_cite));
                    }
                } else {
                    let mut uri = format!("/us/usc/t{title_num}/s{sec_tok}");
                    for s in &subs {
                        uri.push('/');
                        uri.push_str(s);
                    }
                    let raw_cite = format!("{title_num} U.S.C. {sec_tok}{sub_text}");
                    out.push((uri, raw_cite));
                }
            }

            list_items += 1;

            // Continue scanning comma / `and` list for same title (e.g. `41 U.S.C. 38 and 39`, `15 U.S.C. 46, 57a`)
            let next_rem = &text[cur..];
            let has_other_cite_soon = |s: &str| {
                // Reject when the digits start another citation body (e.g., `5 U.S.C.`, `29 CFR`,
                // `79 FR`, `110 Stat.`, `Pub. L.`), never crossing `;` into the next clause.
                let clause = s.split([';', ')', '.']).next().unwrap_or(s);
                let after_digits = clause.trim_start_matches(|c: char| c.is_ascii_digit());
                let al = after_digits.trim_start().to_ascii_lowercase();
                al.starts_with("u.s.c")
                    || al.starts_with("cfr")
                    || al.starts_with("c.f.r")
                    || al.starts_with("fr ")
                    || al.starts_with("f.r.")
                    || al.starts_with("stat")
                    || al.starts_with("pub")
                    || al.starts_with("p.l.")
                    || al.starts_with("part ")
            };
            if let Some(after_comma) = next_rem.strip_prefix(',') {
                let trimmed = after_comma.trim_start();
                let next_lower = trimmed.to_ascii_lowercase();
                if let Some(after_and) = next_lower.strip_prefix("and ") {
                    let cand = after_and.trim_start();
                    if cand.starts_with(|c: char| c.is_ascii_digit()) && !has_other_cite_soon(cand)
                    {
                        cur = text.len() - trimmed.len() + 4;
                        continue;
                    }
                } else if trimmed.starts_with(|c: char| c.is_ascii_digit())
                    && !has_other_cite_soon(trimmed)
                {
                    cur = text.len() - trimmed.len();
                    continue;
                }
            } else if next_rem.to_ascii_lowercase().starts_with(" and ") {
                let after_and = &next_rem[5..];
                let trimmed = after_and.trim_start();
                if trimmed.starts_with(|c: char| c.is_ascii_digit())
                    && !has_other_cite_soon(trimmed)
                {
                    cur = text.len() - trimmed.len();
                    continue;
                }
            }
            break;
        }
    }
    out
}

/// Extract intra-title CFR section citations (e.g., `"§ 541.600"`, `"§ 312.5(b)"`) from eCFR prose.
///
/// Skips citations explicitly prefixed by a different CFR title (e.g., `"40 CFR § 123.4"` when
/// linting Title 29) and self-citations to `node_id`.
fn extract_ecfr_section_refs(
    ecfr_title_num: &str,
    node_id: &str,
    text: &str,
    out: &mut Vec<CrossRef>,
) {
    let mut seen: BTreeSet<String> = out.iter().map(|r| r.target_id.clone()).collect();
    let mut search_start = 0usize;
    while let Some(rel) = text[search_start..].find('§') {
        let idx = search_start + rel;
        let after_sym = &text[idx + '§'.len_utf8()..];
        // Skip double section sign `§§` first char so we handle single `§` cleanly at the second char
        if after_sym.starts_with('§') {
            search_start = idx + '§'.len_utf8();
            continue;
        }
        // Check whether preceded in the current sentence/clause by `<other_title> CFR`, `U.S.C.`,
        // or Treasury/IRS regulation qualifiers.
        let before = text[..idx].trim_end();
        let before_upper = before.to_ascii_uppercase();
        if before_upper.ends_with("U.S.C.") || before_upper.ends_with("U.S.C") {
            search_start = idx + '§'.len_utf8();
            continue;
        }
        let clause_before = before.rsplit(['\n', ';']).next().unwrap_or(before);
        let clause_before_tail = if clause_before.len() > 120 {
            let mut start = clause_before.len() - 120;
            while start < clause_before.len() && !clause_before.is_char_boundary(start) {
                start += 1;
            }
            &clause_before[start..]
        } else {
            clause_before
        };
        if has_foreign_cfr_title(clause_before_tail, ecfr_title_num)
            || clause_before_tail
                .to_ascii_lowercase()
                .contains("treasury regulation")
        {
            search_start = idx + '§'.len_utf8();
            continue;
        }
        // Parse `<digits>.<alphanumeric-sec>` (must contain `.` to avoid statutory `§ 7` or `§ 13`)
        let trimmed = after_sym.trim_start();
        let token: String = trimmed
            .chars()
            .take_while(|c| c.is_ascii_alphanumeric() || *c == '.' || *c == '-')
            .collect();
        let clean_tok = token.trim_end_matches(['.', '-']);
        let after_tok = &trimmed[token.len()..];
        let clause_after = after_tok.split(['\n', ';']).next().unwrap_or(after_tok);
        let clause_after_head = if clause_after.len() > 120 {
            let mut end = 120;
            while end > 0 && !clause_after.is_char_boundary(end) {
                end -= 1;
            }
            &clause_after[..end]
        } else {
            clause_after
        };
        let after_lower = clause_after_head.to_ascii_lowercase();
        let foreign_after = has_foreign_cfr_title(clause_after_head, ecfr_title_num)
            || after_lower.contains("of the nepa regulations")
            || after_lower.contains("of the federal claims collection standards");
        if !foreign_after
            && let Some((part, sec)) = clean_tok.split_once('.')
            && !part.is_empty()
            && part.chars().all(|c| c.is_ascii_digit())
            && !sec.is_empty()
            && sec.chars().next().is_some_and(|c| c.is_ascii_digit())
            && !sec.contains('.')
        {
            let target_id = format!("/us/cfr/t{ecfr_title_num}/s{clean_tok}");
            if target_id != node_id && seen.insert(target_id.clone()) {
                out.push(CrossRef {
                    raw_href: format!("§ {clean_tok}"),
                    target_id,
                    display_text: format!("§ {clean_tok}"),
                    kind: CrossRefKind::ExplicitHref,
                });
            }
        }
        search_start = idx + '§'.len_utf8();
    }
}

/// Return `true` when `snippet` explicitly names `<N> CFR` for a CFR title `N != ecfr_title_num`.
fn has_foreign_cfr_title(snippet: &str, ecfr_title_num: &str) -> bool {
    let upper = snippet.to_ascii_uppercase();
    let mut start = 0usize;
    while let Some(rel) = upper[start..].find("CFR") {
        let pos = start + rel;
        let pre = upper[..pos].trim_end();
        let digits: String = pre
            .chars()
            .rev()
            .take_while(char::is_ascii_digit)
            .collect::<String>()
            .chars()
            .rev()
            .collect();
        if !digits.is_empty() && digits != ecfr_title_num {
            return true;
        }
        start = pos + 3;
    }
    false
}

fn push_unique_rel_ref(
    out: &mut Vec<CrossRef>,
    raw_href: String,
    target_id: String,
    display_text: String,
) {
    if !out
        .iter()
        .any(|r| r.target_id == target_id && r.kind == CrossRefKind::RelativeInternal)
    {
        out.push(CrossRef {
            raw_href,
            target_id,
            display_text,
            kind: CrossRefKind::RelativeInternal,
        });
    }
}

fn is_simple_desig(s: &str) -> bool {
    !s.is_empty() && s.len() <= 5 && s.chars().all(|c| c.is_ascii_alphanumeric())
}

fn is_skip_meta_tag(tag: &str) -> bool {
    matches!(
        tag,
        "notes"
            | "note"
            | "NOTE"
            | "FTNT"
            | "sourceCredit"
            | "toc"
            | "editorialNote"
            | "statutoryNote"
            | "footnote"
            | "footnotes"
            | "meta"
            | "layout"
    )
}

fn local_tag_name(s: &str) -> &str {
    s.rsplit_once(':').map_or(s, |(_, local)| local)
}

fn attr_value(e: &BytesStart<'_>, name: &str) -> Option<String> {
    for attr in e.attributes().flatten() {
        let key = local_tag_name(attr.key.as_ref());
        if key == name {
            return attr
                .normalized_value(quick_xml::XmlVersion::Implicit1_0)
                .ok()
                .map(std::borrow::Cow::into_owned);
        }
    }
    None
}

fn clean_num(raw: &str) -> String {
    raw.trim()
        .trim_start_matches('§')
        .trim()
        .trim_start_matches('(')
        .trim_end_matches([')', '.', ':', ';', '—', '-'])
        .trim()
        .to_string()
}

fn normalize_bill_slug(raw: &str) -> String {
    raw.chars()
        .filter(char::is_ascii_alphanumeric)
        .collect::<String>()
        .to_ascii_lowercase()
}

fn normalize_parsable_cite(cite: &str) -> String {
    let trimmed = cite.trim();
    if let Some(rest) = trimmed.strip_prefix("usc-chapter/")
        && let Some(title) = rest.split('/').next()
        && !title.is_empty()
    {
        return format!("/us/usc/t{title}");
    }
    if let Some(rest) = trimmed.strip_prefix("usc/") {
        let mut parts = rest.split('/');
        if let (Some(title), Some(sec)) = (parts.next(), parts.next()) {
            let mut out = format!("/us/usc/t{title}/s{sec}");
            for sub in parts {
                if !sub.is_empty() {
                    let _ = write!(out, "/{sub}");
                }
            }
            return out;
        }
    }
    trimmed.to_string()
}

/// Append trailing subdivision path segments from GPO `<external-xref>` display text
/// (e.g., `parsable-cite="usc/26/45E"` with display `"Section 45E(e)"` -> `"/us/usc/t26/s45E/e"`,
/// or `parsable-cite="usc/16/1539"` with display `"16 U.S.C. 1539(a)(2)"` -> `"/us/usc/t16/s1539/a/2"`).
fn append_display_subdivisions(target_id: &str, display_text: &str) -> String {
    // Only refine bare section-level `/us/usc/t<N>/s<sec>` URIs.
    if target_id.bytes().filter(|&b| b == b'/').count() != 4 {
        return target_id.to_string();
    }
    let Some((_, sec_num)) = target_id.rsplit_once("/s") else {
        return target_id.to_string();
    };
    if sec_num.is_empty() {
        return target_id.to_string();
    }
    let needle = format!("{sec_num}(");
    let Some(pos) = display_text.find(&needle) else {
        return target_id.to_string();
    };
    let mut rem = &display_text[pos + sec_num.len()..];
    let mut out = target_id.to_string();
    while let Some(after_open) = rem.strip_prefix('(') {
        let Some(close) = after_open.find(')') else {
            break;
        };
        let seg = after_open[..close].trim();
        if is_simple_desig(seg) {
            out.push('/');
            out.push_str(seg);
            rem = &after_open[close + 1..];
        } else {
            break;
        }
    }
    out
}

/// Natural ordering for U.S. Code section designations (e.g. `"228e" < "228f" < "228z–1"`, `"761" < "769c"`).
fn compare_usc_sec(a: &str, b: &str) -> std::cmp::Ordering {
    fn split(s: &str) -> (u64, &str) {
        let idx = s.find(|c: char| !c.is_ascii_digit()).unwrap_or(s.len());
        let num = s[..idx].parse::<u64>().unwrap_or(0);
        (num, &s[idx..])
    }
    let (na, sa) = split(a);
    let (nb, sb) = split(b);
    na.cmp(&nb).then_with(|| sa.cmp(sb))
}

/// Normalize a USLM `href` attribute (stripping fragment/range suffixes where appropriate).
pub fn normalize_href(href: &str) -> String {
    let trimmed = href.trim();
    if !trimmed.starts_with('/') {
        return String::new();
    }
    // Strip query or trailing slash
    trimmed
        .split('#')
        .next()
        .unwrap_or(trimmed)
        .trim_end_matches('/')
        .to_string()
}

/// Extract the section-level prefix of a canonical URI (e.g., `"/us/usc/t42/s423/c/2"` -> `"/us/usc/t42/s423"`).
pub fn section_prefix(id: &str) -> &str {
    // Format: /us/usc/t42/s423/... -> keep first 4 path components
    let mut slashes = 0usize;
    for (idx, b) in id.bytes().enumerate() {
        if b == b'/' {
            slashes += 1;
            if slashes == 5 {
                return &id[..idx];
            }
        }
    }
    id
}

fn matches_section_filter(id: &str, num: &str, filter: &[String]) -> bool {
    if filter.is_empty() {
        return true;
    }
    filter.iter().any(|f| {
        let ft = f.trim();
        id == ft
            || id.ends_with(&format!("/s{ft}"))
            || num.eq_ignore_ascii_case(ft)
            || ft
                .strip_prefix('§')
                .is_some_and(|s| num.eq_ignore_ascii_case(s.trim()))
    })
}

fn normalize_ws(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut prev_ws = true;
    for ch in s.chars() {
        if ch.is_whitespace() {
            if !prev_ws {
                out.push(' ');
                prev_ws = true;
            }
        } else {
            out.push(ch);
            prev_ws = false;
        }
    }
    if out.ends_with(' ') {
        out.pop();
    }
    out
}

fn non_empty_ws(s: &str) -> Option<String> {
    let n = normalize_ws(s);
    if n.is_empty() { None } else { Some(n) }
}

/// Render an ingested [`StatutoryCorpus`] into a compilable Literate Markdown (`.law.md`)
/// file binding verbatim statutory headings, prose, and cross-references to `juris` code blocks.
pub fn corpus_to_law_md(corpus: &StatutoryCorpus, options: &IngestOptions) -> String {
    let mut out = String::new();
    let _ = writeln!(out, "# {}\n", corpus.title);
    let _ = writeln!(
        out,
        "> Ingested from official {} XML (`{}`) — {} section(s), {} provision(s), {} cross-reference(s).\n",
        corpus.schema,
        corpus.source_files.join(", "),
        corpus.section_count(),
        corpus.provisions.len(),
        corpus.cross_ref_count()
    );

    let non_derog = if options.non_derogable {
        " non_derogable"
    } else {
        ""
    };
    let authority = match corpus.schema {
        XmlSchemaKind::Ecfr => "Regulation(Federal)",
        XmlSchemaKind::Uslm
        | XmlSchemaKind::CongressBill
        | XmlSchemaKind::AkomaNtoso
        | XmlSchemaKind::Docx => "Statute(Federal)",
    };

    out.push_str("```juris\n");
    let _ = writeln!(out, "authority {authority}{non_derog};");
    let _ = writeln!(out, "domain {};", options.domain);
    out.push_str("```\n\n");

    let mut emitted_any = false;
    for sec_id in &corpus.section_order {
        let Some(sec) = corpus.provisions.get(sec_id) else {
            continue;
        };
        if !matches_section_filter(&sec.id, &sec.num, &options.section_filter) {
            continue;
        }
        emitted_any = true;
        render_provision_md(&mut out, corpus, sec, 2, options.max_heading_depth);
    }

    if !emitted_any {
        out.push_str("*(No sections matched the active filter.)*\n");
    }
    out
}

fn render_provision_md(
    out: &mut String,
    corpus: &StatutoryCorpus,
    node: &ProvisionNode,
    heading_level: usize,
    max_heading_depth: usize,
) {
    let hashes = "#".repeat(heading_level.min(6));
    let label = format_provision_heading(node);
    let status_tag = if node.status.is_in_force() {
        String::new()
    } else {
        format!(" [{}]", node.status)
    };
    let _ = writeln!(out, "{hashes} {label}{status_tag}\n");
    let prov_hash = crate::sync::provision_node_hash(node);
    let _ = writeln!(out, "<!-- juris-uslm-id: {} -->", node.id);
    let _ = writeln!(out, "<!-- juris-provision-hash: {prov_hash} -->");
    let attr_name = if node.id.starts_with("/us/cfr/") {
        "cfr"
    } else {
        "usc"
    };
    let _ = writeln!(
        out,
        "<!-- bind rules with: #[{attr_name}(\"{}\")] #[provision_hash(\"{prov_hash}\")] -->",
        node.id
    );
    if !node.text.is_empty() {
        let _ = writeln!(out, "{}\n", node.text);
    }
    if !node.cross_refs.is_empty() {
        let refs: Vec<String> = node
            .cross_refs
            .iter()
            .filter(|r| r.kind == CrossRefKind::ExplicitHref)
            .map(|r| format!("`{}`", r.target_id))
            .collect();
        if !refs.is_empty() {
            let _ = writeln!(out, "*Cross-references:* {}\n", refs.join(", "));
        }
    }
    if heading_level < max_heading_depth + 1 {
        for child_id in &node.children {
            if let Some(child) = corpus.provisions.get(child_id) {
                render_provision_md(out, corpus, child, heading_level + 1, max_heading_depth);
            }
        }
    }
}

fn format_provision_heading(node: &ProvisionNode) -> String {
    let prefix = if node.kind == SubdivisionKind::Section {
        format!("§ {}", node.num)
    } else {
        format!("({})", node.num)
    };
    match &node.heading {
        Some(h) if !h.is_empty() => format!("{prefix} — {h}"),
        _ => prefix,
    }
}
