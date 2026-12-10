# Changelog

All notable changes to `juris` are documented in this file.

The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and `juris` adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html) starting at `1.0.0`.

## [Unreleased]

### Changed
- **Modular `juris-core::lint` Architecture & Typed `AmendmentOp` IR (`crates/juris-core/src/lint/`)**: split monolithic `lint.rs` (2,748 LOC) into four focused modules (`mod.rs`, `corpus.rs`, `amendment_ir.rs`, `patch_engine.rs`). Bill prose is now parsed into a typed `BillAmendmentPlan` of `AmendmentOp` instructions before any tree mutation, with stable Kahn topological scheduling for intra-bill `"as amended by section X"` dependencies (e.g., executing `H.R. 6955 § 604` ahead of `§ 601`).
- **`L002` `Transferred` Warning Severity**: citations to editorially relocated `Transferred` U.S. Code sections now report `LintSeverity::Warning` (separating 126 live recodification references across the 58-file U.S. Code from 455 `Repealed`/`Reserved`/`Omitted` `Error`s), with new `LintReport::error_count()`/`warning_count()` and `BatchLintReport::total_errors()`/`total_warnings()` helpers.
- **Scoped CI Mutation Testing (`.github/workflows/ci.yml`)**: gated `cargo mutants` to weekly schedule, `workflow_dispatch`, or PR/push diffs modifying `crates/juris-core/src/{date,decimal,bitemporal,precedent}.rs`, cutting per-PR Actions usage by ~80%.

### Fixed
- **Multi-Sibling & Nested `<quoted-block>` Capture (`crates/juris-core/src/xml_ingest.rs`)**: captures all sibling subdivisions inside a single `<quoted-block>` (e.g., paragraphs `(14)` and `(15)` in `H.R. 6955 § 604(c)`) along with their immediate nested child designations, and inherits the LHS subdivision level word when redesignations omit it on the RHS (`as (9) through (18)`).

## [1.2.0] - 2026-12-09

### Added
- **Full-Code Directory Mode, Lazy LRU Title Loading & Markdown Audit Reports (`juris lint --usc-dir`, `--bills-dir`, `--report-md`)**:
  - `juris lint --usc-dir <DIR>` streams all 58 OLRC U.S. Code XML files (`usc01.xml`–`usc54.xml` plus appendix titles `usc05A.xml`/`usc11a.xml`/`usc18a.xml`/`usc28a.xml`/`usc50A.xml`, 698.02 MB, 772,486 provisions) in ~10–12 s at ~170 MB peak RSS.
  - `juris lint --usc-dir <DIR> --bill <BILL.xml>` and `--bills-dir <BILLS_DIR>` inspect referenced U.S. Code titles upfront, load only the titles each bill touches via a bounded LRU cache with cached single-title baselines, and emit structured JSON, terminal, or Markdown (`--report-md`) batch reports (`BatchLintReport`, `discover_usc_title_files`, `referenced_usc_titles`, `lint_bill_against_corpus_with_baseline`).
- **All-58-File U.S. Code & 200-Active-Bill Audit Findings** ([docs/REAL_CORPORA_AUDIT.md](docs/REAL_CORPORA_AUDIT.md)): documents primary-source-verified findings across the entire 698.02 MB U.S. Code (Release Point `119-154`, including 3 enacted `18 U.S.C.` `L008` drafting typos) and 200 non-enrolled 119th Congress Session 2 advanced bills (`eh`/`es`/`rh`/`rs`, 6/6 verified findings with 0 false positives, including live House-passed `L010` silent cross-reference redirections in H.R. 9086 and H.R. 7726 and an `L004` collision in H.R. 2406, plus 26 cross-title `L004` collisions in H.R. 185 across 7 U.S. Code titles).

### Fixed
- **OLRC U.S. Code All-Title Hardening (`crates/juris-core/src/xml_ingest.rs`, `crates/juris-core/src/lint.rs`)**:
  - Replaced substring heading checks (`hl.contains("reserved")` / `"transferred"`) with strict `detect_status_from_heading`, eliminating false `L002` findings on live statutes whose substantive headings contain those words (e.g., `30 U.S.C. § 181` *"helium rights reserved"*, `5 U.S.C. § 5724` *"employees transferred"*, `50 U.S.C. § 4309`).
  - Resolved OLRC en-dash section range `<ref>` targets (`16 U.S.C. 528–531`, `16 U.S.C. 1–4`), NEPA chapeau-run-in skipped segments (`42 U.S.C. § 4332(2)(C)` → `/us/usc/t42/s4332/C`), and Medicaid single-child run-in siblings (`42 U.S.C. § 1396d(a)(4)(B)–(E)` inside `/s1396d/a/4/A`).
