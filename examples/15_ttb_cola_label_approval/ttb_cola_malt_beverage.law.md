# Showcase 15: TTB Malt Beverage COLA Pre-Flight Compliance & Specialist Review (27 C.F.R. Parts 7 & 16)

This literate `.law.md` specification encodes a **post-classification pre-flight screening model** for
federal Alcohol and Tobacco Tax and Trade Bureau (TTB) Certificate of Label Approval (COLA) rules
governing malt beverages under **27 C.F.R. Part 7** (T.D. TTB-176 Modernization) and the Alcoholic
Beverage Labeling Act Health Warning rules under **27 C.F.R. Part 16** (`27 U.S.C. §§ 205(e), 215`).

> **Upstream Classification & Non-Authoritative Scope Notice:**
> Input booleans and enums (e.g., `has_mandatory_core_info`, `ingredient_profile`, `geo_claim`,
> `has_explicit_disease_claim`, `implies_contains_spirits`) represent **pre-classified facts** supplied
> by a compliance reviewer, lab report, or PDF/vision extractor. `juris` verifies downstream numeric
> thresholds, tolerances, and structural requirements over those inputs—it cannot inspect artwork
> legibility/contrast or grant legal safe harbor with TTB. A `PreFlightPassedNoFlags` outcome is an
> advisory pre-flight pass only, **not** TTB COLA approval.

---

## 1. Regulatory Authority, Fact Schema & Adjudicator

```juris
authority Regulation(Federal);
domain AlcoholLabeling;
adjudicator TtbAlfdSpecialist;

enum IngredientProfile {
    Traditional,
    ExemptAdjunct,
    NonExemptSpecialty,
}

enum GeoOriginClaim {
    NoGeoClaim,
    GenericStyle,
    UsPilsnerException,
    NonGenericRegional,
}

enum ColaOutcome {
    PreFlightPassedNoFlags,
    NoFederalColaRequired,
    DeterministicViolation,
}

struct MaltBeverageLabel {
    interstate_commerce: Bool,
    destination_state_requires_cola: Bool,
    destination_state_has_similar_labeling_law: Bool,
    container_ml: Int in 50..=50_000,
    has_mandatory_core_info: Bool,
    mandatory_font_mm: Decimal in 0.0..=20.0,
    actual_abv: Percent in 0.0%..=25.0%,
    abv_stated: Bool,
    stated_abv: Percent in 0.0%..=25.0%,
    abv_font_mm: Decimal in 0.0..=20.0,
    has_nonbeverage_flavor_alcohol: Bool,
    uses_beer_class_name: Bool,
    has_verbatim_health_warning: Bool,
    warning_header_bold_only: Bool,
    warning_font_mm: Decimal in 0.0..=20.0,
    warning_chars_per_inch: Int in 1..=60,
    sulfites_ppm: Int in 0..=500,
    declares_sulfites: Bool,
    ingredient_profile: IngredientProfile,
    has_adjunct_modifier: Bool,
    has_approved_formula: Bool,
    has_statement_of_composition: Bool,
    geo_claim: GeoOriginClaim,
    has_geo_qualifier_or_origin: Bool,
    has_explicit_disease_claim: Bool,
    has_implied_wellness_claim: Bool,
    has_calorie_or_carb_claim: Bool,
    has_average_analysis_or_serving_facts: Bool,
    implies_contains_spirits: Bool,
    references_barrel_or_cocktail: Bool,
    spirits_term_overshadows_class: Bool,
    llm_cola_precedent_flag: Bool,
}
```

---

## 2. Alcoholic Beverage Health Warning Statement (27 C.F.R. Part 16)

Under the Alcoholic Beverage Labeling Act (`27 U.S.C. § 215` and `27 C.F.R. §§ 16.10, 16.21, 16.22`),
**every** domestic or imported beverage with `actual_abv >= 0.5%` must display the verbatim Surgeon
General warning—even if no federal Part 7 COLA is required. Under `§ 16.22(a)(2)`,
`"GOVERNMENT WARNING:"` must be ALL CAPS and **bold**, while the remainder of the warning text
**may not** appear in bold type.

