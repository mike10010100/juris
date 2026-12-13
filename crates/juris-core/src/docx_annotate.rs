//! Pure-safe Rust Microsoft Word (`.docx` / OOXML) margin-comment annotator.
//!
//! Injects native Word review comments (`word/comments.xml`, `<w:commentRangeStart>`,
//! `<w:commentRangeEnd>`, `<w:commentReference>`, `[Content_Types].xml`, and
//! `word/_rels/document.xml.rels`) directly onto offending paragraphs of a `.docx` archive
//! while preserving every original style, table, header, footer, media asset, and existing
//! human comment byte-for-byte.
//!
//! Uses `#![forbid(unsafe_code)]`, zero external ZIP crates (pure Rust ZIP + IEEE CRC-32 +
//! `miniz_oxide` Deflate), and compiles cleanly to both native CLI and WebAssembly (`juris-wasm`).

use crate::docx_ingest::{build_corpus_with_para_map, extract_word_paragraphs_indexed};
use crate::lint::{LintFinding, LintKind, LintSeverity};
use crate::xml_ingest::XmlIngestError;
use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::path::Path;

const COMMENTS_CONTENT_TYPE: &str =
    "application/vnd.openxmlformats-officedocument.wordprocessingml.comments+xml";
const COMMENTS_REL_TYPE: &str =
    "http://schemas.openxmlformats.org/officeDocument/2006/relationships/comments";

#[derive(Debug, Clone)]
struct ZipEntry {
    name: String,
    data: Vec<u8>,
}

#[derive(Debug, Clone)]
struct AssignedComment<'a> {
    id: u32,
    finding: &'a LintFinding,
}

/// Annotate a `.docx` file on disk with native Microsoft Word margin comments for every finding
/// in `findings`, writing the resulting `.docx` to `output_path`.
pub fn annotate_docx_file(
    input_path: &Path,
    output_path: &Path,
    findings: &[LintFinding],
) -> Result<(), XmlIngestError> {
    let bytes = std::fs::read(input_path).map_err(|source| XmlIngestError::Io {
        path: input_path.display().to_string(),
        source,
    })?;
    let source_name = input_path
        .file_name()
        .and_then(|n| n.to_str())
        .map_or_else(|| input_path.display().to_string(), ToString::to_string);
    let annotated = annotate_docx_bytes(&bytes, &source_name, findings)?;
    std::fs::write(output_path, annotated).map_err(|source| XmlIngestError::Io {
        path: output_path.display().to_string(),
        source,
    })
}

