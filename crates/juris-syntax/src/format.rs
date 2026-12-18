use crate::{SyntaxError, parse_source};

const INDENT_WIDTH: usize = 4;
const HANGING_WIDTH: usize = 2;

const HEADER_CONTINUATION_KEYWORDS: &[&str] = &[
    "effective",
    "enacted",
    "sunset",
    "overrides",
    "amends",
    "follows",
    "delegated_by",
    "by",
    "grandfather_if",
    "priority",
    "max_iters",
    "tolerance",
    "court",
    "decided",
    "cite",
    "interprets",
    "overrules",
    "distinguishes",
    "abrogated_by",
    "adjudicator",
    "returns",
    "factors",
    "where",
];

const DEONTIC_CONTINUATION_KEYWORDS: &[&str] = &[
    "bearer",
    "beneficiary",
    "must",
    "must_not",
    "may",
    "delegates",
    "may_enact",
    "immune_from",
    "rollover",
    "when",
    "on_breach",
];

/// Canonically format a `.law` or literate `.law.md` source file while preserving all
/// `//` and `/* ... */` comments and leaving Markdown prose byte-for-byte intact.
///
/// Validates both input and formatted output via [`parse_source`] so formatting can never
/// silently corrupt valid syntax.
pub fn format_source(source: &str, filename: &str) -> Result<String, SyntaxError> {
    // 1. Refuse to reformat syntactically invalid source
    let _ = parse_source(source, filename)?;

    let is_literate = std::path::Path::new(filename)
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("md"));

    let formatted = if is_literate {
        format_literate_markdown(source)
    } else {
        format_juris_block(source)
    };

    // 2. Safety invariant: formatted output must remain 100% syntactically valid
    let _ = parse_source(&formatted, filename)?;
    Ok(formatted)
}

fn format_literate_markdown(markdown: &str) -> String {
    let mut out = String::with_capacity(markdown.len());
    let mut in_fence = false;
    let mut fence_is_juris = false;
    let mut fence_buf = String::new();

    for raw_line in markdown.split_inclusive('\n') {
        let line = raw_line.trim_end_matches(&['\r', '\n'][..]);
        let trimmed = line.trim();

        if !in_fence {
            out.push_str(raw_line);
            if let Some(rest) = trimmed.strip_prefix("```") {
                let lang = rest.trim().to_ascii_lowercase();
                in_fence = true;
                fence_is_juris = lang == "juris" || lang == "law";
                fence_buf.clear();
            }
        } else if trimmed.starts_with("```") {
            if fence_is_juris {
                let formatted_block = format_juris_block(&fence_buf);
                out.push_str(&formatted_block);
            } else {
                out.push_str(&fence_buf);
            }
            out.push_str(raw_line);
            in_fence = false;
            fence_is_juris = false;
            fence_buf.clear();
        } else {
            fence_buf.push_str(raw_line);
        }
    }

    if in_fence {
        out.push_str(&fence_buf);
    }
    out
}

