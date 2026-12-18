use crate::ast::{
    AbrogationSpec, ActionPattern, AdjudicatorDecl, Attribute, AuthorityDecl, AuthorityTier,
    BinaryOp, Block, BreachHandler, BurdenSpec, CalendarDecl, CourtTier, DateValue,
    DeadlineRollover, DeadlineSpec, DeonticClause, DeonticDecl, DiscretionaryExpr, DomainDecl,
    DurationUnit, EffectSpec, EnumDecl, EnumVariant, EvidenceStandard, Expr, ExprKind, FieldDef,
    FixpointSpec, HoldingDecl, HolidayRule, ImportDecl, InterpretationDecl, Item, MatchArm,
    NormKind, ObservedPolicy, OptimizeDecl, OptimizeDirection, Param, PartyDecl, Pattern,
    PhysicalUnit, PreemptionMode, QuantVar, RepealDecl, RuleDecl, SafeHarbor, SourceBinding, Stmt,
    StructDecl, TemporalSpec, TestDecl, TypeExpr, UnaryOp, VerifyDecl, VerifyKind, Weekday,
};
use crate::span::Span;
use crate::token::{Token, TokenKind};
use thiserror::Error;

/// Error produced during syntactic parsing.
#[derive(Debug, Error, Clone, PartialEq, Eq)]
#[error("parse error at {span}: {message}")]
pub struct ParseError {
    /// Human-readable parse error description.
    pub message: String,
    /// Exact source span where parsing failed.
    pub span: Span,
}

/// Parse a flat token stream into top-level AST [`Item`]s, attaching optional literate citation/prose.
pub fn parse_tokens(
    tokens: Vec<Token>,
    default_cite: Option<String>,
    default_prose: Option<String>,
) -> Result<Vec<Item>, ParseError> {
    let mut parser = Parser {
        tokens,
        pos: 0,
        default_cite,
        default_prose,
        eof_fallback: Token {
            kind: TokenKind::Eof,
            span: Span::default(),
        },
    };
    parser.parse_items()
}

/// Parse a flat token stream with top-level item error recovery, returning all successfully
/// parsed items alongside every syntax error encountered.
pub fn parse_tokens_recovering(
    tokens: Vec<Token>,
    default_cite: Option<String>,
    default_prose: Option<String>,
) -> (Vec<Item>, Vec<ParseError>) {
    let mut parser = Parser {
        tokens,
        pos: 0,
        default_cite,
        default_prose,
        eof_fallback: Token {
            kind: TokenKind::Eof,
            span: Span::default(),
        },
    };
    parser.parse_items_recovering()
}

struct Parser {
    tokens: Vec<Token>,
    pos: usize,
    default_cite: Option<String>,
    default_prose: Option<String>,
    eof_fallback: Token,
}

impl Parser {
    fn peek(&self) -> &Token {
        self.tokens
            .get(self.pos)
            .or_else(|| self.tokens.last())
            .unwrap_or(&self.eof_fallback)
    }

    fn peek_kind(&self) -> &TokenKind {
        &self.peek().kind
    }

    fn peek_at(&self, offset: usize) -> &TokenKind {
        self.tokens
            .get(self.pos + offset)
            .map_or(&TokenKind::Eof, |t| &t.kind)
    }

    fn bump(&mut self) -> Token {
        let tok = self.peek().clone();
        if self.pos + 1 < self.tokens.len() {
            self.pos += 1;
        }
        tok
    }

    fn check(&self, kind: &TokenKind) -> bool {
        self.peek_kind() == kind
    }

    fn eat(&mut self, kind: &TokenKind) -> bool {
        if self.check(kind) {
            self.bump();
            true
        } else {
            false
        }
    }

    fn expect(&mut self, expected: &TokenKind, label: &str) -> Result<Token, ParseError> {
        if self.check(expected) {
            Ok(self.bump())
        } else {
            Err(ParseError {
                message: format!("expected {label}, found {:?}", self.peek_kind()),
                span: self.peek().span.clone(),
            })
        }
    }

    fn expect_ident(&mut self, label: &str) -> Result<(String, Span), ParseError> {
        let tok = self.peek().clone();
        match tok.kind {
            TokenKind::Ident(s) => {
                self.bump();
                Ok((s, tok.span))
            }
            // Allow contextual legal keywords as identifiers in field/label positions when unambiguous
            TokenKind::Domain => {
                self.bump();
                Ok(("domain".to_string(), tok.span))
            }
            TokenKind::Default => {
                self.bump();
                Ok(("default".to_string(), tok.span))
            }
            TokenKind::Priority => {
                self.bump();
                Ok(("priority".to_string(), tok.span))
            }
            TokenKind::Remedy => {
                self.bump();
                Ok(("remedy".to_string(), tok.span))
            }
            TokenKind::Party => {
                self.bump();
                Ok(("party".to_string(), tok.span))
            }
            TokenKind::Burden => {
                self.bump();
                Ok(("burden".to_string(), tok.span))
            }
            TokenKind::Factors => {
                self.bump();
                Ok(("factors".to_string(), tok.span))
            }
            TokenKind::Tolerance => {
                self.bump();
                Ok(("tolerance".to_string(), tok.span))
            }
            _ => Err(ParseError {
                message: format!("expected {label}, found {:?}", tok.kind),
                span: tok.span,
            }),
        }
    }

    fn expect_string(&mut self, label: &str) -> Result<(String, Span), ParseError> {
        let tok = self.peek().clone();
        match tok.kind {
            TokenKind::StringLit(s) => {
                self.bump();
                Ok((s, tok.span))
            }
            _ => Err(ParseError {
                message: format!("expected {label} string literal, found {:?}", tok.kind),
                span: tok.span,
            }),
        }
    }

    fn expect_date(&mut self, label: &str) -> Result<(DateValue, Span), ParseError> {
        let tok = self.peek().clone();
        match tok.kind {
            TokenKind::DateLit { year, month, day } => {
                self.bump();
                Ok((DateValue { year, month, day }, tok.span))
            }
            _ => Err(ParseError {
                message: format!(
                    "expected {label} ISO date (YYYY-MM-DD), found {:?}",
                    tok.kind
                ),
                span: tok.span,
            }),
        }
    }

    fn parse_items(&mut self) -> Result<Vec<Item>, ParseError> {
        let mut items = Vec::new();
        while !self.check(&TokenKind::Eof) {
            let attrs = self.parse_attributes()?;
            let item = self.parse_item(&attrs)?;
            items.push(item);
        }
        Ok(items)
    }

    fn parse_items_recovering(&mut self) -> (Vec<Item>, Vec<ParseError>) {
        let mut items = Vec::new();
        let mut errors = Vec::new();
        while !self.check(&TokenKind::Eof) {
            let start_pos = self.pos;
            match self
                .parse_attributes()
                .and_then(|attrs| self.parse_item(&attrs))
            {
                Ok(item) => items.push(item),
                Err(err) => {
                    errors.push(err);
                    if self.pos == start_pos {
                        self.bump();
                    }
                    self.sync_to_next_top_level();
                }
            }
        }
        (items, errors)
    }

    fn sync_to_next_top_level(&mut self) {
        let mut brace_depth: usize = 0;
        while !self.check(&TokenKind::Eof) {
            if brace_depth == 0 && self.is_top_level_start() {
                break;
            }
            match self.peek_kind() {
                TokenKind::LBrace => {
                    brace_depth += 1;
                    self.bump();
                }
                TokenKind::RBrace => {
                    if brace_depth > 0 {
                        brace_depth -= 1;
                        self.bump();
                        if brace_depth == 0 {
                            break;
                        }
                    } else {
                        self.bump();
                        break;
                    }
                }
                TokenKind::Semi if brace_depth == 0 => {
                    self.bump();
                    break;
                }
                _ => {
                    self.bump();
                }
            }
        }
    }

    fn is_top_level_start(&self) -> bool {
        matches!(
            self.peek_kind(),
            TokenKind::Import
                | TokenKind::Authority
                | TokenKind::Domain
                | TokenKind::Adjudicator
                | TokenKind::Party
                | TokenKind::Struct
                | TokenKind::Enum
                | TokenKind::Pure
                | TokenKind::Rule
                | TokenKind::Fixpoint
                | TokenKind::Repeals
                | TokenKind::Deontic
                | TokenKind::Verify
                | TokenKind::Optimize
                | TokenKind::Test
                | TokenKind::Hash
        ) || matches!(self.peek_kind(), TokenKind::Ident(s) if s == "holding" || s == "interpretation" || s == "calendar")
    }

    fn parse_attributes(&mut self) -> Result<Vec<Attribute>, ParseError> {
        let mut attrs = Vec::new();
        while self.check(&TokenKind::Hash) {
            let start = self.bump().span;
            self.expect(&TokenKind::LBracket, "'['")?;
            let (name, _) = self.expect_ident("attribute name")?;
            let mut args = Vec::new();
            if self.eat(&TokenKind::LParen) {
                while !self.check(&TokenKind::RParen) && !self.check(&TokenKind::Eof) {
                    let tok = self.peek().clone();
                    match tok.kind {
                        TokenKind::StringLit(s) | TokenKind::Ident(s) => {
                            self.bump();
                            args.push(s);
                        }
                        _ => {
                            return Err(ParseError {
                                message: format!("unexpected attribute argument {:?}", tok.kind),
                                span: tok.span,
                            });
                        }
                    }
                    if !self.eat(&TokenKind::Comma) {
                        break;
                    }
                }
                self.expect(&TokenKind::RParen, "')'")?;
            }
            let end = self.expect(&TokenKind::RBracket, "']'")?.span;
            attrs.push(Attribute {
                name,
                args,
                span: start.merge(&end),
            });
        }
        Ok(attrs)
    }

    fn resolve_cite(&self, attrs: &[Attribute]) -> Option<String> {
        for a in attrs {
            if a.name == "cite"
                && let Some(c) = a.args.first()
            {
                return Some(c.clone());
            }
        }
        self.default_cite.clone()
    }

    fn resolve_source_binding(attrs: &[Attribute]) -> SourceBinding {
        let mut binding = SourceBinding::default();
        for a in attrs {
            match a.name.as_str() {
                "usc" | "cfr" | "uri" | "uslm" => {
                    if let Some(u) = a.args.first() {
                        binding.uri = Some(u.trim().to_string());
                    }
                }
                "provision_hash" | "hash" => {
                    if let Some(h) = a.args.first() {
                        binding.provision_hash = Some(h.trim().to_ascii_lowercase());
                    }
                }
                _ => {}
            }
        }
        binding
    }

    fn parse_item(&mut self, attrs: &[Attribute]) -> Result<Item, ParseError> {
        match self.peek_kind() {
            TokenKind::Import => self.parse_import_decl().map(Item::Import),
            TokenKind::Authority => self.parse_authority_decl().map(Item::Authority),
            TokenKind::Domain => self.parse_domain_decl().map(Item::Domain),
            TokenKind::Adjudicator => self.parse_adjudicator_decl().map(Item::Adjudicator),
            TokenKind::Party => self.parse_party_decl().map(Item::Party),
            TokenKind::Ident(s) if s == "calendar" => {
                self.parse_calendar_decl(attrs).map(Item::Calendar)
            }
            TokenKind::Struct => self.parse_struct_decl(attrs).map(Item::Struct),
            TokenKind::Enum => self.parse_enum_decl(attrs).map(Item::Enum),
            TokenKind::Pure | TokenKind::Rule | TokenKind::Fixpoint => {
                self.parse_rule_decl(attrs).map(|r| Item::Rule(Box::new(r)))
            }
            TokenKind::Ident(s) if s == "holding" => self
                .parse_holding_decl(attrs)
                .map(|h| Item::Holding(Box::new(h))),
            TokenKind::Ident(s) if s == "interpretation" => self
                .parse_interpretation_decl(attrs)
                .map(|i| Item::Interpretation(Box::new(i))),
            TokenKind::Repeals => self.parse_repeal_decl(attrs).map(Item::Repeal),
            TokenKind::Deontic => self.parse_deontic_decl(attrs).map(Item::Deontic),
            TokenKind::Verify => self.parse_verify_decl(attrs).map(Item::Verify),
            TokenKind::Optimize => self.parse_optimize_decl(attrs).map(Item::Optimize),
            TokenKind::Test => self.parse_test_decl(attrs).map(Item::Test),
            other => Err(ParseError {
                message: format!("unexpected token at top level: {other:?}"),
                span: self.peek().span.clone(),
            }),
        }
    }

