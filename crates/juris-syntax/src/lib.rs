#![forbid(unsafe_code)]
#![deny(
    clippy::all,
    clippy::pedantic,
    clippy::nursery,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::todo,
    clippy::unimplemented,
    missing_docs,
    rust_2018_idioms
)]
#![allow(
    clippy::missing_errors_doc,
    clippy::too_many_lines,
    clippy::must_use_candidate
)]

//! # `juris-syntax`: Lexer, Literate Extractor & Parser for `juris`
//!
//! Parses both standard `.law` files and literate Markdown `.law.md` files (preserving exact
//! original file spans and binding Markdown headings automatically to statutory citations).
//!
//! ## Example
//!
//! ```rust
//! use juris_syntax::parse_source;
//!
//! let src = "pure rule flat_tax(income: Money<USD>) -> Money<USD> { income * 10% }";
//! let program = parse_source(src, "tax.law").expect("valid syntax");
//! assert_eq!(program.items.len(), 1);
//! ```

/// Abstract syntax tree definitions for `juris`.
pub mod ast;
/// Comment-preserving canonical formatter for `.law` and `.law.md` files (`juris fmt`).
pub mod format;
/// Lexical analyzer for `.law` and `.law.md` chunks.
pub mod lexer;
/// Literate Markdown extractor mapping prose headings to statutory citations.
pub mod literate;
/// Recursive-descent and Pratt parser producing typed ASTs.
pub mod parser;
/// Source spans and compiler-style diagnostic snippet rendering.
pub mod span;
/// Lexical token definitions and keyword tables.
pub mod token;

use ast::Program;
pub use format::format_source;
use lexer::LexError;
use parser::ParseError;
use span::Span;
use thiserror::Error;

/// Unified syntax error returned by [`parse_source`].
#[derive(Debug, Error)]
pub enum SyntaxError {
    /// Lexical scanning error.
    #[error(transparent)]
    Lex(#[from] LexError),
    /// Grammar parsing error.
    #[error(transparent)]
    Parse(#[from] ParseError),
}

impl SyntaxError {
    /// Return the source span associated with this syntax error.
    pub const fn span(&self) -> &Span {
        match self {
            Self::Lex(e) => &e.span,
            Self::Parse(e) => &e.span,
        }
    }

    /// Render a source-annotated diagnostic pointing at the failing span.
    pub fn render(&self, source: &str) -> String {
        let msg = match self {
            Self::Lex(e) => &e.message,
            Self::Parse(e) => &e.message,
        };
        self.span().render_snippet(source, msg)
    }
}

/// Result of parsing with error recovery: preserves every valid top-level item alongside all
/// lexical and syntactic errors encountered (used by `juris lsp` and multi-error reporting).
#[derive(Debug)]
pub struct ParseRecovery {
    /// Partial or complete AST containing all successfully parsed items.
    pub program: Program,
    /// All lexical and syntactic errors encountered.
    pub errors: Vec<SyntaxError>,
}

/// Parse a `.law` or literate `.law.md` source string with top-level item recovery so multiple
/// syntax errors can be surfaced in one pass without hiding downstream declarations.
pub fn parse_source_recovering(source: &str, filename: &str) -> ParseRecovery {
    let is_literate = std::path::Path::new(filename)
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("md"));
    let mut all_items = Vec::new();
    let mut all_errors = Vec::new();

    if is_literate {
        for chunk in literate::extract_literate_chunks(source) {
            match lexer::lex(&chunk.code, filename, chunk.byte_offset, chunk.start_line) {
                Ok(tokens) => {
                    let (items, errs) =
                        parser::parse_tokens_recovering(tokens, chunk.citation, chunk.prose);
                    all_items.extend(items);
                    all_errors.extend(errs.into_iter().map(SyntaxError::Parse));
                }
                Err(lex_err) => all_errors.push(SyntaxError::Lex(lex_err)),
            }
        }
    } else {
        match lexer::lex(source, filename, 0, 1) {
            Ok(tokens) => {
                let (items, errs) = parser::parse_tokens_recovering(tokens, None, None);
                all_items.extend(items);
                all_errors.extend(errs.into_iter().map(SyntaxError::Parse));
            }
            Err(lex_err) => all_errors.push(SyntaxError::Lex(lex_err)),
        }
    }

    ParseRecovery {
        program: Program {
            source_name: filename.to_string(),
            is_literate,
            items: all_items,
        },
        errors: all_errors,
    }
}

/// Parse a `.law` or literate `.law.md` source string into a [`Program`] AST.
pub fn parse_source(source: &str, filename: &str) -> Result<Program, SyntaxError> {
    let is_literate = std::path::Path::new(filename)
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("md"));
    if is_literate {
        let chunks = literate::extract_literate_chunks(source);
        let mut all_items = Vec::new();
        for chunk in chunks {
            let tokens = lexer::lex(&chunk.code, filename, chunk.byte_offset, chunk.start_line)?;
            let items = parser::parse_tokens(tokens, chunk.citation, chunk.prose)?;
            all_items.extend(items);
        }
        Ok(Program {
            source_name: filename.to_string(),
            is_literate: true,
            items: all_items,
        })
    } else {
        let tokens = lexer::lex(source, filename, 0, 1)?;
        let items = parser::parse_tokens(tokens, None, None)?;
        Ok(Program {
            source_name: filename.to_string(),
            is_literate: false,
            items,
        })
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]
mod tests {
    use super::*;
    use crate::ast::*;

