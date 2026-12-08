use serde::{Deserialize, Serialize};
use std::fmt::{self, Write as _};

/// Source span preserving exact file name, byte range, and 1-based line/column.
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
pub struct Span {
    /// Source filename or virtual buffer name.
    pub file: String,
    /// Inclusive start byte offset in the original source file.
    pub start: usize,
    /// Exclusive end byte offset in the original source file.
    pub end: usize,
    /// 1-based starting line number in the original source file.
    pub line: usize,
    /// 1-based starting column number in the original source file.
    pub col: usize,
}

/// Secondary source location attached to a multi-span diagnostic (e.g., pointing to a governing
/// `non_derogable` statutory floor, an original type definition, or an overruling court holding).
#[derive(Debug, Clone, PartialEq, Eq, Hash, Serialize, Deserialize)]
pub struct RelatedSpan {
    /// Explanation of why this secondary source location is relevant.
    pub label: String,
    /// Exact source span of the related declaration or clause.
    pub span: Span,
}

impl RelatedSpan {
    /// Construct a new [`RelatedSpan`].
    pub fn new(label: impl Into<String>, span: Span) -> Self {
        Self {
            label: label.into(),
            span,
        }
    }
}

impl Span {
    /// Construct a new [`Span`] with exact file, byte offsets, and 1-based line/column.
    pub fn new(file: impl Into<String>, start: usize, end: usize, line: usize, col: usize) -> Self {
        Self {
            file: file.into(),
            start,
            end,
            line,
            col,
        }
    }

    /// Merge two spans into the smallest enclosing span.
    #[must_use]
    pub fn merge(&self, other: &Self) -> Self {
        if self.start <= other.start {
            Self {
                file: self.file.clone(),
                start: self.start,
                end: self.end.max(other.end),
                line: self.line,
                col: self.col,
            }
        } else {
            Self {
                file: other.file.clone(),
                start: other.start,
                end: self.end.max(other.end),
                line: other.line,
                col: other.col,
            }
        }
    }

    /// Render a Rust-compiler-style source snippet pointing at this span.
    pub fn render_snippet(&self, source: &str, message: &str) -> String {
        self.render_labeled_snippet("error", '^', source, message)
    }

    /// Render a secondary cross-file diagnostic note snippet pointing at this span.
    pub fn render_note_snippet(&self, source: &str, label: &str) -> String {
        self.render_labeled_snippet("note", '-', source, label)
    }

    fn render_labeled_snippet(
        &self,
        level: &str,
        underline: char,
        source: &str,
        message: &str,
    ) -> String {
        let mut out = format!(
            "{level}: {message}\n  --> {}:{}:{}\n",
            self.file, self.line, self.col
        );
        if self.line == 0 {
            return out;
        }
        if let Some(line_str) = source.lines().nth(self.line - 1) {
            let line_num = self.line.to_string();
            let pad = " ".repeat(line_num.len());
            let caret_offset = self.col.saturating_sub(1);
            let width = self
                .end
                .saturating_sub(self.start)
                .max(1)
                .min(line_str.len().saturating_sub(caret_offset).max(1));
            let _ = writeln!(out, "{pad} |");
            let _ = writeln!(out, "{line_num} | {line_str}");
            let _ = writeln!(
                out,
                "{pad} | {}{}",
                " ".repeat(caret_offset),
                underline.to_string().repeat(width)
            );
        }
        out
    }
}

impl fmt::Display for Span {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{}:{}:{}", self.file, self.line, self.col)
    }
}