    fn parse_import_decl(&mut self) -> Result<ImportDecl, ParseError> {
        let start = self.expect(&TokenKind::Import, "'import'")?.span;
        let (path, _) = self.expect_string("import path")?;
        let alias = if self.eat(&TokenKind::As) {
            let (a, _) = self.expect_ident("import alias")?;
            Some(a)
        } else {
            None
        };
        let end = self.expect(&TokenKind::Semi, "';'")?.span;
        Ok(ImportDecl {
            path,
            alias,
            span: start.merge(&end),
        })
    }

    fn parse_qualified_ident(&mut self, label: &str) -> Result<(String, Span), ParseError> {
        let (mut name, start) = self.expect_ident(label)?;
        let mut end = start.clone();
        while self.eat(&TokenKind::ColonColon) {
            let (seg, seg_span) = self.expect_ident(label)?;
            name.push_str("::");
            name.push_str(&seg);
            end = seg_span;
        }
        Ok((name, start.merge(&end)))
    }

    fn parse_authority_tier(
        &mut self,
    ) -> Result<(AuthorityTier, bool, PreemptionMode, Span), ParseError> {
        let (tier_name, start) = self.expect_ident("authority tier")?;
        let mut end = start.clone();
        let mut arg_scope: Option<String> = None;
        let mut arg_detail: Option<String> = None;
        if self.eat(&TokenKind::LParen) {
            let (first, _) = self.expect_ident("authority scope")?;
            if self.eat(&TokenKind::Colon) || self.eat(&TokenKind::Comma) {
                let (second, _) = self.expect_ident("authority jurisdiction or agency")?;
                arg_scope = Some(first);
                arg_detail = Some(second);
            } else {
                arg_scope = Some(first);
            }
            end = self.expect(&TokenKind::RParen, "')'")?.span;
        }

        let tier = match tier_name.as_str() {
            "Constitution" => AuthorityTier::Constitution,
            "Statute" => match (arg_scope.as_deref(), arg_detail) {
                (Some("Federal") | None, _) => AuthorityTier::StatuteFederal,
                (Some("State"), detail) => AuthorityTier::StatuteState(detail),
                (Some(other), _) => AuthorityTier::StatuteState(Some(other.to_string())),
            },
            "Regulation" => match (arg_scope.as_deref(), arg_detail) {
                (Some("State"), detail) => AuthorityTier::RegulationState(detail),
                (Some("Federal") | None, detail) => AuthorityTier::RegulationFederal(detail),
                (Some(agency), None) => AuthorityTier::RegulationFederal(Some(agency.to_string())),
                (Some(scope), Some(detail)) => {
                    AuthorityTier::RegulationFederal(Some(format!("{scope}:{detail}")))
                }
            },
            "Local" => match (arg_scope, arg_detail) {
                (Some(scope), Some(detail)) => {
                    AuthorityTier::Local(Some(format!("{scope}:{detail}")))
                }
                (scope, None) => AuthorityTier::Local(scope),
                (None, Some(detail)) => AuthorityTier::Local(Some(detail)),
            },
            "Contract" => AuthorityTier::Contract,
            other => {
                return Err(ParseError {
                    message: format!(
                        "unknown authority tier '{other}' (expected Constitution, Statute, Regulation, Local, or Contract)"
                    ),
                    span: start,
                });
            }
        };

        let preemption = if self.eat(&TokenKind::NonDerogable) {
            end = self.tokens[self.pos.saturating_sub(1)].span.clone();
            PreemptionMode::NonDerogable
        } else if matches!(self.peek_kind(), TokenKind::Ident(s) if s == "floor") {
            end = self.bump().span;
            PreemptionMode::Floor
        } else if matches!(self.peek_kind(), TokenKind::Ident(s) if s == "ceiling") {
            end = self.bump().span;
            PreemptionMode::Ceiling
        } else if matches!(self.peek_kind(), TokenKind::Ident(s) if s == "field") {
            end = self.bump().span;
            PreemptionMode::Field
        } else {
            PreemptionMode::None
        };
        let non_derogable = preemption.is_non_derogable_floor();

        Ok((tier, non_derogable, preemption, start.merge(&end)))
    }

    fn parse_authority_decl(&mut self) -> Result<AuthorityDecl, ParseError> {
        let start = self.expect(&TokenKind::Authority, "'authority'")?.span;
        let (tier, non_derogable, preemption, _) = self.parse_authority_tier()?;
        let end = self.expect(&TokenKind::Semi, "';'")?.span;
        Ok(AuthorityDecl {
            tier,
            non_derogable,
            preemption,
            span: start.merge(&end),
        })
    }

    fn parse_domain_decl(&mut self) -> Result<DomainDecl, ParseError> {
        let start = self.expect(&TokenKind::Domain, "'domain'")?.span;
        let (domain, _) = self.expect_ident("domain name")?;
        let end = self.expect(&TokenKind::Semi, "';'")?.span;
        Ok(DomainDecl {
            domain,
            span: start.merge(&end),
        })
    }

    fn parse_adjudicator_decl(&mut self) -> Result<AdjudicatorDecl, ParseError> {
        let start = self.expect(&TokenKind::Adjudicator, "'adjudicator'")?.span;
        let (name, _) = self.expect_ident("adjudicator name")?;
        let end = self.expect(&TokenKind::Semi, "';'")?.span;
        Ok(AdjudicatorDecl {
            name,
            span: start.merge(&end),
        })
    }

    fn parse_party_decl(&mut self) -> Result<PartyDecl, ParseError> {
        let start = self.expect(&TokenKind::Party, "'party'")?.span;
        let mut names = Vec::new();
        loop {
            let (name, _) = self.expect_ident("party name")?;
            names.push(name);
            if !self.eat(&TokenKind::Comma) {
                break;
            }
        }
        let end = self.expect(&TokenKind::Semi, "';'")?.span;
        Ok(PartyDecl {
            names,
            span: start.merge(&end),
        })
    }

    fn expect_int(&mut self, label: &str) -> Result<(i128, Span), ParseError> {
        let neg = self.eat(&TokenKind::Minus);
        let tok = self.peek().clone();
        match tok.kind {
            TokenKind::IntLit(v) => {
                self.bump();
                let val = if neg { -v } else { v };
                Ok((val, tok.span))
            }
            _ => Err(ParseError {
                message: format!("expected {label} integer literal, found {:?}", tok.kind),
                span: tok.span,
            }),
        }
    }

    fn parse_calendar_decl(&mut self, attrs: &[Attribute]) -> Result<CalendarDecl, ParseError> {
        let start = self.bump().span; // contextual 'calendar'
        let (name, _) = self.expect_ident("calendar name")?;
        let mut extends = if matches!(self.peek_kind(), TokenKind::Ident(s) if s == "extends") {
            self.bump();
            let (base, _) = self.expect_ident("parent calendar name")?;
            Some(base)
        } else {
            None
        };
        self.expect(&TokenKind::LBrace, "'{'")?;

        let mut weekends: Option<Vec<Weekday>> = None;
        let mut observed: Option<ObservedPolicy> = None;
        let mut holidays: Vec<HolidayRule> = Vec::new();
        let mut exclude: Vec<HolidayRule> = Vec::new();

        while !self.check(&TokenKind::RBrace) && !self.check(&TokenKind::Eof) {
            let (field, fspan) = self.expect_ident("calendar property")?;
            match field.as_str() {
                "extends" => {
                    let _ = self.eat(&TokenKind::Colon);
                    let (base, _) = self.expect_ident("parent calendar name")?;
                    extends = Some(base);
                }
                "weekends" => {
                    self.expect(&TokenKind::Colon, "':'")?;
                    self.expect(&TokenKind::LBracket, "'['")?;
                    let mut days = Vec::new();
                    while !self.check(&TokenKind::RBracket) && !self.check(&TokenKind::Eof) {
                        let (wname, wspan) = self.expect_ident("weekday name")?;
                        let wd = Weekday::from_name(&wname).ok_or_else(|| ParseError {
                            message: format!(
                                "unknown weekday `{wname}` (expected Monday..Sunday / Mon..Sun)"
                            ),
                            span: wspan,
                        })?;
                        days.push(wd);
                        if !self.eat(&TokenKind::Comma) {
                            break;
                        }
                    }
                    self.expect(&TokenKind::RBracket, "']'")?;
                    weekends = Some(days);
                }
                "observed" => {
                    self.expect(&TokenKind::Colon, "':'")?;
                    let (pname, pspan) = self.expect_ident("observed policy")?;
                    let pol = ObservedPolicy::from_name(&pname).ok_or_else(|| ParseError {
                        message: format!(
                            "unknown observed policy `{pname}` (expected NearestWeekday, MondayIfSunday, or None)"
                        ),
                        span: pspan,
                    })?;
                    observed = Some(pol);
                }
                "holidays" => {
                    self.expect(&TokenKind::Colon, "':'")?;
                    holidays.extend(self.parse_holiday_rule_list()?);
                }
                "exclude" => {
                    self.expect(&TokenKind::Colon, "':'")?;
                    exclude.extend(self.parse_holiday_rule_list()?);
                }
                other => {
                    return Err(ParseError {
                        message: format!(
                            "unknown calendar field `{other}` (expected extends, weekends, observed, holidays, or exclude)"
                        ),
                        span: fspan,
                    });
                }
            }
            let _ = self.eat(&TokenKind::Semi) || self.eat(&TokenKind::Comma);
        }
        let end = self.expect(&TokenKind::RBrace, "'}'")?.span;
        Ok(CalendarDecl {
            name,
            extends,
            weekends,
            observed,
            holidays,
            exclude,
            cite: self.resolve_cite(attrs),
            source_binding: Self::resolve_source_binding(attrs),
            span: start.merge(&end),
        })
    }

    fn parse_holiday_rule_list(&mut self) -> Result<Vec<HolidayRule>, ParseError> {
        self.expect(&TokenKind::LBracket, "'['")?;
        let mut rules = Vec::new();
        while !self.check(&TokenKind::RBracket) && !self.check(&TokenKind::Eof) {
            rules.push(self.parse_holiday_rule()?);
            if !self.eat(&TokenKind::Comma) {
                break;
            }
        }
        self.expect(&TokenKind::RBracket, "']'")?;
        Ok(rules)
    }

