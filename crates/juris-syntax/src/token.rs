use crate::span::Span;
use serde::{Deserialize, Serialize};

/// A single lexical token paired with its exact source [`Span`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct Token {
    /// Lexical kind and payload of the token.
    pub kind: TokenKind,
    /// Exact source span where the token appeared.
    pub span: Span,
}

/// Lexical token kinds recognized by the `juris` lexer.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum TokenKind {
    /// Identifier token.
    Ident(String),
    /// Exact integer literal.
    IntLit(i128),
    /// Exact decimal stored as canonical decimal string (e.g., `"3.14"`).
    DecimalLit(String),
    /// Exact currency literal (e.g., `"$250_000.00"` -> currency `"USD"`, amount `"250000.00"`).
    MoneyLit {
        /// ISO currency code (defaults to `"USD"` for `$`).
        currency: String,
        /// Exact decimal string amount.
        amount: String,
    },
    /// Exact percentage literal (e.g., `"5%"` -> `"5"`, `"12.5%"` -> `"12.5"`).
    PercentLit(String),
    /// ISO 8601 calendar date literal `YYYY-MM-DD`.
    DateLit {
        /// Gregorian calendar year.
        year: i32,
        /// Calendar month (`1..=12`).
        month: u8,
        /// Calendar day of month (`1..=31`).
        day: u8,
    },
    /// UTF-8 string literal.
    StringLit(String),

    /// Keyword `import`.
    Import,
    /// Keyword `authority`.
    Authority,
    /// Keyword `non_derogable`.
    NonDerogable,
    /// Keyword `domain`.
    Domain,
    /// Keyword `struct`.
    Struct,
    /// Keyword `enum`.
    Enum,
    /// Keyword `party`.
    Party,
    /// Keyword `adjudicator`.
    Adjudicator,
    /// Keyword `rule`.
    Rule,
    /// Keyword `fixpoint`.
    Fixpoint,
    /// Keyword `deontic`.
    Deontic,
    /// Keyword `obligation`.
    Obligation,
    /// Keyword `prohibition`.
    Prohibition,
    /// Keyword `permission`.
    Permission,
    /// Keyword `bearer`.
    Bearer,
    /// Keyword `beneficiary`.
    Beneficiary,
    /// Keyword `must`.
    Must,
    /// Keyword `may`.
    May,
    /// Keyword `must_not`.
    MustNot,
    /// Keyword `within`.
    Within,
    /// Keyword `of`.
    Of,
    /// Keyword `on_breach`.
    OnBreach,
    /// Keyword `remedy`.
    Remedy,
    /// Keyword `effective`.
    Effective,
    /// Keyword `enacted`.
    Enacted,
    /// Keyword `sunset`.
    Sunset,
    /// Keyword `overrides`.
    Overrides,
    /// Keyword `amends`.
    Amends,
    /// Keyword `repeals`.
    Repeals,
    /// Keyword `grandfather_if`.
    GrandfatherIf,
    /// Keyword `priority`.
    Priority,
    /// Keyword `max_iters`.
    MaxIters,
    /// Keyword `tolerance`.
    Tolerance,
    /// Keyword `discretionary`.
    Discretionary,
    /// Keyword `returns`.
    Returns,
    /// Keyword `factors`.
    Factors,
    /// Keyword `safe_harbor`.
    SafeHarbor,
    /// Keyword `when`.
    When,
    /// Keyword `ask`.
    Ask,
    /// Keyword `require`.
    Require,
    /// Keyword `else`.
    Else,
    /// Keyword `return`.
    Return,
    /// Keyword `let`.
    Let,
    /// Keyword `if`.
    If,
    /// Keyword `match`.
    Match,
    /// Keyword `in`.
    In,
    /// Keyword `where`.
    Where,
    /// Keyword `forall`.
    Forall,
    /// Keyword `exists`.
    Exists,
    /// Keyword `verify`.
    Verify,
    /// Keyword `optimize`.
    Optimize,
    /// Keyword `maximize`.
    Maximize,
    /// Keyword `minimize`.
    Minimize,
    /// Keyword `test`.
    Test,
    /// Keyword `forbid_retroactive`.
    ForbidRetroactive,
    /// Keyword `no_conflicts`.
    NoConflicts,
    /// Keyword `deontic_consistent`.
    DeonticConsistent,
    /// Keyword `pure`.
    Pure,
    /// Boolean literal `true`.
    True,
    /// Boolean literal `false`.
    False,
    /// Kleene 3-valued literal `unknown`.
    Unknown,
    /// Keyword `presumed`.
    Presumed,
    /// Keyword `default`.
    Default,
    /// Keyword `rebuttable_by`.
    RebuttableBy,
    /// Keyword `at`.
    At,
    /// Keyword `burden`.
    Burden,
    /// Keyword `as`.
    As,

    /// Return-type arrow `->`.
    Arrow,
    /// Match / safe-harbor / breach arrow `=>`.
    FatArrow,
    /// Inclusive range `..=`.
    DotDotEq,
    /// Half-open range `..`.
    DotDot,
    /// Path separator `::`.
    ColonColon,
    /// Equality `==`.
    EqEq,
    /// Inequality `!=`.
    BangEq,
    /// Less-than-or-equal `<=`.
    LtEq,
    /// Greater-than-or-equal `>=`.
    GtEq,
    /// Logical conjunction `&&`.
    AndAnd,
    /// Logical disjunction `||`.
    OrOr,
    /// Logical negation or effect marker `!`.
    Bang,
    /// Addition `+`.
    Plus,
    /// Subtraction / negation `-`.
    Minus,
    /// Multiplication `*`.
    Star,
    /// Division `/`.
    Slash,
    /// Less-than `<`.
    Lt,
    /// Greater-than `>`.
    Gt,
    /// Assignment `=`.
    Eq,
    /// Colon `:`.
    Colon,
    /// Semicolon `;`.
    Semi,
    /// Comma `,`.
    Comma,
    /// Dot `.`.
    Dot,
    /// Left parenthesis `(`.
    LParen,
    /// Right parenthesis `)`.
    RParen,
    /// Left brace `{`.
    LBrace,
    /// Right brace `}`.
    RBrace,
    /// Left bracket `[`.
    LBracket,
    /// Right bracket `]`.
    RBracket,
    /// Pipe `|`.
    Pipe,
    /// Attribute prefix `#`.
    Hash,

    /// End of token stream.
    Eof,
}

