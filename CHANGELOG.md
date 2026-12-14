# Changelog

All notable changes to `juris` are documented in this file.

The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and `juris` adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html) starting at `1.0.0`.

## [2.4.2] - 2026-12-13

### Fixed
- **Quoted-Block Self-Wrapper Unwrapping & Comma-Lead Refinement (`crates/juris-core/src/lint/patch_engine.rs`, `crates/juris-core/src/lint/amendment_ir.rs`)**:
  - When an inline `<quoted-block>` repeats the target's own header (e.g., amending `subsection (a)` by inserting `<subsection>(a)<paragraph>(1)...`), unwraps the self-wrapper and attaches its nested children directly under the target so subsequent `(2)` additions do not trigger false `L005` designation gaps (clearing the Farm Bill `H.R. 11270 EH` self-wrapper `L005`s).
  - Supports `"is amended, in subsection (...)"` comma lead-ins in `refine_target_from_lead`.

## [2.4.1] - 2026-12-13

### Fixed
- **Live Congressional Drafting Radar Precision & Chamber Balance (`crates/juris-cli/src/main.rs`, `crates/juris-core/src/lint/patch_engine.rs`, `crates/juris-core/src/lint/amendment_ir.rs`, `.github/workflows/congress-ci.yml`)**:
  - **Enrolled-bill stem exclusion & stage deduplication (`select_active_govinfo_bills`):** Groups GovInfo bulkdata entries by bill stem (e.g., `119s629`), drops *all* earlier stages (`is`, `rs`, `es`, `ih`, `rh`, `eh`) of any bill that already has an Enrolled (`enr`) XML file in the feed (eliminating false collisions from already-enacted Public Laws like `S. 629` / `Pub. L. 119–102`), and keeps only the single most-advanced active stage per pending bill.
  - **Balanced House/Senate numeric selection:** Sorts bills numerically newest-first (`bill_num DESC`) within each stage tier and interleaves round-robin across chambers (`hr`, `s`) so both chambers are equally represented on the live Radar (default raised to 150 active bills).
  - **Already-enacted verbatim provision guard (`insertion_matches_existing_node`):** Suppresses `L004` (`DuplicateDesignation`) when a companion/pending bill adds a subdivision whose normalized heading and prose already exist verbatim at that exact U.S.C. URI.
  - **Cross-level Roman numeral ranges (`expand_desig_range`):** Uses `SubdivisionKind` (`Clause` → lowercase Roman, `Subclause` → uppercase Roman) so 1-character endpoints like `clauses (i) through (v)` expand to 5 Roman numerals (`i..v`) rather than 14 alphabetic letters (`i..v`), eliminating false collisions on cross-level margin redesignations (e.g., `S. 3923 ES`).
  - **Inline initial subdivision designation (`parse_inline_initial_designation`):** Models inline prose designations (`by designating ... as paragraph (1)` and `by striking "..." and inserting "(1) ..."`) as inserting child `(1)` before subsequent `(2)` additions, eliminating false `L005` designation gaps (e.g., `H.R. 9613 EH`) while preserving real `L005` findings (such as `H.R. 930`).

## [2.4.0] - 2026-12-13

### Added
- **Showcase 14 — Flagship Civic/Policy Deployment: 2026 Federal SNAP Eligibility Crucible (`examples/14_federal_snap_eligibility/`, `7 U.S.C. §§ 2014, 2017`)**:
  - Complete closed-loop literate specification (`snap_2026_eligibility.law.md`) encoding FY 2026 48-State/D.C. Federal SNAP financial eligibility, statutory deductions (`snap_net_income`), benefit formula (`snap_monthly_allotment` with `$23` 1–2 person statutory minimum), and `7 C.F.R. § 273.7(i)` voluntary-quit good-cause discretion (`StateSnapAgency`).
  - All 10 statutory rules are hash-pinned directly to official OLRC Title 7 XML (`10/10 IN_SYNC` via `juris sync --corpus usc07.xml`), verified with **6/6 Z3 SMT proofs**, **0-error / 0-`sorry` Lean 4.36 kernel proofs**, **4/4 concrete regression tests**, automated `juris hunt` cliff discovery (18 findings including the 130% FPL gross-income cliff), `juris attest` HTML/test synthesis, `juris serve` adaptive intake (short-circuiting 7 of 10 fields on asset ineligibility), and live Python/TypeScript/Rust SDK packages executing all 59 Z3 boundary tests.
  - Added **Preset 8 (`2026 Federal SNAP Eligibility & Adaptive Intake`)** to the WebAssembly Browser Playground (`playground/presets.js`) defaulting directly to the interactive **Adaptive Intake** wizard, plus end-to-end flagship integration suite (`crates/juris-cli/tests/v24_snap_flagship.rs`) and CI Lean 4.36 verification.