fn format_juris_block(code: &str) -> String {
    let mut lines: Vec<String> = Vec::new();
    let mut brace_depth: usize = 0;
    let mut paren_depth: usize = 0;
    let mut bracket_depth: usize = 0;
    let mut in_block_comment = false;
    let mut prev_blank = true; // suppresses leading blank lines
    let mut prev_ended_with_cont = false;
    let mut in_deontic_clause = false;

    for raw in code.lines() {
        let trimmed = raw.trim();
        if trimmed.is_empty() {
            if !prev_blank {
                lines.push(String::new());
                prev_blank = true;
            }
            in_deontic_clause = false;
            prev_ended_with_cont = false;
            continue;
        }
        prev_blank = false;

        if in_block_comment {
            let indent = " ".repeat(brace_depth * INDENT_WIDTH);
            lines.push(format!("{indent}{trimmed}"));
            if trimmed.contains("*/") {
                in_block_comment = false;
            }
            continue;
        }

        // Pure comment line: keep text untouched, align to active indentation
        if trimmed.starts_with("//") {
            let extra = if paren_depth > 0 || bracket_depth > 0 {
                INDENT_WIDTH
            } else {
                0
            };
            let indent = " ".repeat(brace_depth * INDENT_WIDTH + extra);
            lines.push(format!("{indent}{trimmed}"));
            continue;
        }
        if trimmed.starts_with("/*") {
            let indent = " ".repeat(brace_depth * INDENT_WIDTH);
            lines.push(format!("{indent}{trimmed}"));
            if !trimmed.contains("*/") {
                in_block_comment = true;
            }
            continue;
        }

        let (code_part, trailing_comment) = split_code_and_line_comment(trimmed);
        let normalized_code = normalize_code_spacing(code_part.trim());

        let (leading_close_braces, leading_close_parens, leading_close_brackets) =
            count_leading_closers(&normalized_code);

        let effective_brace = brace_depth.saturating_sub(leading_close_braces);
        let effective_paren = paren_depth.saturating_sub(leading_close_parens);
        let effective_bracket = bracket_depth.saturating_sub(leading_close_brackets);

        let first_word = normalized_code
            .split(|c: char| !c.is_ascii_alphanumeric() && c != '_')
            .next()
            .unwrap_or("");

        let is_header_cont = effective_brace == 0
            && effective_paren == 0
            && HEADER_CONTINUATION_KEYWORDS.contains(&first_word);
        let is_expr_header_cont = effective_brace > 0
            && effective_paren == 0
            && matches!(first_word, "adjudicator" | "returns" | "factors");
        let is_deontic_cont = in_deontic_clause
            && effective_brace > 0
            && DEONTIC_CONTINUATION_KEYWORDS.contains(&first_word);
        let is_logical_cont = normalized_code.starts_with("&&")
            || normalized_code.starts_with("||")
            || normalized_code.starts_with("when ")
            || normalized_code.starts_with("else ")
                && !normalized_code.starts_with("else {")
                && !normalized_code.starts_with("else if")
            || (prev_ended_with_cont
                && !normalized_code.starts_with('}')
                && !normalized_code.starts_with('{')
                && !normalized_code.starts_with(')')
                && !normalized_code.starts_with(']'));

        let extra_indent = if is_header_cont {
            HANGING_WIDTH
        } else if is_expr_header_cont || is_deontic_cont || is_logical_cont {
            INDENT_WIDTH
        } else {
            0
        };
        let nesting_indent = if effective_paren > 0 || effective_bracket > 0 {
            INDENT_WIDTH
        } else {
            0
        };

        let total_indent = effective_brace * INDENT_WIDTH + nesting_indent + extra_indent;
        let indent_str = " ".repeat(total_indent);

        if let Some(comment) = trailing_comment {
            if normalized_code.is_empty() {
                lines.push(format!("{indent_str}{comment}"));
            } else {
                lines.push(format!("{indent_str}{normalized_code} {comment}"));
            }
        } else {
            lines.push(format!("{indent_str}{normalized_code}"));
        }

        // Update block & grouping depths from the normalized code portion
        let delta = scan_delimiters(&normalized_code);
        brace_depth = apply_delta(brace_depth, delta.brace_open, delta.brace_close);
        paren_depth = apply_delta(paren_depth, delta.paren_open, delta.paren_close);
        bracket_depth = apply_delta(bracket_depth, delta.bracket_open, delta.bracket_close);

        if matches!(
            first_word,
            "obligation" | "prohibition" | "permission" | "power" | "immunity"
        ) {
            in_deontic_clause = true;
        } else if normalized_code.ends_with(';') || normalized_code.ends_with('}') {
            in_deontic_clause = false;
        }

        prev_ended_with_cont = normalized_code.ends_with('+')
            || normalized_code.ends_with('-')
            || normalized_code.ends_with('*')
            || normalized_code.ends_with('/')
            || normalized_code.ends_with("&&")
            || normalized_code.ends_with("||")
            || normalized_code.ends_with("==");
    }

    // Trim trailing blank lines and guarantee a single trailing newline
    while lines.last().is_some_and(String::is_empty) {
        lines.pop();
    }
    if lines.is_empty() {
        String::new()
    } else {
        let mut out = lines.join("\n");
        out.push('\n');
        out
    }
}

fn split_code_and_line_comment(line: &str) -> (&str, Option<&str>) {
    let bytes = line.as_bytes();
    let mut in_str = false;
    let mut escaped = false;
    let mut i = 0;
    while i < bytes.len() {
        let b = bytes[i];
        if in_str {
            if escaped {
                escaped = false;
            } else if b == b'\\' {
                escaped = true;
            } else if b == b'"' {
                in_str = false;
            }
        } else if b == b'"' {
            in_str = true;
        } else if b == b'/' && i + 1 < bytes.len() && bytes[i + 1] == b'/' {
            return (&line[..i], Some(line[i..].trim()));
        }
        i += 1;
    }
    (line, None)
}

#[derive(Default)]
struct DelimCounts {
    brace_open: usize,
    brace_close: usize,
    paren_open: usize,
    paren_close: usize,
    bracket_open: usize,
    bracket_close: usize,
}

fn scan_delimiters(code: &str) -> DelimCounts {
    let mut c = DelimCounts::default();
    let mut in_str = false;
    let mut escaped = false;
    for ch in code.chars() {
        if in_str {
            if escaped {
                escaped = false;
            } else if ch == '\\' {
                escaped = true;
            } else if ch == '"' {
                in_str = false;
            }
            continue;
        }
        match ch {
            '"' => in_str = true,
            '{' => c.brace_open += 1,
            '}' => c.brace_close += 1,
            '(' => c.paren_open += 1,
            ')' => c.paren_close += 1,
            '[' => c.bracket_open += 1,
            ']' => c.bracket_close += 1,
            _ => {}
        }
    }
    c
}

const fn apply_delta(current: usize, opens: usize, closes: usize) -> usize {
    current.saturating_add(opens).saturating_sub(closes)
}