- **Pending-Bill Amendment Simulation Across 200 Passed-Chamber Bills (`crates/juris-core/src/lint.rs`)**:
  - Supported positional `"by inserting after/before ... the following:"` insertions and tracked redesignated-and-replaced slots in `rebound_ids` so un-updated citations trigger exact `L010` (`SilentCrossReferenceRedirect`) alerts (catching House-passed H.R. 9086 `22 U.S.C. § 4341(4)` → `§ 3902(3)` and H.R. 7726 `42 U.S.C. § 1760(r)` → `§ 1766(d)(5)(E)`).
  - Excluded uncodified statutory `note` amendments (`(33 U.S.C. 652 note)`, `(21 U.S.C. 360ee note)`, `(31 U.S.C. 6101 note)`) and `Section`-level `<quoted-block>` additions against `et seq.` Title targets.
  - Added multi-section context switching (`in section 12311 (33 U.S.C. 3610)—`), chained lead-in refinement (`in subsection (a)(2)—`), chained strike paths (`by striking paragraph (39)(B)`), comma-separated and Roman-numeral redesignation lists (`paragraphs (7), (8), ..., and (16)` / `clauses (i) through (iii)`), comma-less `"and inserting"` redesignation terminators, duplicate-disambiguation redesignations (`the second paragraph designated as paragraph (10)`), prose-only citation replacement guards, forward intra-bill dependency guards (`as amended by section X`), and short-token guards on conforming reference rewrites.

## [1.1.1] - 2026-12-09

### Added
- **Full OLRC U.S. Code & Pending-Bill Audit Benchmarks** ([docs/REAL_CORPORA_AUDIT.md](docs/REAL_CORPORA_AUDIT.md)): verified `juris lint` across 9 full unmodified OLRC USLM U.S. Code titles (332.09 MB, 385,608 provisions, 47,141 intra-title refs in 6.83 s) and 24 unmodified 119th Congress bills applied directly against full U.S. Code XMLs (catching all 9 H.R. 930 defects in 3.20 s against 116.84 MB `usc42.xml` + `usc45.xml`, 16/16 live SECURE 2.0 `L004` collisions in H.R. 185 against `usc26.xml`, and `L008` in H.R. 1897 against `usc16.xml`).
- **Missing `of the` Statutory Citation Detection (`L008`)**: catches omitted `of the` before multi-word Act names (e.g., `Section 3(2) Endangered Species Act of 1973`) while skipping quoted Act/program short titles (`“Doug Bereuter Section 502 Single Family Housing Loan Guarantee Act”`).
- **Baseline-Diff Filtering for `--bill` Linting (`lint_bill_against_corpus`)**: filters out pre-existing baseline findings in full multi-tens-of-MB U.S. Code titles so `--bill` reports only bill-specific and newly-introduced defects.

### Fixed
- **OLRC U.S. Code Structural Fidelity (`crates/juris-core/src/xml_ingest.rs`, `crates/juris-core/src/lint.rs`)**:
  - Resolved OLRC range-collapsed repealed/omitted sections (e.g., `/us/usc/t45/s761...769c`) using natural section ordering so references inside collapsed repealed ranges report `L002` instead of false `L001`.
  - Resolved OLRC inline run-in subdivisions (e.g., `8 U.S.C. § 1101(a)(42)(A)`) without falsely matching dangling citations or chained parentheticals (`paragraph (1)(A)`).
  - Detected childless inline-content OLRC `Repealed.` / `Omitted.` / `Reserved.` / `Transferred.` markers lacking `<heading>` tags (e.g., `16 U.S.C. § 1532(11)`).
  - Filtered benign `"et seq."` self-citations, historical grandfathering references (`"as such sections were in effect before..."`, `"prior to its repeal"`), statutory modification/deeming chapeaus (`"shall be applied"`, `"treated as reading"`), intra-provision external anaphora, `"other than"` external parentheticals, and cascading `L004` duplicates on children of already-duplicated siblings.