- **Modular Lean 4.36 Proof Synthesis & Struct-Field Domain Hypotheses (`crates/juris-lean/src/lib.rs`)**:
  - `forall x: MyStruct` theorems now emit field-level `in lo..=hi` domain hypotheses matching Z3 (`juris-smt`), added proven `jurisCeilDollars_nonneg`/`jurisCeilDollars_mono`/`jurisFloorDollars_nonneg`/`jurisFloorDollars_mono` `grind_pattern` lemmas, added struct-literal `grind_pattern` extraction, and added compact-helper unfolding tiers so statutory lookup tables do not explode `grind` case splits.

### Fixed
- **Live Congressional Drafting Radar OLRC & GovInfo Feed Reliability (`.github/workflows/congress-ci.yml`, `crates/juris-cli/src/main.rs`)**:
  - Updated OLRC U.S. Code bulk XML discovery to `https://uscode.house.gov/download.html` (avoiding OLRC's deprecated `.shtml` 404 and `pipefail` SIGPIPE) and added `Accept: application/json` (`fetch_https_json`) for GovInfo's `/bulkdata/json/BILLS/...` feed endpoint so `juris watch --congress 119 --session 2` runs cleanly end-to-end in GitHub Actions.
- **Sub-Cent Money Precision in Z3 Boundary Attestation & Generated SDK Tests (`crates/juris-core/src/decimal.rs`, `crates/juris-smt/src/attest.rs`)**:
  - Added `ExactDecimal::format_money_exact` preserving exact fractional precision beyond cents (e.g., `$0.504`) in `juris attest` outcomes, `--format tests`, and compiled Python/TypeScript/Rust SDK boundary assertions instead of rounding to 2 decimal places (`$0.50`).

## [2.3.0] - 2026-12-13

### Added
- **Live Public Congressional Drafting Radar (`/watch/`, `crates/juris-core/src/lint/watch.rs`, `.github/workflows/congress-ci.yml`, `.github/workflows/pages.yml`)**:
  - Upgraded `WatchReport::render_html()` into a searchable, keyboard-accessible **Juris Congressional Drafting Radar** with live search, clickable `L001`–`L017` code breakdown pills, Ramseyer Before/After diffs, **Suggested Conforming Fix** panels, RSS 2.0 (`feed.xml`), JSON (`feed.json`), and seamless links to/from the Browser Playground.
  - Automated daily `congress-ci.yml` builds the complete 58-title OLRC U.S. Code sharded index, lints active 119th Congress GovInfo bills, publishes gzipped shards + Radar output to a zero-git-bloat rolling release (`usc-radar-latest`), and automatically chains into `pages.yml` to deploy `/` (Playground), `/watch/` (Live Radar), and `/shards/` (58-title gzipped U.S.C. shards) atomically on GitHub Pages.
- **Zero-Install Full 58-Title U.S. Code Shards in the Browser Playground (`crates/juris-wasm`, `playground/`)**:
  - Added `detect_bill_usc_titles_source`, `detect_docx_usc_titles_bytes`, `lint_bill_against_shards_source`, `lint_docx_bill_against_shards_bytes`, and `annotate_docx_with_findings_bytes_wasm` to `juris-wasm`.
  - Uploading *any* real Congress Bill `.xml` or Word `.docx` draft in the Browser Playground now automatically detects referenced U.S. Code titles, fetches only the needed 50 KB–2.5 MB gzipped `.jidx.json.gz` title shards + `backrefs.jidx.json.gz` via native `DecompressionStream("gzip")`, renders live Ramseyer Before/After diffs client-side, and injects those U.S.C. findings directly into **Download Commented .docx**.

## [2.2.0] - 2026-12-13

### Added
- **Native Microsoft Word `.docx` Margin-Comment Annotator (`crates/juris-core/src/docx_annotate.rs`, `juris lint --annotate-docx`, `annotate_docx_bytes_wasm`)**:
  - Pure-safe Rust (`#![forbid(unsafe_code)]`, zero added crate dependencies, exact IEEE CRC-32 + `miniz_oxide` Deflate) OOXML writer that preserves every original style, table, header, footer, media asset, and existing human review comment while injecting native Word margin comments (`word/comments.xml`, `<w:commentRangeStart>` strictly after `</w:pPr>`, `<w:commentRangeEnd>`, `<w:commentReference>`, `[Content_Types].xml`, and `word/_rels/document.xml.rels`) directly onto the offending paragraphs for every `L001`–`L017` finding (including suggestions and Ramseyer Before/After diffs).
  - CLI support via `juris lint draft.docx --annotate-docx redlined.docx` (and `juris lint --index ./usc_idx --bill draft_bill.docx --annotate-docx redlined.docx`).
  - Client-side browser support via `annotate_docx_bytes_wasm` in `juris-wasm` and a one-click **"Download Commented .docx"** button in the WebAssembly Playground whenever a `.docx` file is loaded.

## [2.1.0] - 2026-12-13

### Added
- **Zero-Hand-Encoding Semantic & Drafting Lints Over Raw XML & `.docx` (`L013`–`L017`, `crates/juris-core/src/lint/semantic.rs`)**:
  - **`L013` (`BrokenDefinedTermRef`, Error):** detects `"the term 'X' has the meaning given in <ref>"` pointing to an in-force statutory provision that never defines or mentions `'X'` (handling explicit aliased incorporations like `"has the meaning given the term 'Y' in ..."`). Live-fire sweep across all 58 U.S. Code titles (772,497 provisions in 14.07 s) surfaced 26 real federal defects, including `10 U.S.C. § 4872(f)(3)` citing `§ 4863(m)` for `"end item"` (when `§ 4863(m)` defines `"specialty metal"`) and `7 U.S.C. § 1627c(a)(3)` citing `§ 1632a(a)` for `"family farm"`.
  - **`L014` (`ConflictingOrCircularDefinition`, Error):** detects duplicate conflicting inline definitions inside the same explicit statutory/contract scope (`clause`/`subparagraph`/`paragraph`/`subsection`/`section`) and circular definition dependency cycles (`A -> B -> A`).
  - **`L015` (`OrphanDefinedTerm`, Warning):** detects locally scoped defined terms (`"In this section..."`, `"For purposes of this subsection..."`, or `.docx` drafts) never referenced anywhere outside their own defining clause.
  - **`L016` (`MixedConjunctiveDisjunctiveList`, Warning):** detects sibling list subdivisions mixing `; and` and `; or` connectors at the same nesting level without explicit grouping (*Pulsifer* / *Duguid* boolean precedence ambiguity; 23 verified hits across the entire 58-title U.S. Code including `5 U.S.C. § 557(c)` and `15 U.S.C. § 2821(17)`).
  - **`L017` (`NumericBoundaryGapOrDateInversion`, Error / Warning):** detects effective dates strictly after sunset/termination dates (`Error`), sibling strict numeric boundary holes (`< V` paired with `> V` leaving exact `== V` unhandled), and double-inclusive conditional tier overlaps (`<= V` paired with `>= V`).
- **Incremental Touched-Section Semantic Diffing (`lint_corpus_structural_only` & `lint_corpus_semantic_sections`)**:
  - Bill-against-corpus simulation runs `L013`–`L017` incrementally on only the U.S. Code sections modified by the bill (diffed by `(kind, section_prefix, target)` to avoid redesignation noise) plus freestanding bill sections, and exports all 5 new `FaultKind` constructors into zero-`sorry` Lean 4.36 structural certificates.

## [2.0.0] - 2026-12-13

### Added
- **Kleene 3-Valued Minimal-Fact Adaptive Intake Solver (`crates/juris-eval/src/intake.rs`, `juris_intake` MCP, `intake_source` WASM)**:
  - New `next_questions` and `rule_input_schema` APIs evaluate any legal rule under partial JSON facts using strong Kleene 3-valued logic, recursively expanding omitted struct parameters into per-field `Unknown` leaves so evaluation short-circuits at the earliest decisive guard and **never asks legally irrelevant questions**.
  - Returns typed, UI-ready `IntakeQuestion` metadata (`field`, `param`, `subpath`, `ty`, `input_kind`, discrete `choices`, plain-English `prompt`, and `decisive` flag) ordered by AST evaluation order, alongside `known_inputs_count`, `total_fields_count`, `skipped_questions_count`, controlling statutory citations, and full Kleene proof traces.
- **Pure-Rust Contestable Automated Decision Engine (`juris serve`, `crates/juris-cli/src/serve.rs`)**:
  - New `juris serve <PATH> [--bind 127.0.0.1:8080] [--as-of YYYY-MM-DD] [--court COURT]` subcommand launches a zero-dependency, `#![forbid(unsafe_code)]` HTTP/1.1 microservice directly from any `.law`, `.law.md`, or `juris.toml` package (with 1 MiB body caps, 10s socket timeouts, and CORS headers):
    - `GET /health` — liveness, version, loaded rules, and active defaults.
    - `GET /schema` — complete flattened typed input/output schema for every rule.
    - `POST /intake` — one Kleene minimal-fact adaptive intake step (`next_questions`).
    - `POST /decide` — deterministic exact-decimal evaluation with full proof trace, controlling citations, safe harbors, and structured `NeedsAdjudication` escalation.
    - `POST /recourse` — formal Z3 counterfactual abduction (`juris explain` over HTTP) returning the exact minimal factual change required to flip an adverse determination (`target` outcome) for legally contestable due-process notices.
- **Ready-to-Ship Python, TypeScript, and Rust SDK Packages (`juris compile --package <DIR>`, `crates/juris-core/src/codegen/package.rs`)**:
  - Extended `juris compile` with `--package <OUT_DIR>`, `--package-name <NAME>`, and `--no-tests` to emit complete, zero-runtime-dependency, immediately testable packages bundled with Z3-synthesized boundary test suites (`juris attest`):
    - **Python**: `pyproject.toml`, `src/<pkg>/__init__.py`, `src/<pkg>/rules.py` (`decimal.Decimal`), `tests/test_rules.py` (`unittest`), `README.md`.
    - **TypeScript**: `package.json`, `tsconfig.json`, `src/index.ts` (exact 6-decimal `bigint`), `tests/rules.test.ts` (`node:test`), `README.md`.
    - **Rust**: `Cargo.toml`, `src/lib.rs` (`#![forbid(unsafe_code)]`, `JurisDec(i128)` + `#[cfg(test)]` Z3 boundary tests), `README.md`.
- **Interactive Adaptive Intake Tab in the WebAssembly Playground (`playground/`, `crates/juris-wasm`)**:
  - Added an accessible **Adaptive Intake** tab (`#tab-intake` / `#panel-intake`) backed by `intake_source` in WASM with semantic `<form>`, `<fieldset>`/`<legend>` radio controls for 2–5 choices, `<select>` for 6+, `inputmode` numeric keyboards, `aria-live="polite"` status updates, `:focus-visible` outlines, and live Kleene short-circuiting counters.

### Changed
- **MCP Server Expansion**: grew from 20 to **21 tools** with `juris_intake`.
- **Major Release Milestone (`2.0.0`)**: culminates the 4-milestone statutory-engineering roadmap (`v1.4.0` 3-layer Bills→U.S.C.→eCFR CI → `v1.5.0` 3D preemption, statutory ambiguity `MaxSMT` exposure & Hohfeldian delegation cascades → `v1.6.0` clause-bound XML drift sync & Z3 boundary attestation → `v2.0.0` Kleene adaptive intake, contestable `juris serve` decision engine & Z3-tested Python/TypeScript/Rust SDK packages) while maintaining 100% backward compatibility for valid `1.x` `.law` / `.law.md` programs.

## [1.6.0] - 2026-12-13

### Added
- **Clause-Bound `.law.md` ↔ Official XML Linkage & Statutory Drift Detection (`juris sync`, `juris_sync` MCP, `sync_source` WASM)**:
  - Captures `#[usc("/us/usc/...")]`, `#[cfr("/us/cfr/...")]`, and `#[provision_hash("<fnv1a-64-hex>")]` attributes into typed `SourceBinding` metadata on rules, deontics, and competing interpretations.
  - `juris ingest` (`corpus_to_law_md`) now automatically stamps deterministic 64-bit FNV-1a provision hashes and copy-paste `#[usc(...)] #[provision_hash(...)]` binding comments on every ingested section/subdivision.
  - New `juris sync <FILE> (--corpus <XML> | --usc-dir <DIR> | --index <PATH>) [--bill <BILL.xml>] [--json]` CLI subcommand, `juris_sync` MCP tool, and `sync_source` WASM binding audit bound `.law`/`.law.md` rules against live U.S. Code / eCFR XML and pending Congress.gov bills, classifying each binding as `InSync`, `Unpinned`, `TextDrifted`, `StatusChanged` (`Repealed`/`Reserved`/`Transferred`/`Omitted`), `BillImpacted`, or `MissingUri` (exiting with status 2 on drift/impact for CI gating).
- **Z3 Minimal Boundary Attestation Engine (`juris attest`, `juris_attest` MCP)**:
  - New `crates/juris-smt/src/attest.rs` extracts every reachable branch, guard, `match` arm, `safe_harbor`, `discretionary` escalation, and **both sides of every numeric statutory threshold cliff (`x == C` and `x == C ± ε`)**, solves them in one batched Z3 SAT pass, deduplicates into a minimal covering witness set, and evaluates every concrete input through `juris-eval` for authoritative exact-decimal outputs and controlling statutory citations.
  - Renders plain-English **Markdown checklists** (`[ ] PASS / [ ] DISPUTED`), standalone interactive printable **HTML worksheets** (`--format html`), structured **JSON** (`--json`), and immediately compilable **`.law` regression tests** (`--format tests`).

### Changed
- **MCP Server Expansion**: grew from 18 to 20 tools with `juris_sync` and `juris_attest`.

## [1.5.0] - 2026-12-13

### Added
- **3D Federal Preemption (`floor`, `ceiling`, `field`) + Z3 `preemption_sound` (`juris-syntax`, `juris-core`, `juris-smt`)**:
  - Extended `authority` directives and per-rule/deontic/repeal headers with contextual 3D preemption modes (`floor`, `ceiling`, `field`) while preserving `non_derogable` as a 100% backward-compatible hard lock.
  - Static **`E0304`** (Field Preemption violation) rejects any lower-authority `rule` or `deontic` legislating inside a `domain` occupied by a higher-authority `field` provision, with cross-file `RelatedSpan`s.
  - Static **`E0305`** (Ceiling Preemption violation) blocks lower-authority `repeals` or non-orderable overrides on `ceiling` provisions.
  - New `verify "..." { preemption_sound [on <rule>] }` Z3 verifier proves `forall x. lower(x) >= floor(x)` (or `floor(x) => lower(x)` for `Bool`) for every lower-authority override/amendment of a `floor` rule and `lower(x) <= ceiling(x)` (or `lower(x) => ceiling(x)`) for every `ceiling` rule, synthesizing exact preemption counterexamples when violated.
- **First-Class Statutory Ambiguity (`interpretation`) & Z3 `MaxSMT` Exposure Analyzer (`juris exposure`, `juris_exposure` MCP)**:
  - New contextual top-level `interpretation <name> of <target> [by "<proponent>"] [follows <holdings>] [delegated_by <sources>] (params...) -> RetTy { body }` declaration (`E0706` duplicate check, `E0707` signature compatibility, full integration into `juris-eval`, `juris-smt`, `juris-lsp`, `juris audit`, and zombie-precedent detection).
  - New `juris exposure <FILE> [--rule <TARGET>] [--bound var=lo..=hi] [--json]` CLI command and `juris_exposure` MCP tool prove semantic equivalence (`Equivalent`) or synthesize concrete divergence flip witnesses (`Divergent`) via Z3 SAT, plus exact worst-case directional liability deltas in both directions via Z3 `Optimize` (`MaxSMT`).
- **Hohfeldian `power` / `immunity` Clauses & Transitive Delegation Cascade Analyzer (`juris cascade`, `juris_cascade` MCP, `cascade_source` WASM)**:
  - Extended `deontic` clauses with second-order Hohfeldian `power <id>: bearer <X> delegates|may_enact|may <Action>` and `immunity <id>: bearer <X> immune_from <Action>`, plus `delegated_by` headers on rules, deontics, and interpretations.
  - Static **`E0306`** (Hohfeldian Immunity violation) rejects lower-authority `power`/duty/permission clauses targeting an action shielded by a higher-authority `immunity`, with `RelatedSpan` attribution; **`E0307`** / **`E0308`** catch unresolved internal delegations and cyclic delegation chains.
  - New `juris cascade <FILE> --vacate <TARGET>... [--json]` CLI command, `juris_cascade` MCP tool, and `cascade_source` WASM binding trace multi-hop vacatur blast radius across powers, rules, deontics, interpretations, and holdings (modeling *Loper Bright* / Major Questions invalidation).
- **Showcase 13 (`examples/13_preemption_ambiguity_and_hohfeldian/`)**: end-to-end literate `.law.md` crucible demonstrating 3D preemption (`floor`/`ceiling`/`field` + Z3 `preemption_sound`), TCPA competing statutory damages interpretations (`$14,998,500.00` worst-case exposure via Z3 `MaxSMT`), and Clean Air Act / Fourth Amendment Hohfeldian delegation cascades.

### Changed
- **MCP Server Expansion**: grew from 16 to 18 tools with `juris_exposure` and `juris_cascade`.

## [1.4.0] - 2026-12-13

### Added
- **3-Layer Statutory ↔ Regulatory Graph (`Bills → U.S. Code → eCFR`, `xml_ingest.rs`, `index.rs`, `patch_engine.rs`)**:
  - Extracts eCFR `<AUTH>` statutory authority grants (`CfrUscEdgeKind::AuthorityGrant`) and operative `<DIV8>` CFR→U.S.C. citations (`CfrUscEdgeKind::RegulatoryCitation`) via `extract_usc_cites_from_prose`.
  - `juris index --usc-dir <DIR> --ecfr-dir <DIR> --output <OUT> --sharded` writes `ecfr_backrefs.jidx.json` alongside `backrefs.jidx.json`.
  - `juris lint --index <DIR> --bill <BILL>` now surfaces both direct regulatory `L010` silent redirections (with Ramseyer Before/After diffs) and `downstream_cfr_impacts` listing every live CFR Part/Section affected by the bill.
  - `juris lint --ecfr-dir <DIR> --usc-dir <DIR>` (`lint_ecfr_against_usc_index`) audits live federal regulations against the 58-title U.S. Code, catching stale/repealed `<AUTH>` statutory grants (e.g., `29 CFR Parts 4 & 6` citing recodified Title 40/41 provisions and `16 CFR Parts 1145 & 1199` citing repealed Title 15 provisions).
- **Automated Congressional & Regulatory CI (`juris watch`, `watch.rs`, `.github/workflows/congress-ci.yml`)**:
  - New `juris watch --index <DIR> [--bills-dir <DIR> | --congress <N>] --output-dir <OUT>` subcommand with in-memory shard caching emits a standalone static HTML dashboard (`index.html`), machine-readable `feed.json`, and valid RSS 2.0 `feed.xml` (verified across 200 live Session 2 bills: `133` downstream CFR impacts across Title 16 & Title 29).
  - Scheduled daily GitHub Actions workflow (`.github/workflows/congress-ci.yml`) runs live GovInfo bill linting with step summaries and artifact publication.
- **Full-Code Cross-Title Reverse Citation Table (`backrefs.jidx.json`, `load_backrefs_from_index`, `lint_bill_against_corpus_with_backrefs`)**: `juris index --sharded` now indexes cross-title citations across all 58 U.S. Code titles (5.5 MB `backrefs.jidx.json`), enabling `juris lint --index ... --bill ...` to catch `L010` silent redirections even inside untouched foreign U.S. Code titles (uncovering `39 U.S.C. § 1003(b)` on H.R. 4465 and `50 U.S.C. § 3052(c)(2)` in the National Security Act on H.R. 9086).

### Fixed
- **Cross-Title OLRC `<ref>` Artifact Elimination (`xml_ingest.rs`, `index.rs`, `corpus.rs`)**: reassembles OLRC split italic section suffixes (`15 U.S.C. 78</ref><i>o</i>` → `/us/usc/t15/s78o`), filters trailing statutory `note` and District of Columbia Code mis-tags, resolves cross-title en-dash/truncated section ranges (`42 U.S.C. 12112–121`, `37 U.S.C. 551–558`), and extends historical-reference guards (`as it existed before`), cutting cross-title `L001` noise by 55% (`199 → 90`) and eliminating all 14 trailing-`note` cross-title `L002` false positives.
- **Zero-False-Positive 200-Bill Patch Engine Precision (`amendment_ir.rs`, `patch_engine.rs`, `xml_ingest.rs`)**: added `AmendmentOp::ReplaceSubtree` for `"amended to read as follows"`, combined `" and redesignating "` parsing, recursive multi-level descendant rekeying during redesignation, `usc-chapter/<T>/<CH>` + `"in section N(a)"` chapter lead-ins, `<continuation>`-anchored `SpanStrike`, and deferred post-patch `L005` gap verification—eliminating every remaining partial-patch false positive across all 200 Session 2 bills (11 verified live defects across 6 House-passed bills).

## [1.3.0] - 2026-12-13

### Added
- **Zero-Dependency Exact-Decimal Production Codegen (`juris compile`, `juris_compile` MCP, `compile_source` WASM)**: compiles checked `.law` / `.law.md` statutes into standalone exact-decimal **Python** (`decimal.Decimal`), **TypeScript** (6-decimal `bigint`), and **Rust** (`#![forbid(unsafe_code)]`, `JurisDec(i128)`), verified bit-for-bit across all 4 engines on real 2025 IRC § 32(i) EITC and across all 6 major multi-file showcases with 0 warnings.
- **Plain-English Lawyer Review Packets & Decision Tables (`juris report`, `juris_report` MCP, `report_source` WASM)**: generates attorney-auditable Markdown and self-contained printable HTML briefs translating every rule, prerequisite, safe harbor, branch, and discretionary escalation into plain-English decision tables (with optional `--with-z3` proof status and explicit scope notices).
- **Popular-Act → U.S. Code Crosswalk (`crates/juris-core/src/lint/crosswalk.rs`, `--crosswalk`)**: resolves bills amending statutes solely by popular Act name (22+ major federal Acts built in plus user-supplied JSON crosswalks), boosting 200-bill amendment coverage from 579 to 1,004 (+73%) and uncovering a live cross-title `L010` silent redirection in House-passed `H.R. 4465` (`5 U.S.C. § 402(a)(1)` / `§ 402(b)(1)` / `42 U.S.C. § 8262f(a)` → `5 U.S.C. § 401(1)`).
- **Two-Pass Cross-Title U.S. Code Validation (`juris lint --cross-title`, `GlobalStatusIndex`)**: validates explicit `<ref href="/us/usc/tN/...">` citations across all 58 OLRC U.S. Code files (110,000 references in 27.06 s, surfacing 592 cross-title findings including repealed references such as `2 U.S.C. § 143a` → repealed `22 U.S.C. § 889(a)` and wrong-title citations such as `6 U.S.C. § 1143(d)(1)` → non-existent `49 U.S.C. § 70105(c)`).
- **Ramseyer Before/After Context Diffs (`RamseyerContext`)**: attaches verbatim `- BEFORE:` / `+ AFTER:` statutory excerpts to `L010` silent redirections and `L004` bill insertion collisions across CLI text/Markdown/JSON and browser playground cards.
- **Compact Pre-Built Sharded Structural Index (`juris index`, `juris lint --index`)**: compiles all 58 OLRC U.S. Code XMLs (698 MB) into a 179 MB sharded `.jidx.json` directory in 17.86 s, enabling sub-second single-bill linting (`0.43 s` and `74.9 MB` peak RSS for `H.R. 9086` against Title 22).
- **Direct Congress.gov / HTTPS Bill Fetching (`--congress <cong>/<type>/<num>[/<ver>]`, `--bill-url <https://...>`)**: enforces HTTPS-only TLS with 64 MiB download caps and explicit timeouts.
- **Akoma Ntoso XML (`<akomaNtoso>`) & Pure-Safe Rust Word `.docx` Ingestion (`docx_ingest.rs`)**: ingests OASIS LegalDocML Akoma Ntoso bills/acts and extracts Word OOXML `.docx` archives via `miniz_oxide` (zero `unsafe`, WASM-compatible) in both CLI and browser playground.
- **Upgraded WebAssembly Playground (`crates/juris-wasm`, `playground/`)**: adds **Lawyer Brief** tab, **Compile** tab (Python/TS/Rust + copy), Ramseyer Before/After diff cards, Preset 6 (`H.R. 9086` vs. 22 U.S.C. live Ramseyer redline), Preset 7 (Akoma Ntoso XML), and client-side `Open File…` upload for `.docx`, `.xml`, `.law`, and `.law.md` (`lint_bill_against_xml_source`, `lint_docx_bytes`, `compile_source`, `report_source`).

### Changed
- **Supremacy Clause `AuthorityTier` Ordering (`crates/juris-syntax`, `crates/juris-core`)**: fixed authority precedence to `Constitution > Statute(Federal) > Regulation(Federal) > Statute(State) > Regulation(State) > Local > Contract` (supporting `Regulation(Federal:Agency)`, `Regulation(State:Jurisdiction)`, and preserving legacy `Regulation`/`Regulation(Agency)` as federal).
- **Surgical `L001` Confidence Triage (`crates/juris-core/src/lint/corpus.rs`)**: downgrades explicit sibling context-carried shorthands and pre-1950 FDCA numeric-subparagraph conventions from `Error` to `Warning` (splitting 698 intra-title `L001` findings across the 58-title U.S. Code into 520 Errors and 178 Warnings).
- **Modular `juris-core::lint` Architecture & Typed `AmendmentOp` IR (`crates/juris-core/src/lint/`)**: split monolithic `lint.rs` (2,748 LOC) into focused modules (`mod.rs`, `corpus.rs`, `amendment_ir.rs`, `patch_engine.rs`, `crosswalk.rs`, `index.rs`), with typed `BillAmendmentPlan` instructions and stable Kahn topological scheduling for intra-bill `"as amended by section X"` dependencies.
- **`L002` `Transferred` Warning Severity**: citations to editorially relocated `Transferred` U.S. Code sections report `LintSeverity::Warning` (separating transferred recodification references from `Repealed`/`Reserved`/`Omitted` `Error`s), with `LintReport::error_count()`/`warning_count()` and `BatchLintReport::total_errors()`/`total_warnings()`.
- **Scoped CI Mutation Testing (`.github/workflows/ci.yml`)**: gated `cargo mutants` to weekly schedule, `workflow_dispatch`, or PR/push diffs modifying `crates/juris-core/src/{date,decimal,bitemporal,precedent}.rs`, cutting per-PR Actions usage by ~80%.
- **MCP Server Expansion**: grew from 14 to 16 tools with `juris_compile` and `juris_report`.

### Fixed
- **Multi-Sibling & Nested `<quoted-block>` Capture (`crates/juris-core/src/xml_ingest.rs`)**: captures all sibling subdivisions inside a single `<quoted-block>` (e.g., paragraphs `(14)` and `(15)` in `H.R. 6955 § 604(c)`) along with immediate nested child designations, and inherits the LHS subdivision level word when redesignations omit it on the RHS (`as (9) through (18)`).
- **GitHub Pages Auto-Deploy & Playground Polish (`.github/workflows/pages.yml`, `playground/`)**: pinned `wasm-bindgen-cli` to match `Cargo.lock` (`0.2.130`), enabled automatic `push` deploys on `main`, added `playground/favicon.svg`, and fixed stale tab/badge state across preset & `.docx` transitions.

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