impl TokenKind {
    /// Resolve a `juris` keyword string into its corresponding [`TokenKind`].
    pub fn keyword(word: &str) -> Option<Self> {
        Some(match word {
            "import" => Self::Import,
            "authority" => Self::Authority,
            "non_derogable" => Self::NonDerogable,
            "domain" => Self::Domain,
            "struct" => Self::Struct,
            "enum" => Self::Enum,
            "party" => Self::Party,
            "adjudicator" => Self::Adjudicator,
            "rule" => Self::Rule,
            "fixpoint" => Self::Fixpoint,
            "deontic" => Self::Deontic,
            "obligation" => Self::Obligation,
            "prohibition" => Self::Prohibition,
            "permission" => Self::Permission,
            "bearer" => Self::Bearer,
            "beneficiary" => Self::Beneficiary,
            "must" => Self::Must,
            "may" => Self::May,
            "must_not" => Self::MustNot,
            "within" => Self::Within,
            "of" => Self::Of,
            "on_breach" => Self::OnBreach,
            "remedy" => Self::Remedy,
            "effective" => Self::Effective,
            "enacted" => Self::Enacted,
            "sunset" => Self::Sunset,
            "overrides" => Self::Overrides,
            "amends" => Self::Amends,
            "repeals" => Self::Repeals,
            "grandfather_if" => Self::GrandfatherIf,
            "priority" => Self::Priority,
            "max_iters" => Self::MaxIters,
            "tolerance" => Self::Tolerance,
            "discretionary" => Self::Discretionary,
            "returns" => Self::Returns,
            "factors" => Self::Factors,
            "safe_harbor" => Self::SafeHarbor,
            "when" => Self::When,
            "ask" => Self::Ask,
            "require" => Self::Require,
            "else" => Self::Else,
            "return" => Self::Return,
            "let" => Self::Let,
            "if" => Self::If,
            "match" => Self::Match,
            "in" => Self::In,
            "where" => Self::Where,
            "forall" => Self::Forall,
            "exists" => Self::Exists,
            "verify" => Self::Verify,
            "optimize" => Self::Optimize,
            "maximize" => Self::Maximize,
            "minimize" => Self::Minimize,
            "test" => Self::Test,
            "forbid_retroactive" => Self::ForbidRetroactive,
            "no_conflicts" => Self::NoConflicts,
            "deontic_consistent" => Self::DeonticConsistent,
            "pure" => Self::Pure,
            "true" => Self::True,
            "false" => Self::False,
            "unknown" => Self::Unknown,
            "presumed" => Self::Presumed,
            "default" => Self::Default,
            "rebuttable_by" => Self::RebuttableBy,
            "at" => Self::At,
            "burden" => Self::Burden,
            "as" => Self::As,
            _ => return None,
        })
    }
}