- **GPO Bill Amendment Simulation (`crates/juris-core/src/xml_ingest.rs`, `crates/juris-core/src/lint.rs`)**:
  - Extracted subdivision paths from `<external-xref>` display text when `parsable-cite` only encodes a bare section (`Section 45E(e)` → `/us/usc/t26/s45E/e`) and refined bare U.S. Code section parentheticals from paired popular-Act cites (`Section 487(a) of the Higher Education Act of 1965 (20 U.S.C. 1094)` → `/us/usc/t20/s1094/a`).
  - Supported plural and `"through"`-range strikes and redesignations (`subsections (a) and (b)`, `paragraphs (5) through (10) as paragraphs (6) through (11)`), inline `<quoted-block>` insertions after `"by striking ... and inserting the following:"`, vacated `[Repealed]` slot replacement, and `CrossRefKind::RelativeInternal` target-prefix rekeying during redesignation.

## [1.1.0] - 2026-12-08

### Added
- **VS Code Extension (`editors/vscode/`)**: TextMate syntax highlighting for `.law` (`source.juris`) and embedded ` ```juris ` / ` ```law ` code fences in Literate Markdown (`.law.md`), bracket/comment language configuration, and a stdio LSP client wired to `juris lsp`.
- **WebAssembly Crate (`crates/juris-wasm`) & Zero-Install Browser Playground (`playground/`)**: `#![forbid(unsafe_code)]` WASM bindings compiling `juris-syntax`, `juris-core`, `juris-eval`, and `juris-lean` to `wasm32-unknown-unknown`, paired with a self-contained static playground (live check/lint, canonical formatting, Kleene 3-valued partial-fact evaluation, in-file tests, deontic timeline simulation, audit reports, statute/precedent graphs, Lean 4.36 export, and live federal XML linting) plus a GitHub Pages workflow (`.github/workflows/pages.yml`).
- **Real-World Federal XML Audit Report** ([docs/REAL_CORPORA_AUDIT.md](docs/REAL_CORPORA_AUDIT.md)): documents throughput benchmarks and primary-source-verified real defects uncovered across 32 unmodified GovInfo federal XML files (54+ MB spanning USLM 2.0 Public Laws, multi-volume eCFR Titles 16 & 29, and 25 119th Congress House bills).

### Fixed
- **GovInfo Bulk USLM 2.0 & Multi-Volume eCFR Ingestion (`crates/juris-core/src/xml_ingest.rs`)**:
  - Recognized USLM 2.0 `<pLaw>` root elements and `<quotedContent>` insertions, plus GovInfo Bulk eCFR `<DLPSTEXTCLASS>` / `<IDNO TYPE="title">` headers and multi-volume `<DIV1 N="1" NODE="29:1">` title prefixes (eliminating cross-volume title-number overwrites).
  - Extracted intra-title `§ <part>.<sec>` eCFR regulatory cross-references while skipping `<NOTE>`/`<FTNT>` editorial blocks and foreign-title CFR/NEPA/Treasury references.
  - Assigned distinct `__unnumbered_N` IDs to unnumbered appropriations sections and skipped un-identified root-level USLM note/appendix sections, eliminating false `L004` duplicates.
  - Filtered external amendment-instruction clauses (`by striking`, `by transferring`, `by moving`, etc.) and conjunction/range qualifiers (`subparagraph (A) through (E) of paragraph (1)`, `subparagraphs (B)(i) and (B)(ii) of such program`) from relative internal reference checks while preserving local `"of such sentence"` references.
- **Drafting Typo Linter Precision (`L008`, `crates/juris-core/src/lint.rs`)**: detects both missing-space (`section 24(c)of the`) and missing-`of` Act/Code citations (`section 455 the Higher Education Act`, `section 8 the Act`) while eliminating false positives on valid English clauses (`after section 223 the following`, `Under section 6(b)(5) the Commission`).
- **Single-Runner macOS Release Packaging (`.github/workflows/release.yml`)**: builds both `aarch64-apple-darwin` and `x86_64-apple-darwin` release archives inside a single `macos-latest` job to avoid hosted macOS arm64 concurrency queue timeouts.

## [1.0.0] - 2026-12-08

