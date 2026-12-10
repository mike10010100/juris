# `juris` — A Formally Verified Legal Programming Language

`juris` is a standalone, Rust-implemented legal programming language designed as a unified home for statutory math, contracts, permitting, judicial boundaries, and AI-agent compliance—bringing together the pillars that prior computational-law tools split into silos:

> **Try it in your browser (zero install):** [Juris WebAssembly Playground](https://mike10010100.github.io/juris/) — live type/authority/precedent checking, Kleene 3-valued evaluation, deontic simulation, federal XML linting, and Lean 4.36 export running 100% client-side.

- **Dual-Mode Syntax:** Clean Rust-inspired `.law` files plus first-class **Literate Markdown** (`.law.md`) that binds verbatim statutory/contract headings directly to citations and proof traces.
- **Defeasible Rules & Authority Supremacy:** Explicit `overrides` / `amends` / `repeals` plus a formal `authority` hierarchy (`Constitution > Statute(Federal) > Statute(State) > Regulation > Local > Contract`) with `non_derogable` floors.
- **Rust-`unsafe`-Style `discretionary` Boundaries:** Effect-tracked blocks (`! Discretionary<Adjudicator>`) with bounded return types, deterministic `safe_harbor` fast paths, structured `NeedsAdjudication` runtime escalation, `cargo-geiger`-style `juris audit` reporting, and worst-case symbolic verification in SMT.
- **Kleene 3-Valued Partial Info & Abduction:** Native `Unknown` propagation with lazy relevance pruning, minimal missing-fact reporting, and SMT-backed `juris abduce` ("what-if") solving.
- **Lattice-Indexed Evidentiary Types:** Statically checked burdens of proof (`Preponderance < ClearAndConvincing < BeyondReasonableDoubt < Stipulated`) and rebuttable presumptions (`presumed(...)`).
- **Event-Driven Deontic State Machines & Symbolic Model Checking:** First-class `must`, `may`, `must_not`, deadlines, and contrary-to-duty `on_breach` cascades with runtime simulation (`juris simulate`), automatic `non_derogable` statutory floor enforcement, and K-step Z3 symbolic model checking (`deontic_consistent`) detecting reachable Catch-22 deadlocks, nested breach-cascade floor violations, impossible parameter bounds, and liveness.
- **Bitemporal Versioning:** First-class `effective` (event-time) and `enacted` (law-time) dates, `grandfather_if` clauses, temporal-gap detection, and *ex post facto* verification.
- **Exact Numerics, Tagged Enums, `Map<K, V>` & Verified `fixpoint`s:** Exact 6-decimal `Money<Currency>`, `Percent`, `Date`, canonical-hours `Duration` (`72.hours == 3.days`, `Date +/- Duration`), and physical units (`Feet`, `SqFt`, `Mph`, `Acres`); tagged enum payloads (`Enum::Variant(payload)`) with exhaustive `match` destructuring; `Map<K, V>` lookup tables (`map { k => v }`, `get_or`, `contains_key`, `insert`, `k in m`, `m[k]`); and monotonic `fixpoint` recursion verified in both Z3 (bounded unrolling with explicit caveat) and Lean 4.36+ (total fuel-bounded structural recursion, 0 `sorry`s).
- **Multi-File Statute Graphs & Packages (`juris.toml`):** First-class `import "..." [as alias];`, `juris.toml` manifests with `[dependencies]` and `[modules]`, diamond deduplication, cycle detection, per-file authority isolation, cross-file `non_derogable` floor enforcement, and `juris graph` (text, Mermaid, Graphviz DOT).
- **Z3 Legislative Bill & Precedent Impact Analysis (`juris diff`):** Compare current law against proposed bills (or diff two bitemporal snapshots on one codebase) to get transparency/discretion deltas, formal `verify` regression checks (`--fail-on-regression`), Z3 equivalence proofs, concrete winner/loser witnesses, path-sensitive discretionary exposure shifts, and judicial `PrecedentDelta` tracking (newly overruled/abrogated holdings, new/resolved zombie citations, and Z3-verified new/resolved appellate circuit splits).
- **Z3 Worst-Case Statutory Optimization (`juris optimize`):** Declarative `optimize "..." { maximize|minimize forall ... [where ...] { ... } }` blocks and ad-hoc single-rule optimization (`--rule`, `--objective`, `--bound`) backed by Z3 `Optimize` + certified `nlsat` bisection—finding exact global worst benefit cliffs, peak smooth-zone EMTRs, maximum marriage penalties/bonuses, and liquidation wipeout thresholds.
- **Symbolic Collections & Automatic Bilinear Monotonicity:** Bounded symbolic `List<T>` (`sum`, `filter`, `len`, `any`, `all`, `fold`, indexing, membership) in Z3 with transparent bounded-length reporting, unbounded `List` induction proofs in Lean 4.36+, and sound automatic bilinear product-monotonicity tactics (`a₁ ≥ a₂ ≥ 0 ∧ b₁ ≥ b₂ ≥ 0 ⇒ a₁·b₁ ≥ a₂·b₂`) in both `juris-smt` and `juris-lean`.
- **Official Legislative XML Ingestion & Structural Bill Linting (`juris ingest`, `juris lint`):** Streaming `quick-xml` parser for official OLRC USLM U.S. Code XML, Congress.gov Bill DTD XML, and eCFR XML scaffolding verbatim Literate Markdown (`.law.md`); structural cross-reference/designation/amendment-patch linter catching dangling references (`L001`), repealed/reserved citations (`L002`), duplicate/skipped designations (`L004`/`L005`), wrong level words (`L006`), orphaned `"matter following"` edits (`L007`), drafting typos (`L008`), non-`fixpoint` circular definitions (`L009`), silent cross-reference redirections after redesignation (`L010`), and phase-down/effective-date overlaps (`L011`), with zero-`sorry` Lean 4.36 structural certificate export (`--verify-lean`).
- **Plain-Language Challengeable Explanations (`juris explain`):** Combines `juris-eval` proof traces (controlling citations, safe harbors, discretionary escalation) with single-factor & multi-factor Z3 counterfactual abduction to show the minimal factual/evidentiary delta that flips an adverse legal determination.
- **Automated Statutory Loophole & Dead-Law Hunter (`juris hunt`):** Zero-config Z3 SAT & `MaxSMT` sweep over any statute or package without requiring hand-written `verify` or `optimize` blocks—proving dead branches (`H001`), vacuous guards (`H002`), shadowed safe harbors (`H003`), unreachable discretionary blocks (`H004`), benefit cliffs (`H005`), >100% marginal tax spikes (`H006`), and entity/income-splitting arbitrage (`H007`) via exact 4-point Cauchy non-additivity.
- **Case-Law Precedent, Court Hierarchy & Circuit-Split Verification (`holding`):** First-class `holding` declarations with `SupremeCourt > Appellate(Circuit) > Trial(District)` stare decisis (`E0701`–`E0704`), `overrules`, `follows`, `distinguishes`, and statutory `abrogated_by`; transitive zombie-precedent auditing (`L012` / `verify { no_zombie_precedent }`); Z3 symbolic appellate circuit-split witness synthesis (`verify { no_circuit_split }`); bitemporal forum-aware `juris eval --court`; precedent edges in `juris graph`; and zero-`sorry` Lean 4.36 precedent proofs.
- **Zero-`sorry` Lean 4 Export, Canonical Formatter, LSP, VS Code, WebAssembly Playground & MCP:** Built-in SMT-LIB2 verifier (`z3`/`cvc5` or `uv` `z3-solver`), zero-`sorry` Lean 4.36+ proof synthesizer & kernel verifier (`juris export --target lean4 --verify`), comment- & Markdown-preserving canonical formatter (`juris fmt`), recovering parser with multi-span cross-file diagnostics, pure-Rust stdio Language Server (`juris lsp`) + VS Code extension ([editors/vscode/](editors/vscode/README.md)), zero-install [WebAssembly Browser Playground](https://mike10010100.github.io/juris/) ([playground/](playground/README.md) + `crates/juris-wasm`), and a 14-tool stdio MCP server (`juris mcp`).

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

# Export to Lean 4 with zero-sorry synthesized proofs and kernel-verify via `lean`
./target/release/juris export examples/01_us_tax_code/irc_tax_showcase.law.md --target lean4 --verify
./target/release/juris export examples/06_symbolic_deontic_and_lean/escrow_and_rounding.law.md --target lean4 --verify
./target/release/juris export examples/08_us_tax_benefit_cliff_stack --target lean4 --verify

# Format `.law` / `.law.md` files canonically (preserving comments & Markdown prose)
./target/release/juris fmt examples/01_us_tax_code/irc_tax_showcase.law.md --stdout

# Start the Language Server Protocol (LSP) server or AI-native MCP server over stdio
./target/release/juris lsp
./target/release/juris mcp
```

## Specification, Stability & Licensing

- **Language & Soundness Specification**: [docs/SPEC.md](docs/SPEC.md) — full EBNF grammar, static/dynamic semantics, diagnostic/lint/hunt code catalog (`E0101`–`E0705`, `L001`–`L012`, `H001`–`H007`), three-backend soundness & boundedness matrix (`juris-eval` vs. Z3 vs. Lean 4.36), and `1.x` compatibility guarantees.
- **Real-World Federal XML Audit**: [docs/REAL_CORPORA_AUDIT.md](docs/REAL_CORPORA_AUDIT.md) — benchmarks and verified real-world defects uncovered across 32 unmodified GovInfo USLM 2.0 Public Laws, eCFR Titles 16 & 29, and 119th Congress House bills.
- **Editor & Browser Tooling**: [VS Code Extension](editors/vscode/README.md) (`.law` & `.law.md` TextMate + `juris lsp`) and [Live WebAssembly Browser Playground](https://mike10010100.github.io/juris/) ([build docs](playground/README.md), `crates/juris-wasm`).
- **Changelog**: [CHANGELOG.md](CHANGELOG.md)
- **Engineering Standards & Verification**: `juris` follows the production Rust stability standards documented in [AGENTS.md](AGENTS.md) (`#![forbid(unsafe_code)]`, zero production `.unwrap()`/`.expect()`/`panic!`, `clippy::pedantic` + `clippy::nursery`, `missing_docs`, `proptest`, `cargo-nextest`, `cargo-deny`, `cargo-audit`, `cargo-llvm-cov`, and parallel `cargo-mutants` across `date.rs`, `decimal.rs`, `bitemporal.rs`, and `precedent.rs`), plus three-way differential verification (`juris-eval` == Z3 == Lean 4.36 kernel), CLI/MCP/LSP contract tests, and CI Lean 4.36 kernel verification across all 12 showcases.
- **License**: Dual-licensed under [MIT](LICENSE-MIT) or [Apache-2.0](LICENSE-APACHE), at your option.

