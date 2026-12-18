# The `juris` Language & Verification Specification (v2.x)

This specification defines the syntax, static semantics, runtime evaluation rules, adaptive intake semantics, contestable HTTP decision engine, production SDK code generation, formal verification encodings, diagnostic codes, and backend soundness boundaries for **`juris` 2.x** (current release: **`2.4.2`**).

---

## 1. Source Modes & Lexical Structure

`juris` supports two canonical source file formats:

1. **Plain source (`.law`)**: the entire file is parsed as `juris` tokens.
2. **Literate Legal Markdown (`.law.md`)**: standard Markdown prose containing fenced ` ```juris ` code blocks.
   - Non-code Markdown prose is preserved verbatim by `juris fmt`.
   - Markdown headings (`# ...` through `###### ...`) immediately preceding a fenced block are automatically captured as default statutory citation metadata (`cite`) for rules, holdings, and deontics declared in that block, and mapped back to exact file byte offsets and line numbers for diagnostics and proof traces.

### 1.1 Comments & Whitespace
- Line comments: `// ...` until newline.
- Block comments: `/* ... */`.
- Comments are ignored by the parser and preserved by `juris fmt`.

### 1.2 Literals
- **Booleans**: `true`, `false`
- **Kleene Unknown**: `unknown`
- **Integers**: `42`, `1_000_000` (`i128`)
- **Exact Decimals**: `12.345`, `0.0001` (exact 6-decimal fixed-point `ExactDecimal`, scale $10^6$)
- **Percentages**: `20%`, `12.5%` (stored as exact decimal fraction, e.g., `20% = 0.200000`)
- **Currency (`Money<Currency>`)**: `$10_000.00` (USD shorthand) or `EUR 500.00` / `USD 1_250.50`
- **ISO-8601 Dates**: `YYYY-MM-DD` (proleptic Gregorian calendar; invalid dates such as `2025-02-29` are rejected at parse/check time)
- **Durations**: `<int>.hours`, `<int>.days`, `<int>.months`, `<int>.years` (canonicalized to hours for exact `Date +/- Duration` arithmetic: `1.days == 24.hours`, `72.hours == 3.days`)
- **Physical Units**: `<dec>.ft`, `<dec>.sqft`, `<dec>.mph`, `<dec>.acres`
- **Strings**: `"..."` with standard escape sequences (`\"`, `\\`, `\n`, `\t`, `\r`)

---

## 2. EBNF Grammar