```juris
#[cite("27 C.F.R. § 16.22(b) — Health Warning Minimum Type Size by Container Volume")]
#[cfr("/us/cfr/t27/s16.22")]
#[provision_hash("189f9e013d9409a2")]
pure rule warning_min_font_mm(container_ml: Int in 50..=50_000) -> Decimal {
    if container_ml <= 237 {
        1.0
    } else if container_ml <= 3_000 {
        2.0
    } else {
        3.0
    }
}

#[cite("27 C.F.R. § 16.22(a)(4) — Health Warning Maximum Characters Per Inch")]
#[cfr("/us/cfr/t27/s16.22")]
#[provision_hash("189f9e013d9409a2")]
pure rule warning_max_chars_per_inch(container_ml: Int in 50..=50_000) -> Int {
    if container_ml <= 237 {
        40
    } else if container_ml <= 3_000 {
        25
    } else {
        12
    }
}

#[cite("27 C.F.R. §§ 16.21, 16.22 — Mandatory Health Warning Compliance")]
#[cfr("/us/cfr/t27/s16.21")]
#[provision_hash("89bb61cd13243656")]
pure rule health_warning_compliant(label: MaltBeverageLabel) -> Bool {
    if label.actual_abv < 0.5% {
        true
    } else {
        label.has_verbatim_health_warning
            && label.warning_header_bold_only
            && label.warning_font_mm >= warning_min_font_mm(label.container_ml)
            && label.warning_chars_per_inch <= warning_max_chars_per_inch(label.container_ml)
    }
}
```

---

## 3. Type Size Bounds, ABV Tolerances & Mandatory Disclosures (27 C.F.R. Part 7)

### 3.1 Minimum Mandatory Type Size & Maximum ABV Type Size (`27 C.F.R. § 7.53`)

```juris
#[cite("27 C.F.R. § 7.53(a) — Minimum Type Size for Mandatory Label Information")]
#[cfr("/us/cfr/t27/s7.53")]
#[provision_hash("e2967a49a8612dce")]
pure rule mandatory_min_font_mm(container_ml: Int in 50..=50_000) -> Decimal {
    if container_ml <= 237 {
        1.0
    } else {
        2.0
    }
}

#[cite("27 C.F.R. § 7.53(b) — Maximum Type Size Ceiling for Alcohol Content Statements")]
#[cfr("/us/cfr/t27/s7.53")]
#[provision_hash("e2967a49a8612dce")]
pure rule abv_max_font_mm(container_ml: Int in 50..=50_000) -> Decimal {
    if container_ml <= 1_183 {
        3.0
    } else {
        4.0
    }
}
```

### 3.2 Alcohol Content Statements, Asymmetric Tolerances & `< 0.5%` Class Ban (`27 C.F.R. §§ 7.65, 7.145`)

```juris
#[cite("27 C.F.R. §§ 7.53(a)-(b), 7.65(b)-(c) — Alcohol Content Statement, Type-Size Bounds & Tolerances")]
#[cfr("/us/cfr/t27/s7.65")]
#[provision_hash("a88eec5e7c75c0b4")]
pure rule abv_statement_compliant(label: MaltBeverageLabel) -> Bool {
    if label.has_nonbeverage_flavor_alcohol && !label.abv_stated {
        false
    } else if !label.abv_stated {
        true
    } else if label.abv_font_mm > abv_max_font_mm(label.container_ml)
        || (label.has_nonbeverage_flavor_alcohol
            && label.abv_font_mm < mandatory_min_font_mm(label.container_ml))
    {
        // § 7.53(b) maximum (3 mm / 4 mm) applies whether required or optional;
        // § 7.53(a) minimum (1 mm / 2 mm) applies only to mandatory ABV (§ 7.63(a)(3)).
        false
    } else if label.stated_abv >= 0.5% {
        label.actual_abv >= 0.5%
            && (label.actual_abv - label.stated_abv) <= 0.3%
            && (label.stated_abv - label.actual_abv) <= 0.3%
    } else {
        // § 7.65(b)(2): below 0.5% ABV, statement may be rounded to the nearest tenth (0.05% rounding)
        // with no additional tolerance beyond rounding and actual ABV strictly below 0.5%.
        label.actual_abv < 0.5%
            && (label.actual_abv - label.stated_abv) <= 0.05%
            && (label.stated_abv - label.actual_abv) <= 0.05%
    }
}

#[cite("27 C.F.R. § 7.145(c) — Prohibition on Beer/Ale/Lager Class Names Below 0.5% ABV")]
#[cfr("/us/cfr/t27/s7.145")]
#[provision_hash("ccc79a444c5f0ab3")]
pure rule sub_half_percent_class_compliant(label: MaltBeverageLabel) -> Bool {
    if label.actual_abv < 0.5% {
        !label.uses_beer_class_name
    } else {
        true
    }
}
```

### 3.3 Mandatory Core Info, Sulfites, Exempt Adjuncts vs. Specialty Formulas & Geo Names

Under **TTB Ruling 2015-1** and `27 C.F.R. § 7.144`, malt beverages fermented or flavored *only* with
exempt traditional ingredients (such as whole fruit, honey, or listed spices) do **not** require a
TTB formula—only a descriptive ingredient modifier (`has_adjunct_modifier`, e.g., `"Cherry Ale"`).
Only **`NonExemptSpecialty`** products require both an approved formula (`§ 7.28` / `27 C.F.R. § 25.55`)
and a statement of composition (`§ 7.147`).