/// Annotate an in-memory `.docx` archive with native Microsoft Word margin comments for every
/// finding in `findings` (works natively and client-side in WebAssembly).
pub fn annotate_docx_bytes(
    bytes: &[u8],
    source_name: &str,
    findings: &[LintFinding],
) -> Result<Vec<u8>, XmlIngestError> {
    let mut entries = read_all_zip_entries(bytes, source_name)?;
    let Some(doc_idx) = entries.iter().position(|e| e.name == "word/document.xml") else {
        return Err(XmlIngestError::Xml {
            source_name: source_name.to_string(),
            message: "archive does not contain `word/document.xml`".to_string(),
        });
    };

    if findings.is_empty() {
        return Ok(bytes.to_vec());
    }

    let doc_xml =
        String::from_utf8(entries[doc_idx].data.clone()).map_err(|e| XmlIngestError::Xml {
            source_name: source_name.to_string(),
            message: format!("non-UTF-8 `word/document.xml`: {e}"),
        })?;

    let paragraphs = extract_word_paragraphs_indexed(&doc_xml, source_name)?;
    let (_corpus, para_map) = build_corpus_with_para_map(&paragraphs, source_name);
    let fallback_para = paragraphs.first().map_or(0, |p| p.xml_index);

    // Find starting comment ID beyond any existing comments in `word/comments.xml`
    let existing_comments_idx = entries.iter().position(|e| e.name == "word/comments.xml");
    let existing_comments_xml =
        existing_comments_idx.and_then(|i| String::from_utf8(entries[i].data.clone()).ok());
    let mut next_id = existing_comments_xml
        .as_deref()
        .map_or(0, |xml| max_existing_comment_id(xml).saturating_add(1));

    // Group findings by target `<w:p>` ordinal index
    let mut by_para: BTreeMap<usize, Vec<AssignedComment<'_>>> = BTreeMap::new();
    let mut all_comments: Vec<AssignedComment<'_>> = Vec::with_capacity(findings.len());
    for finding in findings {
        let para_idx = resolve_finding_para_index(finding, &para_map, fallback_para);
        let assigned = AssignedComment {
            id: next_id,
            finding,
        };
        next_id = next_id.saturating_add(1);
        by_para.entry(para_idx).or_default().push(assigned.clone());
        all_comments.push(assigned);
    }

    // 1. Inject `<w:commentRangeStart>`, `<w:commentRangeEnd>`, and `<w:commentReference>` into `word/document.xml`
    let updated_doc_xml = inject_comments_into_document_xml(&doc_xml, &by_para);
    entries[doc_idx].data = updated_doc_xml.into_bytes();

    // 2. Build or extend `word/comments.xml`
    let updated_comments_xml =
        build_or_extend_comments_xml(existing_comments_xml.as_deref(), &all_comments);
    if let Some(cidx) = existing_comments_idx {
        entries[cidx].data = updated_comments_xml.into_bytes();
    } else {
        entries.push(ZipEntry {
            name: "word/comments.xml".to_string(),
            data: updated_comments_xml.into_bytes(),
        });
    }

    // 3. Ensure `[Content_Types].xml` declares `/word/comments.xml`
    if let Some(ct_idx) = entries.iter().position(|e| e.name == "[Content_Types].xml") {
        if let Ok(ct_xml) = String::from_utf8(entries[ct_idx].data.clone()) {
            entries[ct_idx].data = ensure_comments_content_type(&ct_xml).into_bytes();
        }
    } else {
        entries.push(ZipEntry {
            name: "[Content_Types].xml".to_string(),
            data: default_content_types_xml().into_bytes(),
        });
    }

    // 4. Ensure `word/_rels/document.xml.rels` links `comments.xml`
    if let Some(rels_idx) = entries
        .iter()
        .position(|e| e.name == "word/_rels/document.xml.rels")
    {
        if let Ok(rels_xml) = String::from_utf8(entries[rels_idx].data.clone()) {
            entries[rels_idx].data = ensure_comments_relationship(&rels_xml).into_bytes();
        }
    } else {
        entries.push(ZipEntry {
            name: "word/_rels/document.xml.rels".to_string(),
            data: default_document_rels_xml().into_bytes(),
        });
    }

    write_zip_entries(&entries, source_name)
}

fn resolve_finding_para_index(
    finding: &LintFinding,
    para_map: &BTreeMap<String, usize>,
    fallback: usize,
) -> usize {
    if finding.kind == LintKind::DuplicateDesignation
        && let Some(t) = &finding.target
        && let Some(&idx) = para_map.get(&format!("dup:{t}"))
    {
        return idx;
    }
    if let Some(&idx) = para_map.get(&finding.site) {
        return idx;
    }
    if let Some(t) = &finding.target
        && let Some(&idx) = para_map.get(t)
    {
        return idx;
    }
    // Walk up `/` path ancestors of `finding.site`
    let mut cur = finding.site.as_str();
    while let Some((parent, _)) = cur.rsplit_once('/') {
        if let Some(&idx) = para_map.get(parent) {
            return idx;
        }
        cur = parent;
    }
    fallback
}

