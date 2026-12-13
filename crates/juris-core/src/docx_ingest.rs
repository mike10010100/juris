//! Pure-safe Rust Microsoft Word (`.docx` / OOXML) legislative and contract draft ingester.
//!
//! Extracts `word/document.xml` from an uncompressed or Deflate-compressed `.docx` ZIP container
//! using `miniz_oxide` (zero `unsafe` code, compatible with both native CLI and WebAssembly),
//! parses paragraph outline hierarchy (`SEC. 101.`, `Section 1.`, `(a)`, `(1)`, `(A)`, `(i)`),
//! extracts explicit U.S.C./CFR and relative internal citations, and yields a [`StatutoryCorpus`]
//! ready for `juris lint` and `juris ingest`.

use crate::xml_ingest::{
    CrossRef, CrossRefKind, ProvisionNode, ProvisionStatus, StatutoryCorpus, SubdivisionKind,
    XmlIngestError, XmlSchemaKind,
};
use quick_xml::Reader;
use quick_xml::events::Event;
use std::collections::BTreeMap;
use std::path::Path;

#[derive(Debug, Clone)]
pub(crate) struct IndexedParagraph {
    pub(crate) xml_index: usize,
    pub(crate) text: String,
}

/// Parse a Microsoft Word `.docx` file from disk into a [`StatutoryCorpus`].
pub fn parse_docx_file(path: &Path) -> Result<StatutoryCorpus, XmlIngestError> {
    let bytes = std::fs::read(path).map_err(|source| XmlIngestError::Io {
        path: path.display().to_string(),
        source,
    })?;
    let source_name = path
        .file_name()
        .and_then(|n| n.to_str())
        .map_or_else(|| path.display().to_string(), ToString::to_string);
    parse_docx_bytes(&bytes, &source_name)
}

/// Parse a Microsoft Word `.docx` archive from in-memory bytes (works natively and in WASM).
pub fn parse_docx_bytes(
    bytes: &[u8],
    source_name: &str,
) -> Result<StatutoryCorpus, XmlIngestError> {
    let doc_xml = extract_zip_entry(bytes, "word/document.xml", source_name)?;
    let paragraphs = extract_word_paragraphs_indexed(&doc_xml, source_name)?;
    Ok(build_corpus_with_para_map(&paragraphs, source_name).0)
}

/// Extract a named file (e.g., `"word/document.xml"`) from a standard ZIP archive using
/// pure-safe Rust ZIP Central Directory / Local File Header parsing + `miniz_oxide` Deflate.
fn extract_zip_entry(
    data: &[u8],
    target_name: &str,
    source_name: &str,
) -> Result<String, XmlIngestError> {
    // Locate End of Central Directory (EOCD) signature 0x06054b50 from the tail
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
        let entry_name = String::from_utf8_lossy(name_bytes);

        if entry_name == target_name {
            if data.get(local_offset..local_offset + 4) != Some(&[0x50, 0x4b, 0x03, 0x04])
                || local_offset + 30 > data.len()
            {
                return Err(XmlIngestError::Xml {
                    source_name: source_name.to_string(),
                    message: format!("corrupt ZIP local header for `{target_name}`"),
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
                    message: format!("truncated ZIP payload for `{target_name}`"),
                });
            };
            let raw = match method {
                0 => compressed.to_vec(),
                8 => miniz_oxide::inflate::decompress_to_vec(compressed).map_err(|e| {
                    XmlIngestError::Xml {
                        source_name: source_name.to_string(),
                        message: format!("failed to deflate `{target_name}`: {e:?}"),
                    }
                })?,
                other => {
                    return Err(XmlIngestError::Xml {
                        source_name: source_name.to_string(),
                        message: format!(
                            "unsupported ZIP compression method {other} for `{target_name}` (expected Stored or Deflate)"
                        ),
                    });
                }
            };
            return String::from_utf8(raw).map_err(|e| XmlIngestError::Xml {
                source_name: source_name.to_string(),
                message: format!("non-UTF-8 `{target_name}` in .docx: {e}"),
            });
        }

        cursor = name_end
            .saturating_add(extra_len)
            .saturating_add(comment_len);
    }

    Err(XmlIngestError::Xml {
        source_name: source_name.to_string(),
        message: format!("archive does not contain `{target_name}`"),
    })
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