### Added
- **Three-Way Differential Verification Suite** (`crates/juris-cli/tests/differential_three_way.rs`): verifies exact agreement across `juris-eval`, Z3 (`juris-smt`), and the Lean 4.36.0 kernel (`juris-lean`) over 84 deterministic and seeded-random vectors spanning signed statutory rounding, fixed-point arithmetic, structs, tagged enum payloads, `Date`/`Duration`, sparse filtered `List<T>` combinators, `Map<K, V>` shadowing, and bounded `fixpoint` recursion.
- **In-Repo Integration & Schema Stability Suite** (`crates/juris-cli/tests/integration_e2e.rs`): freezes CLI `--json` top-level contracts across 10 subcommands, verifies all 14 MCP tool schemas and live JSON-RPC execution, tests live `Content-Length`-framed `juris lsp` sessions, and validates `juris fmt`, multi-span `E0302` diagnostics, and parser error recovery.
- **Formal Language & Soundness Specification** ([docs/SPEC.md](docs/SPEC.md)): complete EBNF grammar, static/dynamic semantics, diagnostic/lint/hunt catalogs (`E0101`–`E0705`, `L001`–`L012`, `H001`–`H007`), and a transparent three-backend soundness & boundedness matrix.
- **CI Lean 4.36 Kernel Verification & Parallel Mutation Matrix** (`.github/workflows/ci.yml`): installs Lean 4.36.0 via `elan` in CI to run `juris export --target lean4 --verify`, `juris lint --verify-lean`, and `JURIS_REQUIRE_LEAN=1` three-way differential tests, and runs `cargo mutants` in parallel across `date.rs`, `decimal.rs`, `bitemporal.rs`, and `precedent.rs`.
- **Cross-Platform Release Automation** (`.github/workflows/release.yml`): tagged `v*.*.*` releases automatically build prebuilt binaries and `SHA256SUMS.txt` for Linux (`x86_64`), macOS (`aarch64`/`x86_64`), and Windows (`x86_64`).
- **Dual License Files**: added [LICENSE-MIT](LICENSE-MIT) and [LICENSE-APACHE](LICENSE-APACHE).

### Fixed
- **Signed `round_half_up` Cross-Backend Alignment**: aligned `juris-smt` (Z3) and `juris-lean` (`jurisRoundHalfUp`) with `ExactDecimal::round_half_up` (round-half-away-from-zero) on negative half-dollar values (`-$1.50` -> `-$2.00`).
- **Typed Empty `sum(...)` in `juris-eval`**: tracked lexical `type_scopes` inside `Evaluator` so `sum(empty_list, |x| ...)` returns the exact typed zero (`0`, `$0.00`, `0%`, etc.) instead of hardcoded `0%`.
- **SMT Parameter Type Propagation on Empty Lists**: propagated declared `List<T>`/`Map<K, V>` parameter element types onto empty `ListLit` arguments in `SmtEmitter`.
- **SMT `let` Variable Type Tracking**: recorded inferred `Date`/`Duration`/`List`/`Map` types for `Stmt::Let` bindings in `SmtEmitter` so chained `let d = filed + 72.hours; let g = d + 4.days;` scales days vs. hours accurately in Z3.

## [0.9.0] - 2026-12-08

### Added
- **Pure-Rust Stdio Language Server (`crates/juris-lsp`, `juris lsp`)**: zero new external dependencies; provides live recovering syntax/type/lint diagnostics with cross-file `relatedInformation`, hover signatures & `PrecedentStatus`, cross-file go-to-definition, document symbols, completions, code lenses, and document formatting.
- **Canonical Formatter (`juris fmt`)**: comment- and Markdown-preserving formatter (`--check`, `--stdout`) verified strictly idempotent across all showcases.
- **Multi-Span Cross-File Diagnostics**: `RelatedSpan` + `Span::render_note_snippet` on `E0109`, `E0302`, `E0303`, `E0701`, `E0703`, and `E0705`.
- **Top-Level Parser Error Recovery**: `parse_source_recovering` reports all top-level syntax errors in one pass.
- **Sound SMT `List`/`Map` Indexing**: typed `ListLit`/`MapLit` inference and compacted prefix-rank lowering for sparse post-`filter` indexing (`filter(xs, ...)[i]`).
- **Precedent-Aware `juris diff` (`PrecedentDelta`)**: tracks added/removed/overruled/abrogated holdings, new/resolved zombie precedents (`L012`), and Z3-verified new/resolved appellate circuit splits.