/// Losslessly insert OOXML comment anchors into `word/document.xml` at matching `<w:p>` indices,
/// keeping `<w:pPr>` as the strict first child of `<w:p>` for Word/LibreOffice schema compliance.
fn inject_comments_into_document_xml(
    xml: &str,
    by_para: &BTreeMap<usize, Vec<AssignedComment<'_>>>,
) -> String {
    if by_para.is_empty() {
        return xml.to_string();
    }
    let bytes = xml.as_bytes();
    let len = bytes.len();
    let mut out = String::with_capacity(len + by_para.len() * 192);
    let mut cursor = 0usize;
    let mut para_depth = 0usize;
    let mut next_xml_index = 0usize;
    let mut active_comments: Option<&[AssignedComment<'_>]> = None;
    let mut starts_inserted = false;
    let mut i = 0usize;

    while i < len {
        if bytes[i] != b'<' {
            i += 1;
            continue;
        }
        let Some(rel_end) = xml[i..].find('>') else {
            break;
        };
        let tag_end = i + rel_end + 1;
        let tag = &xml[i..tag_end];
        let is_self_closing = tag.ends_with("/>");

        if is_opening_tag(tag, "p") && !is_self_closing {
            if para_depth == 0 {
                let idx = next_xml_index;
                next_xml_index += 1;
                active_comments = by_para.get(&idx).map(Vec::as_slice);
                starts_inserted = false;

                // If there are comments for this paragraph and no immediate `<w:pPr>` follows,
                // insert `<w:commentRangeStart/>` right after `<w:p ...>`.
                if let Some(comments) = active_comments
                    && !next_non_ws_starts_with(&xml[tag_end..], "<w:pPr")
                    && !next_non_ws_starts_with(&xml[tag_end..], "<pPr")
                {
                    out.push_str(&xml[cursor..tag_end]);
                    write_comment_range_starts(&mut out, comments);
                    cursor = tag_end;
                    starts_inserted = true;
                }
            }
            para_depth += 1;
        } else if para_depth == 1
            && active_comments.is_some()
            && !starts_inserted
            && (is_closing_tag(tag, "pPr") || (is_opening_tag(tag, "pPr") && is_self_closing))
        {
            // Insert `<w:commentRangeStart/>` immediately AFTER `</w:pPr>` (or `<w:pPr/>`)
            out.push_str(&xml[cursor..tag_end]);
            if let Some(comments) = active_comments {
                write_comment_range_starts(&mut out, comments);
            }
            cursor = tag_end;
            starts_inserted = true;
        } else if is_closing_tag(tag, "p") && para_depth > 0 {
            para_depth -= 1;
            if para_depth == 0 {
                if let Some(comments) = active_comments {
                    out.push_str(&xml[cursor..i]);
                    if !starts_inserted {
                        write_comment_range_starts(&mut out, comments);
                    }
                    write_comment_range_ends_and_refs(&mut out, comments);
                    cursor = i;
                }
                active_comments = None;
                starts_inserted = false;
            }
        }

        i = tag_end;
    }

    out.push_str(&xml[cursor..]);
    out
}

fn next_non_ws_starts_with(rest: &str, prefix: &str) -> bool {
    rest.trim_start().starts_with(prefix)
}

fn is_opening_tag(tag: &str, local: &str) -> bool {
    let Some(inner) = tag.strip_prefix('<') else {
        return false;
    };
    if inner.starts_with('/') || inner.starts_with('!') || inner.starts_with('?') {
        return false;
    }
    let name_end = inner
        .find(|c: char| c.is_ascii_whitespace() || c == '>' || c == '/')
        .unwrap_or(inner.len());
    let qname = &inner[..name_end];
    let lname = qname.rsplit_once(':').map_or(qname, |(_, t)| t);
    lname == local
}

fn is_closing_tag(tag: &str, local: &str) -> bool {
    let Some(inner) = tag.strip_prefix("</") else {
        return false;
    };
    let name_end = inner
        .find(|c: char| c.is_ascii_whitespace() || c == '>')
        .unwrap_or(inner.len());
    let qname = &inner[..name_end];
    let lname = qname.rsplit_once(':').map_or(qname, |(_, t)| t);
    lname == local
}

fn write_comment_range_starts(out: &mut String, comments: &[AssignedComment<'_>]) {
    for c in comments {
        let _ = write!(out, r#"<w:commentRangeStart w:id="{}"/>"#, c.id);
    }
}

fn write_comment_range_ends_and_refs(out: &mut String, comments: &[AssignedComment<'_>]) {
    for c in comments {
        let _ = write!(
            out,
            r#"<w:commentRangeEnd w:id="{id}"/><w:r><w:rPr><w:rStyle w:val="CommentReference"/></w:rPr><w:commentReference w:id="{id}"/></w:r>"#,
            id = c.id
        );
    }
}

fn max_existing_comment_id(comments_xml: &str) -> u32 {
    let mut max_id = 0u32;
    let mut found = false;
    let mut pos = 0usize;
    while let Some(rel) = comments_xml[pos..].find("w:id=\"") {
        let start = pos + rel + "w:id=\"".len();
        pos = start;
        if let Some(end) = comments_xml[start..].find('"')
            && let Ok(n) = comments_xml[start..start + end].parse::<u32>()
            && (!found || n > max_id)
        {
            max_id = n;
            found = true;
        }
    }
    if found { max_id } else { 0 }
}

fn build_or_extend_comments_xml(
    existing: Option<&str>,
    comments: &[AssignedComment<'_>],
) -> String {
    let mut items_xml = String::with_capacity(comments.len() * 320);
    for c in comments {
        let sev_label = match c.finding.severity {
            LintSeverity::Error => "Error",
            LintSeverity::Warning => "Warning",
        };
        let header = format!("[{} | {sev_label}]", c.finding.code);
        let msg = escape_xml_text(&c.finding.message);
        let _ = write!(
            items_xml,
            concat!(
                r#"  <w:comment w:id="{id}" w:author="Juris Linter" w:date="2026-12-13T00:00:00Z" w:initials="JL">"#,
                "\n",
                r#"    <w:p><w:r><w:rPr><w:b/></w:rPr><w:t>{header}</w:t></w:r>"#,
                r#"<w:r><w:t xml:space="preserve"> {msg}</w:t></w:r></w:p>"#,
                "\n"
            ),
            id = c.id,
            header = escape_xml_text(&header),
            msg = msg,
        );
        if let Some(sugg) = &c.finding.suggestion {
            let _ = writeln!(
                items_xml,
                "    <w:p><w:r><w:t>Suggestion: {}</w:t></w:r></w:p>",
                escape_xml_text(sugg)
            );
        }
        if let Some(ram) = &c.finding.ramseyer {
            let _ = writeln!(
                items_xml,
                "    <w:p><w:r><w:t>Ramseyer BEFORE: {}</w:t></w:r></w:p>",
                escape_xml_text(&ram.before)
            );
            let _ = writeln!(
                items_xml,
                "    <w:p><w:r><w:t>Ramseyer AFTER: {}</w:t></w:r></w:p>",
                escape_xml_text(&ram.after)
            );
        }
        items_xml.push_str("  </w:comment>\n");
    }

    if let Some(prev) = existing
        && let Some(close_pos) = prev.rfind("</w:comments>")
    {
        let mut merged = String::with_capacity(prev.len() + items_xml.len());
        merged.push_str(&prev[..close_pos]);
        merged.push_str(&items_xml);
        merged.push_str(&prev[close_pos..]);
        return merged;
    }

    format!(
        concat!(
            r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>"#,
            "\n",
            r#"<w:comments xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main">"#,
            "\n",
            "{items_xml}",
            "</w:comments>\n"
        ),
        items_xml = items_xml
    )
}

fn ensure_comments_content_type(ct_xml: &str) -> String {
    if ct_xml.contains("/word/comments.xml") {
        return ct_xml.to_string();
    }
    let override_tag = format!(
        r#"  <Override PartName="/word/comments.xml" ContentType="{COMMENTS_CONTENT_TYPE}"/>"#
    );
    ct_xml
        .rfind("</Types>")
        .map_or_else(default_content_types_xml, |close_pos| {
            let mut out = String::with_capacity(ct_xml.len() + override_tag.len() + 2);
            out.push_str(&ct_xml[..close_pos]);
            out.push_str(&override_tag);
            out.push('\n');
            out.push_str(&ct_xml[close_pos..]);
            out
        })
}

fn default_content_types_xml() -> String {
    format!(
        concat!(
            r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>"#,
            "\n",
            r#"<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types">"#,
            "\n",
            r#"  <Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/>"#,
            "\n",
            r#"  <Default Extension="xml" ContentType="application/xml"/>"#,
            "\n",
            r#"  <Override PartName="/word/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/>"#,
            "\n",
            r#"  <Override PartName="/word/comments.xml" ContentType="{ct}"/>"#,
            "\n",
            "</Types>\n"
        ),
        ct = COMMENTS_CONTENT_TYPE
    )
}

fn ensure_comments_relationship(rels_xml: &str) -> String {
    if rels_xml.contains(COMMENTS_REL_TYPE) {
        return rels_xml.to_string();
    }
    let mut rid_num = 1u32;
    let mut rid = format!("rIdJurisComments{rid_num}");
    while rels_xml.contains(&rid) {
        rid_num = rid_num.saturating_add(1);
        rid = format!("rIdJurisComments{rid_num}");
    }
    let rel_tag =
        format!(r#"  <Relationship Id="{rid}" Type="{COMMENTS_REL_TYPE}" Target="comments.xml"/>"#);
    rels_xml
        .rfind("</Relationships>")
        .map_or_else(default_document_rels_xml, |close_pos| {
            let mut out = String::with_capacity(rels_xml.len() + rel_tag.len() + 2);
            out.push_str(&rels_xml[..close_pos]);
            out.push_str(&rel_tag);
            out.push('\n');
            out.push_str(&rels_xml[close_pos..]);
            out
        })
}

fn default_document_rels_xml() -> String {
    format!(
        concat!(
            r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>"#,
            "\n",
            r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">"#,
            "\n",
            r#"  <Relationship Id="rIdJurisComments1" Type="{rel}" Target="comments.xml"/>"#,
            "\n",
            "</Relationships>\n"
        ),
        rel = COMMENTS_REL_TYPE
    )
}

fn escape_xml_text(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            _ => out.push(ch),
        }
    }
    out
}

// ============================================================================
// Pure-Safe Rust ZIP Reader & Writer (IEEE CRC-32 + miniz_oxide Deflate)
// ============================================================================

fn read_all_zip_entries(data: &[u8], source_name: &str) -> Result<Vec<ZipEntry>, XmlIngestError> {
    let min_eocd = 22usize;
    if data.len() < min_eocd {
        return Err(XmlIngestError::Xml {
            source_name: source_name.to_string(),
            message: "file is too small to be a valid .docx ZIP archive".to_string(),
        });
    }
    let search_start = data.len().saturating_sub(65_557);
    let mut eocd_pos = None;
    for pos in (search_start..=data.len() - min_eocd).rev() {
        if data.get(pos..pos + 4) == Some(&[0x50, 0x4b, 0x05, 0x06]) {
            eocd_pos = Some(pos);
            break;
        }
    }
    let Some(eocd) = eocd_pos else {
        return Err(XmlIngestError::Xml {
            source_name: source_name.to_string(),
            message: "invalid .docx archive: missing ZIP end-of-central-directory record"
                .to_string(),
        });
    };

    let cd_size = read_u32_le(data, eocd + 12) as usize;
    let cd_offset = read_u32_le(data, eocd + 16) as usize;
    let cd_end = cd_offset.saturating_add(cd_size).min(data.len());
    let mut cursor = cd_offset;
    let mut entries = Vec::new();

    while cursor + 46 <= cd_end {
        if data.get(cursor..cursor + 4) != Some(&[0x50, 0x4b, 0x01, 0x02]) {
            break;
        }
        let method = read_u16_le(data, cursor + 10);
        let comp_size = read_u32_le(data, cursor + 20) as usize;
        let name_len = read_u16_le(data, cursor + 28) as usize;
        let extra_len = read_u16_le(data, cursor + 30) as usize;
        let comment_len = read_u16_le(data, cursor + 32) as usize;
        let local_offset = read_u32_le(data, cursor + 42) as usize;

        let name_start = cursor + 46;
        let name_end = name_start.saturating_add(name_len);
        let Some(name_bytes) = data.get(name_start..name_end) else {
            break;
        };
        let entry_name = String::from_utf8_lossy(name_bytes).into_owned();

        if data.get(local_offset..local_offset + 4) != Some(&[0x50, 0x4b, 0x03, 0x04])
            || local_offset + 30 > data.len()
        {
            return Err(XmlIngestError::Xml {
                source_name: source_name.to_string(),
                message: format!("corrupt ZIP local header for `{entry_name}`"),
            });
        }
        let l_name_len = read_u16_le(data, local_offset + 26) as usize;
        let l_extra_len = read_u16_le(data, local_offset + 28) as usize;
        let payload_start = local_offset
            .saturating_add(30)
            .saturating_add(l_name_len)
            .saturating_add(l_extra_len);
        let payload_end = payload_start.saturating_add(comp_size);
        let Some(compressed) = data.get(payload_start..payload_end) else {
            return Err(XmlIngestError::Xml {
                source_name: source_name.to_string(),
                message: format!("truncated ZIP payload for `{entry_name}`"),
            });
        };
        let raw = match method {
            0 => compressed.to_vec(),
            8 => miniz_oxide::inflate::decompress_to_vec(compressed).map_err(|e| {
                XmlIngestError::Xml {
                    source_name: source_name.to_string(),
                    message: format!("failed to deflate `{entry_name}`: {e:?}"),
                }
            })?,
            other => {
                return Err(XmlIngestError::Xml {
                    source_name: source_name.to_string(),
                    message: format!(
                        "unsupported ZIP compression method {other} for `{entry_name}`"
                    ),
                });
            }
        };
        entries.push(ZipEntry {
            name: entry_name,
            data: raw,
        });

        cursor = name_end
            .saturating_add(extra_len)
            .saturating_add(comment_len);
    }

    Ok(entries)
}

fn write_zip_entries(entries: &[ZipEntry], source_name: &str) -> Result<Vec<u8>, XmlIngestError> {
    struct CdRecord {
        name: Vec<u8>,
        method: u16,
        crc: u32,
        comp_len: u32,
        uncomp_len: u32,
        local_offset: u32,
    }

    let mut out = Vec::with_capacity(entries.iter().map(|e| e.data.len() + 96).sum());
    let mut cd_records = Vec::with_capacity(entries.len());

    for entry in entries {
        let name_bytes = entry.name.as_bytes();
        let name_len = u16::try_from(name_bytes.len()).map_err(|_| XmlIngestError::Xml {
            source_name: source_name.to_string(),
            message: format!("ZIP entry name too long: `{}`", entry.name),
        })?;
        let uncomp_len = u32::try_from(entry.data.len()).map_err(|_| XmlIngestError::Xml {
            source_name: source_name.to_string(),
            message: format!("ZIP entry exceeds 4 GiB: `{}`", entry.name),
        })?;
        let local_offset = u32::try_from(out.len()).map_err(|_| XmlIngestError::Xml {
            source_name: source_name.to_string(),
            message: "output .docx archive exceeds 4 GiB ZIP32 limit".to_string(),
        })?;
        let crc = crc32_ieee(&entry.data);
        let deflated = miniz_oxide::deflate::compress_to_vec(&entry.data, 6);
        let (method, payload): (u16, &[u8]) = if deflated.len() < entry.data.len() {
            (8, &deflated)
        } else {
            (0, &entry.data)
        };
        let comp_len = u32::try_from(payload.len()).map_err(|_| XmlIngestError::Xml {
            source_name: source_name.to_string(),
            message: format!("compressed entry exceeds 4 GiB: `{}`", entry.name),
        })?;

        // Local file header
        out.extend_from_slice(&0x0403_4b50_u32.to_le_bytes());
        out.extend_from_slice(&20_u16.to_le_bytes()); // version needed (2.0)
        out.extend_from_slice(&0_u16.to_le_bytes()); // general purpose flags
        out.extend_from_slice(&method.to_le_bytes());
        out.extend_from_slice(&0_u16.to_le_bytes()); // mod time
        out.extend_from_slice(&0_u16.to_le_bytes()); // mod date
        out.extend_from_slice(&crc.to_le_bytes());
        out.extend_from_slice(&comp_len.to_le_bytes());
        out.extend_from_slice(&uncomp_len.to_le_bytes());
        out.extend_from_slice(&name_len.to_le_bytes());
        out.extend_from_slice(&0_u16.to_le_bytes()); // extra len
        out.extend_from_slice(name_bytes);
        out.extend_from_slice(payload);

        cd_records.push(CdRecord {
            name: name_bytes.to_vec(),
            method,
            crc,
            comp_len,
            uncomp_len,
            local_offset,
        });
    }

    let cd_offset = u32::try_from(out.len()).map_err(|_| XmlIngestError::Xml {
        source_name: source_name.to_string(),
        message: "output .docx archive exceeds 4 GiB ZIP32 limit".to_string(),
    })?;
    for rec in &cd_records {
        let name_len = u16::try_from(rec.name.len()).unwrap_or(0);
        out.extend_from_slice(&0x0201_4b50_u32.to_le_bytes());
        out.extend_from_slice(&20_u16.to_le_bytes()); // version made by
        out.extend_from_slice(&20_u16.to_le_bytes()); // version needed
        out.extend_from_slice(&0_u16.to_le_bytes()); // flags
        out.extend_from_slice(&rec.method.to_le_bytes());
        out.extend_from_slice(&0_u16.to_le_bytes()); // time
        out.extend_from_slice(&0_u16.to_le_bytes()); // date
        out.extend_from_slice(&rec.crc.to_le_bytes());
        out.extend_from_slice(&rec.comp_len.to_le_bytes());
        out.extend_from_slice(&rec.uncomp_len.to_le_bytes());
        out.extend_from_slice(&name_len.to_le_bytes());
        out.extend_from_slice(&0_u16.to_le_bytes()); // extra len
        out.extend_from_slice(&0_u16.to_le_bytes()); // comment len
        out.extend_from_slice(&0_u16.to_le_bytes()); // disk number
        out.extend_from_slice(&0_u16.to_le_bytes()); // internal attrs
        out.extend_from_slice(&0_u32.to_le_bytes()); // external attrs
        out.extend_from_slice(&rec.local_offset.to_le_bytes());
        out.extend_from_slice(&rec.name);
    }

    let cd_end = u32::try_from(out.len()).map_err(|_| XmlIngestError::Xml {
        source_name: source_name.to_string(),
        message: "output .docx central directory exceeds 4 GiB".to_string(),
    })?;
    let cd_size = cd_end.saturating_sub(cd_offset);
    let count = u16::try_from(cd_records.len()).map_err(|_| XmlIngestError::Xml {
        source_name: source_name.to_string(),
        message: "too many entries in .docx archive".to_string(),
    })?;

    // End of Central Directory record
    out.extend_from_slice(&0x0605_4b50_u32.to_le_bytes());
    out.extend_from_slice(&0_u16.to_le_bytes()); // disk num
    out.extend_from_slice(&0_u16.to_le_bytes()); // cd disk
    out.extend_from_slice(&count.to_le_bytes());
    out.extend_from_slice(&count.to_le_bytes());
    out.extend_from_slice(&cd_size.to_le_bytes());
    out.extend_from_slice(&cd_offset.to_le_bytes());
    out.extend_from_slice(&0_u16.to_le_bytes()); // comment len

    Ok(out)
}

fn crc32_ieee(bytes: &[u8]) -> u32 {
    let mut crc = 0xFFFF_FFFF_u32;
    for &b in bytes {
        crc ^= u32::from(b);
        for _ in 0..8 {
            if (crc & 1) != 0 {
                crc = (crc >> 1) ^ 0xEDB8_8320;
            } else {
                crc >>= 1;
            }
        }
    }
    !crc
}

fn read_u16_le(data: &[u8], offset: usize) -> u16 {
    let b0 = data.get(offset).copied().unwrap_or(0);
    let b1 = data.get(offset + 1).copied().unwrap_or(0);
    u16::from_le_bytes([b0, b1])
}

fn read_u32_le(data: &[u8], offset: usize) -> u32 {
    let b0 = data.get(offset).copied().unwrap_or(0);
    let b1 = data.get(offset + 1).copied().unwrap_or(0);
    let b2 = data.get(offset + 2).copied().unwrap_or(0);
    let b3 = data.get(offset + 3).copied().unwrap_or(0);
    u32::from_le_bytes([b0, b1, b2, b3])
}