```ebnf
Program       := { Item } ;

Item          := ImportDecl
               | AuthorityDecl
               | DomainDecl
               | PartyDecl
               | CalendarDecl
               | AdjudicatorDecl
               | StructDecl
               | EnumDecl
               | RuleDecl
               | FixpointDecl
               | InterpretationDecl
               | HoldingDecl
               | RepealDecl
               | DeonticDecl
               | VerifyDecl
               | OptimizeDecl
               | TestDecl ;

ImportDecl    := "import" StringLit [ "as" Ident ] ";" ;

PreemptionMode := "non_derogable" | "floor" | "ceiling" | "field" ;
AuthorityDecl := "authority" AuthorityLevel [ PreemptionMode ] ";" ;
AuthorityLevel:= "Constitution"
               | "Statute" "(" ( "Federal" | "State" [ ":" Ident ] | "Local" | Ident ) ")"
               | "Regulation" [ "(" ( "Federal" [ ":" Ident ] | "State" [ ":" Ident ] | Ident ) ")" ]
               | "Local" [ "(" Ident ")" ]
               | "Contract" ;

DomainDecl    := "domain" Ident ";" ;
PartyDecl     := "party" Ident { "," Ident } ";" ;
AdjudicatorDecl := "adjudicator" Ident { "," Ident } ";" ;

CalendarDecl  := { SourceAttr } "calendar" Ident [ "extends" Ident ] "{"
                 { "extends" [ ":" ] Ident [ ";" ]
                 | "weekends" ":" "[" [ Weekday { "," Weekday } ] "]" [ ";" ]
                 | "observed" ":" ( "NearestWeekday" | "MondayIfSunday" | "None" ) [ ";" ]
                 | "holidays" ":" "[" [ HolidayRule { "," HolidayRule } ] "]" [ ";" ]
                 | "exclude" ":" "[" [ HolidayRule { "," HolidayRule } ] "]" [ ";" ] }
                 "}" ;
HolidayRule   := "fixed" "(" IntLit "," IntLit [ "," "since" ":" IntLit ] ")"
               | "nth_weekday" "(" IntLit "," Weekday "," IntLit [ "," "since" ":" IntLit ] ")" [ ( "+" | "-" ) IntLit ]
               | "last_weekday" "(" IntLit "," Weekday [ "," "since" ":" IntLit ] ")" [ ( "+" | "-" ) IntLit ]
               | "date" "(" DateLit ")" ;

StructDecl    := [ CiteAttr ] "struct" Ident "{" { Ident ":" TypeExpr "," } "}" ;
EnumDecl      := [ CiteAttr ] "enum" Ident "{" { Ident [ "(" TypeExpr ")" ] "," } "}" ;

RuleDecl      := [ CiteAttr ] [ "pure" ] "rule" Ident "(" [ ParamList ] ")"
                 "->" TypeExpr [ EffectClause ] { RuleHeader } Block ;

FixpointDecl  := [ CiteAttr ] [ "pure" ] "fixpoint" Ident "(" [ ParamList ] ")"
                 "->" TypeExpr { FixpointHeader | RuleHeader } Block ;

FixpointHeader:= "max_iters" IntLit
               | "tolerance" ( DecimalLit | IntLit ) ;

SourceAttr    := "#[" ( "cite" | "usc" | "cfr" | "provision_hash" ) "(" StringLit ")" "]" ;

RuleHeader    := "effective" DateLit ".." [ DateLit ]
               | "enacted" DateLit
               | "overrides" Ident
               | "amends" Ident
               | "follows" Ident { "," Ident }
               | "delegated_by" QualifiedIdent { "," QualifiedIdent }
               | "grandfather_if" Expr
               | "cite" StringLit
               | PreemptionMode ;

InterpretationDecl := { SourceAttr } "interpretation" Ident "of" Ident
                      [ "by" StringLit ] { RuleHeader }
                      "(" [ ParamList ] ")" "->" TypeExpr [ EffectClause ] Block ;

EffectClause  := "!" EffectItem { "+" EffectItem } ;
EffectItem    := "Discretionary" "<" Ident ">"
               | "Deontic" ;

HoldingDecl   := [ CiteAttr ] "holding" Ident { HoldingHeader }
                 ( ";" | "(" [ ParamList ] ")" "->" TypeExpr Block ) ;

HoldingHeader := "court" CourtTier
               | "decided" DateLit
               | "interprets" StringLit { "," StringLit }
               | "overrules" Ident { "," Ident }
               | "follows" Ident { "," Ident }
               | "distinguishes" Ident { "," Ident }
               | "abrogated_by" StringLit [ "on" DateLit ]
               | "cite" StringLit ;

CourtTier     := "SupremeCourt"
               | "Appellate" "(" Ident ")"
               | "Trial" "(" Ident ")" ;

RepealDecl    := "repeals" Ident [ "effective" DateLit ] [ "enacted" DateLit ]
                 [ "grandfather_if" Expr ] ";" ;

DeonticDecl   := { SourceAttr } "deontic" Ident "(" [ ParamList ] ")" { RuleHeader } "{" { ClauseDecl } "}" ;
ClauseDecl    := ( "obligation" | "permission" | "prohibition" | "power" | "immunity" ) Ident ":"
                 "bearer" Expr
                 [ "beneficiary" Expr ]
                 ( "must" | "may" | "must_not" | "delegates" | "may_enact" | "immune_from" ) Ident
                 [ "when" Expr ]
                 [ "within" ( IntLit "." ( "business_days" | "business_day" ) [ "(" Ident ")" ] "of" Ident [ "using" Ident ]
                            | Expr "of" Ident [ "rollover" [ "next" | "prev" | "previous" ] [ Ident ] ] ) ]
                 [ "on_breach" "=>" BreachAction { "," BreachAction } ]
                 [ ";" ] ;

VerifyDecl    := "verify" StringLit "{" VerifyBody "}" ;
VerifyBody    := "forall" QuantList [ "where" Expr ] "{" Expr "}"
               | "forbid_retroactive" [ "where" "domain" "==" Ident ]
               | "no_conflicts"
               | "deontic_consistent" Ident
               | "no_zombie_precedent"
               | "no_circuit_split" [ "on" StringLit ]
               | "preemption_sound" [ "on" Ident ] ;

OptimizeDecl  := "optimize" StringLit "{"
                 ( "maximize" | "minimize" ) "forall" QuantList [ "where" Expr ]
                 "{" Expr "}" "}" ;

TestDecl      := "test" StringLit Block ;

TypeExpr      := "Bool" | "Int" | "Decimal" | "Percent" | "Date" | "Duration"
               | "String" | "Party" | "Unit"
               | "Money" "<" Ident ">"
               | "Feet" | "SqFt" | "Mph" | "Acres"
               | "List" "<" TypeExpr ">"
               | "Map" "<" TypeExpr "," TypeExpr ">"
               | "Proven" "<" TypeExpr "," EvidenceStandard ">"
               | "Presumed" "<" TypeExpr "," EvidenceStandard ">"
               | TypeExpr "in" Expr ( ".." | "..=" ) Expr
               | Ident ;

Block         := "{" { Stmt } [ Expr ] "}" ;
Stmt          := "let" Ident [ ":" TypeExpr ] "=" Expr ";"
               | "require" Expr "else" "return" Expr ";"
               | "return" Expr ";"
               | Expr ";" ;
```