pub(crate) fn extract_word_paragraphs_indexed(
    xml: &str,
    source_name: &str,
) -> Result<Vec<IndexedParagraph>, XmlIngestError> {
    let mut reader = Reader::from_str(xml);
    reader.config_mut().trim_text(false);
    let mut buf = Vec::with_capacity(4096);
    let mut paragraphs = Vec::new();
    let mut current = String::new();
    let mut para_depth = 0usize;
    let mut next_xml_index = 0usize;
    let mut active_xml_index = 0usize;
    let mut in_text = false;

    loop {
        match reader.read_event_into(&mut buf) {
            Ok(Event::Start(e)) => {
                let qname = e.name();
                let local = local_name(qname.as_ref());
                if local == "p" {
                    if para_depth == 0 {
                        active_xml_index = next_xml_index;
                        next_xml_index += 1;
                        current.clear();
                    }
                    para_depth += 1;
                } else if para_depth > 0 && local == "t" {
                    in_text = true;
                }
            }
            Ok(Event::Empty(e)) => {
                let qname = e.name();
                let local = local_name(qname.as_ref());
                if para_depth > 0 && (local == "tab" || local == "br") {
                    current.push(' ');
                }
            }
            Ok(Event::Text(t)) => {
                if para_depth > 0 && in_text {
                    let raw: &str = t.as_ref();
                    let text = quick_xml::escape::unescape(raw)
                        .map_or_else(|_| raw.to_string(), std::borrow::Cow::into_owned);
                    current.push_str(&text);
                }
            }
            Ok(Event::End(e)) => {
                let qname = e.name();
                let local = local_name(qname.as_ref());
                if local == "t" {
                    in_text = false;
                } else if local == "p" && para_depth > 0 {
                    para_depth -= 1;
                    if para_depth == 0 {
                        let cleaned: String =
                            current.split_whitespace().collect::<Vec<_>>().join(" ");
                        if !cleaned.is_empty() {
                            paragraphs.push(IndexedParagraph {
                                xml_index: active_xml_index,
                                text: cleaned,
                            });
                        }
                        current.clear();
                    }
                }
            }
            Ok(Event::Eof) => break,
            Err(e) => {
                return Err(XmlIngestError::Xml {
                    source_name: source_name.to_string(),
                    message: e.to_string(),
                });
            }
            _ => {}
        }
        buf.clear();
    }
    Ok(paragraphs)
}

fn local_name(raw: &str) -> &str {
    raw.rsplit_once(':').map_or(raw, |(_, tail)| tail)
}