```juris
#[cite("27 C.F.R. § 7.63(a)-(b) — Mandatory Core Info & Sulfite Disclosure (>= 10 ppm)")]
#[cfr("/us/cfr/t27/s7.63")]
#[provision_hash("bae03df976848680")]
pure rule mandatory_disclosures_compliant(label: MaltBeverageLabel) -> Bool {
    label.has_mandatory_core_info
        && label.mandatory_font_mm >= mandatory_min_font_mm(label.container_ml)
        && (label.sulfites_ppm < 10 || label.declares_sulfites)
}

#[cite("27 C.F.R. §§ 7.28, 7.144, 7.147 — Exempt Adjunct Modifiers vs. Specialty Formula & Composition")]
#[cfr("/us/cfr/t27/s7.147")]
#[provision_hash("e6528e8099a8e33f")]
pure rule formula_and_composition_compliant(label: MaltBeverageLabel) -> Bool {
    match label.ingredient_profile {
        IngredientProfile::Traditional => true,
        IngredientProfile::ExemptAdjunct => label.has_adjunct_modifier,
        IngredientProfile::NonExemptSpecialty => {
            label.has_approved_formula && label.has_statement_of_composition
        }
    }
}

#[cite("27 C.F.R. § 7.146 — Geographical Names & U.S. Pilsner Proviso")]
#[cfr("/us/cfr/t27/s7.146")]
#[provision_hash("fd53a0bb75c1f84d")]
pure rule geographical_claim_compliant(label: MaltBeverageLabel) -> Bool {
    match label.geo_claim {
        GeoOriginClaim::NoGeoClaim => true,
        GeoOriginClaim::GenericStyle => true,
        GeoOriginClaim::UsPilsnerException => true,
        GeoOriginClaim::NonGenericRegional => label.has_geo_qualifier_or_origin,
    }
}
```

---

## 4. Health & Spirits Claims + Competing TTB Specialist Interpretations (`juris exposure`)

Both `health_claim_compliant` (`27 C.F.R. § 7.129`) and `spirits_reference_compliant` (`27 C.F.R. § 7.128`)
are wired directly into `cola_deterministic_compliant` below. Their paired `interpretation` blocks model
stricter TTB ALFD specialist Needs Correction practice (TTB Rulings 2004-1 / 2013-2 and BAM Ch. 4) so
`juris exposure` quantifies exact fact patterns where literal regulatory text diverges from known
specialist pushback.

```juris
#[cite("27 C.F.R. § 7.129(a)-(b) — Health-Related Statements (Express & Implied CFR Baseline)")]
#[cfr("/us/cfr/t27/s7.129")]
#[provision_hash("9660f8ecb5afb516")]
pure rule health_claim_compliant(
    has_explicit_disease_claim: Bool,
    has_implied_wellness_claim: Bool,
    has_calorie_or_carb_claim: Bool,
    has_average_analysis_or_serving_facts: Bool,
) -> Bool {
    // Verbatim § 7.129(a)(1) & (b)(1)-(2) bars untrue/misleading health-related statements made
    // "expressly or by implication" as well as unsubstantiated specific health/disease claims,
    // while excluding numerical calorie/carb/protein/fat statements from § 7.129(a)(1).
    !has_explicit_disease_claim && !has_implied_wellness_claim
}

#[cite("27 C.F.R. § 7.129 & TTB Rulings 2004-1 / 2013-2 — Calorie/Carb Average Analysis or Serving Facts")]
#[cfr("/us/cfr/t27/s7.129")]
#[provision_hash("9660f8ecb5afb516")]
interpretation ttb_specialist_health_review of health_claim_compliant
  by "TTB Rulings 2004-1 (Statement of Average Analysis) & 2013-2 (Optional Serving Facts)"
(
    has_explicit_disease_claim: Bool,
    has_implied_wellness_claim: Bool,
    has_calorie_or_carb_claim: Bool,
    has_average_analysis_or_serving_facts: Bool,
) -> Bool
{
    // Under TTB Ruling 2004-1, calorie/carb claims require a Statement of Average Analysis;
    // TTB Ruling 2013-2 authorizes an optional Serving Facts panel as an alternative.
    !has_explicit_disease_claim
        && !has_implied_wellness_claim
        && (!has_calorie_or_carb_claim || has_average_analysis_or_serving_facts)
}

#[cite("27 C.F.R. § 7.128 — Distilled Spirits & Barrel-Aged References (Literal Regulatory Baseline)")]
#[cfr("/us/cfr/t27/s7.128")]
#[provision_hash("00f46a7a1cca29e8")]
pure rule spirits_reference_compliant(
    implies_contains_spirits: Bool,
    references_barrel_or_cocktail: Bool,
    spirits_term_overshadows_class: Bool,
) -> Bool {
    // Literal § 7.128(b)(3)-(4) permits cocktail fanciful names and truthful barrel-aging statements
    // provided the label does not falsely imply the malt beverage contains distilled spirits.
    !implies_contains_spirits
}

#[cite("27 C.F.R. § 7.128 & TTB BAM Ch. 4 — Strict Specialist Prominence Review")]
#[cfr("/us/cfr/t27/s7.128")]
#[provision_hash("00f46a7a1cca29e8")]
interpretation ttb_specialist_barrel_review of spirits_reference_compliant
  by "TTB ALFD Specialist Practice (BAM Ch. 4 Prominence)"
(
    implies_contains_spirits: Bool,
    references_barrel_or_cocktail: Bool,
    spirits_term_overshadows_class: Bool,
) -> Bool
{
    !implies_contains_spirits
        && (!references_barrel_or_cocktail || !spirits_term_overshadows_class)
}
```

