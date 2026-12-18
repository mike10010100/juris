# `juris` — Legislative Drafting Linter & Formally Verified Statutory Compiler

`juris` is a standalone, pure-Rust (`#![forbid(unsafe_code)]`) toolchain built around two concrete legal-engineering jobs:

1. **Zero-Setup Legislative & Regulatory Drafting Linter (`juris lint` / `juris index` / `juris watch`):** Stream official OLRC U.S. Code XML (all 58 titles, 698 MB in ~12 s), Congress.gov Bill DTD XML, eCFR XML (3-layer `Bills → U.S. Code → eCFR` graph), Akoma Ntoso (EU/UK/state XML), and Microsoft Word `.docx` drafts—catching broken citations, cross-title repealed references, stale eCFR `<AUTH>` citations, designation collisions, and silent cross-reference redirections (`L010`) with **Ramseyer Before/After redline diffs** in **< 0.5 s** via compact sharded indexes (`juris index`), or publish automated Congress CI HTML/JSON/RSS dashboards (`juris watch`).
2. **Formally Verified Quantitative Statutory Compiler & Contestable Decision Engine (`juris verify` / `juris hunt` / `juris serve` / `juris compile --package`):** Express arithmetic-heavy rules (tax brackets, benefit cliffs, wage/hour formulas, zoning envelopes, fee schedules) in Literate Legal Markdown (`.law.md`) pinned directly to official USLM/eCFR URIs (`juris sync`), audit them with Z3 SMT + zero-`sorry` Lean 4.36 proofs + minimal boundary attestations (`juris attest`), serve them live as a **contestable HTTP/1.1 decision & adaptive intake API (`juris serve`)** with Z3 counterfactual recourse (`/recourse`), and package them into **ready-to-ship exact-decimal Python, TypeScript, and Rust SDKs (`juris compile --package`)** bundled with Z3-synthesized boundary tests.

