# Agent Coding & Engineering Handover Guide (`juris`)

Welcome, Agent! This document defines the mandatory engineering, stability, safety, and formal-verification standards for AI coding assistants (Antigravity, Claude, Cursor, Copilot, etc.) working in **`juris`**.

---

## Repository Standards & Reference Blueprint

This workspace strictly adheres to the **Production-Grade Rust Best Practices & Architecture Standards** defined in **`mike10010100/rust-best-practices`**:
- **Reference Repository**: <https://github.com/mike10010100/rust-best-practices>
- **Architecture Blueprint**: `BEST_PRACTICES.md`
- **QA & Verification Tooling Blueprint**: `TOOLING.md`

When working in this repository:
- Treat every safety gate, lint rule, and verification invariant below as a **strict non-negotiable requirement**, never an incidental detail.
- Never lower quality gates, weaken crate-root lint attributes, add `unsafe`, or bypass typed error handling for convenience.
- Any new language feature, backend, crate, or refactor must uphold the exact same zero-panic resilience and formal-verification standard.

---

## Core Non-Negotiable Rust Invariants

### 1. Zero Unsafe Code
Every crate root (`crates/*/src/lib.rs` and `crates/juris-cli/src/main.rs`) enforces:
```rust
#![forbid(unsafe_code)]
```
Never introduce `unsafe` blocks, weaken this attribute, or add dependencies that circumvent Rust memory safety.

### 2. Strict Crate-Root Safety Guard
Every crate root must enforce:
```rust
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
#![allow(clippy::missing_errors_doc)]
```
All workspace targets must compile with **zero warnings** under `cargo clippy --workspace --all-targets --all-features -- -D warnings`.

### 3. Zero Production Panics & Typed Domain Errors
- **Banned in production code**: `.unwrap()`, `.expect()`, `panic!`, `todo!`, `unimplemented!`, unchecked integer/index panics.
- All fallible operations must return typed `Result<T, E>` errors (using `thiserror` error enums in domain crates) and propagate via `?`, `match`, or `if let`.
- Validate inputs at boundaries (`parse_iso_date`, `ExactDecimal::parse`, `validate_ruling_bounds`).
- Use saturating or checked arithmetic (`saturating_add`, `saturating_sub`, `checked_mul`, `try_from`) for financial, date, and index math so malformed inputs never panic.
- Only test modules (`#[cfg(test)] mod tests` and `tests/*.rs`) may opt into `#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]`.

### 4. Defensive Concurrency, Locks & Time (for Async / Server Extensions)
If adding async runtimes, network servers, or concurrent evaluators (e.g., LSP or HTTP/MCP workers):
- **Clock-Warp Safety**: Compute elapsed monotonic time via `now.saturating_duration_since(earlier)` (never raw `.duration_since()`).
- **Drift-Free Scheduling**: Anchor recurring schedules to the previous target timestamp or `tokio::time::interval`, never relative `Instant::now() + delay`.
- **Never Hold Locks Across `.await` Points**: Always drop mutex/`RwLock` guards before `.await`, `sleep()`, or blocking I/O. Prefer `std::sync::Mutex` / atomics for fast synchronous critical sections; use `tokio::sync::Mutex` only when a lock must span an `.await`.
- **Task Leak Prevention**: Track spawned background tasks in a `JoinSet` tied to a `CancellationToken`, and explicitly call `abort_handle.abort()` on `tokio::time::timeout`.
- **Zero-Cost Future Desugaring**: Use return-position `impl Future<Output = ...> + Send` on async traits rather than heap-boxing `#[async_trait]`.
- **Panic Boundaries**: Wrap foreign/user-supplied worker callbacks in `std::panic::AssertUnwindSafe(...).catch_unwind()`.

### 5. 100% Public API Documentation & Runnable Doc-Tests
- Every public module, struct, field, enum, variant, and function must carry descriptive rustdoc comments (`missing_docs` is denied).
- Enclose bare URLs in angle brackets (`<https://...>`).
- Every library crate must include runnable rustdoc examples verified by `cargo test --doc --all-features`.

