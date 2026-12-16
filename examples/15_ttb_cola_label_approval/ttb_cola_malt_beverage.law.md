# Showcase 15: TTB Malt Beverage COLA Pre-Flight Compliance & Specialist Review (27 C.F.R. Parts 7 & 16)

This literate `.law.md` specification encodes federal Alcohol and Tobacco Tax and Trade Bureau (TTB)
Certificate of Label Approval (COLA) compliance rules for malt beverages under **27 C.F.R. Part 7**
(T.D. TTB-176 Modernization) and the Alcoholic Beverage Labeling Act Health Warning rules under
**27 C.F.R. Part 16** (`27 U.S.C. §§ 205(e), 215`).

It demonstrates the three-layer architecture for alcohol label pre-flight tooling:
1. **Deterministic Regulatory Rules (`pure rule`)**: Exact statutory/regulatory requirements pinned to
   live Title 27 eCFR XML via `#[cfr("...")]` and `#[provision_hash("...")]` (`juris sync`), including
   hard-to-remember traps like bold-only `"GOVERNMENT WARNING:"` headers (`§ 16.22(a)(2)`), **maximum**
   ABV font size caps (`§ 7.53(b)`), the asymmetric `0.5%` ABV tolerance cliff (`§ 7.65(c)`), `< 0.5%`
   `"beer"`/`"ale"` naming bans (`§ 7.145(c)`), sulfites at `>= 10 ppm` (`§ 7.63(b)(3)`), formula +
   statement-of-composition triggers (`§§ 7.28, 7.144, 7.147`), and the U.S. `"Pilsner"` proviso (`§ 7.146(a)`).
2. **Known TTB Specialist Interpretations (`interpretation` + `juris exposure`)**: Models real-world
   divergences between literal 27 C.F.R. text and stricter TTB ALFD specialist Needs Correction practice
   (e.g., implied wellness copy & Serving Facts panels under `§ 7.129` / TTB Rulings 2004-1 & 2013-2,
   and distilled-spirits term prominence under `§ 7.128` / BAM Ch. 4).
3. **LLM COLA Registry Flag Surface (`discretionary`)**: Separates guaranteed statutory rejections from
   probabilistic `"hey, you might have an issue"` warnings fed by a vision/text LLM inspecting artwork
   against approved/rejected labels in the TTB Public COLA Registry.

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
    ApprovedClear,
    ExemptIntrastate,
    HardRejection,
}