> **Try it in your browser (zero install):** [Juris WebAssembly Playground](https://mike10010100.github.io/juris/) (drag-and-drop *any* Congress bill `.xml` or Word `.docx` for live 58-title U.S. Code Ramseyer diffs & native Word margin-comment download, plus Kleene Adaptive Intake, Lawyer Briefs, exact-decimal Python/TS/Rust compilation, and Lean 4.36 export 100% client-side) · **[Live Congressional Drafting Radar](https://mike10010100.github.io/juris/watch/)** (daily automated lint of active 119th Congress bills with RSS/JSON feeds).

### Scope & Honest Boundaries

- **Where `juris` is strongest:** Structural linting of legislative/regulatory XML & `.docx` drafts (zero hand-encoding required); post-classification quantitative rules with exact currency/unit arithmetic, thresholds, cliffs, and safe harbors; surfacing modeled subjective standards behind explicit typed `discretionary` boundaries; producing human-auditable decision tables and exact-decimal production code.
- **What `juris` does *not* claim to do:**
  - **Upstream classification & factual disputes:** Models evaluate pre-classified inputs supplied by reviewers, lab measurements, or intake forms; `juris` does not adjudicate disputed facts, visual legibility, or open-textured common-law standards (e.g., `35 U.S.C. § 101` patent eligibility).
  - **Non-positive-law U.S. Code (`1 U.S.C. § 204(a)`) & administrative COLAs:** Roughly half of U.S. Code titles are *prima facie* evidence only (Statutes at Large control on conflict), and `juris sync` detects verbatim XML text edits—not annual agency COLA adjustments outside XML (use bitemporal `effective` expiration windows for FY parameter tables) or prose-to-model fidelity.
  - `holding` tracks *already-encoded* precedential rules, court hierarchy (`E0701`–`E0705`), citation hygiene (`L012` zombie precedents), and Z3 divergence witnesses over shared signatures—it does **not** parse judicial opinions or perform open-ended analogical common-law reasoning.
  - `juris cascade --vacate` computes structural reachability over declared `delegated_by` edges (not judicial severability or remand without vacatur), `Proven<T, S>` models static minimum-certification provenance tags (not holistic trial factfinder weighing), and `deontic` verifies *mechanical* obligation/deadline state machines (not equitable contract interpretation).
  - Formal proofs verify the *encoded model* (with `discretionary` blocks modeled as input-parameterized uninterpreted functions in Z3 and parameterized Lean `axiom`s, Z3 collections/`fixpoint`/`deontic` checks finitely bounded, and non-Lean properties explicitly reported via `[JURIS_NON_LEAN_PROPERTY]` markers—see [SPEC.md § 9](docs/SPEC.md#9-backend-soundness-precision--boundedness-matrix)), not its legal fidelity to English prose; `juris report` and `juris attest` generate plain-English decision tables and concrete boundary worksheets so attorneys can audit every branch directly.
- **How this fits into the U.S. legal system:** See [docs/LEGAL_SYSTEM.md](docs/LEGAL_SYSTEM.md) for the full jurisprudential and constitutional design rationale (Hart's *open texture*, Kaplow's *Rules vs. Standards*, why doctrines like `35 U.S.C. § 101` are explicit non-goals, the judge-in-the-loop codification architecture, and Article I / Article III / APA / Due Process boundaries).

## Core Capabilities

- **Dual-Mode Syntax:** Clean Rust-inspired `.law` files plus first-class **Literate Markdown** (`.law.md`) that binds verbatim statutory/contract headings directly to citations and proof traces.
- **Defeasible Rules, 3D Preemption & Supremacy Clause Hierarchy:** Explicit `overrides` / `amends` / `repeals` plus a formal `authority` hierarchy (`Constitution > Statute(Federal) > Regulation(Federal) > Statute(State) > Regulation(State) > Local > Contract`) with `non_derogable` locks and **3D preemption (`floor`, `ceiling`, `field`)**: static `E0304`/`E0305` field & ceiling enforcement plus Z3 `verify { preemption_sound }` proofs (`lower(x) >= floor(x)` and `lower(x) <= ceiling(x)`).
- **First-Class Statutory Ambiguity (`interpretation`) & Z3 `MaxSMT` Exposure (`juris exposure`):** Model competing agency, textualist, or litigant readings of ambiguous statutes side-by-side; Z3 SAT proves equivalence or synthesizes concrete flip witnesses while Z3 `Optimize` (`MaxSMT`) quantifies worst-case directional dollar/liability exposure in both directions.
- **Hohfeldian `power` / `immunity` & Delegation Cascades (`juris cascade`):** Model second-order legal powers (`delegates`), constitutional/statutory immunities (`immune_from`, statically enforced via `E0306`), and `delegated_by` chains; trace multi-hop vacatur blast radius across rules, agencies, and interpretations (`juris cascade --vacate ...`).
- **Ready-to-Ship Exact-Decimal SDK Packages (`juris compile --package`):** Compiles checked `.law` / `.law.md` rules into zero-dependency, exact 6-decimal truncating **Python** (`pyproject.toml` + `decimal.Decimal` with `ROUND_DOWN` + `unittest`), **TypeScript** (`package.json` + 6-decimal `bigint` + `node:test`), and **Rust** (`Cargo.toml` + `#![forbid(unsafe_code)]` `JurisDec(i128)` + `#[test]`) SDK packages bundled with Z3-synthesized boundary test suites and bit-for-bit micro-dollar runtime parity against `juris-eval` (compiled SDKs are static point-in-time snapshots without runtime bitemporal expiration guards—see [SPEC.md § 9](docs/SPEC.md#9-backend-soundness-precision--boundedness-matrix)).
- **Contestable Automated Decision Engine & Kleene Minimal-Fact Intake (`juris serve`, `juris_intake` MCP, Playground Adaptive Intake):** Pure-Rust `#![forbid(unsafe_code)]` HTTP/1.1 microservice (`GET /health`, `GET /schema`, `POST /intake`, `POST /decide`, `POST /recourse`) combining strong Kleene 3-valued minimal-fact questioning (never asking legally irrelevant questions), exact-decimal proof traces with controlling statutory citations, structured `NeedsAdjudication` human escalation, and live Z3 counterfactual recourse explaining the exact minimal factual delta needed to overturn an adverse ruling.
- **Clause-Bound `.law.md` ↔ Official XML Drift Synchronization (`juris sync`):** Pin encoded rules directly to official USLM/eCFR URIs (`#[usc("/us/usc/...")]`, `#[cfr("/us/cfr/...")]`, `#[provision_hash("...")]`); detect statutory text drift, repeals, or pending-bill amendment impacts automatically across full U.S. Code indexes or live bills.
- **Z3 Minimal Boundary Attestation (`juris attest`):** Automatically synthesize a minimal attorney-auditable set of concrete boundary cases (both sides of every statutory numeric threshold cliff, every branch, safe harbor, and discretionary escalation), evaluated via `juris-eval` into Markdown checklists, printable HTML sign-off worksheets, or ready-to-run `.law` regression `test` blocks.
- **Plain-English Lawyer Review Packets (`juris report`):** Renders checked statutes into attorney-auditable Markdown or standalone printable HTML briefs with branch-by-branch decision tables, statutory citations, safe harbors, discretionary escalation points, and optional Z3 verification results (`--with-z3`).
- **Rust-`unsafe`-Style `discretionary` Boundaries:** Effect-tracked blocks (`! Discretionary<Adjudicator>`) with bounded return types, deterministic `safe_harbor` fast paths, structured `NeedsAdjudication` runtime escalation, `cargo-geiger`-style `juris audit` reporting, and worst-case symbolic verification in SMT.
- **Kleene 3-Valued Partial Info & Abduction:** Native `Unknown` propagation with lazy relevance pruning, minimal missing-fact reporting, and SMT-backed `juris abduce` ("what-if") solving.
- **Lattice-Indexed Evidentiary Types:** Statically checked burdens of proof (`Preponderance < ClearAndConvincing < BeyondReasonableDoubt < Stipulated`) and rebuttable presumptions (`presumed(...)`).
- **Event-Driven Deontic State Machines & Symbolic Model Checking:** First-class `must`, `may`, `must_not`, deadlines, and contrary-to-duty `on_breach` cascades with runtime simulation (`juris simulate`), automatic `non_derogable` statutory floor enforcement, and K-step Z3 symbolic model checking (`deontic_consistent`) detecting reachable Catch-22 deadlocks, nested breach-cascade floor violations, impossible parameter bounds, and liveness.
- **Bitemporal Versioning:** First-class `effective` (event-time) and `enacted` (law-time) dates, `grandfather_if` clauses, temporal-gap detection, and *ex post facto* verification.
- **Exact Numerics, Business-Day Calendars, Tagged Enums, `Map<K, V>` & Verified `fixpoint`s:** Exact 6-decimal `Money<Currency>`, `Percent`, `Date`, canonical-hours `Duration` (`72.hours == 3.days`, `Date +/- Duration`), **first-class business-day calendars** (`Weekdays`, `USFederal` per `5 U.S.C. § 6103(a)–(b)`, `USBanking`, plus declarative `calendar` blocks with `extends`/`exclude`/`observed` and `next_business_day`/`prev_business_day`/`add_business_days`/`business_days_between` + deontic `rollover` / `business_days` deadlines), and physical units (`Feet`, `SqFt`, `Mph`, `Acres`); tagged enum payloads (`Enum::Variant(payload)`) with exhaustive `match` destructuring; `Map<K, V>` lookup tables (`map { k => v }`, `get_or`, `contains_key`, `insert`, `k in m`, `m[k]`); and monotonic `fixpoint` recursion verified in both Z3 (bounded unrolling with explicit caveat) and Lean 4.36+ (total fuel-bounded structural recursion, 0 `sorry`s).
- **Multi-File Statute Graphs & Packages (`juris.toml`):** First-class `import "..." [as alias];`, `juris.toml` manifests with `[dependencies]` and `[modules]`, diamond deduplication, cycle detection, per-file authority isolation, cross-file `non_derogable` floor enforcement, and `juris graph` (text, Mermaid, Graphviz DOT).
- **Z3 Legislative Bill & Precedent Impact Analysis (`juris diff`):** Compare current law against proposed bills (or diff two bitemporal snapshots on one codebase) to get transparency/discretion deltas, formal `verify` regression checks (`--fail-on-regression`), Z3 equivalence proofs, concrete winner/loser witnesses, path-sensitive discretionary exposure shifts, and judicial `PrecedentDelta` tracking (newly overruled/abrogated holdings, new/resolved zombie citations, and Z3-verified new/resolved appellate circuit splits).
- **Z3 Worst-Case Statutory Optimization (`juris optimize`):** Declarative `optimize "..." { maximize|minimize forall ... [where ...] { ... } }` blocks and ad-hoc single-rule optimization (`--rule`, `--objective`, `--bound`) backed by Z3 `Optimize` + certified `nlsat` bisection—finding exact global worst benefit cliffs, peak smooth-zone EMTRs, maximum marriage penalties/bonuses, and liquidation wipeout thresholds.
- **Symbolic Collections & Automatic Bilinear Monotonicity:** Bounded symbolic `List<T>` (`sum`, `filter`, `len`, `any`, `all`, `fold`, indexing, membership) in Z3 with transparent bounded-length reporting, unbounded `List` induction proofs in Lean 4.36+, and sound automatic bilinear product-monotonicity tactics (`a₁ ≥ a₂ ≥ 0 ∧ b₁ ≥ b₂ ≥ 0 ⇒ a₁·b₁ ≥ a₂·b₂`) in both `juris-smt` and `juris-lean`.
- **Official Legislative XML, Akoma Ntoso & `.docx` Structural Linting (`juris ingest`, `juris lint`, `juris index`):** Streaming `quick-xml` parser for official OLRC USLM U.S. Code XML, Congress.gov Bill DTD XML, eCFR XML, OASIS LegalDocML **Akoma Ntoso** (`<akomaNtoso>`), and pure-safe Rust **Microsoft Word `.docx`** archives; built-in **popular-Act → U.S. Code crosswalk** (`--crosswalk`), **two-pass cross-title validation (`--cross-title`)**, **Ramseyer Before/After context diffs** on `L010`/`L004` findings, **compact sharded structural indexes (`juris index` + `juris lint --index`)** for sub-second bill linting (`0.43 s` on H.R. 9086 vs. Title 22), HTTPS-only **`--congress` / `--bill-url`** fetching, surgical `L001` Error/Warning confidence triage, and zero-`sorry` Lean 4.36 structural certificate export (`--verify-lean`).
- **Plain-Language Challengeable Explanations (`juris explain`):** Combines `juris-eval` proof traces (controlling citations, safe harbors, discretionary escalation) with single-factor & multi-factor Z3 counterfactual abduction to show the minimal factual/evidentiary delta that flips an adverse legal determination.
- **Automated Statutory Loophole & Dead-Law Hunter (`juris hunt`):** Zero-config Z3 SAT & `MaxSMT` sweep over any statute or package without requiring hand-written `verify` or `optimize` blocks—proving dead branches (`H001`), vacuous guards (`H002`), shadowed safe harbors (`H003`), unreachable discretionary blocks (`H004`), benefit cliffs (`H005`), >100% marginal tax spikes (`H006`), and entity/income-splitting arbitrage (`H007`) via exact 4-point Cauchy non-additivity.
- **Case-Law Precedent, Court Hierarchy & Circuit-Split Verification (`holding`):** First-class `holding` declarations with `SupremeCourt > Appellate(Circuit) > Trial(District)` stare decisis (`E0701`–`E0704`), `overrules`, `follows`, `distinguishes`, and statutory `abrogated_by`; transitive zombie-precedent auditing (`L012` / `verify { no_zombie_precedent }`); Z3 symbolic appellate circuit-split witness synthesis (`verify { no_circuit_split }`); bitemporal forum-aware `juris eval --court`; precedent edges in `juris graph`; and zero-`sorry` Lean 4.36 precedent proofs.
- **Zero-`sorry` Lean 4 Export, Canonical Formatter, LSP, VS Code, WebAssembly Playground & MCP:** Built-in SMT-LIB2 verifier (`z3`/`cvc5` or `uv` `z3-solver`), zero-`sorry` Lean 4.36+ proof synthesizer & kernel verifier (`juris export --target lean4 --verify`), comment- & Markdown-preserving canonical formatter (`juris fmt`), recovering parser with multi-span cross-file diagnostics, pure-Rust stdio Language Server (`juris lsp`) + VS Code extension ([editors/vscode/](editors/vscode/README.md)), zero-install [WebAssembly Browser Playground](https://mike10010100.github.io/juris/) ([playground/](playground/README.md) + `crates/juris-wasm`), and a 21-tool stdio MCP server (`juris mcp`).

## Install & How-To Guide

- **Step-by-step workflows:** See **[docs/HOWTO.md](docs/HOWTO.md)** for task-oriented walkthroughs covering Word `.docx` margin-comment redlining, building a 58-title sharded U.S. Code index, running your own Congress CI radar, formalizing `.law.md` statutes, deploying `juris serve` + SDKs, and configuring VS Code / MCP.
- **Pre-built binaries:** Download `linux-x86_64`, `macos-universal`, or `windows-x86_64` archives from [GitHub Releases](https://github.com/mike10010100/juris/releases/latest), or install from source via `cargo install --path crates/juris-cli`.

## Quick Start

```bash
cargo build --release

# Type/effect/evidence/authority check + cargo-geiger-style statutory audit
./target/release/juris check examples/01_us_tax_code/irc_tax_showcase.law.md
./target/release/juris audit examples/01_us_tax_code/irc_tax_showcase.law.md

# Run in-file regression tests & Z3 formal proofs
./target/release/juris test examples/01_us_tax_code/irc_tax_showcase.law.md
./target/release/juris verify examples/01_us_tax_code/irc_tax_showcase.law.md

# Evaluate with explanation trace, partial facts, bitemporal dates, or judicial oracles
./target/release/juris eval examples/01_us_tax_code/irc_tax_showcase.law.md \
  --rule irc_162_deduction \
  --inputs '{"exp": {"tax_year": 2026, "amount": "$18000.00", "category": "ClientEntertainment", "is_personal_commute": false}, "year": 2026}' \
  --explain

# Abduce legal ADU dimensions from partial lot facts
./target/release/juris abduce examples/02_municipal_zoning/adu_permitting.law.md \
  --rule adu_by_right \
  --inputs '{"p": {"lot_area": "5000.sqft"}}' \
  --target true

# Simulate a deontic lease timeline against state statutory housing floors
./target/release/juris simulate examples/03_lease_contract/residential_lease.law \
  --contract residential_lease \
  --params '{"tenant": "Alice", "landlord": "Landlord", "rent": "$2000.00"}' \
  --events @examples/03_lease_contract/events_breach.json \
  --horizon 2026-01-20

# Inspect a 4-tier multi-file Federal -> State -> Local -> Contract legal package
./target/release/juris check examples/05_federal_state_local_package
./target/release/juris graph examples/05_federal_state_local_package
./target/release/juris verify examples/05_federal_state_local_package

# Legislative bill impact analysis via Z3 (current law vs. proposed bill SB-42)
./target/release/juris diff \
  examples/05_federal_state_local_package \
  examples/05_federal_state_local_package/proposed_bill_sb42 \
  --fail-on-regression

# Bitemporal legislative diff across enactment dates in the same statute
./target/release/juris diff examples/01_us_tax_code/irc_tax_showcase.law.md \
  --rule clean_energy_credit \
  --before-event-date 2024-03-01 --before-as-of 2024-03-01 \
  --after-event-date 2024-03-01 --after-as-of 2024-09-01

# Real-law crucible Stage 1: Federal FLSA vs California Labor Code §§ 510/515/1182.12
./target/release/juris verify examples/07_flsa_california_overtime
./target/release/juris export examples/07_flsa_california_overtime --target lean4 --verify

# Real-law crucible Stage 2: Authentic US IRC Tax & Benefit Cliff Stack (§§ 1, 24, 32, 36B, 63)
./target/release/juris test examples/08_us_tax_benefit_cliff_stack
./target/release/juris verify examples/08_us_tax_benefit_cliff_stack
# Let Z3 automatically synthesize real US §32(i) & §36B cliffs, marriage penalty/bonus, and >45% EMTR!
./target/release/juris verify examples/08_us_tax_benefit_cliff_stack/anomaly_hunt/real_us_tax_anomalies.law.md
# Solve for the EXACT GLOBAL worst US cliffs, peak EMTR, max marriage penalty, and max bonus via Z3 MaxSMT!
./target/release/juris optimize examples/08_us_tax_benefit_cliff_stack/anomaly_hunt/real_us_tax_anomalies.law.md
# Diff current US law vs smooth-phaseout cliff-elimination bill
./target/release/juris diff \
  examples/08_us_tax_benefit_cliff_stack \
  examples/08_us_tax_benefit_cliff_stack/proposed_cliff_fix \
  --rule irc_32_eitc

# Showcase 9: Symbolic List<Struct> (sum/filter/len/any/all/fold) + Z3 optimization + unbounded Lean 4 proofs
./target/release/juris verify examples/09_optimization_and_collections/cap_table_and_dependent_credits.law.md
./target/release/juris optimize examples/09_optimization_and_collections/cap_table_and_dependent_credits.law.md
./target/release/juris export examples/09_optimization_and_collections/cap_table_and_dependent_credits.law.md --target lean4 --verify

# Showcase 10: Cross-Border EU GDPR + California CCPA/CPRA + SaaS Vendor DPA (tagged enums, Maps, 72.hours, fixpoint laundering)
./target/release/juris graph examples/10_gdpr_ccpa_cross_border_privacy
./target/release/juris test examples/10_gdpr_ccpa_cross_border_privacy
./target/release/juris verify examples/10_gdpr_ccpa_cross_border_privacy
./target/release/juris optimize examples/10_gdpr_ccpa_cross_border_privacy
./target/release/juris export examples/10_gdpr_ccpa_cross_border_privacy --target lean4 --verify

# Showcase 11: Real Official OLRC USLM XML + H.R. 930 (Stop the Wait Act) Structural Linting + Semantic Verification + Plain-Language Explain
./target/release/juris ingest examples/11_hr930_bill_lint_and_uslm/xml/usc_42_45_ssa_rra_extract.xml --section 423 --domain SocialSecurity
./target/release/juris lint examples/11_hr930_bill_lint_and_uslm/xml/usc_42_45_ssa_rra_extract.xml \
  --bill examples/11_hr930_bill_lint_and_uslm/xml/hr930_as_introduced.xml --verify-lean
./target/release/juris lint examples/11_hr930_bill_lint_and_uslm/xml/usc_42_45_ssa_rra_extract.xml \
  --bill examples/11_hr930_bill_lint_and_uslm/xml/hr930_revised.xml --verify-lean
# Sweep an entire OLRC U.S. Code directory (all 58 XML files) or batch-lint bills with lazy LRU title loading:
# ./target/release/juris lint --usc-dir ./usc_all --report-md usc_audit.md
# ./target/release/juris lint --usc-dir ./usc_all --bill BILLS-119hr9086eh.xml
# ./target/release/juris lint --usc-dir ./usc_all --bills-dir ./active_bills --report-md bills_audit.md
./target/release/juris verify examples/11_hr930_bill_lint_and_uslm/hr930_as_introduced.law.md
./target/release/juris verify examples/11_hr930_bill_lint_and_uslm/hr930_revised.law.md
./target/release/juris export examples/11_hr930_bill_lint_and_uslm/hr930_revised.law.md --target lean4 --verify
./target/release/juris explain examples/11_hr930_bill_lint_and_uslm/hr930_revised.law.md \
  --rule ssdi_insured_status \
  --inputs '{"quarters_total": 40, "quarters_in_last_40": 15, "age": 45, "is_statutorily_blind": false}'

# Showcase 12: Case-Law Precedent (Chevron -> Loper Bright), Zombie Citations, Z3 Circuit Splits & Zero-Config `juris hunt`
./target/release/juris verify examples/12_case_law_precedent_and_loophole_hunt
./target/release/juris export examples/12_case_law_precedent_and_loophole_hunt --target lean4 --verify
./target/release/juris audit examples/12_case_law_precedent_and_loophole_hunt/cases/circuit_split_and_zombie.law.md
./target/release/juris lint examples/12_case_law_precedent_and_loophole_hunt/cases/circuit_split_and_zombie.law.md
./target/release/juris verify examples/12_case_law_precedent_and_loophole_hunt/cases/circuit_split_and_zombie.law.md
./target/release/juris eval examples/12_case_law_precedent_and_loophole_hunt/cases/circuit_split_and_zombie.law.md \
  --rule apa_706_agency_review \
  --inputs '{"statute_ambiguous":true,"agency_reasonable":true,"best_reading_matches":false}' \
  --court SupremeCourt --as-of 2020-01-01 --explain
./target/release/juris eval examples/12_case_law_precedent_and_loophole_hunt/cases/circuit_split_and_zombie.law.md \
  --rule apa_706_agency_review \
  --inputs '{"statute_ambiguous":true,"agency_reasonable":true,"best_reading_matches":false}' \
  --court SupremeCourt --as-of 2025-01-01 --explain
./target/release/juris hunt examples/12_case_law_precedent_and_loophole_hunt/loophole_hunt_crucible.law.md --max-domain 500000
./target/release/juris hunt examples/08_us_tax_benefit_cliff_stack/juris.toml --rule irc_32_eitc --max-domain 200000

# Showcase 13: 3D Preemption (`floor`/`ceiling`/`field`), Statutory Ambiguity Z3 Exposure & Hohfeldian Delegation Cascades
./target/release/juris verify examples/13_preemption_ambiguity_and_hohfeldian/preemption_ambiguity_delegation.law.md
./target/release/juris exposure examples/13_preemption_ambiguity_and_hohfeldian/preemption_ambiguity_delegation.law.md
./target/release/juris cascade examples/13_preemption_ambiguity_and_hohfeldian/preemption_ambiguity_delegation.law.md \
  --vacate CleanAirActDelegation::emissions_rulemaking

# Showcase 14: Flagship 2026 Federal SNAP Eligibility Crucible (7 U.S.C. §§ 2014, 2017 — 10 OLRC-pinned rules, Z3 + Lean 4.36, Hunt, Attest, Adaptive Intake, SDKs)
./target/release/juris test examples/14_federal_snap_eligibility/snap_2026_eligibility.law.md
./target/release/juris verify examples/14_federal_snap_eligibility/snap_2026_eligibility.law.md
./target/release/juris export examples/14_federal_snap_eligibility/snap_2026_eligibility.law.md --target lean4 --verify
./target/release/juris hunt examples/14_federal_snap_eligibility/snap_2026_eligibility.law.md --rule snap_monthly_allotment --max-domain 10000
./target/release/juris attest examples/14_federal_snap_eligibility/snap_2026_eligibility.law.md --rule snap_monthly_allotment --format html --output snap_attestation.html

# Showcase 15: TTB Malt Beverage COLA Pre-Flight Compliance & Specialist Review (27 C.F.R. Parts 7 & 16 — 16 eCFR-pinned rules, Specialist Interpretations, LLM Flag Surface)
./target/release/juris test examples/15_ttb_cola_label_approval/ttb_cola_malt_beverage.law.md
./target/release/juris verify examples/15_ttb_cola_label_approval/ttb_cola_malt_beverage.law.md
./target/release/juris exposure examples/15_ttb_cola_label_approval/ttb_cola_malt_beverage.law.md
./target/release/juris export examples/15_ttb_cola_label_approval/ttb_cola_malt_beverage.law.md --target lean4 --verify

# Showcase 16: Business-Day Calendars, Legal Holidays & Deadline Rollover (5 U.S.C. § 6103, FRCP 6, ORS 187.010 / 174.120, Deontic Rollover)
./target/release/juris test examples/16_business_day_deadlines/business_day_deadlines.law.md
./target/release/juris verify examples/16_business_day_deadlines/business_day_deadlines.law.md
./target/release/juris export examples/16_business_day_deadlines/business_day_deadlines.law.md --target lean4 --verify
./target/release/juris simulate examples/16_business_day_deadlines/business_day_deadlines.law.md \
  --contract CommercialRolloverLease \
  --params '{"tenant": "Alice", "landlord": "Landlord", "rent": "$2000.00"}' \
  --events @examples/16_business_day_deadlines/events_rollover.json \
  --horizon 2026-12-15

# Export to Lean 4 with zero-sorry synthesized proofs and kernel-verify via `lean`
./target/release/juris export examples/01_us_tax_code/irc_tax_showcase.law.md --target lean4 --verify
./target/release/juris export examples/06_symbolic_deontic_and_lean/escrow_and_rounding.law.md --target lean4 --verify
./target/release/juris export examples/08_us_tax_benefit_cliff_stack --target lean4 --verify

# Compile verified statutory models into standalone files OR ready-to-ship SDK packages (with Z3 boundary tests)
./target/release/juris compile examples/08_us_tax_benefit_cliff_stack --target python --package ./sdk/eitc-py
./target/release/juris compile examples/08_us_tax_benefit_cliff_stack --target typescript --package ./sdk/eitc-ts
./target/release/juris compile examples/08_us_tax_benefit_cliff_stack --target rust --package ./sdk/eitc-rs

# Launch a pure-Rust Contestable Automated Decision & Adaptive Intake HTTP/1.1 API (`/health`, `/schema`, `/intake`, `/decide`, `/recourse`)
# ./target/release/juris serve examples/08_us_tax_benefit_cliff_stack --bind 127.0.0.1:8080

# Generate a plain-English attorney review packet & Z3 minimal boundary attestation worksheet / regression tests
./target/release/juris report examples/08_us_tax_benefit_cliff_stack --format html --output review_brief.html
./target/release/juris attest examples/08_us_tax_benefit_cliff_stack --rule irc_32_eitc --format markdown
./target/release/juris attest examples/08_us_tax_benefit_cliff_stack --rule irc_32_eitc --format tests

# Sync clause-bound `.law.md` rules (`#[usc(...)]` + `#[provision_hash(...)]`) against live XML or pending bills
# ./target/release/juris sync my_statute.law.md --index ./usc_index --bill BILLS-119hr930ih.xml

# Build a compact 3-layer sharded index (58 U.S. Code titles + eCFR `<AUTH>` & CFR→U.S.C. links), then lint bills or run Congress CI
# ./target/release/juris index --usc-dir ./usc_all --ecfr-dir ./ecfr --output ./usc_index --sharded
# ./target/release/juris lint --index ./usc_index --bill BILLS-119hr4465eh.xml
# ./target/release/juris lint --ecfr-dir ./ecfr --usc-dir ./usc_all
# ./target/release/juris watch --index ./usc_index --congress 119 --session 2 --limit 150 --output-dir ./congress-ci
# ./target/release/juris lint --usc-dir ./usc_all --cross-title --report-md usc_crosstitle_audit.md
# ./target/release/juris lint draft_bill.docx --annotate-docx draft_bill_redlined.docx   # Native Word margin comments directly on offending paragraphs!

# Format `.law` / `.law.md` files canonically (preserving comments & Markdown prose)
./target/release/juris fmt examples/01_us_tax_code/irc_tax_showcase.law.md --stdout

# Start the Language Server Protocol (LSP) server or AI-native 21-tool MCP server over stdio
./target/release/juris lsp
./target/release/juris mcp
```

## Specification, How-To, Stability & Licensing

- **Practical How-To Guide**: [docs/HOWTO.md](docs/HOWTO.md) — copy-pasteable walkthroughs for `.docx`/XML linting, sharded U.S.C. indexing, `juris watch`, `.law.md` formalization + drift sync, `juris serve`, Python/TS/Rust SDK packages, and VS Code / MCP setup.
- **Language & Soundness Specification**: [docs/SPEC.md](docs/SPEC.md) — full EBNF grammar, static/dynamic semantics, diagnostic/lint/hunt code catalog (`E0101`–`E0707`, `L001`–`L017`, `H001`–`H007`), three-backend soundness & boundedness matrix (`juris-eval` vs. Z3 vs. Lean 4.36), and `2.x` compatibility guarantees.
- **Real-World Federal XML Audit**: [docs/REAL_CORPORA_AUDIT.md](docs/REAL_CORPORA_AUDIT.md) — benchmarks and verbatim-verified defects across the complete 58-title OLRC U.S. Code (including cross-title sweeps & sharded `< 0.5 s` bill linting), 200 active 119th Congress bills (including H.R. 4465, H.R. 9086, H.R. 7726, H.R. 2406), USLM 2.0 Public Laws, and eCFR Titles 16 & 29.
- **Editor & Browser Tooling**: [VS Code Extension](editors/vscode/README.md) (`.law` & `.law.md` TextMate + `juris lsp`) and [Live WebAssembly Browser Playground](https://mike10010100.github.io/juris/) ([build docs](playground/README.md), `crates/juris-wasm`).
- **Contributing**: [CONTRIBUTING.md](CONTRIBUTING.md) — fork → branch → PR workflow and local check commands for adding `.law.md` statutory models or engine improvements.
- **Changelog**: [CHANGELOG.md](CHANGELOG.md)
- **Engineering Standards & Verification**: `juris` follows the production Rust stability standards documented in [AGENTS.md](AGENTS.md) (`#![forbid(unsafe_code)]`, zero production `.unwrap()`/`.expect()`/`panic!`, `clippy::pedantic` + `clippy::nursery`, `missing_docs`, `proptest`, `cargo-nextest`, `cargo-deny`, `cargo-audit`, `cargo-llvm-cov`, and parallel `cargo-mutants` across `date.rs`, `decimal.rs`, `bitemporal.rs`, and `precedent.rs`), plus three-way differential verification (`juris-eval` == Z3 == Lean 4.36 kernel), CLI/HTTP/SDK/MCP/LSP contract tests, and CI Lean 4.36 kernel verification across all 16 showcases.
- **License**: Dual-licensed under [MIT](LICENSE-MIT) or [Apache-2.0](LICENSE-APACHE), at your option.