    fn parse_holiday_rule(&mut self) -> Result<HolidayRule, ParseError> {
        let (kind, kspan) =
            self.expect_ident("holiday rule (fixed, nth_weekday, last_weekday, date)")?;
        self.expect(&TokenKind::LParen, "'('")?;
        let mut rule = match kind.as_str() {
            "fixed" => {
                let (m_raw, mspan) = self.expect_int("month (1..=12)")?;
                let month = u8::try_from(m_raw)
                    .ok()
                    .filter(|m| (1..=12).contains(m))
                    .ok_or_else(|| ParseError {
                        message: format!("invalid holiday month {m_raw} (expected 1..=12)"),
                        span: mspan,
                    })?;
                self.expect(&TokenKind::Comma, "','")?;
                let (d_raw, dspan) = self.expect_int("day (1..=31)")?;
                let day = u8::try_from(d_raw)
                    .ok()
                    .filter(|d| (1..=31).contains(d))
                    .ok_or_else(|| ParseError {
                        message: format!("invalid holiday day {d_raw} (expected 1..=31)"),
                        span: dspan,
                    })?;
                let since = self.parse_optional_since_arg()?;
                self.expect(&TokenKind::RParen, "')'")?;
                HolidayRule::Fixed { month, day, since }
            }
            "nth_weekday" => {
                let (m_raw, mspan) = self.expect_int("month (1..=12)")?;
                let month = u8::try_from(m_raw)
                    .ok()
                    .filter(|m| (1..=12).contains(m))
                    .ok_or_else(|| ParseError {
                        message: format!("invalid holiday month {m_raw} (expected 1..=12)"),
                        span: mspan,
                    })?;
                self.expect(&TokenKind::Comma, "','")?;
                let (wname, wspan) = self.expect_ident("weekday name")?;
                let weekday = Weekday::from_name(&wname).ok_or_else(|| ParseError {
                    message: format!("unknown weekday `{wname}`"),
                    span: wspan,
                })?;
                self.expect(&TokenKind::Comma, "','")?;
                let (n_raw, nspan) = self.expect_int("occurrence (1..=5)")?;
                let nth = u8::try_from(n_raw)
                    .ok()
                    .filter(|n| (1..=5).contains(n))
                    .ok_or_else(|| ParseError {
                        message: format!("invalid weekday occurrence {n_raw} (expected 1..=5)"),
                        span: nspan,
                    })?;
                let since = self.parse_optional_since_arg()?;
                self.expect(&TokenKind::RParen, "')'")?;
                HolidayRule::NthWeekday {
                    month,
                    weekday,
                    nth,
                    day_offset: 0,
                    since,
                }
            }
            "last_weekday" => {
                let (m_raw, mspan) = self.expect_int("month (1..=12)")?;
                let month = u8::try_from(m_raw)
                    .ok()
                    .filter(|m| (1..=12).contains(m))
                    .ok_or_else(|| ParseError {
                        message: format!("invalid holiday month {m_raw} (expected 1..=12)"),
                        span: mspan,
                    })?;
                self.expect(&TokenKind::Comma, "','")?;
                let (wname, wspan) = self.expect_ident("weekday name")?;
                let weekday = Weekday::from_name(&wname).ok_or_else(|| ParseError {
                    message: format!("unknown weekday `{wname}`"),
                    span: wspan,
                })?;
                let since = self.parse_optional_since_arg()?;
                self.expect(&TokenKind::RParen, "')'")?;
                HolidayRule::LastWeekday {
                    month,
                    weekday,
                    day_offset: 0,
                    since,
                }
            }
            "date" => {
                let (dt, _) = self.expect_date("holiday closure date")?;
                self.expect(&TokenKind::RParen, "')'")?;
                HolidayRule::SpecificDate(dt)
            }
            other => {
                return Err(ParseError {
                    message: format!(
                        "unknown holiday rule `{other}` (expected fixed, nth_weekday, last_weekday, or date)"
                    ),
                    span: kspan,
                });
            }
        };

        // Optional trailing `+ k` or `- k` day offset on weekday rules (e.g. `nth_weekday(11, Thursday, 4) + 1`)
        if matches!(
            rule,
            HolidayRule::NthWeekday { .. } | HolidayRule::LastWeekday { .. }
        ) && (self.check(&TokenKind::Plus) || self.check(&TokenKind::Minus))
        {
            let sign: i128 = if self.eat(&TokenKind::Minus) {
                -1
            } else {
                self.bump();
                1
            };
            let (raw_off, ospan) = self.expect_int("day offset")?;
            let signed = sign * raw_off;
            let day_offset = i8::try_from(signed)
                .ok()
                .filter(|d| (-14..=14).contains(d))
                .ok_or_else(|| ParseError {
                    message: format!("holiday day offset {signed} out of range (-14..=14)"),
                    span: ospan,
                })?;
            match &mut rule {
                HolidayRule::NthWeekday { day_offset: d, .. }
                | HolidayRule::LastWeekday { day_offset: d, .. } => *d = day_offset,
                _ => {}
            }
        }
        Ok(rule)
    }

    fn parse_optional_since_arg(&mut self) -> Result<Option<i32>, ParseError> {
        if self.eat(&TokenKind::Comma) {
            let (kw, kspan) = self.expect_ident("'since'")?;
            if kw != "since" {
                return Err(ParseError {
                    message: format!("expected `since: <year>`, found `{kw}`"),
                    span: kspan,
                });
            }
            self.expect(&TokenKind::Colon, "':'")?;
            let (y_raw, yspan) = self.expect_int("starting year")?;
            let year = i32::try_from(y_raw).map_err(|_| ParseError {
                message: format!("invalid starting year {y_raw}"),
                span: yspan,
            })?;
            Ok(Some(year))
        } else {
            Ok(None)
        }
    }

    fn parse_struct_decl(&mut self, attrs: &[Attribute]) -> Result<StructDecl, ParseError> {
        let start = self.expect(&TokenKind::Struct, "'struct'")?.span;
        let (name, _) = self.expect_ident("struct name")?;
        self.expect(&TokenKind::LBrace, "'{'")?;
        let mut fields = Vec::new();
        while !self.check(&TokenKind::RBrace) && !self.check(&TokenKind::Eof) {
            let (fname, fstart) = self.expect_ident("field name")?;
            self.expect(&TokenKind::Colon, "':'")?;
            let ty = self.parse_type()?;
            let fspan = fstart.merge(ty.span());
            fields.push(FieldDef {
                name: fname,
                ty,
                span: fspan,
            });
            if !self.eat(&TokenKind::Comma) {
                break;
            }
        }
        let end = self.expect(&TokenKind::RBrace, "'}'")?.span;
        Ok(StructDecl {
            name,
            fields,
            cite: self.resolve_cite(attrs),
            prose: self.default_prose.clone(),
            span: start.merge(&end),
        })
    }

    fn parse_enum_decl(&mut self, attrs: &[Attribute]) -> Result<EnumDecl, ParseError> {
        let start = self.expect(&TokenKind::Enum, "'enum'")?.span;
        let (name, _) = self.expect_ident("enum name")?;
        self.expect(&TokenKind::LBrace, "'{'")?;
        let mut variants = Vec::new();
        while !self.check(&TokenKind::RBrace) && !self.check(&TokenKind::Eof) {
            let (vname, vstart) = self.expect_ident("variant name")?;
            let (payload, vend) = if self.eat(&TokenKind::LParen) {
                let ty = self.parse_type()?;
                let end = self.expect(&TokenKind::RParen, "')'")?.span;
                (Some(ty), end)
            } else {
                (None, vstart.clone())
            };
            variants.push(EnumVariant {
                name: vname,
                payload,
                span: vstart.merge(&vend),
            });
            if !self.eat(&TokenKind::Comma) {
                break;
            }
        }
        let end = self.expect(&TokenKind::RBrace, "'}'")?.span;
        Ok(EnumDecl {
            name,
            variants,
            cite: self.resolve_cite(attrs),
            prose: self.default_prose.clone(),
            span: start.merge(&end),
        })
    }

    fn parse_params(&mut self) -> Result<Vec<Param>, ParseError> {
        self.expect(&TokenKind::LParen, "'('")?;
        let mut params = Vec::new();
        while !self.check(&TokenKind::RParen) && !self.check(&TokenKind::Eof) {
            let (name, pstart) = self.expect_ident("parameter name")?;
            self.expect(&TokenKind::Colon, "':'")?;
            let ty = self.parse_type()?;
            let mut pend = ty.span().clone();
            let burden = if self.eat(&TokenKind::Burden) {
                self.expect(&TokenKind::LParen, "'('")?;
                let (party, _) = self.expect_ident("burden party")?;
                self.expect(&TokenKind::At, "'at'")?;
                let (std_name, std_span) = self.expect_ident("evidence standard")?;
                let standard =
                    EvidenceStandard::from_name(&std_name).ok_or_else(|| ParseError {
                        message: format!("unknown evidentiary standard '{std_name}'"),
                        span: std_span,
                    })?;
                pend = self.expect(&TokenKind::RParen, "')'")?.span;
                Some(BurdenSpec { party, standard })
            } else {
                None
            };
            params.push(Param {
                name,
                ty,
                burden,
                span: pstart.merge(&pend),
            });
            if !self.eat(&TokenKind::Comma) {
                break;
            }
        }
        self.expect(&TokenKind::RParen, "')'")?;
        Ok(params)
    }

    fn parse_temporal_clauses(&mut self, temporal: &mut TemporalSpec) -> Result<bool, ParseError> {
        match self.peek_kind() {
            TokenKind::Effective => {
                self.bump();
                if self.eat(&TokenKind::DotDot) {
                    let (end_date, _) = self.expect_date("effective end")?;
                    temporal.effective_end = Some(end_date);
                } else {
                    let (start_date, _) = self.expect_date("effective start")?;
                    temporal.effective_start = Some(start_date);
                    if (self.eat(&TokenKind::DotDot) || self.eat(&TokenKind::DotDotEq))
                        && matches!(self.peek_kind(), TokenKind::DateLit { .. })
                    {
                        let (end_date, _) = self.expect_date("effective end")?;
                        temporal.effective_end = Some(end_date);
                    }
                }
                Ok(true)
            }
            TokenKind::Enacted => {
                self.bump();
                let (date, _) = self.expect_date("enacted")?;
                temporal.enacted = Some(date);
                Ok(true)
            }
            TokenKind::Sunset => {
                self.bump();
                let (date, _) = self.expect_date("sunset")?;
                temporal.sunset = Some(date);
                if temporal.effective_end.is_none() {
                    temporal.effective_end = Some(date);
                }
                Ok(true)
            }
            _ => Ok(false),
        }
    }

    fn parse_rule_decl(&mut self, attrs: &[Attribute]) -> Result<RuleDecl, ParseError> {
        let start = self.peek().span.clone();
        let explicitly_pure = self.eat(&TokenKind::Pure);
        let is_fixpoint = if self.eat(&TokenKind::Fixpoint) {
            true
        } else {
            self.expect(&TokenKind::Rule, "'rule' or 'fixpoint'")?;
            false
        };
        let (name, _) = self.expect_ident("rule name")?;
        let params = self.parse_params()?;
        self.expect(&TokenKind::Arrow, "'->'")?;
        let return_type = self.parse_type()?;

        // Optional effect row: `! Discretionary<TaxCourt, Jury>` or `! Deontic`
        let mut declared_effects = Vec::new();
        if self.eat(&TokenKind::Bang) {
            loop {
                let (eff_name, eff_span) = self.expect_ident("effect name")?;
                match eff_name.as_str() {
                    "Discretionary" => {
                        let mut adjs = Vec::new();
                        if self.eat(&TokenKind::Lt) {
                            while !self.check(&TokenKind::Gt) && !self.check(&TokenKind::Eof) {
                                let (a, _) = self.expect_ident("adjudicator name")?;
                                adjs.push(a);
                                if !self.eat(&TokenKind::Comma) {
                                    break;
                                }
                            }
                            self.expect(&TokenKind::Gt, "'>'")?;
                        }
                        declared_effects.push(EffectSpec::Discretionary(adjs));
                    }
                    "Deontic" => declared_effects.push(EffectSpec::Deontic),
                    other => {
                        return Err(ParseError {
                            message: format!(
                                "unknown effect '{other}' (expected Discretionary or Deontic)"
                            ),
                            span: eff_span,
                        });
                    }
                }
                if !self.eat(&TokenKind::Plus) {
                    break;
                }
            }
        }

        // Optional header clauses in any order before `{`
        let mut temporal = TemporalSpec::default();
        let mut authority = None;
        let mut preemption = None;
        let mut domain = None;
        let mut overrides = None;
        let mut amends = None;
        let mut follows = Vec::new();
        let mut delegated_by = Vec::new();
        let mut grandfather_if = None;
        let mut priority = None;
        let mut max_iters = 100usize;
        let mut tolerance = None;

        while !self.check(&TokenKind::LBrace) && !self.check(&TokenKind::Eof) {
            if self.parse_temporal_clauses(&mut temporal)? {
                continue;
            }
            match self.peek_kind() {
                TokenKind::Authority => {
                    self.bump();
                    let (tier, non_derog, mode, _) = self.parse_authority_tier()?;
                    authority = Some((tier, non_derog));
                    preemption = Some(mode);
                }
                TokenKind::Domain => {
                    self.bump();
                    let (d, _) = self.expect_ident("domain name")?;
                    domain = Some(d);
                }
                TokenKind::Overrides => {
                    self.bump();
                    let (target, _) = self.parse_qualified_ident("overridden rule name")?;
                    overrides = Some(target);
                }
                TokenKind::Amends => {
                    self.bump();
                    let (target, _) = self.parse_qualified_ident("amended rule name")?;
                    amends = Some(target);
                }
                TokenKind::Ident(kw) if kw == "follows" => {
                    self.bump();
                    loop {
                        let (target, _) = self.parse_qualified_ident("holding name")?;
                        follows.push(target);
                        if !self.eat(&TokenKind::Comma) {
                            break;
                        }
                    }
                }
                TokenKind::Ident(kw) if kw == "delegated_by" => {
                    self.bump();
                    loop {
                        if let TokenKind::StringLit(s) = self.peek_kind().clone() {
                            self.bump();
                            delegated_by.push(s);
                        } else {
                            let (target, _) =
                                self.parse_qualified_ident("delegating authority or power")?;
                            delegated_by.push(target);
                        }
                        if !self.eat(&TokenKind::Comma) {
                            break;
                        }
                    }
                }
                TokenKind::GrandfatherIf => {
                    self.bump();
                    grandfather_if = Some(self.parse_expr_no_struct()?);
                }
                TokenKind::Priority => {
                    self.bump();
                    let neg = self.eat(&TokenKind::Minus);
                    let tok = self.bump();
                    match tok.kind {
                        TokenKind::IntLit(v) => {
                            let signed = if neg { -v } else { v };
                            priority = Some(i64::try_from(signed).map_err(|_| ParseError {
                                message: format!("priority out of i64 range: {signed}"),
                                span: tok.span,
                            })?);
                        }
                        _ => {
                            return Err(ParseError {
                                message: format!("expected integer priority, found {:?}", tok.kind),
                                span: tok.span,
                            });
                        }
                    }
                }
                TokenKind::MaxIters => {
                    self.bump();
                    let tok = self.bump();
                    match tok.kind {
                        TokenKind::IntLit(v) if v > 0 => {
                            max_iters = usize::try_from(v).map_err(|_| ParseError {
                                message: format!("max_iters out of usize range: {v}"),
                                span: tok.span,
                            })?;
                        }
                        _ => {
                            return Err(ParseError {
                                message: format!(
                                    "expected positive integer for max_iters, found {:?}",
                                    tok.kind
                                ),
                                span: tok.span,
                            });
                        }
                    }
                }
                TokenKind::Tolerance => {
                    self.bump();
                    let tok = self.bump();
                    match tok.kind {
                        TokenKind::DecimalLit(s) | TokenKind::PercentLit(s) => tolerance = Some(s),
                        TokenKind::IntLit(v) => tolerance = Some(v.to_string()),
                        _ => {
                            return Err(ParseError {
                                message: format!(
                                    "expected numeric tolerance, found {:?}",
                                    tok.kind
                                ),
                                span: tok.span,
                            });
                        }
                    }
                }
                other => {
                    return Err(ParseError {
                        message: format!("unexpected token in rule header: {other:?}"),
                        span: self.peek().span.clone(),
                    });
                }
            }
        }

        let body = self.parse_block()?;
        let end = body.span.clone();

        Ok(RuleDecl {
            name,
            is_fixpoint,
            fixpoint: if is_fixpoint {
                Some(FixpointSpec {
                    max_iters,
                    tolerance,
                })
            } else {
                None
            },
            params,
            return_type,
            declared_effects,
            explicitly_pure,
            authority,
            preemption,
            domain,
            temporal,
            overrides,
            amends,
            follows,
            delegated_by,
            grandfather_if,
            priority,
            body,
            cite: self.resolve_cite(attrs),
            source_binding: Self::resolve_source_binding(attrs),
            prose: self.default_prose.clone(),
            span: start.merge(&end),
        })
    }