struct MaltBeverageLabel {
    interstate_commerce: Bool,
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
    has_formula_and_composition: Bool,
    geo_claim: GeoOriginClaim,
    has_geo_qualifier_or_origin: Bool,
    llm_cola_precedent_flag: Bool,
}
```

---

## 2. Alcoholic Beverage Health Warning Statement (27 C.F.R. Part 16)

Under the Alcoholic Beverage Labeling Act (`27 U.S.C. § 215` and `27 C.F.R. §§ 16.10, 16.21, 16.22`),
**every** domestic or imported beverage with `actual_abv >= 0.5%` must display the verbatim Surgeon
General warning—even if sold purely intrastate. A notorious COLA rejection trap in `§ 16.22(a)(2)`:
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

Section `7.53(a)` sets minimum mandatory type heights (`1 mm` for `<= 237 mL` / 8 fl oz; `2 mm` above).
Section `7.53(b)` sets a **maximum** type height for alcohol content statements (whether mandatory or
optional): `3 mm` for containers `<= 40 fl oz` (`1,183 mL`) and `4 mm` for larger containers.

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

- Under `§ 7.63(a)(3)`, alcohol content is **mandatory** if any alcohol comes from added nonbeverage
  flavors or ingredients (other than hops extract).
- Under `§ 7.65(c)`, malt beverages `>= 0.5% ABV` get a `±0.3%` tolerance, **except** a product labeled
  `>= 0.5% ABV` may never actually contain `< 0.5% ABV` regardless of tolerance.
- Under `§ 7.65(b)(2)` & `(e)`, malt beverages `< 0.5% ABV` get **zero tolerance**.
- Under `§ 7.145(c)`, products `< 0.5% ABV` may **not** use `"beer"`, `"ale"`, `"lager"`, `"porter"`,
  or `"stout"` as their class designation (they must use `"malt beverage"`, `"cereal beverage"`, or `"near beer"`).

```juris
#[cite("27 C.F.R. § 7.65(b)-(c) — Alcohol Content Statement & Asymmetric Tolerance Rules")]
#[cfr("/us/cfr/t27/s7.65")]
#[provision_hash("a88eec5e7c75c0b4")]
pure rule abv_statement_compliant(label: MaltBeverageLabel) -> Bool {
    if label.has_nonbeverage_flavor_alcohol && !label.abv_stated {
        false
    } else if !label.abv_stated {
        true
    } else if label.abv_font_mm < mandatory_min_font_mm(label.container_ml)
        || label.abv_font_mm > abv_max_font_mm(label.container_ml)
    {
        false
    } else if label.stated_abv >= 0.5% {
        label.actual_abv >= 0.5%
            && (label.actual_abv - label.stated_abv) <= 0.3%
            && (label.stated_abv - label.actual_abv) <= 0.3%
    } else {
        label.actual_abv < 0.5% && label.actual_abv == label.stated_abv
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

### 3.3 Mandatory Core Info, Sulfites, Formulas & Geographical Names (`27 C.F.R. §§ 7.28, 7.63, 7.144, 7.146, 7.147`)

```juris
#[cite("27 C.F.R. § 7.63(a)-(b) — Mandatory Core Info & Sulfite Disclosure (>= 10 ppm)")]
#[cfr("/us/cfr/t27/s7.63")]
#[provision_hash("bae03df976848680")]
pure rule mandatory_disclosures_compliant(label: MaltBeverageLabel) -> Bool {
    label.has_mandatory_core_info
        && label.mandatory_font_mm >= mandatory_min_font_mm(label.container_ml)
        && (label.sulfites_ppm < 10 || label.declares_sulfites)
}

#[cite("27 C.F.R. §§ 7.28, 7.144, 7.147 — Traditional Adjunct Modifiers vs. Specialty Formula & Composition")]
#[cfr("/us/cfr/t27/s7.147")]
#[provision_hash("e6528e8099a8e33f")]
pure rule formula_and_composition_compliant(label: MaltBeverageLabel) -> Bool {
    match label.ingredient_profile {
        IngredientProfile::Traditional => true,
        IngredientProfile::ExemptAdjunct => label.has_formula_and_composition,
        IngredientProfile::NonExemptSpecialty => label.has_formula_and_composition,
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

## 4. Master Deterministic Gate & Hybrid LLM/Specialist Review (`27 C.F.R. § 7.21`)

Notice the `require` ordering for **Kleene 3-valued Adaptive Intake**:
1. Check Part 16 Health Warning first (applies to every beverage `>= 0.5% ABV`).
2. If `interstate_commerce == false`, short-circuit immediately under `27 C.F.R. § 7.21(c)`—no federal
   COLA is required, so Part 7 questions (`abv_font_mm`, `sulfites_ppm`, `geo_claim`, etc.) are never asked.
3. For interstate shipments, enforce all deterministic Part 7 rules, then pass clean labels through the
   `discretionary` screen so an LLM-generated COLA Registry precedent risk flag surfaces a `"hey, you might
   have an issue"` warning without fabricating a hard statutory violation.

```juris
#[cite("27 C.F.R. § 7.21 & Part 16 — Deterministic Federal Label Compliance Gate")]
#[cfr("/us/cfr/t27/s7.21")]
#[provision_hash("6c7ffebd9c6c0003")]
pure rule cola_deterministic_compliant(label: MaltBeverageLabel) -> Bool {
    require health_warning_compliant(label) else return false;
    if !label.interstate_commerce {
        true
    } else {
        mandatory_disclosures_compliant(label)
            && abv_statement_compliant(label)
            && sub_half_percent_class_compliant(label)
            && formula_and_composition_compliant(label)
            && geographical_claim_compliant(label)
    }
}

#[cite("27 C.F.R. §§ 7.21, 7.28, 7.122 — Pre-Flight COLA Review with LLM Precedent Risk Screen")]
#[cfr("/us/cfr/t27/s7.28")]
#[provision_hash("0c2c17f1ad91b0ba")]
rule cola_preflight_review(label: MaltBeverageLabel) -> ColaOutcome ! Discretionary<TtbAlfdSpecialist> {
    require cola_deterministic_compliant(label) else return ColaOutcome::HardRejection;
    require label.interstate_commerce else return ColaOutcome::ExemptIntrastate;

    discretionary("TTB ALFD Specialist & LLM COLA Registry Risk Screen (27 C.F.R. § 7.122)")
        adjudicator TtbAlfdSpecialist
        returns ColaOutcome
        factors [
            "LLM comparison against approved/rejected labels in the TTB Public COLA Registry",
            "implied health/wellness or misleading consumer impression under 27 C.F.R. § 7.122",
            "fanciful name or artwork prominence relative to mandatory class designation"
        ]
    {
        safe_harbor "No LLM Precedent Risk Flag"
            when !label.llm_cola_precedent_flag
            => ColaOutcome::ApprovedClear;

        ask("LLM COLA Registry scan flagged a potential specialist issue—does this label pass TTB ALFD discretionary review?")
    }
}
```

---

## 5. Known TTB Specialist Interpretations (`interpretation` & `juris exposure`)

These two rules model the exact gap CB described: copy that looks compliant on a literal read of
`27 C.F.R. Part 7`, yet routinely triggers a **TTB Needs Correction** notice from ALFD specialists.
Run `juris exposure` to extract concrete divergence flip witnesses between literal CFR text and
strict TTB specialist practice.

```juris
#[cite("27 C.F.R. § 7.129 — Health-Related Statements (Literal Regulatory Baseline)")]
#[cfr("/us/cfr/t27/s7.129")]
#[provision_hash("9660f8ecb5afb516")]
pure rule health_claim_compliant(
    has_explicit_disease_claim: Bool,
    has_implied_wellness_claim: Bool,
    has_calorie_or_carb_claim: Bool,
    has_serving_facts_panel: Bool,
) -> Bool {
    // Literal § 7.129(a)(1) excludes numerical calorie/carb/protein/fat statements from nutritional claims
    // and § 7.129(b)(2) bars unsubstantiated disease/therapeutic claims.
    !has_explicit_disease_claim
}

#[cite("27 C.F.R. § 7.129 & TTB Rulings 2004-1 / 2013-2 — Strict Specialist Review")]
#[cfr("/us/cfr/t27/s7.129")]
#[provision_hash("9660f8ecb5afb516")]
interpretation ttb_specialist_health_review of health_claim_compliant
  by "TTB ALFD Specialist Practice (Rulings 2004-1 & 2013-2)"
(
    has_explicit_disease_claim: Bool,
    has_implied_wellness_claim: Bool,
    has_calorie_or_carb_claim: Bool,
    has_serving_facts_panel: Bool,
) -> Bool
{
    !has_explicit_disease_claim
        && !has_implied_wellness_claim
        && (!has_calorie_or_carb_claim || has_serving_facts_panel)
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

## 6. Formal Verification Properties (Z3 + Zero-`sorry` Lean 4.36)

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

verify "No interstate malt beverage with >= 10 ppm sulfites passes without declaring sulfites" {
    forall label: MaltBeverageLabel
        where label.interstate_commerce
            && label.sulfites_ppm >= 10
            && !label.declares_sulfites
    {
        !cola_deterministic_compliant(label)
    }
}

verify "No interstate malt beverage labeled >= 0.5% ABV passes if actual ABV is below 0.5%" {
    forall label: MaltBeverageLabel
        where label.interstate_commerce
            && label.abv_stated
            && label.stated_abv >= 0.5%
            && label.actual_abv < 0.5%
    {
        !cola_deterministic_compliant(label)
    }
}

verify "No interstate malt beverage below 0.5% ABV passes while using a beer/ale/lager class name" {
    forall label: MaltBeverageLabel
        where label.interstate_commerce
            && label.actual_abv < 0.5%
            && label.uses_beer_class_name
    {
        !cola_deterministic_compliant(label)
    }
}

verify "No interstate specialty malt beverage passes without approved formula and composition statement" {
    forall label: MaltBeverageLabel
        where label.interstate_commerce
            && label.ingredient_profile == IngredientProfile::NonExemptSpecialty
            && !label.has_formula_and_composition
    {
        !cola_deterministic_compliant(label)
    }
}

verify "No interstate malt beverage with stated ABV exceeds the 27 CFR 7.53(b) maximum font ceiling" {
    forall label: MaltBeverageLabel
        where label.interstate_commerce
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
test "Compliant 16 oz (473 mL) U.S. craft Pilsner clears deterministic and pre-flight review" {
    let label = MaltBeverageLabel {
        interstate_commerce: true,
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
        has_formula_and_composition: false,
        geo_claim: GeoOriginClaim::UsPilsnerException,
        has_geo_qualifier_or_origin: false,
        llm_cola_precedent_flag: false,
    };
    assert_eq(cola_deterministic_compliant(label), true);
    assert_eq(cola_preflight_review(label), ColaOutcome::ApprovedClear);
}

test "Bold health warning body fails 27 CFR 16.22(a)(2) even when text and size are valid" {
    let label = MaltBeverageLabel {
        interstate_commerce: true,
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
        has_formula_and_composition: false,
        geo_claim: GeoOriginClaim::NoGeoClaim,
        has_geo_qualifier_or_origin: false,
        llm_cola_precedent_flag: false,
    };
    assert_eq(cola_deterministic_compliant(label), false);
    assert_eq(cola_preflight_review(label), ColaOutcome::HardRejection);
}

test "Oversized 4.5 mm ABV font on a 16 oz can fails 27 CFR 7.53(b)(2) 3 mm ceiling" {
    let label = MaltBeverageLabel {
        interstate_commerce: true,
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
        has_formula_and_composition: false,
        geo_claim: GeoOriginClaim::GenericStyle,
        has_geo_qualifier_or_origin: false,
        llm_cola_precedent_flag: false,
    };
    assert_eq(cola_deterministic_compliant(label), false);
}

test "Asymmetric 0.5% ABV cliff rejects 0.6% stated / 0.4% actual despite 0.2% delta" {
    let label = MaltBeverageLabel {
        interstate_commerce: true,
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
        has_formula_and_composition: false,
        geo_claim: GeoOriginClaim::NoGeoClaim,
        has_geo_qualifier_or_origin: false,
        llm_cola_precedent_flag: false,
    };
    assert_eq(cola_deterministic_compliant(label), false);
}

test "Intrastate taproom-only 16 oz beer is exempt from federal COLA when Part 16 warning is valid" {
    let label = MaltBeverageLabel {
        interstate_commerce: false,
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
        has_formula_and_composition: false,
        geo_claim: GeoOriginClaim::NonGenericRegional,
        has_geo_qualifier_or_origin: false,
        llm_cola_precedent_flag: true,
    };
    assert_eq(cola_preflight_review(label), ColaOutcome::ExemptIntrastate);
}

test "Deterministically clean label with LLM COLA Registry precedent risk suspends for specialist review" {
    let label = MaltBeverageLabel {
        interstate_commerce: true,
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
        has_formula_and_composition: true,
        geo_claim: GeoOriginClaim::NonGenericRegional,
        has_geo_qualifier_or_origin: true,
        llm_cola_precedent_flag: true,
    };
    assert_eq(cola_deterministic_compliant(label), true);
    let r = cola_preflight_review(label);
    assert_needs_adjudication(r);
}
```