### 2.1 Parser Error Recovery
`parse_source_recovering` parses top-level items sequentially; upon encountering a syntax error, it records the `SyntaxError` span and synchronizes forward to the next top-level item starter (`import`, `authority`, `domain`, `party`, `adjudicator`, `struct`, `enum`, `pure`, `rule`, `fixpoint`, `interpretation`, `holding`, `repeals`, `deontic`, `verify`, `optimize`, `test`) so `juris check` and `juris lsp` report all top-level syntax errors in one pass.

---

## 3. Type System, Numerics & Evidentiary Lattice

### 3.1 Scalar & Composite Types
- **Exact Numerics (`ExactDecimal`)**: 6 fractional decimal digits (`i128` micro-units scaled by $10^6$). No binary floating-point (`f64`) is used in statutory arithmetic.
  - `floor_dollars(x)`: largest whole dollar $\le x$ (Euclidean floor).
  - `ceil_dollars(x)`: smallest whole dollar $\ge x$ (Euclidean ceiling).
  - `round_half_up(x)`: statutory half-away-from-zero rounding (`$1.50 -> $2.00`, `-$1.50 -> -$2.00`).
  - Currency & physical-unit dimensions are statically checked (`Money<USD> + Money<EUR>` and `Feet + SqFt` are compile-time errors `E0105`).
- **Dates & Durations**: exact proleptic Gregorian day count (`days_from_civil` / `civil_from_days`). `Date + Duration` and `Date - Duration` shift by whole days (`hours / 24`); `days_between(a, b) = b - a`.
- **Tagged Enums**: enum variants may optionally carry a typed payload (`Variant(T)`). `match` expressions over enums must be statically exhaustive (`E0126`).
- **Collections**:
  - `List<T>`: literals `[e1, e2]`, `len`, `filter`, `sum`, `any`, `all`, `fold`, membership `x in xs`, and indexing `xs[i]`.
  - `Map<K, V>`: literals `map { k => v }`, `len`, `contains_key`, `get_or`, `insert` (functional update; later keys shadow earlier entries), membership `k in m`, and indexing `m[k]`.

### 3.2 Evidentiary Lattice (Static Provenance / Minimum-Certification Tags)
Every runtime value carries a provenance/certification tag from the totally ordered lattice:

$$\text{Unproven} < \text{Alleged} < \text{ReasonableSuspicion} < \text{ProbableCause} < \text{Preponderance} < \text{ClearAndConvincing} < \text{BeyondReasonableDoubt} < \text{Stipulated}$$

- **Subtyping**: `Proven<T, S₁>` is a subtype of `Proven<T, S₂>` iff $S_1 \ge S_2$ (`E0107` rejects weaker-provenance inputs flowing into a stricter parameter).
- **Provenance Propagation**: binary/compound operations combine operands using the lattice meet ($\min(e_1, e_2)$).
- **Rebuttable Presumptions**: `presumed(default, rebuttable_by Party at Standard when rebuttal)` evaluates to `!default` iff `rebuttal == true` with runtime tag $\ge \text{Standard}$; otherwise `default` holds.
- **Scope Caveat**: This lattice models *static minimum-certification data provenance* in deterministic pipelines (e.g., preventing unverified self-assertions from entering a rule that requires lab-certified or adjudicated facts). It is **not** a probabilistic or Bayesian model of holistic factfinder weighing, corroboration, or conjunction across disputed trial evidence.

