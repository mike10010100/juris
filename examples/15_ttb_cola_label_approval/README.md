# Showcase 15: TTB Malt Beverage COLA Pre-Flight Compliance & Specialist Review (`27 C.F.R. Parts 7 & 16`)

End-to-end demonstration of a three-layer alcohol label compliance checker modeled on **27 C.F.R. Part 7** (T.D. TTB-176 Modernization) and **27 C.F.R. Part 16** (Alcoholic Beverage Labeling Act Health Warning Statement, `27 U.S.C. §§ 205(e), 215`).

## Architecture: Deterministic Rules + Specialist Interpretations + LLM COLA Registry Flags

1. **Live Title 27 eCFR Clause Pinning (`juris sync`)**:
   All **16/16** declarations in `ttb_cola_malt_beverage.law.md` are pinned with `#[cfr("/us/cfr/t27/...")]` and 64-bit FNV-1a `#[provision_hash("...")]` against official Title 27 eCFR XML (`Parts 7 & 16`). If TTB amends any bound section, `juris sync` immediately flags `TextDrifted`.
   ```bash
   juris sync examples/15_ttb_cola_label_approval/ttb_cola_malt_beverage.law.md --corpus title27_p7_p16.xml
   ```

2. **Deterministic Verification (8/8 Z3 Universal Proofs + Zero-`sorry` Lean 4 Kernel + 6/6 Tests)**:
   ```bash
   juris check examples/15_ttb_cola_label_approval/ttb_cola_malt_beverage.law.md
   juris test examples/15_ttb_cola_label_approval/ttb_cola_malt_beverage.law.md
   juris verify examples/15_ttb_cola_label_approval/ttb_cola_malt_beverage.law.md
   juris export examples/15_ttb_cola_label_approval/ttb_cola_malt_beverage.law.md --target lean4 --verify
   juris hunt examples/15_ttb_cola_label_approval/ttb_cola_malt_beverage.law.md --max-domain 50000
   ```
   Encodes real COLA rejection traps including bold-header-only/non-bold-body Health Warnings (`§ 16.22(a)(2)`), **maximum** ABV font caps (`§ 7.53(b)`: `3 mm <= 40 fl oz`, `4 mm > 40 fl oz`), the asymmetric `0.5%` ABV tolerance cliff (`§ 7.65(c)`), `< 0.5%` `"beer"`/`"ale"` naming bans (`§ 7.145(c)`), sulfite disclosure at `>= 10 ppm` (`§ 7.63(b)(3)`), traditional-adjunct vs. non-exempt specialty formula + statement of composition rules (`§§ 7.28, 7.144, 7.147`), and the U.S. `"Pilsner"` proviso (`§ 7.146(a)`).

3. **Unwritten / Known TTB Specialist Interpretations (`juris exposure`)**:
   ```bash
   juris exposure examples/15_ttb_cola_label_approval/ttb_cola_malt_beverage.law.md
   ```
   Pinpoints concrete divergence witnesses between literal 27 C.F.R. text and stricter TTB ALFD Needs Correction practice:
   - `27 C.F.R. § 7.129` literal text vs. `ttb_specialist_health_review` (TTB Rulings 2004-1 & 2013-2: implied wellness copy and calorie/carb claims without a Serving Facts panel).
   - `27 C.F.R. § 7.128` literal text vs. `ttb_specialist_barrel_review` (BAM Ch. 4: distilled-spirits/cocktail terms overshadowing the malt beverage class designation).

4. **Hybrid LLM-Extractor + Contestable API (`juris serve`) & Compiled SDKs**:
   Feed structured facts extracted by a Vision LLM (plus a boolean precedent risk flag from searching approved/rejected labels in TTB's Public COLA Registry) into `juris serve` or a compiled Python/TypeScript/Rust SDK (`60` Z3-synthesized boundary tests per language):
   ```bash
   juris serve examples/15_ttb_cola_label_approval/ttb_cola_malt_beverage.law.md --bind 127.0.0.1:8080
   juris compile examples/15_ttb_cola_label_approval/ttb_cola_malt_beverage.law.md --target typescript --package ./sdk/ttb-cola-ts
   ```
   - `POST /intake`: Kleene 3-valued intake skips 19/21 fields for intrastate `< 0.5% ABV` products and skips all 14 federal Part 7 COLA fields for intrastate `>= 0.5% ABV` products (asking only the 4 Part 16 Health Warning questions).
   - `POST /decide` on `cola_preflight_review`: Clean labels flagged by the LLM COLA Registry check (`llm_cola_precedent_flag: true`) return `NeedsAdjudication` (`TtbAlfdSpecialist`) rather than a false statutory rejection.
   - `POST /recourse` (`flip_to: true`): Automatically computes minimal concrete edits to make a failing label compliant (e.g., for an oversized `4.5 mm` ABV font on a 16 oz can, Z3 returns both valid fixes: shrink `abv_font_mm` into `[2.0, 3.0]` OR omit optional `abv_stated`).

## Scope Notice
Models core federal malt-beverage COLA rules (`27 C.F.R. Parts 7 & 16`) as a proof of concept. Wine (`Part 4`), distilled spirits (`Part 5`), state-level brand registration rules, visual PDF/OCR cap-height measurement, and Public COLA Registry retrieval/embedding pipelines are outside this standalone `.law.md` file (the latter two feed structured inputs into `MaltBeverageLabel`).