    #[test]
    fn parses_literate_tax_statute_with_discretionary_and_safe_harbor() {
        let src = r#"
# 26 U.S.C. § 162 — Trade or Business Expenses

## § 162(a) — In General
There shall be allowed as a deduction all the ordinary and necessary expenses.

```juris
authority Statute(Federal);
domain Tax;

struct Expense {
    tax_year: Int,
    amount: Money<USD>,
    is_personal_commute: Bool,
}

rule deductible_expense(exp: Expense, year: Int) -> Money<USD> ! Discretionary<TaxCourt>
  effective 1954-08-16..
  enacted 1954-08-16
{
    require exp.tax_year == year else return $0.00;
    require !exp.is_personal_commute else return $0.00;

    let qualified: Bool = discretionary("IRC §162(a)")
        adjudicator TaxCourt
        returns Bool
        factors ["customary in trade", "helpful and appropriate"]
    {
        safe_harbor "De Minimis" when exp.amount <= $2_500.00 => true;
        ask("Is this expense ordinary and necessary?")
    };

    if qualified { exp.amount } else { $0.00 }
}
```
"#;

        let prog = parse_source(src, "irc162.law.md").expect("should parse literate file");
        assert!(prog.is_literate);
        assert_eq!(prog.items.len(), 4);
        match &prog.items[3] {
            Item::Rule(r) => {
                assert_eq!(r.name, "deductible_expense");
                assert_eq!(
                    r.cite.as_deref(),
                    Some("26 U.S.C. § 162 — Trade or Business Expenses > § 162(a) — In General")
                );
                assert!(
                    r.prose
                        .as_deref()
                        .unwrap()
                        .contains("ordinary and necessary")
                );
                assert_eq!(
                    r.temporal.effective_start,
                    Some(DateValue {
                        year: 1954,
                        month: 8,
                        day: 16
                    })
                );
                assert_eq!(r.declared_effects.len(), 1);
            }
            other => panic!("expected rule, got {other:?}"),
        }
    }

    #[test]
    fn parses_deontic_evidentiary_fixpoint_and_verify() {
        let src = r#"
authority Statute(State) non_derogable;
domain Housing;

party Landlord, Tenant;

deontic residential_lease(tenant: Party, landlord: Party, rent: Money<USD>)
  effective 2026-01-01..
{
    obligation pay_rent:
        bearer tenant
        beneficiary landlord
        must Pay(rent) within 5.days of MonthStart
        on_breach => {
            obligation late_fee:
                bearer tenant
                beneficiary landlord
                must Pay(rent * 5%) within 10.days of Breach
                on_breach => permission evict: bearer landlord may InitiateEviction
        }

    prohibition waive_habitability:
        bearer landlord
        must_not WaiveHabitability
        on_breach => remedy VoidClause + StatutoryDamages($1_000.00)
}

rule civil_fraud(
    misrep: Proven<Bool, Preponderance> burden(Plaintiff at Preponderance),
    scienter: Presumed<Bool, default = false, rebuttable_by = Plaintiff at ClearAndConvincing>,
) -> Proven<Bool, Preponderance> {
    misrep && scienter
}

fixpoint effective_ownership(owner: String, target: String) -> Percent
  max_iters 50
  tolerance 0.0001
{
    0%
}

verify "No welfare cliff" {
    forall a: Money<USD> in $0.00..=$200_000.00, b: Money<USD> in $0.00..=$200_000.00
    where a < b {
        a <= b
    }
}

verify "Ex post facto" {
    forbid_retroactive where domain == Criminal
}

verify "Lease consistent" {
    deontic_consistent residential_lease
}
"#;
        let prog = parse_source(src, "suite.law").expect("should parse full suite");
        assert!(!prog.is_literate);
        assert_eq!(prog.items.len(), 9);
    }