---

## 5. Master Deterministic Gate & Advisory Pre-Flight Screen (`27 C.F.R. §§ 7.4, 7.21`)

Under the penultimate paragraph of `27 U.S.C. § 205(e)` (codified at `27 C.F.R. §§ 7.4(a), 7.21(b)-(c)`),
Part 7 distinguishes two separate federal triggers for domestically bottled malt beverages shipped in
interstate commerce:
1. **Substantive Part 7 labeling compliance (`27 C.F.R. § 7.4(a)`)** applies whenever the destination
   state imposes *similar* labeling or misbranding requirements—they need not be identical
   (`label.interstate_commerce && (label.destination_state_requires_cola || label.destination_state_has_similar_labeling_law)`).
2. **A federal COLA certificate (`27 C.F.R. § 7.21(b)`)** is required only when the destination state
   imposes identical-in-effect requirements for Subparts D–I (`label.interstate_commerce && label.destination_state_requires_cola`).
Part 16 Health Warnings still apply to all beverages `>= 0.5% ABV` regardless of state law.

Notice that `!label.llm_cola_precedent_flag` yields **`ColaOutcome::PreFlightPassedNoFlags`**—explicitly
an advisory pre-flight signal (NOT TTB approval), because an LLM false negative never confers legal
safe harbor with TTB.

```juris
#[cite("27 C.F.R. §§ 7.4(a), 7.21(b) & Part 16 — Deterministic Federal Label Compliance Gate")]
#[cfr("/us/cfr/t27/s7.21")]
#[provision_hash("6c7ffebd9c6c0003")]
pure rule cola_deterministic_compliant(label: MaltBeverageLabel) -> Bool {
    require health_warning_compliant(label) else return false;
    let part7_substantive_applies = label.interstate_commerce
        && (label.destination_state_requires_cola
            || label.destination_state_has_similar_labeling_law);
    if !part7_substantive_applies {
        true
    } else {
        mandatory_disclosures_compliant(label)
            && abv_statement_compliant(label)
            && sub_half_percent_class_compliant(label)
            && formula_and_composition_compliant(label)
            && geographical_claim_compliant(label)
            && health_claim_compliant(
                label.has_explicit_disease_claim,
                label.has_implied_wellness_claim,
                label.has_calorie_or_carb_claim,
                label.has_average_analysis_or_serving_facts,
            )
            && spirits_reference_compliant(
                label.implies_contains_spirits,
                label.references_barrel_or_cocktail,
                label.spirits_term_overshadows_class,
            )
    }
}

#[cite("27 C.F.R. §§ 7.21, 7.28, 7.122 — Advisory Pre-Flight COLA Screen with Specialist Escalation")]
#[cfr("/us/cfr/t27/s7.28")]
#[provision_hash("0c2c17f1ad91b0ba")]
rule cola_preflight_review(label: MaltBeverageLabel) -> ColaOutcome ! Discretionary<TtbAlfdSpecialist> {
    require cola_deterministic_compliant(label) else return ColaOutcome::DeterministicViolation;
    require label.interstate_commerce && label.destination_state_requires_cola
        else return ColaOutcome::NoFederalColaRequired;

    discretionary("TTB ALFD Specialist & LLM COLA Registry Risk Screen (27 C.F.R. § 7.122)")
        adjudicator TtbAlfdSpecialist
        returns ColaOutcome
        factors [
            "LLM comparison against approved/rejected labels in the TTB Public COLA Registry",
            "implied health/wellness or misleading consumer impression under 27 C.F.R. § 7.122",
            "fanciful name or artwork prominence relative to mandatory class designation"
        ]
    {
        safe_harbor "No LLM Precedent Warning Fired (Advisory Pre-Flight Only — Not Legal Approval)"
            when !label.llm_cola_precedent_flag
            => ColaOutcome::PreFlightPassedNoFlags;

        ask("LLM COLA Registry scan flagged a potential specialist issue—does this label pass TTB ALFD discretionary review?")
    }
}
```

---

## 6. Formal Verification Properties (Z3 + Zero-`sorry` Lean 4)

