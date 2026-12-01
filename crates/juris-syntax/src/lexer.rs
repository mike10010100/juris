use crate::span::Span;
use crate::token::{Token, TokenKind};
use thiserror::Error;

/// Error produced during lexical scanning.
#[derive(Debug, Error, Clone, PartialEq, Eq)]
#[error("lex error at {span}: {message}")]
pub struct LexError {
    /// Human-readable description of the lexical failure.
    pub message: String,
    /// Exact source span where scanning failed.
    pub span: Span,
}

/// Tokenize a `juris` source slice starting at `(base_offset, base_line)`.
pub fn lex(
    source: &str,
    file: &str,
    base_offset: usize,
    base_line: usize,
) -> Result<Vec<Token>, LexError> {
    let mut lexer = Lexer::new(source, file, base_offset, base_line);
    lexer.lex_all()
}

struct Lexer<'a> {
    src: &'a [u8],
    file: String,
    pos: usize,
    base_offset: usize,
    line: usize,
    col: usize,
}

impl<'a> Lexer<'a> {
    fn new(source: &'a str, file: &str, base_offset: usize, base_line: usize) -> Self {
        Self {
            src: source.as_bytes(),
            file: file.to_string(),
            pos: 0,
            base_offset,
            line: base_line,
            col: 1,
        }
    }

    fn peek(&self) -> Option<u8> {
        self.src.get(self.pos).copied()
    }

    fn peek_at(&self, offset: usize) -> Option<u8> {
        self.src.get(self.pos + offset).copied()
    }

    fn bump(&mut self) -> Option<u8> {
        let b = self.src.get(self.pos).copied()?;
        self.pos += 1;
        if b == b'\n' {
            self.line += 1;
            self.col = 1;
        } else {
            self.col += 1;
        }
        Some(b)
    }

    fn make_span(&self, start_pos: usize, start_line: usize, start_col: usize) -> Span {
        Span::new(
            self.file.clone(),
            self.base_offset + start_pos,
            self.base_offset + self.pos,
            start_line,
            start_col,
        )
    }

    fn skip_ws_and_comments(&mut self) -> Result<(), LexError> {
        loop {
            while let Some(b) = self.peek() {
                if b.is_ascii_whitespace() {
                    self.bump();
                } else {
                    break;
                }
            }
            if self.peek() == Some(b'/') && self.peek_at(1) == Some(b'/') {
                while let Some(b) = self.bump() {
                    if b == b'\n' {
                        break;
                    }
                }
                continue;
            }
            if self.peek() == Some(b'/') && self.peek_at(1) == Some(b'*') {
                let start_pos = self.pos;
                let start_line = self.line;
                let start_col = self.col;
                self.bump();
                self.bump();
                let mut depth = 1usize;
                while depth > 0 {
                    if self.peek() == Some(b'/') && self.peek_at(1) == Some(b'*') {
                        self.bump();
                        self.bump();
                        depth += 1;
                    } else if self.peek() == Some(b'*') && self.peek_at(1) == Some(b'/') {
                        self.bump();
                        self.bump();
                        depth -= 1;
                    } else if self.bump().is_none() {
                        return Err(LexError {
                            message: "unterminated block comment".to_string(),
                            span: self.make_span(start_pos, start_line, start_col),
                        });
                    }
                }
                continue;
            }
            break;
        }
        Ok(())
    }