---

## 4. Effect System & `discretionary` Boundaries

Like Rust's `unsafe`, `juris` isolates subjective legal judgment behind explicit typed boundaries:

- `discretionary("citation") adjudicator Adj returns Ty [in lo..=hi] { [safe_harbor "name" when cond => result;]* ask("prompt") }`
- Any rule directly or transitively invoking a `discretionary` block **must** declare `! Discretionary<Adj>` in its signature (`E0201`/`E0202`).
- Rules marked `pure` (or omitting `! Discretionary<...>`) are statically guaranteed to invoke zero discretionary adjudicators.
- At runtime:
  1. `safe_harbor` clauses are evaluated in source order; the first matching guard resolves purely without invoking the adjudicator.
  2. If no safe harbor matches, `juris-eval` checks the pluggable `OracleMap` for `(citation, adjudicator)` and validates the ruling against declared statutory bounds (`in lo..=hi`), returning `EvalError::OracleBoundsViolation` if out of bounds.
  3. Otherwise evaluation suspends cleanly with `EvalVal::NeedsAdjudication`.
- **Kleene 3-Valued Evaluation**: missing facts propagate as `EvalVal::Unknown { missing_facts }` with strong Kleene short-circuiting (`false && unknown == false`, `true || unknown == true`) and branch-equivalence pruning (`if unknown { v } else { v } == v`).

---

## 5. Authority Supremacy, Packages & Bitemporal Resolution

### 5.1 Authority Hierarchy (Supremacy Clause Ordering)
$$\text{Constitution} > \text{Statute}(\text{Federal}) > \text{Regulation}(\text{Federal}) > \text{Statute}(\text{State}) > \text{Regulation}(\text{State}) > \text{Local} > \text{Contract}$$

- Legacy unqualified `Regulation` and `Regulation(Agency)` (e.g., `Regulation(IRS)`) default to `Regulation(Federal)` for `1.x` source compatibility; state agency regulations are written `Regulation(State)` or `Regulation(State:Agency)`.
- Under the U.S. Supremacy Clause, valid federal regulations (`Regulation(Federal)`) preempt conflicting state statutes (`Statute(State)`) and state regulations (`Regulation(State)`).
- Authority declarations are strictly **file-scoped** across `import` graphs and `juris.toml` packages so lower-authority modules cannot escalate their authority by importing a higher-authority statute.
- **`non_derogable` floors**:
  - A lower-authority rule cannot `overrides`, `amends`, or `repeals` a `non_derogable` higher-authority rule (`E0302`, with cross-file `RelatedSpan` pointing to the locked floor).
  - A lower-authority deontic `permission` (`may Action`) cannot authorize an action forbidden by a `non_derogable` higher-authority `prohibition` (`must_not Action`) (`E0303`, with cross-file `RelatedSpan`).

### 5.2 Bitemporal Versioning
Every rule may carry two orthogonal timestamps:
- `effective start..[end]` (**valid time** / event date, closed-inclusive `[start, end]`, e.g., `2025-10-01..2026-09-30` for FY 2026)
- `enacted date` (**law time** / governing snapshot date)
- `grandfather_if predicate` (preserves pre-amendment/pre-repeal rule when matched)

Rule lookup for `(rule_name, event_date, as_of)` filters rules with `enacted <= as_of` and `event_date in [effective_start, effective_end]`, resolves explicit `overrides`/`amends`/`repeals` chains, checks `grandfather_if`, and flags same-tier ambiguity as `EvalError::RuleConflict` (or static conflict in `juris audit` / `verify { no_conflicts }`). When `--event-date` / `--as-of` (or JSON `"event_date"` / `"as_of"` in `juris serve`) are omitted, `juris` uses the deterministic anchor `2026-01-01` for reproducibility; production callers should always supply explicit dates. Rules with `effective_start < enacted` are flagged as retroactive and caught by `verify { forbid_retroactive where domain == Criminal }`.

---

## 6. Case-Law Precedent & Stare Decisis (`holding`)

