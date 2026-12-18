# Showcase 15: TTB Malt Beverage COLA Pre-Flight Compliance & Specialist Review (`27 C.F.R. Parts 7 & 16`)

End-to-end demonstration of a **post-classification advisory pre-flight checker** for malt beverages modeled on **27 C.F.R. Part 7** (T.D. TTB-176 Modernization, including the penultimate-paragraph state-conformity trigger of `27 U.S.C. § 205(e)` / `27 C.F.R. §§ 7.4, 7.21(b)`) and **27 C.F.R. Part 16** (Alcoholic Beverage Labeling Act Health Warning Statement, `27 U.S.C. § 215`).

## Architecture: Deterministic Rules + Specialist Interpretations + Advisory Risk Screening

1. **Live Title 27 eCFR Clause Pinning (`juris sync`)**:
   All **16/16** declarations in `ttb_cola_malt_beverage.law.md` are pinned with `#[cfr("/us/cfr/t27/...")]` and 64-bit FNV-1a `#[provision_hash("...")]` against official Title 27 eCFR XML (`Parts 7 & 16`). Note that `juris sync` detects regulatory XML text edits, not sub-regulatory TTB Rulings/BAM guidance updates or semantic prose-to-model fidelity.
   ```bash
   juris sync examples/15_ttb_cola_label_approval/ttb_cola_malt_beverage.law.md --corpus title27_p7_p16.xml
   ```

2. **Deterministic Verification (9/9 Z3 Universal Proofs + Zero-`sorry` Lean 4 Kernel + 8/8 Tests):**
   ```bash
   juris check examples/15_ttb_cola_label_approval/ttb_cola_malt_beverage.law.md
   juris test examples/15_ttb_cola_label_approval/ttb_cola_malt_beverage.law.md
   juris verify examples/15_ttb_cola_label_approval/ttb_cola_malt_beverage.law.md
   juris export examples/15_ttb_cola_label_approval/ttb_cola_malt_beverage.law.md --target lean4 --verify
   juris hunt examples/15_ttb_cola_label_approval/ttb_cola_malt_beverage.law.md --max-domain 50000
   ```
   Distinguishes TTB Ruling 2015-1 exempt traditional adjuncts (`has_adjunct_modifier` only, no formula required under `§ 7.144`) from `NonExemptSpecialty` products (both `has_approved_formula` and `has_statement_of_composition` required under `§§ 7.28, 7.147`), separates substantive Part 7 jurisdiction (`§ 7.4(a)` similar state law) from the COLA certificate trigger (`§ 7.21(b)` identical state law), enforces `§ 16.22(a)(2)` bold-only Health Warning headers, `§ 7.53(a)` minimum font for mandatory ABV only alongside `§ 7.53(b)` maximum ABV ceilings for both optional and mandatory ABV, `§ 7.65(b)(2)` `< 0.5%` nearest-tenth rounding & `§ 7.65(c)` asymmetric `0.5%` ABV tolerances, `§ 7.145(c)` `< 0.5%` naming bans, `§ 7.63(b)(3)` sulfites (`>= 10 ppm`), `§ 7.129(a)(1)` express & implied health-claim bans, and the `§ 7.146(a)` U.S. `"Pilsner"` proviso.

3. **Competing TTB Specialist Interpretations (`juris exposure`)**:
   ```bash
   juris exposure examples/15_ttb_cola_label_approval/ttb_cola_malt_beverage.law.md
   ```
   Both `health_claim_compliant` (`§ 7.129`) and `spirits_reference_compliant` (`§ 7.128`) are wired directly into `cola_deterministic_compliant`, while their paired `interpretation` blocks model TTB Rulings 2004-1 / 2013-2 (Statement of Average Analysis or optional Serving Facts panel on calorie/carb claims) and BAM Ch. 4 barrel/cocktail prominence review.

4. **Contestable API (`juris serve`) & Compiled SDKs**:
   ```bash
   juris serve examples/15_ttb_cola_label_approval/ttb_cola_malt_beverage.law.md --bind 127.0.0.1:8080
   juris compile examples/15_ttb_cola_label_approval/ttb_cola_malt_beverage.law.md --target typescript --package ./sdk/ttb-cola-ts
   ```
   - `POST /intake`: Kleene 3-valued intake skips all Part 7 fields when `!interstate_commerce` (or when neither `destination_state_requires_cola` nor `destination_state_has_similar_labeling_law` holds), and skips all Part 16 warning fields when `actual_abv < 0.5%`.
   - `POST /decide` on `cola_preflight_review`: Returns `DeterministicViolation`, `NoFederalColaRequired`, `NeedsAdjudication` (`TtbAlfdSpecialist` when `llm_cola_precedent_flag == true`), or `PreFlightPassedNoFlags` (advisory pre-flight signal only—never TTB legal approval).

## Upstream Classification & Scope Notice
Models core federal malt-beverage rules (`27 C.F.R. Parts 7 & 16`) strictly **downstream of upstream factual and legal classification**. Boolean/enum fields (`has_mandatory_core_info`, `ingredient_profile`, `geo_claim`, `has_explicit_disease_claim`, `implies_contains_spirits`, etc.) must be supplied by qualified reviewers, lab results, or PDF/OCR tooling. Passing `PreFlightPassedNoFlags` confers no legal safe harbor with TTB; an LLM false negative can still draw a TTB Needs Correction notice. Wine (`Part 4`), distilled spirits (`Part 5`), and state-level brand registrations are out of scope.