    fn lex_all(&mut self) -> Result<Vec<Token>, LexError> {
        let mut tokens = Vec::new();
        loop {
            self.skip_ws_and_comments()?;
            let start_pos = self.pos;
            let start_line = self.line;
            let start_col = self.col;

            let Some(b) = self.peek() else {
                tokens.push(Token {
                    kind: TokenKind::Eof,
                    span: self.make_span(start_pos, start_line, start_col),
                });
                break;
            };

            let kind = match b {
                b'"' => self.lex_string(start_pos, start_line, start_col)?,
                b'$' => self.lex_money(start_pos, start_line, start_col)?,
                b'0'..=b'9' => self.lex_number_or_date(start_pos, start_line, start_col)?,
                c if c.is_ascii_alphabetic() || c == b'_' => self.lex_ident_or_keyword(),
                b'-' => {
                    self.bump();
                    if self.peek() == Some(b'>') {
                        self.bump();
                        TokenKind::Arrow
                    } else {
                        TokenKind::Minus
                    }
                }
                b'=' => {
                    self.bump();
                    if self.peek() == Some(b'>') {
                        self.bump();
                        TokenKind::FatArrow
                    } else if self.peek() == Some(b'=') {
                        self.bump();
                        TokenKind::EqEq
                    } else {
                        TokenKind::Eq
                    }
                }
                b'!' => {
                    self.bump();
                    if self.peek() == Some(b'=') {
                        self.bump();
                        TokenKind::BangEq
                    } else {
                        TokenKind::Bang
                    }
                }
                b'<' => {
                    self.bump();
                    if self.peek() == Some(b'=') {
                        self.bump();
                        TokenKind::LtEq
                    } else {
                        TokenKind::Lt
                    }
                }
                b'>' => {
                    self.bump();
                    if self.peek() == Some(b'=') {
                        self.bump();
                        TokenKind::GtEq
                    } else {
                        TokenKind::Gt
                    }
                }
                b'&' if self.peek_at(1) == Some(b'&') => {
                    self.bump();
                    self.bump();
                    TokenKind::AndAnd
                }
                b'|' => {
                    self.bump();
                    if self.peek() == Some(b'|') {
                        self.bump();
                        TokenKind::OrOr
                    } else {
                        TokenKind::Pipe
                    }
                }
                b':' => {
                    self.bump();
                    if self.peek() == Some(b':') {
                        self.bump();
                        TokenKind::ColonColon
                    } else {
                        TokenKind::Colon
                    }
                }
                b'.' => {
                    self.bump();
                    if self.peek() == Some(b'.') {
                        self.bump();
                        if self.peek() == Some(b'=') {
                            self.bump();
                            TokenKind::DotDotEq
                        } else {
                            TokenKind::DotDot
                        }
                    } else {
                        TokenKind::Dot
                    }
                }
                b'+' => {
                    self.bump();
                    TokenKind::Plus
                }
                b'*' => {
                    self.bump();
                    TokenKind::Star
                }
                b'/' => {
                    self.bump();
                    TokenKind::Slash
                }
                b';' => {
                    self.bump();
                    TokenKind::Semi
                }
                b',' => {
                    self.bump();
                    TokenKind::Comma
                }
                b'(' => {
                    self.bump();
                    TokenKind::LParen
                }
                b')' => {
                    self.bump();
                    TokenKind::RParen
                }
                b'{' => {
                    self.bump();
                    TokenKind::LBrace
                }
                b'}' => {
                    self.bump();
                    TokenKind::RBrace
                }
                b'[' => {
                    self.bump();
                    TokenKind::LBracket
                }
                b']' => {
                    self.bump();
                    TokenKind::RBracket
                }
                b'#' => {
                    self.bump();
                    TokenKind::Hash
                }
                other => {
                    self.bump();
                    return Err(LexError {
                        message: format!("unexpected character '{}'", other as char),
                        span: self.make_span(start_pos, start_line, start_col),
                    });
                }
            };

            tokens.push(Token {
                kind,
                span: self.make_span(start_pos, start_line, start_col),
            });
        }
        Ok(tokens)
    }

    fn lex_string(
        &mut self,
        start_pos: usize,
        start_line: usize,
        start_col: usize,
    ) -> Result<TokenKind, LexError> {
        self.bump(); // opening quote
        let mut s = String::new();
        loop {
            match self.bump() {
                Some(b'"') => return Ok(TokenKind::StringLit(s)),
                Some(b'\\') => match self.bump() {
                    Some(b'n') => s.push('\n'),
                    Some(b'r') => s.push('\r'),
                    Some(b't') => s.push('\t'),
                    Some(b'\\') => s.push('\\'),
                    Some(b'"') => s.push('"'),
                    Some(other) => {
                        return Err(LexError {
                            message: format!("invalid escape sequence '\\{}'", other as char),
                            span: self.make_span(start_pos, start_line, start_col),
                        });
                    }
                    None => {
                        return Err(LexError {
                            message: "unterminated string escape".to_string(),
                            span: self.make_span(start_pos, start_line, start_col),
                        });
                    }
                },
                Some(b) => {
                    // Handle UTF-8 bytes cleanly by reading directly from source slice
                    if b < 128 {
                        s.push(b as char);
                    } else {
                        let byte_start = self.pos - 1;
                        let rest =
                            std::str::from_utf8(&self.src[byte_start..]).map_err(|_| LexError {
                                message: "invalid UTF-8 in string literal".to_string(),
                                span: self.make_span(start_pos, start_line, start_col),
                            })?;
                        let Some(ch) = rest.chars().next() else {
                            return Err(LexError {
                                message: "unexpected end of UTF-8 character in string".to_string(),
                                span: self.make_span(start_pos, start_line, start_col),
                            });
                        };
                        for _ in 1..ch.len_utf8() {
                            self.bump();
                        }
                        s.push(ch);
                    }
                }
                None => {
                    return Err(LexError {
                        message: "unterminated string literal".to_string(),
                        span: self.make_span(start_pos, start_line, start_col),
                    });
                }
            }
        }
    }