```juris
verify "Health Warning minimum type size is monotonic across container volumes" {
    forall v1: Int in 50..=50_000, v2: Int in 50..=50_000 where v1 <= v2 {
        warning_min_font_mm(v1) <= warning_min_font_mm(v2)
    }
}

verify "Health Warning max characters per inch never loosens on larger containers" {
    forall v1: Int in 50..=50_000, v2: Int in 50..=50_000 where v1 <= v2 {
        warning_max_chars_per_inch(v1) >= warning_max_chars_per_inch(v2)
    }
}

verify "Every compliant alcoholic beverage (>= 0.5% ABV) carries a valid Part 16 Health Warning" {
    forall label: MaltBeverageLabel
        where label.actual_abv >= 0.5% && cola_deterministic_compliant(label)
    {
        label.has_verbatim_health_warning
            && label.warning_header_bold_only
            && label.warning_font_mm >= warning_min_font_mm(label.container_ml)
    }
}

verify "No COLA-subject malt beverage with >= 10 ppm sulfites passes without declaring sulfites" {
    forall label: MaltBeverageLabel
        where label.interstate_commerce
            && label.destination_state_requires_cola
            && label.sulfites_ppm >= 10
            && !label.declares_sulfites
    {
        !cola_deterministic_compliant(label)
    }
}

verify "No COLA-subject malt beverage labeled >= 0.5% ABV passes if actual ABV is below 0.5%" {
    forall label: MaltBeverageLabel
        where label.interstate_commerce
            && label.destination_state_requires_cola
            && label.abv_stated
            && label.stated_abv >= 0.5%
            && label.actual_abv < 0.5%
    {
        !cola_deterministic_compliant(label)
    }
}

verify "No COLA-subject malt beverage below 0.5% ABV passes while using a beer/ale/lager class name" {
    forall label: MaltBeverageLabel
        where label.interstate_commerce
            && label.destination_state_requires_cola
            && label.actual_abv < 0.5%
            && label.uses_beer_class_name
    {
        !cola_deterministic_compliant(label)
    }
}

verify "Exempt traditional adjuncts (TTB Ruling 2015-1) do not require pre-COLA formula approval when modified" {
    forall label: MaltBeverageLabel
        where label.ingredient_profile == IngredientProfile::ExemptAdjunct
            && label.has_adjunct_modifier
            && !label.has_approved_formula
    {
        formula_and_composition_compliant(label)
    }
}

verify "No COLA-subject specialty malt beverage passes without both approved formula and statement of composition" {
    forall label: MaltBeverageLabel
        where label.interstate_commerce
            && label.destination_state_requires_cola
            && label.ingredient_profile == IngredientProfile::NonExemptSpecialty
            && (!label.has_approved_formula || !label.has_statement_of_composition)
    {
        !cola_deterministic_compliant(label)
    }
}

verify "No COLA-subject malt beverage with stated ABV exceeds the 27 CFR 7.53(b) maximum font ceiling" {
    forall label: MaltBeverageLabel
        where label.interstate_commerce
            && label.destination_state_requires_cola
            && label.abv_stated
            && label.abv_font_mm > abv_max_font_mm(label.container_ml)
    {
        !cola_deterministic_compliant(label)
    }
}
```

---

## 7. Concrete TTB COLA Regression Tests