fn count_leading_closers(code: &str) -> (usize, usize, usize) {
    let mut braces = 0usize;
    let mut parens = 0usize;
    let mut brackets = 0usize;
    for ch in code.chars() {
        match ch {
            '}' => braces += 1,
            ')' => parens += 1,
            ']' => brackets += 1,
            ' ' | '\t' => {}
            _ => break,
        }
    }
    (braces, parens, brackets)
}

/// Normalize intra-line whitespace in non-comment code while preserving string literals,
/// inline `/* ... */` comments, generic angle brackets (`Money<USD>`, `Map<K, V>`),
/// negative numbers (`-1`, `-$500.00`), and date literals (`2025-01-01`).
fn normalize_code_spacing(code: &str) -> String {
    if code.is_empty() {
        return String::new();
    }

    // Split into raw segments preserving string literals and `/* ... */` verbatim
    let mut out = String::with_capacity(code.len() + 8);
    let bytes = code.as_bytes();
    let mut i = 0;

    while i < bytes.len() {
        // String literal — copy verbatim
        if bytes[i] == b'"' {
            out.push('"');
            i += 1;
            let mut escaped = false;
            while i < bytes.len() {
                let ch = code[i..].chars().next().unwrap_or('"');
                out.push(ch);
                i += ch.len_utf8();
                if escaped {
                    escaped = false;
                } else if ch == '\\' {
                    escaped = true;
                } else if ch == '"' {
                    break;
                }
            }
            continue;
        }

        // Inline block comment `/* ... */` — copy verbatim
        if bytes[i] == b'/' && i + 1 < bytes.len() && bytes[i + 1] == b'*' {
            let start = i;
            i += 2;
            while i + 1 < bytes.len() && !(bytes[i] == b'*' && bytes[i + 1] == b'/') {
                i += 1;
            }
            if i + 1 < bytes.len() {
                i += 2;
            }
            out.push_str(&code[start..i]);
            continue;
        }

        // Collapse runs of horizontal whitespace to a single space
        if bytes[i].is_ascii_whitespace() {
            while i < bytes.len() && bytes[i].is_ascii_whitespace() {
                i += 1;
            }
            let next_byte = bytes.get(i).copied();
            let prev_char = out.chars().last();
            let suppress = matches!(next_byte, Some(b',' | b';' | b')' | b']'))
                || matches!(prev_char, Some('(' | '['));
            if !suppress && !out.is_empty() && !out.ends_with(' ') {
                out.push(' ');
            }
            continue;
        }

        // Comma: ensure no leading space and one trailing space (unless end-of-line or closer)
        if bytes[i] == b',' {
            while out.ends_with(' ') {
                out.pop();
            }
            out.push(',');
            i += 1;
            while i < bytes.len() && bytes[i].is_ascii_whitespace() {
                i += 1;
            }
            if let Some(&nb) = bytes.get(i)
                && !matches!(nb, b')' | b']' | b'}' | b'>')
            {
                out.push(' ');
            }
            continue;
        }

        // Semicolon: strip any space right before `;`
        if bytes[i] == b';' {
            while out.ends_with(' ') {
                out.pop();
            }
            out.push(';');
            i += 1;
            continue;
        }

        // `::` path separator: no spaces on either side
        if bytes[i] == b':' && i + 1 < bytes.len() && bytes[i + 1] == b':' {
            while out.ends_with(' ') {
                out.pop();
            }
            out.push_str("::");
            i += 2;
            while i < bytes.len() && bytes[i].is_ascii_whitespace() {
                i += 1;
            }
            continue;
        }

        // Single `:` (type annotation / struct field / clause label): no space before, one space after
        if bytes[i] == b':' {
            while out.ends_with(' ') {
                out.pop();
            }
            out.push(':');
            i += 1;
            while i < bytes.len() && bytes[i].is_ascii_whitespace() {
                i += 1;
            }
            if i < bytes.len() {
                out.push(' ');
            }
            continue;
        }

        // Multi-char operators: `->`, `=>`, `&&`, `||`, `==`, `!=`, `<=`, `>=`
        if i + 1 < bytes.len() {
            let pair = &code[i..i + 2];
            if matches!(pair, "->" | "=>" | "&&" | "||" | "==" | "!=" | "<=" | ">=") {
                if !out.is_empty() && !out.ends_with(' ') && !out.ends_with('(') {
                    out.push(' ');
                }
                out.push_str(pair);
                i += 2;
                while i < bytes.len() && bytes[i].is_ascii_whitespace() {
                    i += 1;
                }
                if i < bytes.len() {
                    out.push(' ');
                }
                continue;
            }
        }

        // Opening brace `{`: ensure a single space before `{` unless at line start or after `(`/`[`
        if bytes[i] == b'{' {
            if !out.is_empty() && !out.ends_with(' ') && !out.ends_with('(') && !out.ends_with('[')
            {
                out.push(' ');
            }
            out.push('{');
            i += 1;
            continue;
        }

        // Copy UTF-8 character verbatim
        let ch = code[i..].chars().next().unwrap_or(' ');
        out.push(ch);
        i += ch.len_utf8();
    }

    out.trim_end().to_string()
}