    fn parse_court_tier(&mut self) -> Result<(CourtTier, Span), ParseError> {
        let (name, start) = self.expect_ident("court tier (SupremeCourt, Appellate, or Trial)")?;
        let mut end = start.clone();
        let tier = match name.as_str() {
            "SupremeCourt" => CourtTier::SupremeCourt,
            "Appellate" => {
                let circuit = if self.eat(&TokenKind::LParen) {
                    let (c, _) = self.expect_ident("appellate circuit identifier")?;
                    end = self.expect(&TokenKind::RParen, "')'")?.span;
                    Some(c)
                } else {
                    None
                };
                CourtTier::Appellate(circuit)
            }
            "Trial" => {
                let district = if self.eat(&TokenKind::LParen) {
                    let (d, _) = self.expect_ident("trial court district identifier")?;
                    end = self.expect(&TokenKind::RParen, "')'")?.span;
                    Some(d)
                } else {
                    None
                };
                CourtTier::Trial(district)
            }
            other => {
                return Err(ParseError {
                    message: format!(
                        "unknown court tier '{other}' (expected SupremeCourt, Appellate, or Trial)"
                    ),
                    span: start,
                });
            }
        };
        Ok((tier, start.merge(&end)))
    }

    fn parse_holding_decl(&mut self, attrs: &[Attribute]) -> Result<HoldingDecl, ParseError> {
        let start = self.bump().span; // contextual `holding`
        let (name, _) = self.expect_ident("holding name")?;

        let mut court: Option<CourtTier> = None;
        let mut decided: Option<DateValue> = None;
        let mut cite = self.resolve_cite(attrs);
        let mut interprets: Vec<String> = Vec::new();
        let mut overrules: Vec<String> = Vec::new();
        let mut follows: Vec<String> = Vec::new();
        let mut distinguishes: Vec<String> = Vec::new();
        let mut abrogated_by: Option<AbrogationSpec> = None;

        while !self.check(&TokenKind::LParen)
            && !self.check(&TokenKind::Semi)
            && !self.check(&TokenKind::LBrace)
            && !self.check(&TokenKind::Eof)
        {
            let kw_tok = self.peek().clone();
            let TokenKind::Ident(kw) = kw_tok.kind else {
                return Err(ParseError {
                    message: format!(
                        "unexpected token in holding `{name}` header: {:?}",
                        kw_tok.kind
                    ),
                    span: kw_tok.span,
                });
            };
            self.bump();
            match kw.as_str() {
                "court" => {
                    let (tier, _) = self.parse_court_tier()?;
                    court = Some(tier);
                }
                "decided" => {
                    let (d, _) = self.expect_date("holding decision date")?;
                    decided = Some(d);
                }
                "cite" => {
                    let (c, _) = self.expect_string("case reporter citation")?;
                    cite = Some(c);
                }
                "interprets" => loop {
                    if let TokenKind::StringLit(s) = self.peek_kind().clone() {
                        self.bump();
                        interprets.push(s);
                    } else {
                        let (t, _) = self.parse_qualified_ident("interpreted rule or citation")?;
                        interprets.push(t);
                    }
                    if !self.eat(&TokenKind::Comma) {
                        break;
                    }
                },
                "overrules" => loop {
                    let (t, _) = self.parse_qualified_ident("overruled holding name")?;
                    overrules.push(t);
                    if !self.eat(&TokenKind::Comma) {
                        break;
                    }
                },
                "follows" => loop {
                    let (t, _) = self.parse_qualified_ident("followed holding name")?;
                    follows.push(t);
                    if !self.eat(&TokenKind::Comma) {
                        break;
                    }
                },
                "distinguishes" => loop {
                    let (t, _) = self.parse_qualified_ident("distinguished holding name")?;
                    distinguishes.push(t);
                    if !self.eat(&TokenKind::Comma) {
                        break;
                    }
                },
                "abrogated_by" => {
                    let by = if let TokenKind::StringLit(s) = self.peek_kind().clone() {
                        self.bump();
                        s
                    } else {
                        let (t, _) = self.parse_qualified_ident("abrogating statute/rule name")?;
                        t
                    };
                    let on = if matches!(self.peek_kind(), TokenKind::Ident(w) if w == "on") {
                        self.bump();
                        let (d, _) = self.expect_date("abrogation date")?;
                        Some(d)
                    } else {
                        None
                    };
                    abrogated_by = Some(AbrogationSpec { by, on });
                }
                other => {
                    return Err(ParseError {
                        message: format!(
                            "unknown clause '{other}' in holding `{name}` (expected court, decided, cite, interprets, overrules, follows, distinguishes, or abrogated_by)"
                        ),
                        span: kw_tok.span,
                    });
                }
            }
        }

        let court = court.ok_or_else(|| ParseError {
            message: format!(
                "holding `{name}` must specify `court SupremeCourt | Appellate(...) | Trial(...)`"
            ),
            span: start.clone(),
        })?;

        let (params, return_type, body, end) = if self.check(&TokenKind::LParen) {
            let params = self.parse_params()?;
            self.expect(&TokenKind::Arrow, "'->'")?;
            let ret = self.parse_type()?;
            let blk = self.parse_block()?;
            let end = blk.span.clone();
            (params, Some(ret), Some(blk), end)
        } else {
            let end = self
                .expect(&TokenKind::Semi, "';' or '(params) -> ReturnType { ... }'")?
                .span;
            (Vec::new(), None, None, end)
        };

        Ok(HoldingDecl {
            name,
            court,
            decided,
            interprets,
            overrules,
            follows,
            distinguishes,
            abrogated_by,
            params,
            return_type,
            body,
            cite,
            prose: self.default_prose.clone(),
            span: start.merge(&end),
        })
    }

    fn parse_interpretation_decl(
        &mut self,
        attrs: &[Attribute],
    ) -> Result<InterpretationDecl, ParseError> {
        let start = self.bump().span; // contextual `interpretation`
        let (name, _) = self.expect_ident("interpretation name")?;
        self.expect(&TokenKind::Of, "'of'")?;
        let target = if let TokenKind::StringLit(s) = self.peek_kind().clone() {
            self.bump();
            s
        } else {
            let (t, _) = self.parse_qualified_ident("interpreted rule or statutory citation")?;
            t
        };

        let mut proponent: Option<String> = None;
        let mut follows: Vec<String> = Vec::new();
        let mut delegated_by: Vec<String> = Vec::new();
        let mut authority = None;
        let mut preemption = None;
        let mut domain = None;
        let mut cite = self.resolve_cite(attrs);

        while !self.check(&TokenKind::LParen) && !self.check(&TokenKind::Eof) {
            match self.peek_kind().clone() {
                TokenKind::Authority => {
                    self.bump();
                    let (tier, non_derog, mode, _) = self.parse_authority_tier()?;
                    authority = Some((tier, non_derog));
                    preemption = Some(mode);
                }
                TokenKind::Domain => {
                    self.bump();
                    let (d, _) = self.expect_ident("domain name")?;
                    domain = Some(d);
                }
                TokenKind::Ident(kw) if kw == "by" => {
                    self.bump();
                    if let TokenKind::StringLit(s) = self.peek_kind().clone() {
                        self.bump();
                        proponent = Some(s);
                    } else {
                        let (p, _) = self.expect_ident("interpretation proponent")?;
                        proponent = Some(p);
                    }
                }
                TokenKind::Ident(kw) if kw == "cite" => {
                    self.bump();
                    let (c, _) = self.expect_string("interpretation citation")?;
                    cite = Some(c);
                }
                TokenKind::Ident(kw) if kw == "follows" => {
                    self.bump();
                    loop {
                        let (t, _) = self.parse_qualified_ident("holding name")?;
                        follows.push(t);
                        if !self.eat(&TokenKind::Comma) {
                            break;
                        }
                    }
                }
                TokenKind::Ident(kw) if kw == "delegated_by" => {
                    self.bump();
                    loop {
                        if let TokenKind::StringLit(s) = self.peek_kind().clone() {
                            self.bump();
                            delegated_by.push(s);
                        } else {
                            let (t, _) =
                                self.parse_qualified_ident("delegating authority or power")?;
                            delegated_by.push(t);
                        }
                        if !self.eat(&TokenKind::Comma) {
                            break;
                        }
                    }
                }
                other => {
                    return Err(ParseError {
                        message: format!(
                            "unexpected token in interpretation `{name}` header: {other:?}"
                        ),
                        span: self.peek().span.clone(),
                    });
                }
            }
        }

        let params = self.parse_params()?;
        self.expect(&TokenKind::Arrow, "'->'")?;
        let return_type = self.parse_type()?;
        let body = self.parse_block()?;
        let end = body.span.clone();

        Ok(InterpretationDecl {
            name,
            target,
            proponent,
            follows,
            delegated_by,
            authority,
            preemption,
            domain,
            params,
            return_type,
            body,
            cite,
            source_binding: Self::resolve_source_binding(attrs),
            prose: self.default_prose.clone(),
            span: start.merge(&end),
        })
    }