### 6. Legal & Formal Verification Discipline
- **SMT & Abduction (`juris-smt`)**: Never silently pretend an `Inconclusive` or `PureRustFallback` result is `Proved`. Report solver status and concrete counterexamples transparently.
- **Lean 4 Export (`juris-lean`)**: Any change to the AST, type system, or Lean emitter must continue to type-check cleanly under real `lean` (e.g., `lean` 4.36+ via `~/.elan/bin/lean`). Every `discretionary` site must lower to an explicit `axiom` (marking dependent rules `noncomputable def`) so Lean's `#print axioms` mirrors `juris audit`.
- **Verus / Kani Discipline (when verifying Rust internals)**: Prefer **Verus** (`requires`/`ensures`/`decreases`) for deductive contracts directly on Rust functions. If writing **Kani** harnesses (`#[kani::proof]`), always include `kani::cover!()` anti-vacuity reachability checks and confirm sensitivity with `cargo mutants`.

---

## Workspace Architecture Quick Reference

| Crate | Path | Responsibility |
| :--- | :--- | :--- |
| **`juris-syntax`** | `crates/juris-syntax` | Lexer, `.law.md` literate Markdown extractor (with span & heading-citation mapping), recursive-descent/Pratt parser with top-level error recovery (`parse_source_recovering`), multi-span `RelatedSpan` rendering, AST, and canonical comment-/Markdown-preserving formatter (`format_source`) |
| **`juris-core`** | `crates/juris-core` | Unified Core IR, `juris.toml` manifests & multi-file `import` graph loader/alias linker, cross-file multi-span diagnostics (`E0109`, `E0302`–`E0306`, `E0701`–`E0707`), 3D preemption (`floor`/`ceiling`/`field`), `interpretation` ambiguity & Hohfeldian `power`/`immunity`/`delegated_by` cascade analysis (`cascade`), `StatuteGraph` (text/Mermaid/DOT including case-law precedent edges), case-law `precedent` hierarchy (`CourtTier`, `E0701`–`E0705`, bitemporal status, transitive zombie taint, circuit-split candidate discovery), streaming legislative XML & pure-Rust `.docx` ingester (`xml_ingest`: OLRC USLM, Congress Bill DTD, eCFR, Akoma Ntoso, Word `.docx`), pure-safe Rust native `.docx` margin-comment annotator (`docx_annotate`), compact 3-layer sharded U.S.C.+eCFR index (`index`), structural & semantic corpus/bill linter (`lint`: `L001`–`L017`, Ramseyer diffs, `watch` Radar HTML/JSON/RSS, zero-`sorry` Lean 4.36 certificates), clause-bound `.law.md` ↔ XML drift sync (`sync`), exact-decimal Python/TypeScript/Rust codegen & SDK packager (`codegen`), plain-English lawyer review packets (`report`), exact 6-decimal `ExactDecimal`, Gregorian calendar math, evidentiary lattice & `discretionary` effect checker, bitemporal resolution, and `cargo-geiger`-style `audit` |
| **`juris-eval`** | `crates/juris-eval` | Kleene 3-valued interpreter (`Unknown` + minimal missing facts), Kleene Adaptive Intake solver (`intake`: `next_questions`, `rule_input_schema`), `safe_harbor` bypasses, bounded `OracleMap`, bitemporal forum-aware binding-precedent resolution (`--court`), Jacobi bounded monotonic `fixpoint` engine, citation proof traces, event-driven `deontic` timeline simulator |
| **`juris-smt`** | `crates/juris-smt` | SMT-LIB2 emitter (reachability probe recorder, path-sensitive discretionary triggers, bitemporal snapshots, bounded symbolic `List<T>` & `Map<K, V>` with compacted post-`filter` indexing and typed literal inference, tagged enum payloads, canonical-hours `Date`/`Duration`, bounded-unrolled `fixpoint` rules with honest caveats, rounding/presumption lowering, sound bilinear monotonicity decomposition), `z3`/`cvc5`/`uv` batch solver & `Optimize`/`nlsat` bisection bridge, K-step symbolic deontic SMT model checker (`deontic_smt`), universal `verify` runner (with ISO date counterexample decoding, `no_zombie_precedent`, Z3 `no_circuit_split` witness synthesis, and `preemption_sound` floor/ceiling proofs), zero-config `juris hunt` loophole & dead-law hunter (`H001`–`H007`), statutory ambiguity `juris exposure`, minimal boundary witness generator (`juris attest`), `abduce` what-if solver, plain-language counterfactual `explain` engine, `juris optimize` worst-case statutory optimizer, and precedent-aware `juris diff` legislative bill impact analyzer (`PrecedentDelta`) |
| **`juris-lean`** | `crates/juris-lean` | Zero-`sorry` Lean 4.36+ exporter & kernel verifier (`verify_lean4`) emitting inductive tagged-enum, evidentiary & case-law precedent (`CourtTier`/`PrecedentStatus`) types, topologically ordered structs with field-bound hypotheses, explicit `discretionary` axioms, `noncomputable def`s, total fuel-bounded `fixpoint` definitions, bilinear & exact-rounding (`jurisCeilDollars`/`jurisFloorDollars`) monotonicity + unbounded `List`/`Map` prelude lemmas, struct-literal `grind_pattern` extraction, and modular synthesized tactic proofs (`grind`/`omega`/`decide`) |
| **`juris-lsp`** | `crates/juris-lsp` | Pure-Rust zero-extra-dependency Language Server Protocol (LSP) stdio server (`juris lsp`) delivering live recovering syntax/type/lint diagnostics with cross-file `relatedInformation`, hover signatures & precedent status, cross-file go-to-definition, document symbols, keyword/enum/field completions, code lenses, and canonical document formatting |
| **`juris-mcp`** | `crates/juris-mcp` | Stdio JSON-RPC 2.0 MCP server exposing 21 deterministic legal tools (`juris_abduce`, `juris_attest`, `juris_audit`, `juris_cascade`, `juris_check`, `juris_compile`, `juris_diff`, `juris_eval`, `juris_explain`, `juris_export_lean`, `juris_exposure`, `juris_graph`, `juris_hunt`, `juris_ingest`, `juris_intake`, `juris_lint`, `juris_optimize`, `juris_report`, `juris_simulate_deontic`, `juris_sync`, `juris_verify`) to AI agents |
| **`juris-wasm`** | `crates/juris-wasm` | `#![forbid(unsafe_code)]` WebAssembly bindings (`wasm32-unknown-unknown`) powering the static client-side browser playground (`playground/`) with live check/lint (`L001`–`L017`), Adaptive Intake, Lawyer Briefs, exact-decimal Python/TS/Rust compilation, formatting, Kleene evaluation, in-file tests, deontic simulation, audit, cascade, XML sync, graph, Lean 4.36 export, on-demand 58-title U.S.C. shard bill linting, and client-side `.docx` linting + native margin-comment download |
| **`juris-cli`** | `crates/juris-cli` | `juris` binary (27 subcommands: `check`, `audit`, `eval`, `verify`, `abduce`, `simulate`, `test`, `export`, `graph`, `diff`, `optimize`, `ingest`, `index`, `watch`, `lint`, `explain`, `hunt`, `exposure`, `cascade`, `sync`, `attest`, `compile`, `serve`, `report`, `fmt`, `lsp`, `mcp`) |