    fn lex_money(
        &mut self,
        start_pos: usize,
        start_line: usize,
        start_col: usize,
    ) -> Result<TokenKind, LexError> {
        self.bump(); // '$'
        let mut buf = String::new();
        let mut saw_digit = false;
        while let Some(b) = self.peek() {
            if b.is_ascii_digit() {
                saw_digit = true;
                buf.push(b as char);
                self.bump();
            } else if b == b'_' {
                self.bump();
            } else {
                break;
            }
        }
        if !saw_digit {
            return Err(LexError {
                message: "expected digits after '$' in money literal".to_string(),
                span: self.make_span(start_pos, start_line, start_col),
            });
        }
        if self.peek() == Some(b'.') && self.peek_at(1).is_some_and(|c| c.is_ascii_digit()) {
            buf.push('.');
            self.bump();
            while let Some(b) = self.peek() {
                if b.is_ascii_digit() {
                    buf.push(b as char);
                    self.bump();
                } else if b == b'_' {
                    self.bump();
                } else {
                    break;
                }
            }
        }
        Ok(TokenKind::MoneyLit {
            currency: "USD".to_string(),
            amount: buf,
        })
    }

    fn looks_like_iso_date(&self) -> bool {
        // YYYY-MM-DD followed by non-alphanumeric/non-underscore
        if self.pos + 10 > self.src.len() {
            return false;
        }
        let s = &self.src[self.pos..self.pos + 10];
        let is_pattern = s[0..4].iter().all(u8::is_ascii_digit)
            && s[4] == b'-'
            && s[5..7].iter().all(u8::is_ascii_digit)
            && s[7] == b'-'
            && s[8..10].iter().all(u8::is_ascii_digit);
        if !is_pattern {
            return false;
        }
        self.src
            .get(self.pos + 10)
            .is_none_or(|c| !c.is_ascii_alphanumeric() && *c != b'_')
    }

    fn lex_number_or_date(
        &mut self,
        start_pos: usize,
        start_line: usize,
        start_col: usize,
    ) -> Result<TokenKind, LexError> {
        if self.looks_like_iso_date() {
            let mut raw = [0u8; 10];
            for slot in &mut raw {
                *slot = self.bump().ok_or_else(|| LexError {
                    message: "unexpected EOF while scanning ISO date".to_string(),
                    span: self.make_span(start_pos, start_line, start_col),
                })?;
            }
            let s = std::str::from_utf8(&raw).map_err(|_| LexError {
                message: "invalid UTF-8 in ISO date literal".to_string(),
                span: self.make_span(start_pos, start_line, start_col),
            })?;
            let year: i32 = s[0..4].parse().map_err(|_| LexError {
                message: format!("invalid year in ISO date '{s}'"),
                span: self.make_span(start_pos, start_line, start_col),
            })?;
            let month: u8 = s[5..7].parse().map_err(|_| LexError {
                message: format!("invalid month in ISO date '{s}'"),
                span: self.make_span(start_pos, start_line, start_col),
            })?;
            let day: u8 = s[8..10].parse().map_err(|_| LexError {
                message: format!("invalid day in ISO date '{s}'"),
                span: self.make_span(start_pos, start_line, start_col),
            })?;
            if !(1..=12).contains(&month) || !(1..=31).contains(&day) {
                return Err(LexError {
                    message: format!("invalid ISO date literal '{s}'"),
                    span: self.make_span(start_pos, start_line, start_col),
                });
            }
            return Ok(TokenKind::DateLit { year, month, day });
        }

        let mut buf = String::new();
        while let Some(b) = self.peek() {
            if b.is_ascii_digit() {
                buf.push(b as char);
                self.bump();
            } else if b == b'_' {
                self.bump();
            } else {
                break;
            }
        }

        let mut is_decimal = false;
        if self.peek() == Some(b'.') && self.peek_at(1).is_some_and(|c| c.is_ascii_digit()) {
            is_decimal = true;
            buf.push('.');
            self.bump();
            while let Some(b) = self.peek() {
                if b.is_ascii_digit() {
                    buf.push(b as char);
                    self.bump();
                } else if b == b'_' {
                    self.bump();
                } else {
                    break;
                }
            }
        }

        if self.peek() == Some(b'%') {
            self.bump();
            return Ok(TokenKind::PercentLit(buf));
        }

        if is_decimal {
            Ok(TokenKind::DecimalLit(buf))
        } else {
            let val: i128 = buf.parse().map_err(|_| LexError {
                message: format!("integer literal out of range: '{buf}'"),
                span: self.make_span(start_pos, start_line, start_col),
            })?;
            Ok(TokenKind::IntLit(val))
        }
    }

    fn lex_ident_or_keyword(&mut self) -> TokenKind {
        let mut s = String::new();
        while let Some(b) = self.peek() {
            if b.is_ascii_alphanumeric() || b == b'_' {
                s.push(b as char);
                self.bump();
            } else {
                break;
            }
        }
        TokenKind::keyword(&s).unwrap_or(TokenKind::Ident(s))
    }
}