    fn parse_repeal_decl(&mut self, attrs: &[Attribute]) -> Result<RepealDecl, ParseError> {
        let start = self.expect(&TokenKind::Repeals, "'repeals'")?.span;
        let (target, _) = self.parse_qualified_ident("repealed rule name")?;
        let mut temporal = TemporalSpec::default();
        let mut grandfather_if = None;
        let mut authority = None;
        let mut preemption = None;

        while !self.check(&TokenKind::Semi) && !self.check(&TokenKind::Eof) {
            if self.parse_temporal_clauses(&mut temporal)? {
                continue;
            }
            match self.peek_kind() {
                TokenKind::GrandfatherIf => {
                    self.bump();
                    grandfather_if = Some(self.parse_expr()?);
                }
                TokenKind::Authority => {
                    self.bump();
                    let (tier, non_derog, mode, _) = self.parse_authority_tier()?;
                    authority = Some((tier, non_derog));
                    preemption = Some(mode);
                }
                other => {
                    return Err(ParseError {
                        message: format!("unexpected token in repeals declaration: {other:?}"),
                        span: self.peek().span.clone(),
                    });
                }
            }
        }

        let end = self.expect(&TokenKind::Semi, "';'")?.span;
        Ok(RepealDecl {
            target,
            temporal,
            grandfather_if,
            authority,
            preemption,
            cite: self.resolve_cite(attrs),
            span: start.merge(&end),
        })
    }

    fn parse_deontic_decl(&mut self, attrs: &[Attribute]) -> Result<DeonticDecl, ParseError> {
        let start = self.expect(&TokenKind::Deontic, "'deontic'")?.span;
        let (name, _) = self.expect_ident("deontic contract name")?;
        let params = self.parse_params()?;
        let mut temporal = TemporalSpec::default();
        let mut authority = None;
        let mut preemption = None;
        let mut domain = None;
        let mut delegated_by = Vec::new();

        while !self.check(&TokenKind::LBrace) && !self.check(&TokenKind::Eof) {
            if self.parse_temporal_clauses(&mut temporal)? {
                continue;
            }
            match self.peek_kind() {
                TokenKind::Authority => {
                    self.bump();
                    let (tier, non_derog, mode, _) = self.parse_authority_tier()?;
                    authority = Some((tier, non_derog));
                    preemption = Some(mode);
                }
                TokenKind::Domain => {
                    self.bump();
                    let (d, _) = self.expect_ident("domain name")?;
                    domain = Some(d);
                }
                TokenKind::Ident(kw) if kw == "delegated_by" => {
                    self.bump();
                    loop {
                        if let TokenKind::StringLit(s) = self.peek_kind().clone() {
                            self.bump();
                            delegated_by.push(s);
                        } else {
                            let (t, _) =
                                self.parse_qualified_ident("delegating authority or power")?;
                            delegated_by.push(t);
                        }
                        if !self.eat(&TokenKind::Comma) {
                            break;
                        }
                    }
                }
                other => {
                    return Err(ParseError {
                        message: format!("unexpected token in deontic header: {other:?}"),
                        span: self.peek().span.clone(),
                    });
                }
            }
        }

        self.expect(&TokenKind::LBrace, "'{'")?;
        let mut clauses = Vec::new();
        while !self.check(&TokenKind::RBrace) && !self.check(&TokenKind::Eof) {
            clauses.push(self.parse_deontic_clause()?);
            self.eat(&TokenKind::Semi);
        }
        let end = self.expect(&TokenKind::RBrace, "'}'")?.span;

        Ok(DeonticDecl {
            name,
            params,
            authority,
            preemption,
            domain,
            delegated_by,
            temporal,
            clauses,
            cite: self.resolve_cite(attrs),
            source_binding: Self::resolve_source_binding(attrs),
            prose: self.default_prose.clone(),
            span: start.merge(&end),
        })
    }

    fn parse_deontic_clause(&mut self) -> Result<DeonticClause, ParseError> {
        let start = self.peek().span.clone();
        let kind = match self.peek_kind() {
            TokenKind::Obligation => {
                self.bump();
                NormKind::Obligation
            }
            TokenKind::Prohibition => {
                self.bump();
                NormKind::Prohibition
            }
            TokenKind::Permission => {
                self.bump();
                NormKind::Permission
            }
            TokenKind::Ident(s) if s == "power" => {
                self.bump();
                NormKind::Power
            }
            TokenKind::Ident(s) if s == "immunity" => {
                self.bump();
                NormKind::Immunity
            }
            other => {
                return Err(ParseError {
                    message: format!(
                        "expected 'obligation', 'prohibition', 'permission', 'power', or 'immunity', found {other:?}"
                    ),
                    span: start,
                });
            }
        };

        let (id, _) = self.expect_ident("norm clause id")?;
        self.expect(&TokenKind::Colon, "':'")?;

        let mut bearer: Option<Expr> = None;
        let mut beneficiary: Option<Expr> = None;
        let mut condition: Option<Expr> = None;

        loop {
            match self.peek_kind() {
                TokenKind::Bearer => {
                    self.bump();
                    bearer = Some(self.parse_expr_no_struct()?);
                }
                TokenKind::Beneficiary => {
                    self.bump();
                    beneficiary = Some(self.parse_expr_no_struct()?);
                }
                TokenKind::When => {
                    self.bump();
                    condition = Some(self.parse_expr_no_struct()?);
                }
                _ => break,
            }
        }

        let bearer = bearer.ok_or_else(|| ParseError {
            message: format!("norm clause '{id}' is missing 'bearer <party>'"),
            span: start.clone(),
        })?;

        match kind {
            NormKind::Obligation => {
                self.expect(&TokenKind::Must, "'must'")?;
            }
            NormKind::Prohibition => {
                self.expect(&TokenKind::MustNot, "'must_not'")?;
            }
            NormKind::Permission => {
                self.expect(&TokenKind::May, "'may'")?;
            }
            NormKind::Power => {
                if self.eat(&TokenKind::May) {
                    // `may` already consumed
                } else if matches!(self.peek_kind(), TokenKind::Ident(s) if s == "delegates" || s == "may_enact")
                {
                    self.bump();
                } else {
                    return Err(ParseError {
                        message: format!(
                            "power clause '{id}' expects 'delegates', 'may_enact', or 'may', found {:?}",
                            self.peek_kind()
                        ),
                        span: self.peek().span.clone(),
                    });
                }
            }
            NormKind::Immunity => {
                if matches!(self.peek_kind(), TokenKind::Ident(s) if s == "immune_from") {
                    self.bump();
                } else {
                    return Err(ParseError {
                        message: format!(
                            "immunity clause '{id}' expects 'immune_from', found {:?}",
                            self.peek_kind()
                        ),
                        span: self.peek().span.clone(),
                    });
                }
            }
        }

        let action = self.parse_action_pattern()?;
        let mut end = action.span.clone();

        let deadline = if self.eat(&TokenKind::Within) {
            let dstart = self.tokens[self.pos.saturating_sub(1)].span.clone();
            let mut business_days_calendar: Option<String> = None;
            let duration = if matches!(self.peek_kind(), TokenKind::IntLit(_))
                && matches!(self.peek_at(1), TokenKind::Dot)
                && matches!(
                    self.peek_at(2),
                    TokenKind::Ident(u) if u == "business_days" || u == "business_day"
                ) {
                let tok = self.bump();
                let n = match tok.kind {
                    TokenKind::IntLit(v) => v,
                    _ => 0,
                };
                self.bump(); // '.'
                let unit_tok = self.bump(); // 'business_days' | 'business_day'
                let mut dspan = tok.span.merge(&unit_tok.span);
                let cal = if self.eat(&TokenKind::LParen) {
                    let (cname, _) = self.expect_ident("calendar name")?;
                    let rp = self.expect(&TokenKind::RParen, "')'")?;
                    dspan = dspan.merge(&rp.span);
                    cname
                } else {
                    "USFederal".to_string()
                };
                business_days_calendar = Some(cal);
                Expr {
                    kind: ExprKind::IntLit(n),
                    span: dspan,
                }
            } else {
                self.parse_expr_no_struct()?
            };
            self.expect(&TokenKind::Of, "'of'")?;
            let (trigger_event, mut tend) = self.expect_ident("trigger event name")?;
            if business_days_calendar.is_some()
                && matches!(self.peek_kind(), TokenKind::Ident(s) if s == "using")
            {
                self.bump();
                let (cname, cspan) = self.expect_ident("calendar name")?;
                business_days_calendar = Some(cname);
                tend = cspan;
            }
            let rollover = if matches!(self.peek_kind(), TokenKind::Ident(s) if s == "rollover") {
                let rtok = self.bump();
                let (dir, cal, rspan) = match self.peek_kind() {
                    TokenKind::Ident(s) if s == "prev" || s == "previous" => {
                        self.bump();
                        let (cname, cspan) = self.expect_ident("rollover calendar name")?;
                        (DeadlineRollover::PrevBusinessDay, cname, cspan)
                    }
                    TokenKind::Ident(s) if s == "next" => {
                        self.bump();
                        let (cname, cspan) = self.expect_ident("rollover calendar name")?;
                        (DeadlineRollover::NextBusinessDay, cname, cspan)
                    }
                    TokenKind::Ident(_) => {
                        let (cname, cspan) = self.expect_ident("rollover calendar name")?;
                        (DeadlineRollover::NextBusinessDay, cname, cspan)
                    }
                    _ => (
                        DeadlineRollover::NextBusinessDay,
                        "USFederal".to_string(),
                        rtok.span,
                    ),
                };
                tend = rspan;
                Some((dir, cal))
            } else {
                None
            };
            end = tend.clone();
            Some(DeadlineSpec {
                duration,
                trigger_event,
                business_days_calendar,
                rollover,
                span: dstart.merge(&tend),
            })
        } else {
            None
        };

        if self.eat(&TokenKind::When) {
            let extra = self.parse_expr_no_struct()?;
            end = extra.span.clone();
            condition = Some(match condition {
                Some(prev) => {
                    let s = prev.span.merge(&extra.span);
                    Expr {
                        kind: ExprKind::Binary {
                            op: BinaryOp::And,
                            left: Box::new(prev),
                            right: Box::new(extra),
                        },
                        span: s,
                    }
                }
                None => extra,
            });
        }

        let on_breach = if self.eat(&TokenKind::OnBreach) {
            self.expect(&TokenKind::FatArrow, "'=>'")?;
            let handler = if self.eat(&TokenKind::Remedy) {
                let mut remedies = Vec::new();
                loop {
                    let pat = self.parse_action_pattern()?;
                    end = pat.span.clone();
                    remedies.push(pat);
                    if !self.eat(&TokenKind::Plus) {
                        break;
                    }
                }
                BreachHandler::Remedy(remedies)
            } else if self.eat(&TokenKind::LBrace) {
                let mut sub = Vec::new();
                while !self.check(&TokenKind::RBrace) && !self.check(&TokenKind::Eof) {
                    sub.push(self.parse_deontic_clause()?);
                    self.eat(&TokenKind::Semi);
                }
                end = self.expect(&TokenKind::RBrace, "'}'")?.span;
                BreachHandler::Block(sub)
            } else {
                let sub = self.parse_deontic_clause()?;
                end = sub.span.clone();
                BreachHandler::Clause(Box::new(sub))
            };
            Some(Box::new(handler))
        } else {
            None
        };

        Ok(DeonticClause {
            id,
            kind,
            bearer,
            beneficiary,
            action,
            condition,
            deadline,
            on_breach,
            span: start.merge(&end),
        })
    }

    fn parse_action_pattern(&mut self) -> Result<ActionPattern, ParseError> {
        let (name, start) = self.expect_ident("action name")?;
        let mut end = start.clone();
        let mut args = Vec::new();
        if self.eat(&TokenKind::LParen) {
            while !self.check(&TokenKind::RParen) && !self.check(&TokenKind::Eof) {
                args.push(self.parse_expr()?);
                if !self.eat(&TokenKind::Comma) {
                    break;
                }
            }
            end = self.expect(&TokenKind::RParen, "')'")?.span;
        }
        Ok(ActionPattern {
            name,
            args,
            span: start.merge(&end),
        })
    }