    #[test]
    fn parses_physical_units_and_ranges_cleanly() {
        let src = r#"
rule adu_height_ok(h: Feet, area: SqFt) -> Bool {
    h <= 16.ft && area <= 1200.sqft
}

verify "height bounds" {
    forall h: Feet in 0.ft..=50.ft {
        h >= 0.ft
    }
}
"#;
        let prog = parse_source(src, "zoning.law").expect("should parse units");
        assert_eq!(prog.items.len(), 2);
    }

    #[test]
    fn parses_imports_aliases_and_qualified_references() {
        let src = r#"
import "./federal_floor.law.md";
import "../state/housing.law.md" as state;

authority Local(BayCity);

rule local_cap(p: state::Parcel) -> Money<USD> overrides state::base_cap {
    let q = state::Parcel { area: p.area };
    state::base_cap(q)
}

repeals state::legacy_fee effective 2026-01-01..;
"#;
        let prog = parse_source(src, "local.law").expect("should parse imports and aliases");
        assert_eq!(prog.items.len(), 5);
        match &prog.items[0] {
            Item::Import(imp) => {
                assert_eq!(imp.path, "./federal_floor.law.md");
                assert_eq!(imp.alias, None);
            }
            other => panic!("expected Import, got {other:?}"),
        }
        match &prog.items[1] {
            Item::Import(imp) => {
                assert_eq!(imp.path, "../state/housing.law.md");
                assert_eq!(imp.alias.as_deref(), Some("state"));
            }
            other => panic!("expected aliased Import, got {other:?}"),
        }
        match &prog.items[3] {
            Item::Rule(r) => {
                assert_eq!(r.overrides.as_deref(), Some("state::base_cap"));
            }
            other => panic!("expected Rule, got {other:?}"),
        }
        match &prog.items[4] {
            Item::Repeal(rep) => {
                assert_eq!(rep.target, "state::legacy_fee");
            }
            other => panic!("expected Repeal, got {other:?}"),
        }
    }

    #[test]
    fn parses_let_bindings_inside_verify_forall_blocks() {
        let src = r#"
struct Pair { a: Money<USD>, b: Money<USD> }
pure rule total(p: Pair) -> Money<USD> { p.a + p.b }

verify "let bindings inside verify forall body" {
    forall x: Money<USD> in $0.00..=$10_000.00 {
        let p1 = Pair { a: x, b: $1.00 };
        let p2 = Pair { a: x + $1.00, b: $1.00 };
        total(p2) >= total(p1)
    }
}
"#;
        let prog = parse_source(src, "verify_let.law").expect("should parse let inside verify");
        assert_eq!(prog.items.len(), 3);
    }

    #[test]
    fn parses_optimize_maximize_and_minimize_blocks_with_lets_and_guards() {
        let src = r#"
pure rule fee(x: Money<USD>) -> Money<USD> { x * 10% }

optimize "Max fee drop" {
    maximize forall x: Money<USD> in $0.00..=$10_000.00
    where x >= $100.00
    {
        let a = fee(x);
        let b = fee(x + $1.00);
        b - a
    }
}

optimize "Min fee" {
    minimize forall x: Money<USD> in $0.00..=$10_000.00 {
        fee(x)
    }
}
"#;
        let prog = parse_source(src, "opt.law").expect("should parse optimize blocks");
        assert_eq!(prog.items.len(), 3);
        match &prog.items[1] {
            Item::Optimize(opt) => {
                assert_eq!(opt.name, "Max fee drop");
                assert_eq!(opt.direction, OptimizeDirection::Maximize);
                assert_eq!(opt.vars.len(), 1);
                assert!(opt.guard.is_some());
            }
            other => panic!("expected Optimize, got {other:?}"),
        }
        match &prog.items[2] {
            Item::Optimize(opt) => {
                assert_eq!(opt.name, "Min fee");
                assert_eq!(opt.direction, OptimizeDirection::Minimize);
                assert!(opt.guard.is_none());
            }
            other => panic!("expected Optimize, got {other:?}"),
        }
    }