### Real-World Validation Showcases (`examples/`)
1. `examples/01_us_tax_code/irc_tax_showcase.law.md` — Literate IRC § 121, § 162(a) safe harbors, § 6662 bounded penalty, smooth credit phaseout, bitemporal retroactive amendment + grandfathering, cyclic § 318 ownership `fixpoint`.
2. `examples/02_municipal_zoning/adu_permitting.law.md` — Typed physical units (`Feet`, `SqFt`), by-right safe harbor, `ZoningBoard` variance, Z3 abduction.
3. `examples/03_lease_contract/residential_lease.law` — `Statute(State) non_derogable` housing floor + cascading `on_breach` residential lease state machine.
4. `examples/04_evidentiary_law/civil_vs_criminal.law` — Evidentiary lattice (`Preponderance` vs `ClearAndConvincing` vs `BeyondReasonableDoubt`), rebuttable presumptions, criminal *ex post facto* check.
5. `examples/05_federal_state_local_package/` — 4-tier `juris.toml` legal package (`Federal` → `State` → `Local` → `Contract`) with aliased & diamond imports, cross-file `non_derogable` floor checks, and Z3 legislative bill diffs (`proposed_bill_sb42/` & `proposed_bill_flawed_ab99.law.md`).
6. `examples/06_symbolic_deontic_and_lean/` — Zero-`sorry` Lean 4.36+ statutory rounding/presumption verification + K-step Z3 symbolic deontic model checking (`escrow_and_rounding.law.md` & `buggy_catch22_lease.law`).
7. `examples/07_flsa_california_overtime/` — Authentic multi-file Federal FLSA (29 U.S.C. §§ 206, 207, 213) vs California Labor Code §§ 510, 515 & 1182.12 (daily/double-time/7th-day/anti-pyramiding overtime dominance, unfactored bilinear weekly-pay dominance, and DOL discretionary boundary; 9/9 Z3 + zero-`sorry` Lean 4.36 verified).
8. `examples/08_us_tax_benefit_cliff_stack/` — Authentic 5-file US IRC Tax & Benefit Cliff Stack (26 U.S.C. §§ 1, 24, 32, 36B & 63, IRS Rev. Proc. 2024-40 / 2025-25 & bitemporal OBBBA P.L. 119-21), automated Z3 statutory anomaly hunting & exact worst-case `juris optimize` extrema (`anomaly_hunt/real_us_tax_anomalies.law.md`), and smooth-phaseout cliff-elimination legislative diff (`proposed_cliff_fix/`).
9. `examples/09_optimization_and_collections/cap_table_and_dependent_credits.law.md` — Venture liquidation preference waterfall (`List<PrefTranche>`) & multi-dependent IRC § 24 credit (`List<Dependent>`) verifying `sum`/`filter`/`len`/`any`/`all`/`fold` in Z3 (7/7), solving exact worst-case wipeout & phaseout thresholds via `juris optimize` (3/3), and certifying unbounded list induction proofs in Lean 4.36 (0 `sorry`s).
10. `examples/10_gdpr_ccpa_cross_border_privacy/` — 3-module cross-border privacy crucible linking EU GDPR (Arts. 6, 9, 33, 44–46, 83), California CCPA/CPRA (Cal. Civ. Code §§ 1798.105, 1798.120, 1798.155), and a SaaS Vendor DPA (`vendor_dpa.law.md`) exercising tagged enum payloads & exhaustive destructuring (`GdprFine`, `TransferVerdict`, `CcpaPenalty`), `Map<String, Bool>` adequacy & opt-out registries, `72.hours` / `48.hours` `Date`/`Duration` arithmetic, `Proven` consent burdens, Art. 6(1)(f) `discretionary` legitimate-interest balancing, transitive sub-processor onward-transfer `fixpoint` verification (Z3 bounded unrolling + Lean 4.36 total fuel recursion, 0 `sorry`s), K-step symbolic `deontic_consistent`, and `juris optimize` (2/2 exact worst-case regulatory exposure maxima).
11. `examples/11_hr930_bill_lint_and_uslm/` — Real official public-domain OLRC USLM U.S. Code XML (`42 U.S.C. §§ 423, 426, 1395c, 1395p` & `45 U.S.C. §§ 231b, 231f`) + verbatim GPO XML of H.R. 930 (*Stop the Wait Act of 2025*, 119th Congress) demonstrating `juris ingest`, `juris lint --bill ... --verify-lean` (catching all 7 real H.R. 930 defects on original XML and certifying `lintFaults = []` on revised XML in Lean 4.36), formal Z3 proof of H.R. 930's 2029 waiting-period contradiction (Error #3) with ISO date counterexample, Z3 + Lean 4.36 zero-`sorry` verification of the revised bill, `juris diff` proving strictly non-increasing waits, and `juris explain` synthesizing minimal single-fact counterfactual challenge paths.
12. `examples/12_case_law_precedent_and_loophole_hunt/` — 3-module federal case-law precedent package modeling APA `5 U.S.C. § 706` (*Chevron* 1984 → *Loper Bright* 2024 overruling), RFRA statutory abrogation of *Smith* (1990), and IRC `26 U.S.C. § 162(a)` appellate holdings—proving zero zombie precedent & CA2/CA9 semantic harmonization in Z3 and Lean 4.36 (0 `sorry`s), exposing transitive zombie citations (`L012`) & Z3-synthesized circuit splits in `cases/circuit_split_and_zombie.law.md`, exercising bitemporal `juris eval --court`, and running zero-config `juris hunt` (`H001`–`H007`) on `loophole_hunt_crucible.law.md`.
13. `examples/13_preemption_ambiguity_and_hohfeldian/` — 3D federal/state preemption (`floor`, `ceiling`, `field` + `verify { preemption_sound }`), competing `interpretation` ambiguity blocks quantified via Z3 `MaxSMT` (`juris exposure`), and Hohfeldian `power`/`immunity`/`delegated_by` vacatur blast-radius tracing (`juris cascade`).
14. `examples/14_federal_snap_eligibility/` — Flagship FY 2026 Federal SNAP eligibility & monthly allotment crucible (`7 U.S.C. §§ 2014, 2017`, `7 C.F.R. § 273.7(i)`, closed-inclusive bitemporal `effective 2025-10-01..2026-09-30`): 10/10 OLRC Title 7 hash-pinned rules (`juris sync`), 8/8 Z3 SMT + 0-`sorry` Lean 4.36 proofs, 6/6 tests, automated `juris hunt` cliff discovery, `juris attest`, Kleene 10-of-13-field short-circuiting Adaptive Intake (`juris serve`), and executable Python/TypeScript/Rust SDK packages running Z3-synthesized boundary tests.
15. `examples/15_ttb_cola_label_approval/` — TTB Malt Beverage COLA pre-flight compliance & specialist review (`27 C.F.R. Parts 7 & 16` + `27 U.S.C. § 205(e)` penultimate-paragraph state-conformity trigger): 16/16 live Title 27 eCFR hash-pinned declarations (`juris sync`), 9/9 Z3 SMT + 0-`sorry` Lean 4.36 kernel proofs, 8/8 tests, 2 competing TTB ALFD specialist `interpretation` divergences (`juris exposure`), Kleene 28–30-of-32-field intrastate short-circuiting Adaptive Intake, advisory `discretionary` LLM COLA Registry precedent risk screen, Z3 `/recourse` label-fix synthesis, and compiled Python/TypeScript/Rust SDKs.
16. `examples/16_business_day_deadlines/` — First-class business-day calendars (`Weekdays`, `USFederal` per `5 U.S.C. § 6103(a)–(b)`, `USBanking`, plus declarative `calendar OregonLegal` / `OregonAgency` per `ORS 187.010` & `ORS 174.120(2)`), statutory/contract next- and prev-business-day rollover, `add_business_days`, `business_days_between`, deontic `rollover` / `business_days` timeline simulation (`CommercialRolloverLease`), 5/5 Z3 SMT + zero-`sorry` Lean 4.36 kernel proofs, and bit-for-bit Python/TypeScript/Rust SDK parity.