    fn parse_verify_decl(&mut self, attrs: &[Attribute]) -> Result<VerifyDecl, ParseError> {
        let start = self.expect(&TokenKind::Verify, "'verify'")?.span;
        let (name, _) = self.expect_string("verification property name")?;
        self.expect(&TokenKind::LBrace, "'{'")?;

        let kind = match self.peek_kind() {
            TokenKind::Forall => {
                self.bump();
                let mut vars = Vec::new();
                loop {
                    let (vname, vstart) = self.expect_ident("quantified variable")?;
                    self.expect(&TokenKind::Colon, "':'")?;
                    let ty = self.parse_type()?;
                    let vspan = vstart.merge(ty.span());
                    vars.push(QuantVar {
                        name: vname,
                        ty,
                        span: vspan,
                    });
                    if !self.eat(&TokenKind::Comma) {
                        break;
                    }
                }
                let guard = if self.eat(&TokenKind::Where) {
                    Some(self.parse_expr_no_struct()?)
                } else {
                    None
                };
                let block = self.parse_block()?;
                let body = if block.stmts.is_empty()
                    && let Some(tail) = block.tail
                {
                    *tail
                } else {
                    let span = block.span.clone();
                    Expr {
                        kind: ExprKind::Block(block),
                        span,
                    }
                };
                VerifyKind::Forall {
                    vars,
                    guard: guard.map(Box::new),
                    body: Box::new(body),
                }
            }
            TokenKind::ForbidRetroactive => {
                self.bump();
                let domain = if self.eat(&TokenKind::Where) {
                    self.expect(&TokenKind::Domain, "'domain'")?;
                    self.expect(&TokenKind::EqEq, "'=='")?;
                    let (d, _) = self.expect_ident("domain name")?;
                    Some(d)
                } else {
                    None
                };
                self.eat(&TokenKind::Semi);
                VerifyKind::ForbidRetroactive { domain }
            }
            TokenKind::NoConflicts => {
                self.bump();
                self.eat(&TokenKind::Semi);
                VerifyKind::NoConflicts
            }
            TokenKind::DeonticConsistent => {
                self.bump();
                let (target, _) = self.parse_qualified_ident("deontic contract name")?;
                self.eat(&TokenKind::Semi);
                VerifyKind::DeonticConsistent { target }
            }
            TokenKind::Ident(kw) if kw == "no_zombie_precedent" => {
                self.bump();
                self.eat(&TokenKind::Semi);
                VerifyKind::NoZombiePrecedent
            }
            TokenKind::Ident(kw) if kw == "no_circuit_split" => {
                self.bump();
                let target = if matches!(self.peek_kind(), TokenKind::Ident(w) if w == "on") {
                    self.bump();
                    if let TokenKind::StringLit(s) = self.peek_kind().clone() {
                        self.bump();
                        Some(s)
                    } else {
                        let (t, _) = self.parse_qualified_ident("target citation or rule")?;
                        Some(t)
                    }
                } else {
                    None
                };
                self.eat(&TokenKind::Semi);
                VerifyKind::NoCircuitSplit { target }
            }
            TokenKind::Ident(kw) if kw == "preemption_sound" => {
                self.bump();
                let target = if matches!(self.peek_kind(), TokenKind::Ident(w) if w == "on") {
                    self.bump();
                    let (t, _) = self.parse_qualified_ident("target rule name")?;
                    Some(t)
                } else {
                    None
                };
                self.eat(&TokenKind::Semi);
                VerifyKind::PreemptionSound { target }
            }
            other => {
                return Err(ParseError {
                    message: format!(
                        "expected 'forall', 'forbid_retroactive', 'no_conflicts', 'deontic_consistent', 'no_zombie_precedent', 'no_circuit_split', or 'preemption_sound', found {other:?}"
                    ),
                    span: self.peek().span.clone(),
                });
            }
        };

        let end = self.expect(&TokenKind::RBrace, "'}'")?.span;
        Ok(VerifyDecl {
            name,
            kind,
            cite: self.resolve_cite(attrs),
            span: start.merge(&end),
        })
    }

    fn parse_optimize_decl(&mut self, attrs: &[Attribute]) -> Result<OptimizeDecl, ParseError> {
        let start = self.expect(&TokenKind::Optimize, "'optimize'")?.span;
        let (name, _) = self.expect_string("optimization objective name")?;
        self.expect(&TokenKind::LBrace, "'{'")?;

        let direction = match self.peek_kind() {
            TokenKind::Maximize => {
                self.bump();
                OptimizeDirection::Maximize
            }
            TokenKind::Minimize => {
                self.bump();
                OptimizeDirection::Minimize
            }
            other => {
                return Err(ParseError {
                    message: format!("expected 'maximize' or 'minimize', found {other:?}"),
                    span: self.peek().span.clone(),
                });
            }
        };

        self.expect(&TokenKind::Forall, "'forall'")?;
        let mut vars = Vec::new();
        loop {
            let (vname, vstart) = self.expect_ident("decision variable")?;
            self.expect(&TokenKind::Colon, "':'")?;
            let ty = self.parse_type()?;
            let vspan = vstart.merge(ty.span());
            vars.push(QuantVar {
                name: vname,
                ty,
                span: vspan,
            });
            if !self.eat(&TokenKind::Comma) {
                break;
            }
        }
        let guard = if self.eat(&TokenKind::Where) {
            Some(self.parse_expr_no_struct()?)
        } else {
            None
        };
        let block = self.parse_block()?;
        let objective = if block.stmts.is_empty()
            && let Some(tail) = block.tail
        {
            *tail
        } else {
            let span = block.span.clone();
            Expr {
                kind: ExprKind::Block(block),
                span,
            }
        };
        let end = self.expect(&TokenKind::RBrace, "'}'")?.span;
        Ok(OptimizeDecl {
            name,
            direction,
            vars,
            guard: guard.map(Box::new),
            objective: Box::new(objective),
            cite: self.resolve_cite(attrs),
            span: start.merge(&end),
        })
    }

    fn parse_test_decl(&mut self, attrs: &[Attribute]) -> Result<TestDecl, ParseError> {
        let start = self.expect(&TokenKind::Test, "'test'")?.span;
        let (name, _) = self.expect_string("test name")?;
        let body = self.parse_block()?;
        let end = body.span.clone();
        Ok(TestDecl {
            name,
            body,
            cite: self.resolve_cite(attrs),
            span: start.merge(&end),
        })
    }

    fn parse_type(&mut self) -> Result<TypeExpr, ParseError> {
        let base = self.parse_base_type()?;
        if self.eat(&TokenKind::In) {
            let min = self.parse_unary()?;
            let inclusive = if self.eat(&TokenKind::DotDotEq) {
                true
            } else {
                self.expect(&TokenKind::DotDot, "'..' or '..='")?;
                false
            };
            let max = self.parse_unary()?;
            let span = base.span().merge(&max.span);
            Ok(TypeExpr::Bounded {
                inner: Box::new(base),
                min: Box::new(min),
                max: Box::new(max),
                inclusive,
                span,
            })
        } else {
            Ok(base)
        }
    }

    fn parse_base_type(&mut self) -> Result<TypeExpr, ParseError> {
        let (name, start) = self.expect_ident("type name")?;
        match name.as_str() {
            "Money" => {
                let (currency, end) = if self.eat(&TokenKind::Lt) {
                    let (c, _) = self.expect_ident("currency code")?;
                    let e = self.expect(&TokenKind::Gt, "'>'")?.span;
                    (c, e)
                } else {
                    ("USD".to_string(), start.clone())
                };
                Ok(TypeExpr::Money {
                    currency,
                    span: start.merge(&end),
                })
            }
            "Proven" => {
                self.expect(&TokenKind::Lt, "'<'")?;
                let inner = self.parse_type()?;
                self.expect(&TokenKind::Comma, "','")?;
                let (std_name, std_span) = self.expect_ident("evidence standard")?;
                let standard =
                    EvidenceStandard::from_name(&std_name).ok_or_else(|| ParseError {
                        message: format!("unknown evidentiary standard '{std_name}'"),
                        span: std_span,
                    })?;
                let end = self.expect(&TokenKind::Gt, "'>'")?.span;
                Ok(TypeExpr::Proven {
                    inner: Box::new(inner),
                    standard,
                    span: start.merge(&end),
                })
            }
            "Presumed" => {
                self.expect(&TokenKind::Lt, "'<'")?;
                let inner = self.parse_type()?;
                let mut default_expr = None;
                let mut rebuttable_by = None;
                let mut standard = EvidenceStandard::Preponderance;

                while self.eat(&TokenKind::Comma) {
                    if self.eat(&TokenKind::Default) {
                        self.expect(&TokenKind::Eq, "'='")?;
                        default_expr = Some(Box::new(self.parse_expr()?));
                    } else if self.eat(&TokenKind::RebuttableBy) {
                        self.eat(&TokenKind::Eq);
                        let (party, _) = self.expect_ident("rebutting party")?;
                        rebuttable_by = Some(party);
                        if self.eat(&TokenKind::At) {
                            let (std_name, std_span) = self.expect_ident("evidence standard")?;
                            standard = EvidenceStandard::from_name(&std_name).ok_or_else(|| {
                                ParseError {
                                    message: format!("unknown evidentiary standard '{std_name}'"),
                                    span: std_span,
                                }
                            })?;
                        }
                    } else {
                        let (std_name, std_span) = self.expect_ident("evidence standard")?;
                        standard =
                            EvidenceStandard::from_name(&std_name).ok_or_else(|| ParseError {
                                message: format!("unknown evidentiary standard '{std_name}'"),
                                span: std_span,
                            })?;
                    }
                }
                let end = self.expect(&TokenKind::Gt, "'>'")?.span;
                Ok(TypeExpr::Presumed {
                    inner: Box::new(inner),
                    default_expr,
                    rebuttable_by,
                    standard,
                    span: start.merge(&end),
                })
            }
            "List" => {
                self.expect(&TokenKind::Lt, "'<'")?;
                let inner = self.parse_type()?;
                let end = self.expect(&TokenKind::Gt, "'>'")?.span;
                Ok(TypeExpr::List(Box::new(inner), start.merge(&end)))
            }
            "Map" => {
                self.expect(&TokenKind::Lt, "'<'")?;
                let k = self.parse_type()?;
                self.expect(&TokenKind::Comma, "','")?;
                let v = self.parse_type()?;
                let end = self.expect(&TokenKind::Gt, "'>'")?.span;
                Ok(TypeExpr::Map(Box::new(k), Box::new(v), start.merge(&end)))
            }
            _ => {
                let mut full_name = name;
                let mut end = start.clone();
                while self.eat(&TokenKind::ColonColon) {
                    let (seg, seg_span) = self.expect_ident("qualified type name")?;
                    full_name.push_str("::");
                    full_name.push_str(&seg);
                    end = seg_span;
                }
                Ok(TypeExpr::Named(full_name, start.merge(&end)))
            }
        }
    }

    fn parse_block(&mut self) -> Result<Block, ParseError> {
        let start = self.expect(&TokenKind::LBrace, "'{'")?.span;
        let mut stmts = Vec::new();
        let mut tail = None;

        while !self.check(&TokenKind::RBrace) && !self.check(&TokenKind::Eof) {
            match self.peek_kind() {
                TokenKind::Let => {
                    let stmt_start = self.bump().span;
                    let (name, _) = self.expect_ident("variable name")?;
                    let ty = if self.eat(&TokenKind::Colon) {
                        Some(self.parse_type()?)
                    } else {
                        None
                    };
                    self.expect(&TokenKind::Eq, "'='")?;
                    let value = self.parse_expr()?;
                    let stmt_end = self.expect(&TokenKind::Semi, "';'")?.span;
                    stmts.push(Stmt::Let {
                        name,
                        ty,
                        value,
                        span: stmt_start.merge(&stmt_end),
                    });
                }
                TokenKind::Require => {
                    let req_start = self.bump().span;
                    let cond = self.parse_expr()?;
                    self.expect(&TokenKind::Else, "'else'")?;
                    self.eat(&TokenKind::Return);
                    let else_expr = self.parse_expr()?;
                    let req_end = self.expect(&TokenKind::Semi, "';'")?.span;
                    stmts.push(Stmt::Require {
                        cond,
                        else_expr,
                        span: req_start.merge(&req_end),
                    });
                }
                TokenKind::Return => {
                    let ret_start = self.bump().span;
                    let value = self.parse_expr()?;
                    let ret_end = if self.eat(&TokenKind::Semi) {
                        self.tokens[self.pos.saturating_sub(1)].span.clone()
                    } else {
                        value.span.clone()
                    };
                    stmts.push(Stmt::Return {
                        value,
                        span: ret_start.merge(&ret_end),
                    });
                }
                _ => {
                    let expr = self.parse_expr()?;
                    if self.eat(&TokenKind::Semi) {
                        let span = expr.span.clone();
                        stmts.push(Stmt::Expr { expr, span });
                    } else if self.check(&TokenKind::RBrace) {
                        tail = Some(Box::new(expr));
                        break;
                    } else if matches!(
                        expr.kind,
                        ExprKind::If { .. } | ExprKind::Match { .. } | ExprKind::Block(_)
                    ) {
                        let span = expr.span.clone();
                        stmts.push(Stmt::Expr { expr, span });
                    } else {
                        return Err(ParseError {
                            message: format!(
                                "expected ';' or '}}' after expression, found {:?}",
                                self.peek_kind()
                            ),
                            span: self.peek().span.clone(),
                        });
                    }
                }
            }
        }

        let end = self.expect(&TokenKind::RBrace, "'}'")?.span;
        Ok(Block {
            stmts,
            tail,
            span: start.merge(&end),
        })
    }