```juris
test "Compliant 16 oz (473 mL) U.S. craft Pilsner clears deterministic and advisory pre-flight screen" {
    let label = MaltBeverageLabel {
        interstate_commerce: true,
        destination_state_requires_cola: true,
        destination_state_has_similar_labeling_law: true,
        container_ml: 473,
        has_mandatory_core_info: true,
        mandatory_font_mm: 2.5,
        actual_abv: 5.1%,
        abv_stated: true,
        stated_abv: 5.0%,
        abv_font_mm: 2.5,
        has_nonbeverage_flavor_alcohol: false,
        uses_beer_class_name: true,
        has_verbatim_health_warning: true,
        warning_header_bold_only: true,
        warning_font_mm: 2.0,
        warning_chars_per_inch: 22,
        sulfites_ppm: 4,
        declares_sulfites: false,
        ingredient_profile: IngredientProfile::Traditional,
        has_adjunct_modifier: false,
        has_approved_formula: false,
        has_statement_of_composition: false,
        geo_claim: GeoOriginClaim::UsPilsnerException,
        has_geo_qualifier_or_origin: false,
        has_explicit_disease_claim: false,
        has_implied_wellness_claim: false,
        has_calorie_or_carb_claim: false,
        has_average_analysis_or_serving_facts: false,
        implies_contains_spirits: false,
        references_barrel_or_cocktail: false,
        spirits_term_overshadows_class: false,
        llm_cola_precedent_flag: false,
    };
    assert_eq(cola_deterministic_compliant(label), true);
    assert_eq(cola_preflight_review(label), ColaOutcome::PreFlightPassedNoFlags);
}

test "TTB Ruling 2015-1 exempt cherry ale clears without a TTB formula when ingredient modifier is stated" {
    let label = MaltBeverageLabel {
        interstate_commerce: true,
        destination_state_requires_cola: true,
        destination_state_has_similar_labeling_law: true,
        container_ml: 355,
        has_mandatory_core_info: true,
        mandatory_font_mm: 2.0,
        actual_abv: 5.4%,
        abv_stated: true,
        stated_abv: 5.5%,
        abv_font_mm: 2.5,
        has_nonbeverage_flavor_alcohol: false,
        uses_beer_class_name: true,
        has_verbatim_health_warning: true,
        warning_header_bold_only: true,
        warning_font_mm: 2.0,
        warning_chars_per_inch: 20,
        sulfites_ppm: 0,
        declares_sulfites: false,
        ingredient_profile: IngredientProfile::ExemptAdjunct,
        has_adjunct_modifier: true,
        has_approved_formula: false,
        has_statement_of_composition: false,
        geo_claim: GeoOriginClaim::NoGeoClaim,
        has_geo_qualifier_or_origin: false,
        has_explicit_disease_claim: false,
        has_implied_wellness_claim: false,
        has_calorie_or_carb_claim: false,
        has_average_analysis_or_serving_facts: false,
        implies_contains_spirits: false,
        references_barrel_or_cocktail: false,
        spirits_term_overshadows_class: false,
        llm_cola_precedent_flag: false,
    };
    assert_eq(cola_deterministic_compliant(label), true);
    assert_eq(cola_preflight_review(label), ColaOutcome::PreFlightPassedNoFlags);
}

test "Bold health warning body fails 27 CFR 16.22(a)(2) even when text and size are valid" {
    let label = MaltBeverageLabel {
        interstate_commerce: true,
        destination_state_requires_cola: true,
        destination_state_has_similar_labeling_law: true,
        container_ml: 355,
        has_mandatory_core_info: true,
        mandatory_font_mm: 2.0,
        actual_abv: 6.5%,
        abv_stated: true,
        stated_abv: 6.5%,
        abv_font_mm: 2.5,
        has_nonbeverage_flavor_alcohol: false,
        uses_beer_class_name: true,
        has_verbatim_health_warning: true,
        warning_header_bold_only: false,
        warning_font_mm: 2.0,
        warning_chars_per_inch: 20,
        sulfites_ppm: 0,
        declares_sulfites: false,
        ingredient_profile: IngredientProfile::Traditional,
        has_adjunct_modifier: false,
        has_approved_formula: false,
        has_statement_of_composition: false,
        geo_claim: GeoOriginClaim::NoGeoClaim,
        has_geo_qualifier_or_origin: false,
        has_explicit_disease_claim: false,
        has_implied_wellness_claim: false,
        has_calorie_or_carb_claim: false,
        has_average_analysis_or_serving_facts: false,
        implies_contains_spirits: false,
        references_barrel_or_cocktail: false,
        spirits_term_overshadows_class: false,
        llm_cola_precedent_flag: false,
    };
    assert_eq(cola_deterministic_compliant(label), false);
    assert_eq(cola_preflight_review(label), ColaOutcome::DeterministicViolation);
}

test "Oversized 4.5 mm ABV font on a 16 oz can fails 27 CFR 7.53(b)(2) 3 mm ceiling" {
    let label = MaltBeverageLabel {
        interstate_commerce: true,
        destination_state_requires_cola: true,
        destination_state_has_similar_labeling_law: true,
        container_ml: 473,
        has_mandatory_core_info: true,
        mandatory_font_mm: 2.5,
        actual_abv: 7.0%,
        abv_stated: true,
        stated_abv: 7.0%,
        abv_font_mm: 4.5,
        has_nonbeverage_flavor_alcohol: false,
        uses_beer_class_name: true,
        has_verbatim_health_warning: true,
        warning_header_bold_only: true,
        warning_font_mm: 2.0,
        warning_chars_per_inch: 20,
        sulfites_ppm: 0,
        declares_sulfites: false,
        ingredient_profile: IngredientProfile::Traditional,
        has_adjunct_modifier: false,
        has_approved_formula: false,
        has_statement_of_composition: false,
        geo_claim: GeoOriginClaim::GenericStyle,
        has_geo_qualifier_or_origin: false,
        has_explicit_disease_claim: false,
        has_implied_wellness_claim: false,
        has_calorie_or_carb_claim: false,
        has_average_analysis_or_serving_facts: false,
        implies_contains_spirits: false,
        references_barrel_or_cocktail: false,
        spirits_term_overshadows_class: false,
        llm_cola_precedent_flag: false,
    };
    assert_eq(cola_deterministic_compliant(label), false);
}

test "Asymmetric 0.5% ABV cliff rejects 0.6% stated / 0.4% actual despite 0.2% delta" {
    let label = MaltBeverageLabel {
        interstate_commerce: true,
        destination_state_requires_cola: true,
        destination_state_has_similar_labeling_law: true,
        container_ml: 355,
        has_mandatory_core_info: true,
        mandatory_font_mm: 2.0,
        actual_abv: 0.4%,
        abv_stated: true,
        stated_abv: 0.6%,
        abv_font_mm: 2.0,
        has_nonbeverage_flavor_alcohol: false,
        uses_beer_class_name: false,
        has_verbatim_health_warning: false,
        warning_header_bold_only: false,
        warning_font_mm: 0.0,
        warning_chars_per_inch: 20,
        sulfites_ppm: 0,
        declares_sulfites: false,
        ingredient_profile: IngredientProfile::Traditional,
        has_adjunct_modifier: false,
        has_approved_formula: false,
        has_statement_of_composition: false,
        geo_claim: GeoOriginClaim::NoGeoClaim,
        has_geo_qualifier_or_origin: false,
        has_explicit_disease_claim: false,
        has_implied_wellness_claim: false,
        has_calorie_or_carb_claim: false,
        has_average_analysis_or_serving_facts: false,
        implies_contains_spirits: false,
        references_barrel_or_cocktail: false,
        spirits_term_overshadows_class: false,
        llm_cola_precedent_flag: false,
    };
    assert_eq(cola_deterministic_compliant(label), false);
}

test "Optional 1.5 mm ABV statement and 0.42% rounded to 0.4% both comply with 27 CFR 7.53(a) & 7.65(b)(2)" {
    // 1. Optional ABV (has_nonbeverage_flavor_alcohol == false) at 1.5 mm on a 355 mL can:
    //    § 7.53(a) 2 mm minimum applies only to mandatory ABV; § 7.53(b) 3 mm ceiling is respected.
    let optional_abv = MaltBeverageLabel {
        interstate_commerce: true,
        destination_state_requires_cola: true,
        destination_state_has_similar_labeling_law: true,
        container_ml: 355,
        has_mandatory_core_info: true,
        mandatory_font_mm: 2.0,
        actual_abv: 5.5%,
        abv_stated: true,
        stated_abv: 5.5%,
        abv_font_mm: 1.5,
        has_nonbeverage_flavor_alcohol: false,
        uses_beer_class_name: true,
        has_verbatim_health_warning: true,
        warning_header_bold_only: true,
        warning_font_mm: 2.0,
        warning_chars_per_inch: 20,
        sulfites_ppm: 0,
        declares_sulfites: false,
        ingredient_profile: IngredientProfile::Traditional,
        has_adjunct_modifier: false,
        has_approved_formula: false,
        has_statement_of_composition: false,
        geo_claim: GeoOriginClaim::NoGeoClaim,
        has_geo_qualifier_or_origin: false,
        has_explicit_disease_claim: false,
        has_implied_wellness_claim: false,
        has_calorie_or_carb_claim: false,
        has_average_analysis_or_serving_facts: false,
        implies_contains_spirits: false,
        references_barrel_or_cocktail: false,
        spirits_term_overshadows_class: false,
        llm_cola_precedent_flag: false,
    };
    assert_eq(cola_deterministic_compliant(optional_abv), true);

    // 2. Non-alcoholic malt beverage at 0.42% actual ABV rounded to 0.4% stated (§ 7.65(b)(2)):
    let na_rounded = MaltBeverageLabel {
        interstate_commerce: true,
        destination_state_requires_cola: true,
        destination_state_has_similar_labeling_law: true,
        container_ml: 355,
        has_mandatory_core_info: true,
        mandatory_font_mm: 2.0,
        actual_abv: 0.42%,
        abv_stated: true,
        stated_abv: 0.4%,
        abv_font_mm: 2.0,
        has_nonbeverage_flavor_alcohol: false,
        uses_beer_class_name: false,
        has_verbatim_health_warning: false,
        warning_header_bold_only: false,
        warning_font_mm: 0.0,
        warning_chars_per_inch: 20,
        sulfites_ppm: 0,
        declares_sulfites: false,
        ingredient_profile: IngredientProfile::Traditional,
        has_adjunct_modifier: false,
        has_approved_formula: false,
        has_statement_of_composition: false,
        geo_claim: GeoOriginClaim::NoGeoClaim,
        has_geo_qualifier_or_origin: false,
        has_explicit_disease_claim: false,
        has_implied_wellness_claim: false,
        has_calorie_or_carb_claim: false,
        has_average_analysis_or_serving_facts: false,
        implies_contains_spirits: false,
        references_barrel_or_cocktail: false,
        spirits_term_overshadows_class: false,
        llm_cola_precedent_flag: false,
    };
    assert_eq(cola_deterministic_compliant(na_rounded), true);
}

test "Distinguishes § 7.21(b) COLA trigger from § 7.4(a) substantive Part 7 similar-state-law jurisdiction" {
    // No identical COLA rule and no similar state labeling law -> NoFederalColaRequired when Part 16 passes
    let no_part7 = MaltBeverageLabel {
        interstate_commerce: true,
        destination_state_requires_cola: false,
        destination_state_has_similar_labeling_law: false,
        container_ml: 473,
        has_mandatory_core_info: false,
        mandatory_font_mm: 0.0,
        actual_abv: 5.5%,
        abv_stated: false,
        stated_abv: 0.0%,
        abv_font_mm: 0.0,
        has_nonbeverage_flavor_alcohol: false,
        uses_beer_class_name: true,
        has_verbatim_health_warning: true,
        warning_header_bold_only: true,
        warning_font_mm: 2.0,
        warning_chars_per_inch: 22,
        sulfites_ppm: 0,
        declares_sulfites: false,
        ingredient_profile: IngredientProfile::NonExemptSpecialty,
        has_adjunct_modifier: false,
        has_approved_formula: false,
        has_statement_of_composition: false,
        geo_claim: GeoOriginClaim::NonGenericRegional,
        has_geo_qualifier_or_origin: false,
        has_explicit_disease_claim: false,
        has_implied_wellness_claim: false,
        has_calorie_or_carb_claim: false,
        has_average_analysis_or_serving_facts: false,
        implies_contains_spirits: false,
        references_barrel_or_cocktail: false,
        spirits_term_overshadows_class: false,
        llm_cola_precedent_flag: true,
    };
    assert_eq(cola_preflight_review(no_part7), ColaOutcome::NoFederalColaRequired);

    // No COLA certificate required (§ 7.21(b)), BUT destination state has similar labeling law (§ 7.4(a)):
    // substantive Part 7 violation still returns DeterministicViolation!
    let similar_state = MaltBeverageLabel {
        interstate_commerce: true,
        destination_state_requires_cola: false,
        destination_state_has_similar_labeling_law: true,
        container_ml: 473,
        has_mandatory_core_info: false,
        mandatory_font_mm: 0.0,
        actual_abv: 5.5%,
        abv_stated: false,
        stated_abv: 0.0%,
        abv_font_mm: 0.0,
        has_nonbeverage_flavor_alcohol: false,
        uses_beer_class_name: true,
        has_verbatim_health_warning: true,
        warning_header_bold_only: true,
        warning_font_mm: 2.0,
        warning_chars_per_inch: 22,
        sulfites_ppm: 0,
        declares_sulfites: false,
        ingredient_profile: IngredientProfile::Traditional,
        has_adjunct_modifier: false,
        has_approved_formula: false,
        has_statement_of_composition: false,
        geo_claim: GeoOriginClaim::NoGeoClaim,
        has_geo_qualifier_or_origin: false,
        has_explicit_disease_claim: false,
        has_implied_wellness_claim: false,
        has_calorie_or_carb_claim: false,
        has_average_analysis_or_serving_facts: false,
        implies_contains_spirits: false,
        references_barrel_or_cocktail: false,
        spirits_term_overshadows_class: false,
        llm_cola_precedent_flag: false,
    };
    assert_eq(cola_preflight_review(similar_state), ColaOutcome::DeterministicViolation);
}

test "Deterministically clean label with LLM COLA Registry precedent risk suspends for specialist review" {
    let label = MaltBeverageLabel {
        interstate_commerce: true,
        destination_state_requires_cola: true,
        destination_state_has_similar_labeling_law: true,
        container_ml: 473,
        has_mandatory_core_info: true,
        mandatory_font_mm: 2.5,
        actual_abv: 6.2%,
        abv_stated: true,
        stated_abv: 6.0%,
        abv_font_mm: 2.5,
        has_nonbeverage_flavor_alcohol: false,
        uses_beer_class_name: true,
        has_verbatim_health_warning: true,
        warning_header_bold_only: true,
        warning_font_mm: 2.0,
        warning_chars_per_inch: 20,
        sulfites_ppm: 12,
        declares_sulfites: true,
        ingredient_profile: IngredientProfile::NonExemptSpecialty,
        has_adjunct_modifier: false,
        has_approved_formula: true,
        has_statement_of_composition: true,
        geo_claim: GeoOriginClaim::NonGenericRegional,
        has_geo_qualifier_or_origin: true,
        has_explicit_disease_claim: false,
        has_implied_wellness_claim: false,
        has_calorie_or_carb_claim: false,
        has_average_analysis_or_serving_facts: false,
        implies_contains_spirits: false,
        references_barrel_or_cocktail: false,
        spirits_term_overshadows_class: false,
        llm_cola_precedent_flag: true,
    };
    assert_eq(cola_deterministic_compliant(label), true);
    let r = cola_preflight_review(label);
    assert_needs_adjudication(r);
}
```