---

## Testing & Verification Standard for Agents

Whenever introducing a new feature or modifying existing logic:
1. **Unit & Edge-Case Tests**: Cover both happy paths and rejection/failure paths (out-of-bounds oracle rulings, insufficient evidentiary standards, `non_derogable` violations, unit mismatches, cyclic graphs).
2. **Property-Based Tests (`proptest`)**: Maintain algebraic, calendar, Kleene 3-valued, and statutory monotonicity properties in `crates/juris-core/tests/property_tests.rs` and `crates/juris-eval/tests/property_tests.rs`.
3. **Three-Way Differential & Schema Stability Tests**: Keep `crates/juris-cli/tests/differential_three_way.rs` (`juris-eval` == Z3 == Lean 4.36 kernel), `crates/juris-cli/tests/integration_e2e.rs` (CLI `--json`, 21-tool MCP schema, live stdio LSP, `juris fmt`, multi-span diagnostics, syntax recovery), `crates/juris-cli/tests/m4_contestable_engine.rs` (`juris serve`, Kleene intake, SDK packages), and `crates/juris-cli/tests/v24_snap_flagship.rs` green with `JURIS_REQUIRE_LEAN=1`.
4. **Doc-Tests**: Keep every library crate's doc-tests green under `cargo test --doc --all-features`.
5. **Mutation Testing**: Keep core logic assertions tight enough to kill mutations under `cargo mutants` (`.cargo/mutants.toml`) across `date.rs`, `decimal.rs`, `bitemporal.rs`, and `precedent.rs`.
6. **Language Specification & Architecture Docs**: Keep [docs/SPEC.md](docs/SPEC.md) in sync with any additive grammar, diagnostic, or verification backend changes, and [docs/LEGAL_SYSTEM.md](docs/LEGAL_SYSTEM.md) aligned with `juris`'s jurisprudential and constitutional scope.