## [0.8.0] - 2026-12-08

### Added
- **Automated Statutory Loophole & Dead-Law Hunter (`juris hunt` + `juris_hunt` MCP)**: zero-config Z3 SAT & `MaxSMT` sweep detecting dead branches (`H001`), vacuous guards (`H002`), shadowed safe harbors (`H003`), unreachable discretionary blocks (`H004`), benefit cliffs (`H005`), >100% marginal tax spikes (`H006`), and entity/income-splitting arbitrage (`H007`) via exact 4-point Cauchy non-additivity.
- **Case-Law Precedent, Court Hierarchy & Circuit Splits (`holding`)**: `SupremeCourt > Appellate(Circuit) > Trial(District)` static stare decisis (`E0701`–`E0705`), transitive zombie-precedent detection (`L012` / `no_zombie_precedent`), Z3 circuit-split witness synthesis (`no_circuit_split`), bitemporal forum-aware `juris eval --court`, precedent edges in `juris graph`, zero-`sorry` Lean 4.36 precedent proofs, and Showcase #12.

## [0.7.0] - 2026-12-07

### Added
- **Official Legislative XML Ingester (`juris ingest`)**: streaming `quick-xml` parser for OLRC USLM U.S. Code XML, Congress.gov Bill DTD XML, and eCFR XML scaffolding verbatim `.law.md`.
- **Structural Corpus & Bill Amendment Linter (`juris lint`)**: `L001`–`L011` structural drafting checks with zero-`sorry` Lean 4.36 structural certificate export (`--verify-lean`).
- **Plain-Language Counterfactual Explanations (`juris explain`)**: combines proof traces with single- and multi-factor Z3 abduction challenge paths.
- **Showcase #11**: official U.S. Code Title 42/45 XML + H.R. 930 (*Stop the Wait Act of 2025*).

## [0.6.0] - 2026-12-06

### Added
- **Tagged Enum Payloads & Exhaustive `match`**, **`Map<K, V>`**, **Canonical-Hours `Duration` (`Date +/- Duration`)**, and **Verified Bounded `fixpoint`s** in both Z3 (with explicit caveats) and Lean 4.36 (total fuel recursion, zero `sorry`s).
- **Showcase #10**: Cross-border EU GDPR + California CCPA/CPRA + SaaS Vendor DPA.

## [0.5.0] - 2026-12-05

### Added
- **Z3 Worst-Case Statutory Optimization (`juris optimize`)**: `optimize` declarations and ad-hoc `--rule` extrema via Z3 `Optimize` + certified `nlsat` bisection.
- **Bounded Symbolic `List<T>` in Z3 & Unbounded List Induction in Lean 4.36** plus **Showcase #09**.

## [0.4.0] - 2026-12-04

### Added
- **Automatic Bilinear Product-Monotonicity Tactics** in `juris-smt` and `juris-lean`.
- **Real-Law Crucible Showcases #07 & #08**: Federal FLSA vs. California Labor Code overtime dominance and authentic 5-file US IRC Tax & Benefit Cliff Stack (`§§ 1, 24, 32, 36B, 63` + OBBBA).

## [0.3.0] - 2026-12-03

### Added
- **Zero-`sorry` Lean 4.36 Proof Synthesis & Kernel Verification (`juris export --target lean4 --verify`)**.
- **K-Step Symbolic Deontic SMT Model Checker (`deontic_consistent`)** and **Showcase #06**.

## [0.2.0] - 2026-12-02

### Added
- **Multi-File Statute Graphs & `juris.toml` Packages** (`import`, aliases, diamond deduplication, cycle detection, cross-file authority isolation, `juris graph`).
- **Z3 Legislative Bill Impact Diff (`juris diff`)** and **Showcase #05**.

## [0.1.0] - 2026-12-01

### Added
- Initial standalone Rust workspace (`juris-syntax`, `juris-core`, `juris-eval`, `juris-smt`, `juris-lean`, `juris-mcp`, `juris-cli`) with dual `.law`/`.law.md` syntax, evidentiary lattice, `discretionary` effect boundaries, authority supremacy, bitemporal resolution, Kleene 3-valued evaluation, deontic simulation, Z3 verification/abduction, Lean 4 export, MCP server, and Showcases #01–#04.
