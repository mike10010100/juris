# `juris` Practical How-To Guide

Step-by-step workflows for the real tasks `juris` is built to solve—from zero-install browser linting to formally verified statutory APIs and SDKs.

## Choose Your Entry Point

| Goal | Fastest Path |
| --- | --- |
| Try immediately (zero install) | [WebAssembly Browser Playground](https://mike10010100.github.io/juris/) (drag-and-drop `.xml`, `.docx`, `.law`, `.law.md`) |
| See live federal bill lints today | [Live Congressional Drafting Radar](https://mike10010100.github.io/juris/watch/) (`feed.json` / `feed.xml`) |
| Install pre-built CLI binary | Download `linux-x86_64`, `macos-universal`, or `windows-x86_64` from [GitHub Releases](https://github.com/mike10010100/juris/releases/latest) |
| Build from source | `cargo build --release --bin juris` (binary at `./target/release/juris`, or `cargo install --path crates/juris-cli`) |

### Optional External Solvers
- **Structural linting (`lint`, `index`, `watch`), evaluation (`eval`), simulation (`simulate`), compilation (`compile`), serving (`serve`), formatting (`fmt`), LSP (`lsp`), and browser WASM** require **zero external dependencies**.
- **SMT verification, cliff hunting, optimization, abduction, counterfactual recourse & boundary attestation (`verify`, `hunt`, `optimize`, `abduce`, `explain`, `diff`, `exposure`, `attest`, `serve /recourse`)** auto-discover `z3` or `cvc5` on `PATH` (or `z3-solver` via `uv`). Install Z3 with `apt install z3` (Linux) or `brew install z3` (macOS).
- **Lean 4 kernel certification (`export --target lean4 --verify`, `lint --verify-lean`)** auto-discovers `lean` on `PATH` or `~/.elan/bin/lean` (tested on Lean `4.36.0`).

---

## 1. Lint a Word `.docx` Draft or Pending Bill XML (Zero Hand-Encoding)

No `.law` code is required. `juris lint` streams raw OLRC U.S. Code XML, Congress.gov Bill DTD XML, eCFR XML, Akoma Ntoso XML, and Microsoft Word `.docx` files directly and checks rules `L001`–`L017`.

### A. Lint a standalone Word `.docx` draft and inject native Word margin comments

```bash
# Terminal / JSON audit of a Word draft (broken refs, conflicting/circular definitions,
# orphan defined terms, mixed "; and"/"; or" lists, date inversions & numeric boundary gaps)
juris lint draft_bill.docx

# Write a redlined copy with native Microsoft Word margin comments attached directly to the
# offending paragraphs (preserving all styles, tables, headers, and existing human comments)
juris lint draft_bill.docx --annotate-docx draft_bill_redlined.docx
```

*(You can also drag-and-drop any `.docx` into the [Browser Playground](https://mike10010100.github.io/juris/) and click **Download Commented .docx**—processing stays 100% client-side in WebAssembly.)*

### B. Build a 58-title sharded U.S. Code index once, then lint any bill in < 0.5 s

1. Download the latest `xml_uscAll@<release-point>.zip` from [OLRC U.S. Code Downloads](https://uscode.house.gov/download.html) and unzip into `./usc_all/`.
2. Build the sharded index once (~14 s; produces 58 per-title shards plus `backrefs.jidx.json` for cross-title silent-redirect detection):

```bash
juris index --usc-dir ./usc_all --output ./usc_index --sharded
```

*(Optional: add `--ecfr-dir ./ecfr` to include eCFR `<AUTH>` and CFR → U.S.C. downstream impact links.)*

3. Lint any local bill XML, `.docx` bill draft, or live Congress.gov bill against the full U.S. Code:

```bash
# Local bill XML
juris lint --index ./usc_index --bill BILLS-119hr9086eh.xml

# Local Word .docx bill draft + output redlined Word comments with Ramseyer Before/After diffs
juris lint --index ./usc_index --bill draft_bill.docx --annotate-docx draft_bill_redlined.docx

# Fetch directly from GovInfo by Congress/chamber/number/stage (HTTPS-only; note hyphen separator)
juris lint --index ./usc_index --congress 119-hr-9086-eh

# Fetch from an explicit HTTPS XML URL
juris lint --index ./usc_index --bill-url https://www.govinfo.gov/bulkdata/BILLS/119/2/hr/BILLS-119hr9086eh.xml

# Emit a Markdown audit report or zero-sorry Lean 4.36 structural certificate
juris lint --index ./usc_index --bill BILLS-119hr9086eh.xml --report-md hr9086_audit.md --verify-lean
```

### C. Audit an existing statutory corpus (`--cross-title`)

```bash
# Intra-title sweep across all 58 U.S. Code XMLs (~12 s)
juris lint --usc-dir ./usc_all --report-md usc_audit.md

# Full two-pass cross-title sweep catching dead/wrong-title refs across titles (~25 s)
juris lint --usc-dir ./usc_all --cross-title --report-md usc_crosstitle_audit.md
```

---

## 2. Run Your Own Automated Congressional / Regulatory Radar (`juris watch`)

`juris watch` batch-lints either a local directory of bill drafts or live GovInfo feeds, excludes all stages of already-enrolled (`enr`) bills, deduplicates to each pending bill's latest legislative stage, balances House & Senate bills, and writes a standalone static HTML dashboard (`index.html`), JSON feed (`feed.json`), and RSS 2.0 feed (`feed.xml`).

```bash
# Live GovInfo feed (119th Congress, Session 2, 150 balanced House + Senate pending bills)
juris watch \
  --index ./usc_index \
  --congress 119 \
  --session 2 \
  --limit 150 \
  --output-dir ./radar_out \
  --site-url "https://example.org/watch/"

# Or watch a local folder of committee/firm drafts (XML and/or .docx)
juris watch \
  --index ./usc_index \
  --bills-dir ./committee_drafts \
  --output-dir ./radar_out
```

Open `./radar_out/index.html` in any browser (or deploy `./radar_out` to static hosting).

---

## 3. Formalize a Statute in Literate Legal Markdown (`.law.md`)

For quantitative rules (benefits, tax credits, overtime, zoning, fee schedules), `juris` supports a closed loop from official XML to verified code. Using Showcase 14 (`examples/14_federal_snap_eligibility/snap_2026_eligibility.law.md`, 2026 Federal SNAP under `7 U.S.C. §§ 2014, 2017`) as a concrete template:

### Step 1: Scaffold from official XML (`juris ingest`)

```bash
juris ingest ./usc_all/usc07.xml --section 2014 --domain PublicBenefits
```

### Step 2: Pin encoded rules to official XML hashes and check for drift (`juris sync`)

Annotate rules with `#[usc("/us/usc/t7/s2014/a")]` (or `#[cfr(...)]`) and `#[provision_hash("<fnv1a>")]`. Then check whether live XML or a pending bill has drifted from your encoded logic:

```bash
# Verify every pinned rule matches verbatim Title 7 XML (reports IN_SYNC / TEXT_DRIFTED / BILL_IMPACTED)
juris sync examples/14_federal_snap_eligibility/snap_2026_eligibility.law.md --corpus ./usc_all/usc07.xml

# Or check against a sharded index + pending bill
juris sync my_statute.law.md --index ./usc_index --bill BILLS-119hr11270eh.xml
```

### Step 3: Check, audit, test, Z3-verify, and Lean-4-certify

```bash
# Static type, unit, evidence-lattice, authority & discretionary-effect checks
juris check examples/14_federal_snap_eligibility/snap_2026_eligibility.law.md

# Cargo-geiger-style discretionary surface audit
juris audit examples/14_federal_snap_eligibility/snap_2026_eligibility.law.md

# Execute in-file concrete legal regression tests
juris test examples/14_federal_snap_eligibility/snap_2026_eligibility.law.md

# Prove all universal `verify "..." { forall ... }` invariants via Z3 SMT
juris verify examples/14_federal_snap_eligibility/snap_2026_eligibility.law.md

# Export to Lean 4.36 and kernel-verify with 0 errors and 0 `sorry`s
juris export examples/14_federal_snap_eligibility/snap_2026_eligibility.law.md --target lean4 --verify
```

---

## 4. Hunt Cliffs, Attest Boundaries & Generate Attorney Review Packets

Formal proofs verify properties *you wrote*; `juris hunt`, `juris attest`, and `juris report` surface unintended cliffs and make the encoded logic auditable by non-programming counsel.

```bash
# Zero-config Z3 hunt for dead branches (H001), vacuous guards (H002), shadowed safe harbors (H003),
# unreachable discretion (H004), benefit cliffs (H005), >100% EMTR spikes (H006), and splitting arbitrage (H007)
juris hunt examples/14_federal_snap_eligibility/snap_2026_eligibility.law.md \
  --rule snap_monthly_allotment \
  --max-domain 10000

# Synthesize a minimal attorney sign-off worksheet covering both sides of every threshold cliff & branch
juris attest examples/14_federal_snap_eligibility/snap_2026_eligibility.law.md \
  --rule snap_monthly_allotment \
  --format html \
  --output snap_attestation.html

# Or emit ready-to-paste `.law` regression test blocks from the Z3 boundary witnesses
juris attest examples/14_federal_snap_eligibility/snap_2026_eligibility.law.md \
  --rule snap_monthly_allotment \
  --format tests

# Generate a plain-English legal review packet with branch-by-branch decision tables
juris report examples/14_federal_snap_eligibility/snap_2026_eligibility.law.md \
  --format html \
  --output snap_brief.html
```

---

## 5. Deploy as a Contestable HTTP API (`juris serve`) or Exact-Decimal SDKs

### A. Launch a zero-dependency Contestable Decision & Adaptive Intake API (`juris serve`)

```bash
juris serve examples/14_federal_snap_eligibility/snap_2026_eligibility.law.md --bind 127.0.0.1:8080
```

Exercise all endpoints with `curl`:

```bash
# 1. Health & typed JSON schema
curl -s http://127.0.0.1:8080/health
curl -s http://127.0.0.1:8080/schema

# 2. Kleene 3-valued Adaptive Intake (only asks decisive questions; skips 10/13 fields on asset over-limit!)
#    Note: Always pass an explicit `event_date` in production (omitting it defaults to anchor 2026-01-01).
curl -s -X POST http://127.0.0.1:8080/intake \
  -H "Content-Type: application/json" \
  -d '{"rule":"snap_determination_with_good_cause","event_date":"2026-01-15","inputs":{"h":{"categorically_eligible":false,"has_elderly_or_disabled":false,"countable_assets":"$5000.00"}}}'

# 3. Full determination with exact-decimal result ($641.00), controlling 7 U.S.C. citations, and proof trace
curl -s -X POST http://127.0.0.1:8080/decide \
  -H "Content-Type: application/json" \
  -d '{"rule":"snap_monthly_allotment","event_date":"2026-01-15","inputs":{"h":{"household_size":4,"categorically_eligible":false,"has_elderly_or_disabled":false,"countable_assets":"$1200.00","earned_income":"$2800.00","unearned_income":"$0.00","legally_obligated_child_support":"$100.00","dependent_care":"$200.00","elderly_or_disabled_medical_expenses":"$0.00","is_homeless":false,"shelter_costs":"$1400.00","recent_voluntary_quit":false,"has_work_registration_exemption":false}}}'

# 4. Z3 counterfactual recourse ("what single factual change flips an adverse ruling under the encoded model?")
#    (`flip_to` is optional for Bool rules and specifies the target outcome for numeric rules)
curl -s -X POST http://127.0.0.1:8080/recourse \
  -H "Content-Type: application/json" \
  -d '{"rule":"snap_monthly_allotment","event_date":"2026-01-15","flip_to":"$298.00","inputs":{"h":{"household_size":1,"categorically_eligible":false,"has_elderly_or_disabled":false,"countable_assets":"$5000.00","earned_income":"$0.00","unearned_income":"$0.00","legally_obligated_child_support":"$0.00","dependent_care":"$0.00","elderly_or_disabled_medical_expenses":"$0.00","is_homeless":false,"shelter_costs":"$400.00","recent_voluntary_quit":false,"has_work_registration_exemption":false}}}'
```

### B. Compile into Ready-to-Ship Exact-Decimal SDK Packages (`juris compile --package`)

Every generated SDK uses exact 6-decimal truncating fixed-point arithmetic (zero `f64` floats) and bundles Z3-synthesized boundary regression tests verifying micro-unit parity against `juris-eval`. Note that compiled SDKs are **static point-in-time snapshots**—bitemporal `effective`/`enacted` bounds are not enforced at runtime, so wrap calls with date checks or recompile when annual tables roll over:

```bash
# Python SDK (pyproject.toml + decimal.Decimal + unittest)
juris compile examples/14_federal_snap_eligibility/snap_2026_eligibility.law.md \
  --target python --package ./sdk/snap-py
PYTHONPATH=./sdk/snap-py/src python3 -m unittest discover -s ./sdk/snap-py/tests -v

# TypeScript SDK (package.json + 6-decimal bigint + node:test; requires Node 22.6+ for native TS)
juris compile examples/14_federal_snap_eligibility/snap_2026_eligibility.law.md \
  --target typescript --package ./sdk/snap-ts
node --test ./sdk/snap-ts/tests/rules.test.ts

# Rust SDK (Cargo.toml + #![forbid(unsafe_code)] JurisDec(i128) + #[test])
juris compile examples/14_federal_snap_eligibility/snap_2026_eligibility.law.md \
  --target rust --package ./sdk/snap-rs
cargo test --manifest-path ./sdk/snap-rs/Cargo.toml
```

---

## 6. Wire Into VS Code (`juris lsp`) & AI Agents (21-Tool `juris mcp`)

### VS Code Extension
See [editors/vscode/README.md](../editors/vscode/README.md) for TextMate `.law` / `.law.md` highlighting and `juris lsp` diagnostics, hover, go-to-definition, completions, and formatting.

### MCP Server (`juris mcp`)
Add `juris mcp` to any MCP-compatible client (Claude Desktop, Cursor, Antigravity, etc.) to expose all 21 deterministic legal tools (`juris_check`, `juris_eval`, `juris_intake`, `juris_verify`, `juris_hunt`, `juris_lint`, `juris_attest`, `juris_compile`, `juris_report`, `juris_sync`, `juris_export_lean`, and more):

```json
{
  "mcpServers": {
    "juris": {
      "command": "/absolute/path/to/juris",
      "args": ["mcp"]
    }
  }
}
```

---

## 7. Quick Troubleshooting & Epistemic Hygiene

- **Z3 not found:** Install `z3` (`sudo apt install z3` or `brew install z3`) or install Python `z3-solver` via `uv`. When no SMT solver is available, `juris` reports `Inconclusive` rather than pretending a property is proved.
- **`--congress` format error:** Use hyphens (`119-hr-9086-eh` or `119-hr-9086`), not slashes (`119/hr/9086/eh`).
- **Interpreting `L001` Error vs. Warning:** Explicit broken targets are `Error`; context-carried sibling shorthands and pre-1950 FDCA numeric-subparagraph conventions are triaged as `Warning`.
- **Bounded vs. Unbounded proofs:** In Z3, `List<T>`, `Map<K, V>`, `fixpoint`, and `deontic_consistent` checks are explicitly bounded (and reported as such). Use `juris export --target lean4 --verify` when you need unbounded inductive `List` / `Map` proofs certified by the Lean 4.36 kernel. See [SPEC.md](SPEC.md#9-backend-soundness-precision--boundedness-matrix) for the full soundness matrix.
