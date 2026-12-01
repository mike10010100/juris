# `juris` — A Formally Verified Legal Programming Language

`juris` is a standalone, Rust-implemented legal programming language designed as a unified home for statutory math, contracts, permitting, judicial boundaries, and AI-agent compliance—bringing together the pillars that prior computational-law tools split into silos:

- **Dual-Mode Syntax:** Clean Rust-inspired `.law` files plus first-class **Literate Markdown** (`.law.md`) that binds verbatim statutory/contract headings directly to citations and proof traces.
- **Defeasible Rules & Authority Supremacy:** Explicit `overrides` / `amends` / `repeals` plus a formal `authority` hierarchy (`Constitution > Statute(Federal) > Statute(State) > Regulation > Local > Contract`) with `non_derogable` floors.
- **Rust-`unsafe`-Style `discretionary` Boundaries:** Effect-tracked blocks (`! Discretionary<Adjudicator>`) with bounded return types, deterministic `safe_harbor` fast paths, structured `NeedsAdjudication` runtime escalation, `cargo-geiger`-style `juris audit` reporting, and worst-case symbolic verification in SMT.
- **Kleene 3-Valued Partial Info & Abduction:** Native `Unknown` propagation with lazy relevance pruning, minimal missing-fact reporting, and SMT-backed `juris abduce` ("what-if") solving.
- **Lattice-Indexed Evidentiary Types:** Statically checked burdens of proof (`Preponderance < ClearAndConvincing < BeyondReasonableDoubt < Stipulated`) and rebuttable presumptions (`presumed(...)`).
- **Event-Driven Deontic State Machines:** First-class `must`, `may`, `must_not`, deadlines, and contrary-to-duty `on_breach` cascades with automatic `non_derogable` statutory floor enforcement (`juris simulate`).
- **Bitemporal Versioning:** First-class `effective` (event-time) and `enacted` (law-time) dates, `grandfather_if` clauses, temporal-gap detection, and *ex post facto* verification.
- **Exact Numerics & Bounded `fixpoint`s:** Exact 6-decimal `Money<Currency>`, `Percent`, `Date`, `Duration`, and physical units (`Feet`, `SqFt`, `Mph`, `Acres`), plus bounded monotonic fixed-point iteration for cyclic corporate ownership attribution.
- **Verification, Lean 4 Export & AI-Native MCP:** Built-in SMT-LIB2 verifier (`z3`/`cvc5` or `uv` `z3-solver`), Lean 4 exporter (`juris export --target lean4`), and a stdio MCP server (`juris mcp`).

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

# Export to Lean 4
./target/release/juris export examples/01_us_tax_code/irc_tax_showcase.law.md --target lean4

# Start the AI-native MCP server over stdio
./target/release/juris mcp
```

## Engineering Standards & Verification

`juris` follows the production Rust stability standards documented in [AGENTS.md](AGENTS.md) (`#![forbid(unsafe_code)]`, zero production `.unwrap()`/`.expect()`/`panic!`, `clippy::pedantic` + `clippy::nursery`, `missing_docs`, `proptest`, `cargo-nextest`, `cargo-deny`, `cargo-audit`, `cargo-llvm-cov`, and `cargo-mutants`), plus Z3 SMT proofs and Lean 4.36+ verification of exported `.lean` modules.