    fn parse_expr(&mut self) -> Result<Expr, ParseError> {
        self.parse_or(true)
    }

    fn parse_expr_no_struct(&mut self) -> Result<Expr, ParseError> {
        self.parse_or(false)
    }

    fn parse_or(&mut self, allow_struct: bool) -> Result<Expr, ParseError> {
        let mut left = self.parse_and(allow_struct)?;
        while self.eat(&TokenKind::OrOr) {
            let right = self.parse_and(allow_struct)?;
            let span = left.span.merge(&right.span);
            left = Expr {
                kind: ExprKind::Binary {
                    op: BinaryOp::Or,
                    left: Box::new(left),
                    right: Box::new(right),
                },
                span,
            };
        }
        Ok(left)
    }

    fn parse_and(&mut self, allow_struct: bool) -> Result<Expr, ParseError> {
        let mut left = self.parse_comparison(allow_struct)?;
        while self.eat(&TokenKind::AndAnd) {
            let right = self.parse_comparison(allow_struct)?;
            let span = left.span.merge(&right.span);
            left = Expr {
                kind: ExprKind::Binary {
                    op: BinaryOp::And,
                    left: Box::new(left),
                    right: Box::new(right),
                },
                span,
            };
        }
        Ok(left)
    }

    fn parse_comparison(&mut self, allow_struct: bool) -> Result<Expr, ParseError> {
        let mut left = self.parse_additive(allow_struct)?;
        loop {
            if self.eat(&TokenKind::In) {
                let list = self.parse_additive(allow_struct)?;
                let span = left.span.merge(&list.span);
                left = Expr {
                    kind: ExprKind::InList {
                        item: Box::new(left),
                        list: Box::new(list),
                    },
                    span,
                };
                continue;
            }
            let op = match self.peek_kind() {
                TokenKind::EqEq => BinaryOp::Eq,
                TokenKind::BangEq => BinaryOp::Ne,
                TokenKind::Lt => BinaryOp::Lt,
                TokenKind::LtEq => BinaryOp::Le,
                TokenKind::Gt => BinaryOp::Gt,
                TokenKind::GtEq => BinaryOp::Ge,
                _ => break,
            };
            self.bump();
            let right = self.parse_additive(allow_struct)?;
            let span = left.span.merge(&right.span);
            left = Expr {
                kind: ExprKind::Binary {
                    op,
                    left: Box::new(left),
                    right: Box::new(right),
                },
                span,
            };
        }
        Ok(left)
    }

    fn parse_additive(&mut self, allow_struct: bool) -> Result<Expr, ParseError> {
        let mut left = self.parse_multiplicative(allow_struct)?;
        loop {
            let op = match self.peek_kind() {
                TokenKind::Plus => BinaryOp::Add,
                TokenKind::Minus => BinaryOp::Sub,
                _ => break,
            };
            self.bump();
            let right = self.parse_multiplicative(allow_struct)?;
            let span = left.span.merge(&right.span);
            left = Expr {
                kind: ExprKind::Binary {
                    op,
                    left: Box::new(left),
                    right: Box::new(right),
                },
                span,
            };
        }
        Ok(left)
    }

    fn parse_multiplicative(&mut self, allow_struct: bool) -> Result<Expr, ParseError> {
        let mut left = self.parse_unary_impl(allow_struct)?;
        loop {
            let op = match self.peek_kind() {
                TokenKind::Star => BinaryOp::Mul,
                TokenKind::Slash => BinaryOp::Div,
                _ => break,
            };
            self.bump();
            let right = self.parse_unary_impl(allow_struct)?;
            let span = left.span.merge(&right.span);
            left = Expr {
                kind: ExprKind::Binary {
                    op,
                    left: Box::new(left),
                    right: Box::new(right),
                },
                span,
            };
        }
        Ok(left)
    }

    fn parse_unary(&mut self) -> Result<Expr, ParseError> {
        self.parse_unary_impl(true)
    }

    fn parse_unary_impl(&mut self, allow_struct: bool) -> Result<Expr, ParseError> {
        match self.peek_kind() {
            TokenKind::Minus => {
                let start = self.bump().span;
                let expr = self.parse_unary_impl(allow_struct)?;
                let span = start.merge(&expr.span);
                Ok(Expr {
                    kind: ExprKind::Unary {
                        op: UnaryOp::Neg,
                        expr: Box::new(expr),
                    },
                    span,
                })
            }
            TokenKind::Bang => {
                let start = self.bump().span;
                let expr = self.parse_unary_impl(allow_struct)?;
                let span = start.merge(&expr.span);
                Ok(Expr {
                    kind: ExprKind::Unary {
                        op: UnaryOp::Not,
                        expr: Box::new(expr),
                    },
                    span,
                })
            }
            _ => self.parse_postfix(allow_struct),
        }
    }

    fn parse_postfix(&mut self, allow_struct: bool) -> Result<Expr, ParseError> {
        let mut expr = self.parse_primary(allow_struct)?;
        loop {
            if self.eat(&TokenKind::LParen) {
                let mut args = Vec::new();
                while !self.check(&TokenKind::RParen) && !self.check(&TokenKind::Eof) {
                    args.push(self.parse_expr()?);
                    if !self.eat(&TokenKind::Comma) {
                        break;
                    }
                }
                let end = self.expect(&TokenKind::RParen, "')'")?.span;
                let span = expr.span.merge(&end);
                expr = Expr {
                    kind: ExprKind::Call {
                        callee: Box::new(expr),
                        args,
                    },
                    span,
                };
            } else if self.eat(&TokenKind::Dot) {
                let (field, fspan) = self.expect_ident("field or unit name")?;
                let span = expr.span.merge(&fspan);
                // Convert `5.days`, `15.ft`, `12.5.sqft`, etc. directly into typed Duration/Physical literals
                if let Some(converted) = try_numeric_unit(&expr.kind, &field) {
                    expr = Expr {
                        kind: converted,
                        span,
                    };
                } else {
                    expr = Expr {
                        kind: ExprKind::FieldAccess {
                            target: Box::new(expr),
                            field,
                        },
                        span,
                    };
                }
            } else if self.eat(&TokenKind::LBracket) {
                let index = self.parse_expr()?;
                let end = self.expect(&TokenKind::RBracket, "']'")?.span;
                let span = expr.span.merge(&end);
                expr = Expr {
                    kind: ExprKind::Index {
                        target: Box::new(expr),
                        index: Box::new(index),
                    },
                    span,
                };
            } else {
                break;
            }
        }
        Ok(expr)
    }

    fn parse_primary(&mut self, allow_struct: bool) -> Result<Expr, ParseError> {
        let tok = self.peek().clone();
        match tok.kind {
            TokenKind::IntLit(v) => {
                self.bump();
                Ok(Expr {
                    kind: ExprKind::IntLit(v),
                    span: tok.span,
                })
            }
            TokenKind::DecimalLit(s) => {
                self.bump();
                Ok(Expr {
                    kind: ExprKind::DecimalLit(s),
                    span: tok.span,
                })
            }
            TokenKind::MoneyLit { currency, amount } => {
                self.bump();
                Ok(Expr {
                    kind: ExprKind::MoneyLit { currency, amount },
                    span: tok.span,
                })
            }
            TokenKind::PercentLit(s) => {
                self.bump();
                Ok(Expr {
                    kind: ExprKind::PercentLit(s),
                    span: tok.span,
                })
            }
            TokenKind::DateLit { year, month, day } => {
                self.bump();
                Ok(Expr {
                    kind: ExprKind::DateLit(DateValue { year, month, day }),
                    span: tok.span,
                })
            }
            TokenKind::True => {
                self.bump();
                Ok(Expr {
                    kind: ExprKind::BoolLit(true),
                    span: tok.span,
                })
            }
            TokenKind::False => {
                self.bump();
                Ok(Expr {
                    kind: ExprKind::BoolLit(false),
                    span: tok.span,
                })
            }
            TokenKind::Unknown => {
                self.bump();
                Ok(Expr {
                    kind: ExprKind::UnknownLit,
                    span: tok.span,
                })
            }
            TokenKind::StringLit(s) => {
                self.bump();
                Ok(Expr {
                    kind: ExprKind::StringLit(s),
                    span: tok.span,
                })
            }
            TokenKind::LParen => {
                self.bump();
                let inner = self.parse_expr()?;
                self.expect(&TokenKind::RParen, "')'")?;
                Ok(inner)
            }
            TokenKind::LBracket => {
                let start = self.bump().span;
                let mut elems = Vec::new();
                while !self.check(&TokenKind::RBracket) && !self.check(&TokenKind::Eof) {
                    elems.push(self.parse_expr()?);
                    if !self.eat(&TokenKind::Comma) {
                        break;
                    }
                }
                let end = self.expect(&TokenKind::RBracket, "']'")?.span;
                Ok(Expr {
                    kind: ExprKind::ListLit(elems),
                    span: start.merge(&end),
                })
            }
            TokenKind::OrOr => {
                // Zero-arg lambda: `|| expr`
                let start = self.bump().span;
                let body = self.parse_expr()?;
                let span = start.merge(&body.span);
                Ok(Expr {
                    kind: ExprKind::Lambda {
                        params: Vec::new(),
                        body: Box::new(body),
                    },
                    span,
                })
            }
            TokenKind::Pipe => {
                // Lambda: `|a, b| expr`
                let start = self.bump().span;
                let mut params = Vec::new();
                while !self.check(&TokenKind::Pipe) && !self.check(&TokenKind::Eof) {
                    let (p, _) = self.expect_ident("lambda parameter")?;
                    params.push(p);
                    if !self.eat(&TokenKind::Comma) {
                        break;
                    }
                }
                self.expect(&TokenKind::Pipe, "'|'")?;
                let body = self.parse_expr()?;
                let span = start.merge(&body.span);
                Ok(Expr {
                    kind: ExprKind::Lambda {
                        params,
                        body: Box::new(body),
                    },
                    span,
                })
            }
            TokenKind::If => self.parse_if(),
            TokenKind::Match => self.parse_match(),
            TokenKind::LBrace => {
                let block = self.parse_block()?;
                let span = block.span.clone();
                Ok(Expr {
                    kind: ExprKind::Block(block),
                    span,
                })
            }
            TokenKind::Discretionary => self.parse_discretionary(),
            TokenKind::Presumed => self.parse_presumed_expr(),
            TokenKind::Ident(first) => {
                self.bump();
                if self.check(&TokenKind::ColonColon) {
                    let mut segs = vec![first];
                    let mut end = tok.span.clone();
                    while self.eat(&TokenKind::ColonColon) {
                        let (seg, s) = self.expect_ident("path segment")?;
                        segs.push(seg);
                        end = s;
                    }
                    let last_is_type = segs
                        .last()
                        .and_then(|s| s.chars().next())
                        .is_some_and(|c| c.is_ascii_uppercase());
                    if allow_struct
                        && last_is_type
                        && self.check(&TokenKind::LBrace)
                        && self.looks_like_struct_lit()
                    {
                        self.bump(); // '{'
                        let mut fields = Vec::new();
                        while !self.check(&TokenKind::RBrace) && !self.check(&TokenKind::Eof) {
                            let (fname, _) = self.expect_ident("struct field name")?;
                            self.expect(&TokenKind::Colon, "':'")?;
                            let fval = self.parse_expr()?;
                            fields.push((fname, fval));
                            if !self.eat(&TokenKind::Comma) {
                                break;
                            }
                        }
                        let close_end = self.expect(&TokenKind::RBrace, "'}'")?.span;
                        Ok(Expr {
                            kind: ExprKind::StructLit {
                                name: segs.join("::"),
                                fields,
                            },
                            span: tok.span.merge(&close_end),
                        })
                    } else {
                        Ok(Expr {
                            kind: ExprKind::Path(segs),
                            span: tok.span.merge(&end),
                        })
                    }
                } else if allow_struct && first == "map" && self.check(&TokenKind::LBrace) {
                    self.bump(); // '{'
                    let mut entries = Vec::new();
                    while !self.check(&TokenKind::RBrace) && !self.check(&TokenKind::Eof) {
                        let k = self.parse_expr()?;
                        self.expect(&TokenKind::FatArrow, "'=>'")?;
                        let v = self.parse_expr()?;
                        entries.push((k, v));
                        if !self.eat(&TokenKind::Comma) {
                            break;
                        }
                    }
                    let close_end = self.expect(&TokenKind::RBrace, "'}'")?.span;
                    Ok(Expr {
                        kind: ExprKind::MapLit(entries),
                        span: tok.span.merge(&close_end),
                    })
                } else if allow_struct
                    && first.chars().next().is_some_and(|c| c.is_ascii_uppercase())
                    && self.check(&TokenKind::LBrace)
                    && self.looks_like_struct_lit()
                {
                    self.bump(); // '{'
                    let mut fields = Vec::new();
                    while !self.check(&TokenKind::RBrace) && !self.check(&TokenKind::Eof) {
                        let (fname, _) = self.expect_ident("struct field name")?;
                        self.expect(&TokenKind::Colon, "':'")?;
                        let fval = self.parse_expr()?;
                        fields.push((fname, fval));
                        if !self.eat(&TokenKind::Comma) {
                            break;
                        }
                    }
                    let end = self.expect(&TokenKind::RBrace, "'}'")?.span;
                    Ok(Expr {
                        kind: ExprKind::StructLit {
                            name: first,
                            fields,
                        },
                        span: tok.span.merge(&end),
                    })
                } else {
                    Ok(Expr {
                        kind: ExprKind::Ident(first),
                        span: tok.span,
                    })
                }
            }
            other => Err(ParseError {
                message: format!("expected expression, found {other:?}"),
                span: tok.span,
            }),
        }
    }