    #[test]
    fn parses_tagged_enum_payloads_map_literals_and_hours_durations() {
        let src = r#"
enum Verdict {
    Clear,
    Fine(Money<USD>),
    Blocked(String),
}

pure rule inspect(v: Verdict, d: Date) -> Money<USD> {
    let map = 1;
    let reg = map { "EU" => true, "UK" => true };
    let empty = map {};
    let deadline = d + 72.hours;
    let short = 1.hour;
    match v {
        Verdict::Clear => $0.00,
        Verdict::Fine(amt) => amt,
        Verdict::Blocked(_) => $100.00,
    }
}
"#;
        let prog = parse_source(src, "phase6_syntax.law").expect("should parse Phase 6 constructs");
        assert_eq!(prog.items.len(), 2);
        match &prog.items[0] {
            Item::Enum(e) => {
                assert_eq!(e.variants.len(), 3);
                assert!(e.variants[0].payload.is_none());
                assert!(e.variants[1].payload.is_some());
                assert!(e.variants[2].payload.is_some());
            }
            other => panic!("expected Enum, got {other:?}"),
        }
        match &prog.items[1] {
            Item::Rule(r) => {
                assert_eq!(r.body.stmts.len(), 5);
                if let Stmt::Let { value, .. } = &r.body.stmts[1] {
                    assert!(matches!(&value.kind, ExprKind::MapLit(entries) if entries.len() == 2));
                } else {
                    panic!("expected MapLit let stmt");
                }
                if let Stmt::Let { value, .. } = &r.body.stmts[4] {
                    assert!(matches!(
                        &value.kind,
                        ExprKind::DurationLit {
                            amount: 1,
                            unit: DurationUnit::Hours
                        }
                    ));
                } else {
                    panic!("expected DurationLit::Hours");
                }
                if let Some(Expr {
                    kind: ExprKind::Match { arms, .. },
                    ..
                }) = r.body.tail.as_deref()
                {
                    assert!(matches!(
                        &arms[0].pattern,
                        Pattern::Variant { binding: None, .. }
                    ));
                    assert!(matches!(
                        &arms[1].pattern,
                        Pattern::Variant { binding: Some(b), .. } if b == "amt"
                    ));
                    assert!(matches!(
                        &arms[2].pattern,
                        Pattern::Variant { binding: Some(b), .. } if b == "_"
                    ));
                } else {
                    panic!("expected match tail");
                }
            }
            other => panic!("expected Rule, got {other:?}"),
        }
    }

    #[test]
    fn parser_recovery_collects_multiple_errors_and_preserves_valid_items() {
        let broken = r"
pure rule broken_one(x: Int) -> { x + 1 }

pure rule valid_middle(a: Int) -> Int { a * 2 }

holding bad_holding court InvalidCourt;

pure rule valid_end(b: Bool) -> Bool { !b }
";
        let rec = parse_source_recovering(broken, "multi_err.law");
        assert!(
            rec.errors.len() >= 2,
            "expected >= 2 recovered syntax errors, got: {:?}",
            rec.errors
        );
        let rule_names: Vec<&str> = rec
            .program
            .items
            .iter()
            .filter_map(|it| match it {
                Item::Rule(r) => Some(r.name.as_str()),
                _ => None,
            })
            .collect();
        assert_eq!(rule_names, vec!["valid_middle", "valid_end"]);
    }