pub(crate) fn build_corpus_with_para_map(
    paragraphs: &[IndexedParagraph],
    source_name: &str,
) -> (StatutoryCorpus, BTreeMap<String, usize>) {
    let slug: String = source_name
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() {
                c.to_ascii_lowercase()
            } else {
                '_'
            }
        })
        .collect();
    let root_scope = format!("/us/docx/{slug}");
    let mut corpus = StatutoryCorpus::new(source_name, XmlSchemaKind::Docx);
    corpus.source_files.push(source_name.to_string());
    corpus.loaded_scopes.insert(root_scope.clone());
    let mut para_map: BTreeMap<String, usize> = BTreeMap::new();

    let mut cur_sec: Option<String> = None;
    let mut cur_subsec: Option<String> = None;
    let mut cur_para: Option<String> = None;
    let mut cur_subpara: Option<String> = None;
    let mut last_id: Option<String> = None;

    for ip in paragraphs {
        let para = &ip.text;
        let xml_idx = ip.xml_index;
        if let Some((sec_num, heading, body)) = parse_section_heading(para) {
            let id = format!("{root_scope}/s{sec_num}");
            let mut node = ProvisionNode {
                id: id.clone(),
                parent_id: None,
                kind: SubdivisionKind::Section,
                num: sec_num.clone(),
                heading,
                status: ProvisionStatus::InForce,
                text: body.clone(),
                continuation_text: String::new(),
                children: Vec::new(),
                child_designations: Vec::new(),
                cross_refs: Vec::new(),
                quoted_insertions: Vec::new(),
                source_file: source_name.to_string(),
            };
            extract_docx_refs(&id, &body, &mut node.cross_refs);
            if corpus.provisions.contains_key(&id) {
                corpus
                    .duplicate_ids
                    .push((String::new(), id.clone(), sec_num));
                para_map.insert(format!("dup:{id}"), xml_idx);
            } else {
                corpus.section_order.push(id.clone());
                corpus.provisions.insert(id.clone(), node);
                para_map.insert(id.clone(), xml_idx);
            }
            cur_sec = Some(id.clone());
            cur_subsec = None;
            cur_para = None;
            cur_subpara = None;
            last_id = Some(id);
            continue;
        }

        if let Some((kind, num, rest)) = parse_leading_subdivision(para) {
            let parent_id = match kind {
                SubdivisionKind::Paragraph => cur_subsec.clone().or_else(|| cur_sec.clone()),
                SubdivisionKind::Subparagraph => cur_para
                    .clone()
                    .or_else(|| cur_subsec.clone())
                    .or_else(|| cur_sec.clone()),
                SubdivisionKind::Clause => cur_subpara
                    .clone()
                    .or_else(|| cur_para.clone())
                    .or_else(|| cur_subsec.clone())
                    .or_else(|| cur_sec.clone()),
                _ => cur_sec.clone(),
            };
            if let Some(pid) = parent_id {
                let id = format!("{pid}/{num}");
                let mut node = ProvisionNode {
                    id: id.clone(),
                    parent_id: Some(pid.clone()),
                    kind,
                    num: num.clone(),
                    heading: None,
                    status: ProvisionStatus::InForce,
                    text: rest.clone(),
                    continuation_text: String::new(),
                    children: Vec::new(),
                    child_designations: Vec::new(),
                    cross_refs: Vec::new(),
                    quoted_insertions: Vec::new(),
                    source_file: source_name.to_string(),
                };
                extract_docx_refs(&id, &rest, &mut node.cross_refs);
                if let Some(parent) = corpus.provisions.get_mut(&pid) {
                    if !parent.children.contains(&id) {
                        parent.children.push(id.clone());
                    }
                    parent
                        .child_designations
                        .push((kind, num.clone(), id.clone()));
                }
                if corpus.provisions.contains_key(&id) {
                    corpus.duplicate_ids.push((pid, id.clone(), num));
                    para_map.insert(format!("dup:{id}"), xml_idx);
                } else {
                    corpus.provisions.insert(id.clone(), node);
                    para_map.insert(id.clone(), xml_idx);
                }
                match kind {
                    SubdivisionKind::Subsection => {
                        cur_subsec = Some(id.clone());
                        cur_para = None;
                        cur_subpara = None;
                    }
                    SubdivisionKind::Paragraph => {
                        cur_para = Some(id.clone());
                        cur_subpara = None;
                    }
                    SubdivisionKind::Subparagraph => {
                        cur_subpara = Some(id.clone());
                    }
                    _ => {}
                }
                last_id = Some(id);
                continue;
            }
        }

        // Otherwise append prose to the current active node (or create implicit Section 1)
        if let Some(active) = last_id.clone() {
            if let Some(node) = corpus.provisions.get_mut(&active) {
                if !node.text.is_empty() {
                    node.text.push(' ');
                }
                node.text.push_str(para);
                extract_docx_refs(&active, para, &mut node.cross_refs);
            }
        } else {
            let id = format!("{root_scope}/s1");
            let mut node = ProvisionNode {
                id: id.clone(),
                parent_id: None,
                kind: SubdivisionKind::Section,
                num: "1".to_string(),
                heading: None,
                status: ProvisionStatus::InForce,
                text: para.clone(),
                continuation_text: String::new(),
                children: Vec::new(),
                child_designations: Vec::new(),
                cross_refs: Vec::new(),
                quoted_insertions: Vec::new(),
                source_file: source_name.to_string(),
            };
            extract_docx_refs(&id, para, &mut node.cross_refs);
            corpus.section_order.push(id.clone());
            corpus.provisions.insert(id.clone(), node);
            para_map.insert(id.clone(), xml_idx);
            cur_sec = Some(id.clone());
            last_id = Some(id);
        }
    }

    (corpus, para_map)
}

fn parse_section_heading(line: &str) -> Option<(String, Option<String>, String)> {
    let trimmed = line.trim();
    let rest = trimmed
        .strip_prefix("SEC. ")
        .or_else(|| trimmed.strip_prefix("Sec. "))
        .or_else(|| trimmed.strip_prefix("SECTION "))
        .or_else(|| trimmed.strip_prefix("Section "))
        .or_else(|| trimmed.strip_prefix("§ "))
        .or_else(|| trimmed.strip_prefix('§'))?;
    let rest = rest.trim_start();
    let num_len = rest
        .bytes()
        .take_while(|b| b.is_ascii_alphanumeric() || *b == b'-')
        .count();
    if num_len == 0 {
        return None;
    }
    let num = rest[..num_len].to_string();
    let after = rest[num_len..]
        .trim_start_matches(['.', ':', '—', '-', ' '])
        .trim();
    if after.is_empty() {
        return Some((num, None, String::new()));
    }
    if let Some((head, body)) = after.split_once(". ")
        && head.len() <= 120
    {
        return Some((num, Some(head.to_string()), body.trim().to_string()));
    }
    Some((num, None, after.to_string()))
}