---

## Mandatory Pre-Completion Checklist

Before reporting any task as complete, execute and pass **every step** of this pipeline:

```bash
# 1. Enforce code formatting
cargo fmt --all -- --check

# 2. Enforce strict clippy lints (0 warnings across all targets & features)
cargo clippy --workspace --all-targets --all-features -- -D warnings

# 3. Dependency license, ban & source governance
cargo deny check

# 4. RustSec vulnerability scan
cargo audit

# 5. Process-isolated unit, integration & proptest suite
cargo nextest run --all-features

# 6. Runnable rustdoc examples
cargo test --doc --all-features

# 6b. WebAssembly build check
cargo check -p juris-wasm --target wasm32-unknown-unknown

# 7. Real showcase verification & Lean 4 export compilation
cargo build --release
for f in \
  examples/01_us_tax_code/irc_tax_showcase.law.md \
  examples/02_municipal_zoning/adu_permitting.law.md \
  examples/03_lease_contract/residential_lease.law \
  examples/04_evidentiary_law/civil_vs_criminal.law \
  examples/05_federal_state_local_package \
  examples/06_symbolic_deontic_and_lean/escrow_and_rounding.law.md \
  examples/07_flsa_california_overtime \
  examples/08_us_tax_benefit_cliff_stack \
  examples/09_optimization_and_collections/cap_table_and_dependent_credits.law.md \
  examples/10_gdpr_ccpa_cross_border_privacy \
  examples/11_hr930_bill_lint_and_uslm/hr930_revised.law.md \
  examples/12_case_law_precedent_and_loophole_hunt \
  examples/13_preemption_ambiguity_and_hohfeldian/preemption_ambiguity_delegation.law.md \
  examples/14_federal_snap_eligibility/snap_2026_eligibility.law.md \
  examples/15_ttb_cola_label_approval/ttb_cola_malt_beverage.law.md; do
  ./target/release/juris check "$f"
  ./target/release/juris audit "$f"
  ./target/release/juris verify "$f"
  ./target/release/juris export "$f" --target lean4 --verify
done
./target/release/juris lint examples/11_hr930_bill_lint_and_uslm/xml/usc_42_45_ssa_rra_extract.xml \
  --bill examples/11_hr930_bill_lint_and_uslm/xml/hr930_revised.xml --verify-lean
./target/release/juris optimize examples/08_us_tax_benefit_cliff_stack/anomaly_hunt/real_us_tax_anomalies.law.md
./target/release/juris optimize examples/09_optimization_and_collections/cap_table_and_dependent_credits.law.md
./target/release/juris optimize examples/10_gdpr_ccpa_cross_border_privacy
./target/release/juris graph examples/05_federal_state_local_package
./target/release/juris diff \
  examples/05_federal_state_local_package \
  examples/05_federal_state_local_package/proposed_bill_sb42 \
  --fail-on-regression
./target/release/juris diff \
  examples/08_us_tax_benefit_cliff_stack \
  examples/08_us_tax_benefit_cliff_stack/proposed_cliff_fix \
  --rule irc_32_eitc
./target/release/juris test examples/01_us_tax_code/irc_tax_showcase.law.md
./target/release/juris test examples/02_municipal_zoning/adu_permitting.law.md
./target/release/juris test examples/04_evidentiary_law/civil_vs_criminal.law
./target/release/juris test examples/05_federal_state_local_package
./target/release/juris test examples/06_symbolic_deontic_and_lean/escrow_and_rounding.law.md
./target/release/juris test examples/07_flsa_california_overtime
./target/release/juris test examples/08_us_tax_benefit_cliff_stack
./target/release/juris test examples/09_optimization_and_collections/cap_table_and_dependent_credits.law.md
./target/release/juris test examples/10_gdpr_ccpa_cross_border_privacy
./target/release/juris test examples/11_hr930_bill_lint_and_uslm/hr930_revised.law.md
./target/release/juris test examples/12_case_law_precedent_and_loophole_hunt
./target/release/juris test examples/14_federal_snap_eligibility/snap_2026_eligibility.law.md
./target/release/juris test examples/15_ttb_cola_label_approval/ttb_cola_malt_beverage.law.md
./target/release/juris exposure examples/15_ttb_cola_label_approval/ttb_cola_malt_beverage.law.md

# 8. Coverage & mutation smoke check (when modifying core logic)
cargo llvm-cov --all-features --workspace --summary-only
cargo mutants --file crates/juris-core/src/date.rs
```

If an external verifier (`z3`, `cvc5`, `lean`) is unavailable in an offline environment, explicitly state which verification step could not run in the handoff report—never silently skip it.