    #[test]
    fn formatter_preserves_comments_markdown_and_is_idempotent_across_all_showcases() {
        let messy = r"# Statutory Title

Prose paragraph with   exact  spacing that MUST stay untouched!

```juris
authority   Statute(Federal);
domain   Tax;


// Statutory cliff comment
pure rule messy_tax(x:Money<USD>,y:Bool)->Money<USD>
effective 2025-01-01..
enacted 2024-12-01
{
if y&&x<=$50_000.00{
$5_000.00 // keep inline comment
}else{
$0.00
}
}
```
";
        let once = format_source(messy, "messy.law.md").expect("first format");
        let twice = format_source(&once, "messy.law.md").expect("second format");
        assert_eq!(once, twice, "formatter must be strictly idempotent");
        assert!(once.contains("Prose paragraph with   exact  spacing that MUST stay untouched!"));
        assert!(once.contains("// Statutory cliff comment"));
        assert!(once.contains("// keep inline comment"));
        assert!(once.contains("pure rule messy_tax(x: Money<USD>, y: Bool) -> Money<USD>"));
        assert!(once.contains("  effective 2025-01-01.."));
        assert!(once.contains("    if y && x <= $50_000.00 {"));

        // Verify idempotency & item-count preservation across every showcase `.law` / `.law.md` file!
        let examples_dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .unwrap()
            .parent()
            .unwrap()
            .join("examples");
        let mut checked_files = 0usize;
        let mut stack = vec![examples_dir];
        while let Some(dir) = stack.pop() {
            for entry in std::fs::read_dir(&dir).unwrap() {
                let p = entry.unwrap().path();
                if p.is_dir() {
                    stack.push(p);
                } else if let Some(name) = p.file_name().and_then(|s| s.to_str())
                    && (p
                        .extension()
                        .is_some_and(|ext| ext.eq_ignore_ascii_case("law"))
                        || name.to_ascii_lowercase().ends_with(".law.md"))
                {
                    let raw = std::fs::read_to_string(&p).unwrap();
                    let orig_ast = parse_source(&raw, name).unwrap();
                    let f1 = format_source(&raw, name).unwrap_or_else(|e| {
                        panic!("format failed on {}: {e}", p.display());
                    });
                    let f2 = format_source(&f1, name).unwrap();
                    assert_eq!(f1, f2, "non-idempotent format on {}", p.display());
                    let fmt_ast = parse_source(&f1, name).unwrap();
                    assert_eq!(
                        orig_ast.items.len(),
                        fmt_ast.items.len(),
                        "item count drift on {}",
                        p.display()
                    );
                    checked_files += 1;
                }
            }
        }
        assert!(
            checked_files >= 20,
            "expected >= 20 showcase files tested, got {checked_files}"
        );
    }

    #[test]
    fn parses_and_formats_business_day_calendars_and_deontic_rollovers() {
        let src = r#"
#[cite("ORS 187.010")]
calendar OregonAgency extends USFederal {
    observed: NearestWeekday;
    holidays: [
        nth_weekday(11, Thursday, 4) + 1,
        date(2026-12-24),
    ];
    exclude: [
        nth_weekday(10, Monday, 2),
    ];
}

party Tenant, Landlord;
deontic RolloverLease(tenant: Party, rent: Money<USD>) {
    obligation pay_rent:
        bearer tenant
        must Pay(rent) within 5.days of MonthStart rollover OregonAgency;
    obligation respond_notice:
        bearer tenant
        must Respond within 3.business_days(OregonAgency) of NoticeReceived;
    obligation wire_clear:
        bearer tenant
        must Settle within 10.days of InvoiceDate rollover prev USBanking;
}
"#;
        let prog = parse_source(src, "cal.law").unwrap();
        assert_eq!(prog.items.len(), 3);
        let ast::Item::Calendar(cal) = &prog.items[0] else {
            panic!("expected Calendar item");
        };
        assert_eq!(cal.name, "OregonAgency");
        assert_eq!(cal.extends.as_deref(), Some("USFederal"));
        assert_eq!(cal.observed, Some(ast::ObservedPolicy::NearestWeekday));
        assert_eq!(cal.holidays.len(), 2);
        assert_eq!(cal.exclude.len(), 1);
        assert_eq!(
            cal.holidays[0],
            ast::HolidayRule::NthWeekday {
                month: 11,
                weekday: ast::Weekday::Thursday,
                nth: 4,
                day_offset: 1,
                since: None,
            }
        );

        let ast::Item::Deontic(d) = &prog.items[2] else {
            panic!("expected Deontic item");
        };
        let dl0 = d.clauses[0].deadline.as_ref().unwrap();
        assert_eq!(
            dl0.rollover,
            Some((
                ast::DeadlineRollover::NextBusinessDay,
                "OregonAgency".to_string()
            ))
        );
        let dl1 = d.clauses[1].deadline.as_ref().unwrap();
        assert_eq!(dl1.business_days_calendar.as_deref(), Some("OregonAgency"));
        let dl2 = d.clauses[2].deadline.as_ref().unwrap();
        assert_eq!(
            dl2.rollover,
            Some((
                ast::DeadlineRollover::PrevBusinessDay,
                "USBanking".to_string()
            ))
        );

        let f1 = format_source(src, "cal.law").unwrap();
        let f2 = format_source(&f1, "cal.law").unwrap();
        assert_eq!(f1, f2, "calendar & rollover formatting must be idempotent");
    }
}