Judicial decisions are first-class declarations with a three-tier hierarchy:
- `SupremeCourt` binds all federal courts (`SupremeCourt`, `Appellate(*)`, `Trial(*)`).
- `Appellate(Circuit)` binds exact forum labels matching `Circuit` or `Appellate(Circuit)` and does **not** bind sibling circuits (`CA2` vs. `CA9`); `court_binds_forum` does not embed a federal circuit-to-district table, so pass `--court CA2` (not `--court SDNY`) to resolve binding Second Circuit holdings.
- `Trial(District)` binds exact forum labels matching `District` or `Trial(District)` and cannot overrule appellate or Supreme Court precedent.

### Modeling Boundaries (Intentional Non-Goals)
- **`holding`** formalizes *already-encoded* precedential rules, vertical/horizontal stare decisis constraints (`E0701`–`E0705`), transitive zombie-citation auditing (`L012`), and Z3 circuit-split witnesses over compatible signatures; it does not extract holdings from natural-language opinions or perform analogical common-law reasoning.
- **`deontic`** models mechanical deadline/obligation/remedy state machines and non-derogable statutory floors; it does not adjudicate open-ended equitable contract doctrines (good faith, impracticability, unconscionability).

### Static Checks & Auditing
- `E0701`: Lower court or sibling circuit attempting to `overrules` a higher/sibling court holding (multi-span).
- `E0702`: Reference to an undefined holding in `overrules`, `follows`, or `distinguishes`.
- `E0703`: Anachronistic overruling (`decided` date earlier than the overruled holding's `decided` date, multi-span).
- `E0704`: Cyclic `follows`/`overrules` precedent chain.
- `E0705`: Duplicate holding name (multi-span).
- `L012` / `verify { no_zombie_precedent }`: Transitive reliance on any holding whose status is `Overruled` or `AbrogatedByStatute`.
- `verify { no_circuit_split [on "citation"] }`: Identifies pairs of live (`GoodLaw`) holdings from distinct `Appellate` circuits interpreting the same citation; for compatible executable holdings, Z3 checks `∃ x. h_A(x) ≠ h_B(x)` and synthesizes a concrete split witness (or proves semantic harmonization).
- `juris eval --court <Court> --as-of <Date>`: Bitemporally resolves binding live holdings for the specified forum court.

---

## 7. Event-Driven Deontic State Machines

`deontic` blocks define event-driven legal obligations (`must`), permissions (`may`), and prohibitions (`must_not`) with deadlines (`within D`) and contrary-to-duty `on_breach` cascades (`remedy`, `permit`, `obligate`, `terminate`).

- **Runtime (`juris simulate`)**: replays JSON event timelines up to a `--horizon` date, enforcing `non_derogable` statutory prohibitions and emitting full breach/remedy traces.
- **K-Step Symbolic SMT Model Checking (`verify { deontic_consistent name }`)**: encodes states and event schedules up to $K \ge 6$ steps (`max(6, clauses + 2)`) into Z3 to detect:
  1. Reachable Catch-22 deadlocks (`must A` and `must_not A` active simultaneously),
  2. Reachable `non_derogable` statutory floor violations (including via nested `on_breach` cascades),
  3. Impossible parameter/deadline bounds.

---

## 8. Diagnostic, Lint & Loophole Code Catalog

### Static Compiler Diagnostics (`juris check` / `juris lsp`)
| Range | Category | Key Codes |
| :--- | :--- | :--- |
| `E0101`–`E0153` | Type, dimension, evidence, enum exhaustiveness, calendars | `E0105` (unit/currency mismatch), `E0107` (insufficient evidence), `E0109` (duplicate type, multi-span), `E0126` (non-exhaustive `match`), `E0142` (missing enum payload), `E0150`–`E0153` (duplicate/cyclic/7-day-weekend/unknown business-day calendar or invalid date built-in args) |
| `E0201`–`E0209` | Effect isolation | `E0201`/`E0202` (undeclared `Discretionary` effect in `pure` rule) |
| `E0301`–`E0309` | Authority supremacy, 3D preemption & delegation | `E0302` (`non_derogable` / non-orderable `floor` override/repeal, multi-span), `E0303` (`non_derogable` deontic floor violation, multi-span), `E0304` (`field` preemption violation, multi-span), `E0305` (`ceiling` preemption violation, multi-span), `E0306` (Hohfeldian `immunity` violation, multi-span), `E0307` (unknown `delegated_by` target), `E0308` (cyclic `delegated_by` chain) |
| `E0501`–`E0509` | Verification & optimization blocks | `E0502` (non-`Bool` verify body) |
| `E0701`–`E0707` | Judicial stare decisis & statutory ambiguity | `E0701` (court hierarchy violation, multi-span), `E0702` (unknown holding), `E0703` (anachronistic overrule, multi-span), `E0704` (precedent cycle), `E0705` (duplicate holding, multi-span), `E0706` (duplicate `interpretation`, multi-span), `E0707` (`interpretation` signature mismatch, multi-span) |

### Structural Corpus & Bill Linter (`juris lint`)
- `L001`: Dangling internal or cross-title cross-reference (`Error` for explicit/unresolved broken targets; `Warning` for explicit sibling context-carried shorthands and pre-1950 FDCA numeric-subparagraph conventions)
- `L002`: Citation to repealed, omitted, or reserved provision (`Error`) or editorially transferred provision (`Warning`)
- `L003`: Provision directly citing its own canonical identifier (`SelfReference`)
- `L004` / `L005`: Duplicate or skipped subdivision designation (with Ramseyer Before/After context on bill insertions)
- `L006`: Wrong statutory level word (e.g., `"section"` vs. `"subsection"`)
- `L007`: Orphaned `"matter following"` amendment anchor
- `L008`: Statutory drafting typo / malformed reference
- `L009`: Non-`fixpoint` circular rule definition
- `L010`: Silent cross-reference redirection after redesignation (with Ramseyer Before/After context showing what the un-updated citation meant before vs. after enactment)
- `L011`: Phase-down / effective-date overlap contradiction
- `L012`: Transitive zombie precedent citation (rule or holding relying on overruled/abrogated precedent)
- `L013`: Broken defined-term cross-reference (`"the term 'X' has the meaning given in <ref>"` where `<ref>` is in-force but never defines or mentions `'X'`, respecting explicit aliased incorporations)
- `L014`: Conflicting duplicate definitions of the same term inside the same scope, or circular definition dependency cycle (`A -> B -> A`)
- `L015`: Locally scoped defined term (`"In this section..."`, `"For purposes of this subsection..."`, or `.docx` draft) never used outside its own definition
- `L016`: Sibling subdivisions at the same list level mixing `; and` and `; or` connectors without explicit grouping (syntactic boolean-precedence ambiguity; does not detect all-`and` distributive vs. joint ambiguities such as *Pulsifer v. United States*, 601 U.S. 124 (2024))
- `L017`: Effective date strictly after sunset/termination date (`Error`), or sibling numeric thresholds leaving an unhandled exact-equality boundary hole (`< V` vs `> V`) or double-inclusive conditional tier overlap (`<= V` vs `>= V`)

Supported corpus inputs for `juris lint` / `juris index`: OLRC USLM U.S. Code XML, GovInfo USLM 2.0 Public Laws, Congress.gov Bill DTD XML (local file, `--congress`, or HTTPS-only `--bill-url`), eCFR XML, OASIS LegalDocML Akoma Ntoso (`<akomaNtoso>`), pure-safe Rust Microsoft Word `.docx` archives, and compact pre-built structural index files/sharded directories (`juris index` / `juris lint --index`).

### Automated Loophole & Dead-Law Hunter (`juris hunt`)
- `H001`: Unreachable branch (`if`/`else`/`match` arm proved `unsat`)
- `H002`: Vacuous guard (`require` or condition always true/false)
- `H003`: Shadowed `safe_harbor` (unreachable due to earlier safe harbor or enclosing path)
- `H004`: Unreachable `discretionary` fallthrough (all reachable paths handled by safe harbors)
- `H005`: Benefit cliff / non-monotone jump (Z3 witness + `MaxSMT` worst-case magnitude)
- `H006`: Marginal tax / phaseout spike exceeding `--emtr-threshold` (default 100%)
- `H007`: Entity/income-splitting arbitrage via exact 4-point Cauchy/Jensen non-additivity $(f(a+b) + f(0)) - (f(a) + f(b))$

---

## 9. Backend Soundness, Precision & Boundedness Matrix

`juris` intentionally separates **runtime execution**, **SMT search/optimization**, and **proof-assistant certification**, and reports every boundedness assumption explicitly rather than silently over-claiming universality.

| Feature / Construct | `juris-eval` (Rust Runtime) | `juris-smt` (Z3 SMT-LIB2) | `juris-lean` (Lean 4.36 Kernel) |
| :--- | :--- | :--- | :--- |
| **`Bool`, `Int`, `Date`, `Duration`, `String`** | Exact (`i128` / proleptic Gregorian / UTF-8) | Exact (`Bool` / `Int` / `String`) | Exact (`Bool` / `Int` / `String`) |
| **Business-Day Calendars (`Weekdays`, `USFederal`, `USBanking`, custom `calendar`) & Rollover** | Exact for all Gregorian years (`day_of_week`, `is_weekend`, `is_business_day`, `next_business_day`, `prev_business_day`, `add_business_days`, `business_days_between`) + exact deontic `rollover` & `business_days` deadlines in `juris simulate` + bit-for-bit Python/TS/Rust SDK parity | Exact LIA for `Weekdays` (all years) and exact materialized holiday epoch-days over `[min_year-1..=max_year+1]` when `Date` variables are bounded (0 caveats); defaults to `2020..=2035` with explicit `bounded calendar horizon` caveat when querying holiday calendars on unbounded `Date`s or symbolic `add_business_days` steps. Note: `deontic_consistent` checks abstract relative day offsets without wall-clock calendar dates | Total across all Gregorian years (balanced BST fast path inside program horizon + exact Hinnant Gregorian rule fallback outside); `O(log N)` bisected kernel `decide` proofs for bounded `Date` intervals (<= 4096 days) + universal `grind_pattern` monotonicity lemmas (0 `sorry`s) |
| **`Money`, `Percent`, `Decimal`, `Physical`** | Exact 6-decimal fixed-point ($10^{-6}$ micro-units, truncating `/` toward zero; divide-by-zero errors) | Exact unbounded mathematical rationals ($\mathbb{Q}$, `Real` sort) | Exact 6-decimal fixed-point (`ExactNum := Int`, Euclidean `Int.ediv`—floors toward $-\infty$ for negative dividends and returns `0` on `/ 0`; matches Rust/eval identically on all non-negative quantities with non-zero divisors) |
| **`floor_dollars`, `ceil_dollars`, `round_half_up`** | Exact (half-away-from-zero for signed `round_half_up`) | Exact match (half-away-from-zero for all signed `Real`) | Exact match (half-away-from-zero for all signed `ExactNum`) |
| **Exact Agreement Guarantee** | Bit-for-bit identical across `juris-eval` and compiled **Python** (`decimal.Decimal` with `ROUND_DOWN` to $10^{-6}$), **TypeScript** (`bigint`), and **Rust** (`JurisDec(i128)`) artifacts (`juris compile`) across all micro-unit arithmetic (verified by `codegen_and_report.rs`), and bit-for-bit identical with Z3 and Lean 4 on all non-negative micro-unit-closed expressions (verified by `differential_three_way.rs`). For sub-$10^{-6}$ fractions (e.g. `$1.00 / 3`), Z3 reasons in exact $\mathbb{Q}$ while `eval`, `lean`, and compiled targets operate at $10^{-6}$ resolution. | Same | Same |
| **Compiled SDK Bitemporal Scope (`juris compile`)** | N/A (`juris-eval` enforces `effective`/`enacted` dynamically per `(event_date, as_of)`) | Snapshot-pinned per `(event_date, as_of)` | Static point-in-time snapshot (`juris compile` strips `effective`/`enacted` date checks from generated Python/TS/Rust SDKs; callers must recompile or wrap calls with date guards when statutory tables expire) |
| **`discretionary` blocks** | Safe harbors first -> type- & bound-checked `OracleMap` -> `NeedsAdjudication` | Parameterized uninterpreted function `(declare-fun ...)` over enclosing rule inputs with quantifier-free call-site bounds (identical inputs match across `juris diff`; distinct inputs remain unconstrained) | Parameterized `axiom : T₁ → … → Tₙ → Ret` + quantified `*_bounds` axiom + `grind_pattern`; calling rules marked `noncomputable def` (visible in `#print axioms`) |
| **`List<T>` & `Map<K, V>`** | Unbounded concrete collections | **Bounded** symbolic capacity (default $k=4$, or exact $k$ extracted from `where len(xs) <= k`, capped at `MAX_SMT_LIST_BOUND`); explicitly reported in verification summary | **Unbounded** inductive `List α` / `List (α × β)` with verified induction lemmas (0 `sorry`s) |
| **`fixpoint` recursion** | Bounded synchronous Jacobi iteration (`max_iters`, `tolerance`) | **Bounded** call-depth unrolling ($\min(\text{max\_iters}, 4)$); explicitly reported as bounded caveat | Total fuel-bounded structural recursion (`fuel = max_iters`, 0 `sorry`s) |
| **`preemption_sound` & `no_zombie_precedent`** | Enforced statically (`E0302`–`E0306`) and dynamically | Z3 universal floor/ceiling proof over widened parameter bounds; Rust transitive holding/rule/interpretation graph check | Real universal Lean 4 floor/ceiling inequality theorems (`lower ≥ higher` / `lower ≤ higher`) and in-Lean `decide` transitive zombie computation over `allHoldings` & `allPrecedentDependents` |
| **`deontic_consistent`, `no_conflicts`, `forbid_retroactive`** | Concrete event replay (`juris simulate`) & static conflict/retroactivity checks | **Bounded** $K$-step symbolic state-machine unrolling ($K \ge 6$); returns `Inconclusive` whenever solver is unavailable or returns `Unknown` | Explicitly tagged `-- [JURIS_NON_LEAN_PROPERTY]` and reported in `LeanVerifyReport.non_lean_properties` (verified via Z3/core, not Lean 4) |
| **Bilinear products ($a \cdot b$)** | Exact fixed-point multiplication | Linear `LRA` + nonlinear `QF_NRA` + sound bilinear monotonicity decomposition | `jurisScaledProd_mono` / `jurisMulScaled_mono` + `grind`/`omega` (0 `sorry`s) |
| **Solver `Unknown` / Timeout** | N/A (deterministic) | Reported strictly as `VerifyOutcome::Inconclusive` (never promoted to `Proved`) | Lean exit $\ne 0$ or `sorry_count > 0` fails verification |

---

## 10. `2.x` Compatibility, HTTP Engine & Stability Guarantees

Starting with `v1.0.0` and continuing through `v2.0.0`, `juris` commits to the following stability contracts across all `2.x` releases:

1. **Source Language Compatibility**: Valid `1.x` and `2.0` `.law` and `.law.md` programs remain valid across `2.x` minor releases; new syntax is strictly additive.
2. **CLI `--json` Contracts**: Existing top-level JSON keys produced by `check`, `audit`, `verify`, `eval`, `graph`, `diff`, `lint`, `explain`, `optimize`, `hunt`, `compile`, `report`, `exposure`, `cascade`, `sync`, `attest`, and `watch` will not be removed or incompatibly retyped in `2.x` (additive fields only; verified by `integration_e2e.rs` and milestone suites).
3. **Contestable Decision Engine HTTP/1.1 API (`juris serve`)**: Exposes `GET /health`, `GET /schema`, `POST /intake` (Kleene 3-valued minimal-fact adaptive intake), `POST /decide` (exact-decimal evaluation with proof traces and `NeedsAdjudication` escalation), and `POST /recourse` (Z3 counterfactual abduction for adverse rulings) over pure-Rust `#![forbid(unsafe_code)]` HTTP/1.1 with 1 MiB body limits and 10s socket timeouts.
4. **Packaged SDK Output (`juris compile --package`)**: Emits zero-runtime-dependency, exact-decimal Python (`pyproject.toml` + `unittest`), TypeScript (`package.json` + `node:test`), and Rust (`Cargo.toml` + `#[test]`) SDKs bundled with Z3-synthesized boundary test suites.
5. **MCP Tool Contracts**: All 21 MCP tools (`juris_abduce`, `juris_attest`, `juris_audit`, `juris_cascade`, `juris_check`, `juris_compile`, `juris_diff`, `juris_eval`, `juris_explain`, `juris_export_lean`, `juris_exposure`, `juris_graph`, `juris_hunt`, `juris_ingest`, `juris_intake`, `juris_lint`, `juris_optimize`, `juris_report`, `juris_simulate_deontic`, `juris_sync`, `juris_verify`) maintain backward-compatible names and input schemas across `2.x`.
6. **LSP Protocol Compatibility**: `juris lsp` conforms to LSP 3.17 `Content-Length` stdio framing.
7. **Engineering Invariants**: `#![forbid(unsafe_code)]`, zero production panics, zero `sorry`s in exported Lean 4 proofs, and transparent boundedness reporting remain mandatory across all `2.x` releases.