fn parse_leading_subdivision(line: &str) -> Option<(SubdivisionKind, String, String)> {
    let trimmed = line.trim_start();
    let after_open = trimmed.strip_prefix('(')?;
    let close = after_open.find(')')?;
    let token = after_open[..close].trim();
    if token.is_empty() || token.len() > 5 || !token.bytes().all(|b| b.is_ascii_alphanumeric()) {
        return None;
    }
    let rest = after_open[close + 1..].trim_start().to_string();
    let kind = if token.bytes().all(|b| b.is_ascii_digit()) {
        SubdivisionKind::Paragraph
    } else if matches!(
        token,
        "i" | "ii" | "iii" | "iv" | "v" | "vi" | "vii" | "viii" | "ix" | "x"
    ) {
        SubdivisionKind::Clause
    } else if token.bytes().all(|b| b.is_ascii_uppercase()) {
        SubdivisionKind::Subparagraph
    } else if token.bytes().all(|b| b.is_ascii_lowercase()) {
        SubdivisionKind::Subsection
    } else {
        return None;
    };
    Some((kind, token.to_string(), rest))
}

fn extract_docx_refs(site_id: &str, text: &str, out: &mut Vec<CrossRef>) {
    // 1. Explicit U.S.C. citations (e.g., `42 U.S.C. 423(c)(2)` or `22 U.S.C. § 3902(3)`)
    let bytes = text.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        if let Some(rel) = text[i..].find("U.S.C.") {
            let pos = i + rel;
            let before = text[..pos].trim_end();
            let title_raw = before
                .rsplit_once(char::is_whitespace)
                .map_or(before, |(_, w)| w);
            let title_clean = title_raw.trim_matches(|c: char| !c.is_ascii_alphanumeric());
            if let Some(title_key) = crate::lint::canonical_usc_title_key(title_clean) {
                let after = text[pos + "U.S.C.".len()..]
                    .trim_start()
                    .trim_start_matches('§')
                    .trim_start();
                let sec_len = after
                    .bytes()
                    .take_while(|b| b.is_ascii_alphanumeric() || *b == b'-')
                    .count();
                if sec_len > 0 {
                    let sec = &after[..sec_len];
                    let mut uri = format!("/us/usc/t{title_key}/s{sec}");
                    let mut cursor = &after[sec_len..];
                    while let Some(a) = cursor.strip_prefix('(') {
                        let Some(c) = a.find(')') else { break };
                        let seg = a[..c].trim();
                        if seg.is_empty()
                            || seg.len() > 6
                            || !seg.bytes().all(|b| b.is_ascii_alphanumeric())
                        {
                            break;
                        }
                        uri.push('/');
                        uri.push_str(seg);
                        cursor = &a[c + 1..];
                    }
                    let display = format!("{title_key} U.S.C. {sec}");
                    out.push(CrossRef {
                        raw_href: uri.clone(),
                        target_id: uri,
                        display_text: display,
                        kind: CrossRefKind::ExplicitHref,
                    });
                }
            }
            i = pos + "U.S.C.".len();
        } else {
            break;
        }
    }

    // 2. Relative internal citations (`subparagraph (A)`, `paragraph (2)`, `subsection (b)`)
    let lower = text.to_ascii_lowercase();
    for (kw, depth_from_sec) in [
        ("subsection (", 1usize),
        ("paragraph (", 2usize),
        ("subparagraph (", 3usize),
    ] {
        let mut cur = 0usize;
        while let Some(rel) = lower[cur..].find(kw) {
            let start = cur + rel + kw.len();
            if let Some(close) = lower[start..].find(')') {
                let desig = text[start..start + close].trim();
                if !desig.is_empty()
                    && desig.len() <= 6
                    && desig.bytes().all(|b| b.is_ascii_alphanumeric())
                {
                    let segs: Vec<&str> = site_id.split('/').collect();
                    // `/us/docx/<slug>/s<N>/...` -> section prefix is first 5 segments (index 0..5)
                    if segs.len() >= 5 {
                        let parent_depth = (4 + depth_from_sec).min(segs.len());
                        let base_prefix = segs[..parent_depth].join("/");
                        let target_id = format!("{base_prefix}/{desig}");
                        let display = format!("{} ({desig})", kw.trim_end_matches(" ("));
                        out.push(CrossRef {
                            raw_href: display.clone(),
                            target_id,
                            display_text: display,
                            kind: CrossRefKind::RelativeInternal,
                        });
                    }
                }
            }
            cur = start;
        }
    }
}
