# Showcase 13: 3D Preemption, Statutory Ambiguity Exposure & Hohfeldian Delegation Cascades

This literate `.law.md` specification demonstrates three structural modeling primitives in `juris`:
1. **3D Preemption (`floor`, `ceiling`, `field`)** checked statically (`E0304`/`E0305`) and via Z3 `preemption_sound` (modeling express numeric floors/ceilings and occupied regulatory fields—not implied obstacle/impossibility preemption),
2. **Competing Statutory Interpretations (`interpretation`)** quantified by Z3 SAT + `MaxSMT` (`juris exposure`), using the real Fair Debt Collection Practices Act (`15 U.S.C. § 1692k(a)(2)(A)`) per-action vs. per-violation statutory-damages cap litigation (*Harper*, 961 F.2d 1561; *Wright*, 22 F.3d 647), and
3. **Hohfeldian `power` / `immunity` delegation chains** with structural reachability tracing (`juris cascade`, which computes dependency reachability rather than judicial severability or remand-without-vacatur remedies under *Allied-Signal v. NRC*).

---

## 1. Parties & Judicial Precedent

```juris
party Congress, EPA, StateAgency, Citizen;

#[cite("Chevron U.S.A. Inc. v. NRDC, 467 U.S. 837 (1984)")]
holding chevron_1984
  court SupremeCourt
  decided 1984-06-25
  interprets "5 U.S.C. § 706";

#[cite("Loper Bright Enterprises v. Raimondo, 603 U.S. 369 (2024)")]
holding loper_bright_2024
  court SupremeCourt
  decided 2024-06-28
  overrules chevron_1984
  interprets "5 U.S.C. § 706";

#[cite("Harper v. Better Business Services, Inc., 961 F.2d 1561 (11th Cir. 1992)")]
holding harper_1992
  court Appellate(CA11)
  decided 1992-06-05
  interprets fdcpa_statutory_damages_cap;

#[cite("Wright v. Finance Service of Norwalk, Inc., 22 F.3d 647 (6th Cir. 1994) (en banc)")]
holding wright_1994
  court Appellate(CA6)
  decided 1994-04-14
  interprets fdcpa_statutory_damages_cap;
```

---

## 2. 3D Federal Preemption (`floor`, `ceiling`, `field`)

### 2.1 Floor Preemption: Federal Minimum Wage (`29 U.S.C. § 206(a)(1)(C)`)

For covered, non-exempt employees, states may set a **higher** total minimum wage, never a lower one
(assuming upstream FLSA coverage and exemption classification under `29 U.S.C. §§ 203, 213`). Under
`29 U.S.C. § 206(a)(1)(C)` and `29 U.S.C. § 203(m)(2)(A)(i)`, the federal total hourly wage floor is
`$7.25/hr` for both tipped and non-tipped workers (the `$2.13/hr` tipped cash wage is permissible only
when customer tips make up the `$5.12/hr` balance; employers must make up any shortfall to `$7.25/hr`).

```juris
domain Labor;
authority Statute(Federal) floor;

#[cite("29 U.S.C. §§ 206(a)(1)(C), 203(m)(2)(A)(i) — FLSA Total Hourly Minimum Wage Floor")]
pure rule minimum_wage(tipped: Bool) -> Money<USD> {
    if tipped { $7.25 } else { $7.25 }
}

authority Statute(State: CA);

#[cite("Cal. Lab. Code § 1182.12 — California 2026 Minimum Wage Override ($16.90/hr)")]
pure rule ca_minimum_wage(tipped: Bool) -> Money<USD> overrides minimum_wage {
    // California eliminates the tip credit and exceeds the $7.25 federal floor in every case.
    $16.90
}
```

### 2.2 Ceiling Preemption: Federal Cable Franchise Fee Cap (`47 U.S.C. § 542(b)`)

Under `47 U.S.C. § 542(b)` (Section 622(b) of the Communications Act), Congress caps local
franchising authority cable franchise fees at **5% of annual gross revenues** derived from cable
services. Local franchising authorities may unilaterally negotiate a **lower** fee (e.g., `3%`),
never a higher one.

```juris
domain TelecommunicationsFees;
authority Statute(Federal) ceiling;

#[cite("47 U.S.C. § 542(b) — Federal Cable Franchise Fee Ceiling (5% of Gross Cable Revenues)")]
pure rule federal_cable_franchise_cap(
    gross_cable_revenue: Money<USD> in $0.00..=$100_000_000.00,
) -> Money<USD> {
    gross_cable_revenue * 5%
}

authority Local;

#[cite("Municipal Cable Franchise Ordinance — 3% Franchise Fee")]
pure rule municipal_cable_franchise_fee(
    gross_cable_revenue: Money<USD> in $0.00..=$100_000_000.00,
) -> Money<USD> overrides federal_cable_franchise_cap {
    gross_cable_revenue * 3%
}
```

### 2.3 Field Preemption: Federal Radiological Reactor Safety Occupation (`42 U.S.C. § 2021`)

Under the Atomic Energy Act, federal law occupies the field of **radiological safety construction and
licensing** (`domain RadiologicalReactorSafety`), statically rejecting any lower-authority rule in
that domain with `E0304`. Note that real constitutional field-preemption disputes turn on where the
field boundary lies: *Pacific Gas & Electric Co. v. State Energy Resources Conservation & Development
Commission*, 461 U.S. 190 (1983) preserved state economic moratoriums, and *Silkwood v. Kerr-McGee
Corp.*, 464 U.S. 238 (1984) preserved state tort remedies.

