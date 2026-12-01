use serde::{Deserialize, Serialize};

/// A code chunk extracted from a `.law.md` literate Markdown file,
/// preserving exact original line numbers and byte offsets along with
/// the enclosing heading citation path and preceding prose paragraph.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct LiterateChunk {
    /// Raw extracted `juris` source text from the fenced block.
    pub code: String,
    /// Starting byte offset of `code` in the original Markdown file.
    pub byte_offset: usize,
    /// 1-based starting line number of `code` in the original Markdown file.
    pub start_line: usize,
    /// Hierarchical citation built from enclosing Markdown headings.
    pub citation: Option<String>,
    /// Verbatim legal prose immediately preceding the code block.
    pub prose: Option<String>,
}

/// Extract fenced `juris` / `law` code blocks from literate Markdown source.
pub fn extract_literate_chunks(markdown: &str) -> Vec<LiterateChunk> {
    let mut chunks = Vec::new();
    let mut headings: Vec<(usize, String)> = Vec::new();
    let mut prose_buf: Vec<String> = Vec::new();

    let mut in_fence = false;
    let mut fence_is_juris = false;
    let mut fence_code = String::new();
    let mut fence_byte_offset = 0usize;
    let mut fence_start_line = 1usize;
    let mut fence_prose: Option<String> = None;

    let mut offset = 0usize;
    for (idx, raw_line) in markdown.split_inclusive('\n').enumerate() {
        let line_no = idx + 1;
        let line = raw_line.trim_end_matches(&['\r', '\n'][..]);
        let trimmed = line.trim();

        if !in_fence {
            if let Some(rest) = trimmed.strip_prefix("```") {
                let lang = rest.trim().to_ascii_lowercase();
                in_fence = true;
                fence_is_juris = lang == "juris" || lang == "law";
                fence_code.clear();
                fence_byte_offset = offset + raw_line.len();
                fence_start_line = line_no + 1;
                let joined_prose = prose_buf.join("\n").trim().to_string();
                fence_prose = if joined_prose.is_empty() {
                    None
                } else {
                    Some(joined_prose)
                };
            } else if trimmed.starts_with('#') {
                let level = trimmed.chars().take_while(|&c| c == '#').count();
                let title = trimmed[level..].trim().to_string();
                if level > 0 && !title.is_empty() {
                    headings.retain(|(lvl, _)| *lvl < level);
                    headings.push((level, title));
                    prose_buf.clear();
                }
            } else if trimmed.is_empty() {
                if !prose_buf.is_empty() {
                    prose_buf.push(String::new());
                }
            } else {
                prose_buf.push(trimmed.to_string());
            }
        } else if trimmed.starts_with("```") {
            if fence_is_juris {
                let citation = if headings.is_empty() {
                    None
                } else {
                    Some(
                        headings
                            .iter()
                            .map(|(_, h)| h.as_str())
                            .collect::<Vec<_>>()
                            .join(" > "),
                    )
                };
                chunks.push(LiterateChunk {
                    code: fence_code.clone(),
                    byte_offset: fence_byte_offset,
                    start_line: fence_start_line,
                    citation,
                    prose: fence_prose.take(),
                });
            }
            in_fence = false;
            fence_is_juris = false;
            fence_code.clear();
            prose_buf.clear();
        } else if fence_is_juris {
            fence_code.push_str(raw_line);
        }

        offset += raw_line.len();
    }

    chunks
}