    fn looks_like_struct_lit(&self) -> bool {
        // After `{`: either `}` or `<ident> :`
        matches!(self.peek_at(1), TokenKind::RBrace)
            || (matches!(
                self.peek_at(1),
                TokenKind::Ident(_)
                    | TokenKind::Domain
                    | TokenKind::Default
                    | TokenKind::Priority
                    | TokenKind::Party
            ) && matches!(self.peek_at(2), TokenKind::Colon))
    }

    fn parse_if(&mut self) -> Result<Expr, ParseError> {
        let start = self.expect(&TokenKind::If, "'if'")?.span;
        let cond = self.parse_expr_no_struct()?;
        let then_branch = self.parse_block()?;
        let mut end = then_branch.span.clone();
        let else_branch = if self.eat(&TokenKind::Else) {
            if self.check(&TokenKind::If) {
                let nested = self.parse_if()?;
                end = nested.span.clone();
                Some(Box::new(nested))
            } else {
                let eb = self.parse_block()?;
                end = eb.span.clone();
                Some(Box::new(Expr {
                    span: eb.span.clone(),
                    kind: ExprKind::Block(eb),
                }))
            }
        } else {
            None
        };
        Ok(Expr {
            kind: ExprKind::If {
                cond: Box::new(cond),
                then_branch,
                else_branch,
            },
            span: start.merge(&end),
        })
    }

    fn parse_match(&mut self) -> Result<Expr, ParseError> {
        let start = self.expect(&TokenKind::Match, "'match'")?.span;
        let scrutinee = self.parse_expr_no_struct()?;
        self.expect(&TokenKind::LBrace, "'{'")?;
        let mut arms = Vec::new();
        while !self.check(&TokenKind::RBrace) && !self.check(&TokenKind::Eof) {
            let pstart = self.peek().span.clone();
            let pattern = self.parse_pattern()?;
            self.expect(&TokenKind::FatArrow, "'=>'")?;
            let body = self.parse_expr()?;
            let span = pstart.merge(&body.span);
            arms.push(MatchArm {
                pattern,
                body,
                span,
            });
            self.eat(&TokenKind::Comma);
        }
        let end = self.expect(&TokenKind::RBrace, "'}'")?.span;
        Ok(Expr {
            kind: ExprKind::Match {
                scrutinee: Box::new(scrutinee),
                arms,
            },
            span: start.merge(&end),
        })
    }

    fn parse_pattern(&mut self) -> Result<Pattern, ParseError> {
        let tok = self.peek().clone();
        match tok.kind {
            TokenKind::Ident(s) if s == "_" => {
                self.bump();
                Ok(Pattern::Wildcard)
            }
            TokenKind::Ident(first) => {
                self.bump();
                if self.check(&TokenKind::ColonColon) {
                    let mut segs = vec![first];
                    while self.eat(&TokenKind::ColonColon) {
                        let (seg, _) = self.expect_ident("variant name")?;
                        segs.push(seg);
                    }
                    let binding = if self.eat(&TokenKind::LParen) {
                        let (bname, _) = self.expect_ident("payload binding or `_`")?;
                        self.expect(&TokenKind::RParen, "')'")?;
                        Some(bname)
                    } else {
                        None
                    };
                    Ok(Pattern::Variant {
                        path: segs,
                        binding,
                    })
                } else {
                    Ok(Pattern::Ident(first))
                }
            }
            TokenKind::True => {
                self.bump();
                Ok(Pattern::BoolLit(true))
            }
            TokenKind::False => {
                self.bump();
                Ok(Pattern::BoolLit(false))
            }
            TokenKind::IntLit(v) => {
                self.bump();
                Ok(Pattern::IntLit(v))
            }
            TokenKind::StringLit(s) => {
                self.bump();
                Ok(Pattern::StringLit(s))
            }
            other => Err(ParseError {
                message: format!("unexpected match pattern {other:?}"),
                span: tok.span,
            }),
        }
    }

    fn parse_discretionary(&mut self) -> Result<Expr, ParseError> {
        let start = self
            .expect(&TokenKind::Discretionary, "'discretionary'")?
            .span;
        self.expect(&TokenKind::LParen, "'('")?;
        let (citation, _) = self.expect_string("discretionary citation")?;
        self.expect(&TokenKind::RParen, "')'")?;

        self.expect(&TokenKind::Adjudicator, "'adjudicator'")?;
        let (adjudicator, _) = self.expect_ident("adjudicator name")?;

        self.expect(&TokenKind::Returns, "'returns'")?;
        let return_type = self.parse_type()?;

        let mut factors = Vec::new();
        if self.eat(&TokenKind::Factors) {
            self.expect(&TokenKind::LBracket, "'['")?;
            while !self.check(&TokenKind::RBracket) && !self.check(&TokenKind::Eof) {
                let (f, _) = self.expect_string("factor")?;
                factors.push(f);
                if !self.eat(&TokenKind::Comma) {
                    break;
                }
            }
            self.expect(&TokenKind::RBracket, "']'")?;
        }

        self.expect(&TokenKind::LBrace, "'{'")?;
        let mut safe_harbors = Vec::new();
        let mut prompt: Option<String> = None;

        while !self.check(&TokenKind::RBrace) && !self.check(&TokenKind::Eof) {
            if self.eat(&TokenKind::SafeHarbor) {
                let sh_start = self.tokens[self.pos.saturating_sub(1)].span.clone();
                let (name, _) = self.expect_string("safe_harbor name")?;
                self.expect(&TokenKind::When, "'when'")?;
                let condition = self.parse_expr()?;
                self.expect(&TokenKind::FatArrow, "'=>'")?;
                let result = self.parse_expr()?;
                let sh_end = self.expect(&TokenKind::Semi, "';'")?.span;
                safe_harbors.push(SafeHarbor {
                    name,
                    condition,
                    result,
                    span: sh_start.merge(&sh_end),
                });
            } else if self.eat(&TokenKind::Ask) {
                self.expect(&TokenKind::LParen, "'('")?;
                let (p, _) = self.expect_string("adjudication prompt")?;
                self.expect(&TokenKind::RParen, "')'")?;
                self.eat(&TokenKind::Semi);
                prompt = Some(p);
            } else {
                return Err(ParseError {
                    message: format!(
                        "expected 'safe_harbor' or 'ask' inside discretionary block, found {:?}",
                        self.peek_kind()
                    ),
                    span: self.peek().span.clone(),
                });
            }
        }
        let end = self.expect(&TokenKind::RBrace, "'}'")?.span;
        let prompt = prompt.ok_or_else(|| ParseError {
            message: format!(
                "discretionary block '{citation}' must end with an ask(\"...\") prompt"
            ),
            span: start.merge(&end),
        })?;

        Ok(Expr {
            kind: ExprKind::Discretionary(DiscretionaryExpr {
                citation,
                adjudicator,
                return_type,
                factors,
                safe_harbors,
                prompt,
            }),
            span: start.merge(&end),
        })
    }

    fn parse_presumed_expr(&mut self) -> Result<Expr, ParseError> {
        let start = self.expect(&TokenKind::Presumed, "'presumed'")?.span;
        self.expect(&TokenKind::LParen, "'('")?;
        let default_expr = self.parse_expr()?;
        self.expect(&TokenKind::Comma, "','")?;
        self.expect(&TokenKind::RebuttableBy, "'rebuttable_by'")?;
        let (rebuttable_by, _) = self.expect_ident("rebutting party")?;
        self.expect(&TokenKind::At, "'at'")?;
        let (std_name, std_span) = self.expect_ident("evidence standard")?;
        let standard = EvidenceStandard::from_name(&std_name).ok_or_else(|| ParseError {
            message: format!("unknown evidentiary standard '{std_name}'"),
            span: std_span,
        })?;
        self.expect(&TokenKind::Comma, "','")?;
        let rebuttal = self.parse_expr()?;
        let end = self.expect(&TokenKind::RParen, "')'")?.span;
        Ok(Expr {
            kind: ExprKind::Presumed {
                default_expr: Box::new(default_expr),
                rebuttable_by,
                standard,
                rebuttal: Box::new(rebuttal),
            },
            span: start.merge(&end),
        })
    }
}

fn try_numeric_unit(kind: &ExprKind, suffix: &str) -> Option<ExprKind> {
    let as_int = match kind {
        ExprKind::IntLit(v) => Some(*v),
        _ => None,
    };
    let as_str = match kind {
        ExprKind::IntLit(v) => Some(v.to_string()),
        ExprKind::DecimalLit(s) => Some(s.clone()),
        _ => None,
    };

    match suffix {
        "hours" | "hour" => as_int.map(|amount| ExprKind::DurationLit {
            amount,
            unit: DurationUnit::Hours,
        }),
        "days" | "day" => as_int.map(|amount| ExprKind::DurationLit {
            amount,
            unit: DurationUnit::Days,
        }),
        "months" | "month" => as_int.map(|amount| ExprKind::DurationLit {
            amount,
            unit: DurationUnit::Months,
        }),
        "years" | "year" => as_int.map(|amount| ExprKind::DurationLit {
            amount,
            unit: DurationUnit::Years,
        }),
        "ft" => as_str.map(|amount| ExprKind::PhysicalLit {
            amount,
            unit: PhysicalUnit::Feet,
        }),
        "sqft" => as_str.map(|amount| ExprKind::PhysicalLit {
            amount,
            unit: PhysicalUnit::SqFt,
        }),
        "mph" => as_str.map(|amount| ExprKind::PhysicalLit {
            amount,
            unit: PhysicalUnit::Mph,
        }),
        "acres" | "acre" => as_str.map(|amount| ExprKind::PhysicalLit {
            amount,
            unit: PhysicalUnit::Acres,
        }),
        _ => None,
    }
}