```juris
domain RadiologicalReactorSafety;
authority Statute(Federal) field;

#[cite("42 U.S.C. § 2021 — Atomic Energy Act Radiological Safety Licensing")]
pure rule reactor_licensing_required(thermal_mw: Int in 0..=5_000) -> Bool {
    thermal_mw > 0
}
```

---

## 3. First-Class Statutory Ambiguity (`interpretation`) & Z3 `juris exposure`

Under the Fair Debt Collection Practices Act (`15 U.S.C. § 1692k(a)(2)(A)`), an individual plaintiff
may recover *"such additional damages as the court may allow, but not exceeding `$1,000`."* Note that
the actual award is discretionary up to that statutory ceiling; the litigation question in *Harper v.
Better Business Services, Inc.*, 961 F.2d 1561 (11th Cir. 1992) and *Wright v. Finance Service of
Norwalk, Inc.*, 22 F.3d 647 (6th Cir. 1994) (en banc) was whether the `$1,000` **statutory cap**
applies once **per action** or multiplies **per individual violation**.

```juris
domain ConsumerProtection;
authority Statute(Federal);

#[cite("15 U.S.C. § 1692k(a)(2)(A) — FDCPA Additional Statutory Damages Ceiling (Per-Action Baseline)")]
pure rule fdcpa_statutory_damages_cap(violations: Int in 0..=1_000) -> Money<USD> {
    if violations == 0 {
        $0.00
    } else {
        $1_000.00
    }
}

#[cite("15 U.S.C. § 1692k(a)(2)(A) — Per-Action Cap (Harper / Wright Controlling Reading)")]
interpretation fdcpa_per_action of fdcpa_statutory_damages_cap
  by "11th & 6th Circuits (Harper / Wright)"
  follows harper_1992, wright_1994
(violations: Int in 0..=1_000) -> Money<USD>
{
    if violations == 0 {
        $0.00
    } else {
        $1_000.00
    }
}

#[cite("15 U.S.C. § 1692k(a)(2)(A) — Plaintiff Per-Violation Reading (Rejected in Harper / Wright)")]
interpretation fdcpa_per_violation of fdcpa_statutory_damages_cap
  by "Plaintiff Per-Violation Litigant Reading"
(violations: Int in 0..=1_000) -> Money<USD>
{
    $1_000.00 * violations
}
```

---

## 4. Hohfeldian `power` / `immunity` & Structural Delegation Reachability

`FourthAmendmentShield` models the **baseline warrant requirement** (absent recognized judicial
exceptions such as exigent circumstances, consent, search incident to arrest, or the automobile
exception). In `domain Environmental`, `state_sip_111d_plan` models a state implementation plan
enacted specifically to carry out an EPA Clean Air Act § 111(d) federal emission guideline (`42 U.S.C.
§ 7411(d)`), distinct from independent state-law climate programs grounded in state police power.

```juris
domain ConstitutionalRights;
authority Constitution non_derogable;

#[cite("U.S. Const. amend. IV — Baseline Warrant Requirement (Absent Recognized Exceptions)")]
deontic FourthAmendmentShield(citizen: Party) {
    immunity warrantless_search_shield:
        bearer citizen
        immune_from WarrantlessSearch
}

domain Environmental;
authority Statute(Federal) floor;

#[cite("42 U.S.C. § 7411(d) — Clean Air Act Section 111(d) Delegation")]
deontic CleanAirActDelegation(epa: Party, citizen: Party) {
    power emissions_rulemaking:
        bearer epa
        beneficiary citizen
        delegates RegulateEmissions
}

authority Regulation(Federal: EPA);

#[cite("40 C.F.R. pt. 60, subpt. Ba — Active CAA § 111(d) State-Plan Implementing Framework")]
pure rule epa_carbon_standard(tons: Int in 0..=1_000_000) -> Money<USD>
  delegated_by CleanAirActDelegation::emissions_rulemaking
{
    if tons > 10_000 { $50.00 * (tons - 10_000) } else { $0.00 }
}

#[cite("40 C.F.R. pt. 60, subpt. Ba — Broad Agency Reading")]
interpretation epa_broad_emissions of epa_carbon_standard
  by "EPA (Broad Statutory Reading)"
  delegated_by epa_carbon_standard
(tons: Int in 0..=1_000_000) -> Money<USD>
{
    $50.00 * tons
}

#[cite("42 U.S.C. § 7411(d) — Challenger Post-Loper Bright Textualist Reading (Independent of EPA Delegation)")]
interpretation epa_narrow_textualist_emissions of epa_carbon_standard
  by "Challenger (Post-Loper Bright Textualist)"
  follows loper_bright_2024
(tons: Int in 0..=1_000_000) -> Money<USD>
{
    if tons > 10_000 { $50.00 * (tons - 10_000) } else { $0.00 }
}

authority Regulation(State: CA);

#[cite("42 U.S.C. § 7411(d) — State Section 111(d) Implementation Plan (Federal Delegation Only)")]
pure rule state_sip_111d_plan(tons: Int in 0..=1_000_000) -> Money<USD>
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

test "3D preemption overrides and competing FDCPA cap readings evaluate exactly" {
    assert_eq(ca_minimum_wage(true), $16.90);
    assert_eq(municipal_cable_franchise_fee($1_000_000.00), $30_000.00);
    assert_eq(fdcpa_per_action(100), $1_000.00);
    assert_eq(fdcpa_per_violation(100), $100_000.00);
    assert_eq(state_sip_111d_plan(10_500), $25_000.00);
}
```
