# Showcase 13: 3D Preemption, Statutory Ambiguity Exposure & Hohfeldian Delegation Cascades

This literate `.law.md` specification encodes three foundational constitutional and administrative-law structures:
1. **3D Preemption** (`floor`, `ceiling`, `field`) proved sound by Z3,
2. **Competing Statutory Interpretations** quantified by Z3 `MaxSMT` (`juris exposure`), and
3. **Hohfeldian `power` / `immunity` delegation chains** with transitive vacatur analysis (`juris cascade`).

---

## 1. Parties & Judicial Precedent

```juris
party Congress, EPA, StateAgency, Citizen;

#[cite("467 U.S. 837 (1984)")]
holding chevron_1984
  court SupremeCourt
  decided 1984-06-25
  interprets "5 U.S.C. § 706";

#[cite("603 U.S. 369 (2024)")]
holding loper_bright_2024
  court SupremeCourt
  decided 2024-06-28
  overrules chevron_1984
  interprets "5 U.S.C. § 706";

#[cite("9th Cir. 2021")]
holding ca9_per_call_damages
  court Appellate(CA9)
  decided 2021-05-14
  interprets tcpa_statutory_damages;

#[cite("11th Cir. 2022")]
holding ca11_per_action_damages
  court Appellate(CA11)
  decided 2022-03-09
  interprets tcpa_statutory_damages;
```

---

## 2. 3D Federal Preemption (`floor`, `ceiling`, `field`)

### 2.1 Floor Preemption: Federal Minimum Wage (29 U.S.C. § 206)

States may set a **higher** minimum wage, never a lower one.

```juris
domain Labor;
authority Statute(Federal) floor;

#[cite("29 U.S.C. § 206(a)(1)(C)")]
pure rule minimum_wage(tipped: Bool) -> Money<USD> {
    if tipped { $2.13 } else { $7.25 }
}

authority Statute(State: CA);

#[cite("Cal. Lab. Code § 1182.12")]
pure rule ca_minimum_wage(tipped: Bool) -> Money<USD> overrides minimum_wage {
    // California eliminates the tip credit and exceeds the federal floor in every case.
    $16.50
}
```

### 2.2 Ceiling Preemption: Federal Statutory Fee Cap

States may impose a **lower** fee, never a higher one.

```juris
domain Banking;
authority Statute(Federal) ceiling;

#[cite("12 U.S.C. § 85 (model ceiling)")]
pure rule max_origination_fee(loan: Money<USD> in $0.00..=$100_000.00) -> Money<USD> {
    $500.00
}

authority Statute(State: NY);

#[cite("N.Y. Banking Law § 14-a (model)")]
pure rule ny_origination_fee(loan: Money<USD> in $0.00..=$100_000.00) -> Money<USD> overrides max_origination_fee {
    let pct_fee = loan * 5%;
    if pct_fee > $250.00 { $250.00 } else { pct_fee }
}
```

### 2.3 Field Preemption: Federal Nuclear Safety Occupation (42 U.S.C. § 2011)

Any lower-authority rule or deontic declaration in `domain NuclearSafety` is rejected at compile time with `E0304`.

```juris
domain NuclearSafety;
authority Statute(Federal) field;

#[cite("42 U.S.C. § 2021")]
pure rule reactor_licensing_required(thermal_mw: Int in 0..=5_000) -> Bool {
    thermal_mw > 0
}
```

---

## 3. First-Class Statutory Ambiguity (`interpretation`) & Z3 `juris exposure`

Section 227(b)(3) of the Telephone Consumer Protection Act creates a massive statutory damages ambiguity: does "$500 in damages for each such violation" scale per robocall or per consolidated action?

```juris
domain Telecom;
authority Statute(Federal);

#[cite("47 U.S.C. § 227(b)(3)(B)")]
pure rule tcpa_statutory_damages(calls: Int in 0..=10_000, willful: Bool) -> Money<USD> {
    let base = $500.00 * calls;
    if willful { base * 3 } else { base }
}

#[cite("47 U.S.C. § 227(b)(3)(B) — Per-Call Reading")]
interpretation tcpa_per_call of tcpa_statutory_damages
  by "Plaintiff / CA9"
  follows ca9_per_call_damages
(calls: Int in 0..=10_000, willful: Bool) -> Money<USD>
{
    let base = $500.00 * calls;
    if willful { base * 3 } else { base }
}

#[cite("47 U.S.C. § 227(b)(3)(B) — Per-Action Reading")]
interpretation tcpa_per_action of tcpa_statutory_damages
  by "Defendant / CA11"
  follows ca11_per_action_damages
(calls: Int in 0..=10_000, willful: Bool) -> Money<USD>
{
    if calls == 0 {
        $0.00
    } else if willful {
        $1_500.00
    } else {
        $500.00
    }
}
```

---

## 4. Hohfeldian `power` / `immunity` & Transitive Delegation Cascades

```juris
domain ConstitutionalRights;
authority Constitution non_derogable;

#[cite("U.S. Const. amend. IV")]
deontic FourthAmendmentShield(citizen: Party) {
    immunity warrantless_search_shield:
        bearer citizen
        immune_from WarrantlessSearch
}

domain Environmental;
authority Statute(Federal) floor;

#[cite("42 U.S.C. § 7411")]
deontic CleanAirActDelegation(epa: Party, citizen: Party) {
    power emissions_rulemaking:
        bearer epa
        beneficiary citizen
        delegates RegulateEmissions
}

authority Regulation(Federal: EPA);

#[cite("40 C.F.R. § 60.5700")]
pure rule epa_carbon_standard(tons: Int in 0..=1_000_000) -> Money<USD>
  delegated_by CleanAirActDelegation::emissions_rulemaking
{
    if tons > 10_000 { $50.00 * (tons - 10_000) } else { $0.00 }
}

#[cite("40 C.F.R. § 60.5700 — Broad Agency Reading")]
interpretation epa_broad_emissions of epa_carbon_standard
  by "EPA"
  follows loper_bright_2024
  delegated_by epa_carbon_standard
(tons: Int in 0..=1_000_000) -> Money<USD>
{
    $50.00 * tons
}

authority Regulation(State: CA);

#[cite("Cal. Code Regs. tit. 17")]
pure rule ca_delegated_enforcement(tons: Int in 0..=1_000_000) -> Money<USD>
  delegated_by epa_carbon_standard
{
    epa_carbon_standard(tons)
}
```

---

## 5. Formal Verification & Regression Tests

```juris
verify "All federal floor and ceiling overrides are universally sound" {
    preemption_sound
}

verify "Zero zombie precedent citations remain in live rules or interpretations" {
    no_zombie_precedent
}

verify "CleanAirActDelegation has no Catch-22 or constitutional immunity conflicts" {
    deontic_consistent CleanAirActDelegation
}

test "3D preemption overrides and competing TCPA interpretations evaluate exactly" {
    assert_eq(ca_minimum_wage(true), $16.50);
    assert_eq(ny_origination_fee($10_000.00), $250.00);
    assert_eq(tcpa_per_call(100, true), $150_000.00);
    assert_eq(tcpa_per_action(100, true), $1_500.00);
    assert_eq(ca_delegated_enforcement(10_500), $25_000.00);
}
```
