# Showcase 14: FY 2026 Federal SNAP Eligibility & Monthly Allotment (7 U.S.C. §§ 2014, 2017)

This literate `.law.md` specification encodes a **post-classification benefit worksheet model** for
48-contiguous-States Federal Supplemental Nutrition Assistance Program (SNAP) eligibility and monthly
allotments under the Food and Nutrition Act of 2008 (`7 U.S.C. §§ 2014, 2017`) and USDA FNS
regulations (`7 C.F.R. §§ 273.2, 273.7–273.10`), using official **FY 2026 USDA FNS COLA parameters**
(48 States & D.C., closed-inclusive `effective 2025-10-01..2026-09-30`).

> **Upstream Classification, State Options & Administrative COLA Notice:**
> 1. Input fields (`household_size`, `categorically_eligible`, `countable_assets`, `earned_income`,
>    `elderly_or_disabled_medical_expenses`, `legally_obligated_child_support`, etc.) represent
>    **pre-classified values** after applying household-composition rules (`7 C.F.R. § 273.1`),
>    statutory income exclusions (`7 U.S.C. § 2014(d)`—including states electing the `§ 2014(d)(6)`
>    child-support income exclusion instead of the `§ 2014(e)(4)` deduction modeled here), and state SUA schedules.
> 2. Statutory rules are pinned to live OLRC Title 7 USLM URIs (`#[usc("...")]`) for statutory text
>    drift detection via `juris sync`. **Important:** Annual FY dollar parameters (`$209`–`$299`
>    standard deductions, `$744` shelter cap, `$198.99` homeless shelter deduction, `$298`–`$1,789`
>    maximum allotments, `$24` minimum allotment) are updated administratively by USDA FNS COLA memos
>    every October 1 without amending Title 7 XML; accordingly, those FY 2026 table rules carry
>    explicit closed-inclusive bitemporal `effective 2025-10-01..2026-09-30` expiration bounds so
>    `juris eval` / `juris serve` reject FY 2026 tables starting `2026-10-01` (when an explicit
>    `event_date` is supplied; note that compiled SDKs from `juris compile` are static point-in-time
>    snapshots and do not enforce temporal bounds at runtime).

---

## 1. Household Fact Schema & Adjudicator

```juris
authority Statute(Federal);
domain PublicBenefits;
adjudicator StateSnapAgency;

struct SnapHousehold {
    household_size: Int in 1..=8,
    categorically_eligible: Bool,
    has_elderly_or_disabled: Bool,
    countable_assets: Money<USD> in $0.00..=$50_000.00,
    earned_income: Money<USD> in $0.00..=$20_000.00,
    unearned_income: Money<USD> in $0.00..=$20_000.00,
    legally_obligated_child_support: Money<USD> in $0.00..=$5_000.00,
    dependent_care: Money<USD> in $0.00..=$5_000.00,
    elderly_or_disabled_medical_expenses: Money<USD> in $0.00..=$5_000.00,
    is_homeless: Bool,
    shelter_costs: Money<USD> in $0.00..=$6_000.00,
    recent_voluntary_quit: Bool,
    has_work_registration_exemption: Bool,
}
```

---

## 2. FY 2026 Federal Poverty Line, Deductions & Maximum Allotments (`2025-10-01..2026-09-30`)

### 2.1 Monthly Federal Poverty Level (100% FPL), 130% Gross Cap & 200% BBCE Ceiling

```juris
#[cite("7 U.S.C. § 2014(c)(1) & USDA FNS FY 2026 COLA — 100% Monthly FPL (48 States & D.C.)")]
#[usc("/us/usc/t7/s2014/c/1")]
#[provision_hash("e0904ec76b6f55d1")]
pure rule snap_net_income_limit(size: Int in 1..=8) -> Money<USD>
    effective 2025-10-01..2026-09-30
{
    if size <= 1 {
        $1_305.00
    } else if size == 2 {
        $1_763.00
    } else if size == 3 {
        $2_221.00
    } else if size == 4 {
        $2_680.00
    } else if size == 5 {
        $3_138.00
    } else if size == 6 {
        $3_596.00
    } else if size == 7 {
        $4_055.00
    } else {
        $4_513.00
    }
}

#[cite("7 U.S.C. § 2014(c)(2) & USDA FNS FY 2026 COLA — 130% Gross Monthly Income Cap (48 States & D.C.)")]
#[usc("/us/usc/t7/s2014/c/2")]
#[provision_hash("8a0820b05a5bdb54")]
pure rule snap_gross_income_limit(size: Int in 1..=8) -> Money<USD>
    effective 2025-10-01..2026-09-30
{
    if size <= 1 {
        $1_696.00
    } else if size == 2 {
        $2_292.00
    } else if size == 3 {
        $2_888.00
    } else if size == 4 {
        $3_483.00
    } else if size == 5 {
        $4_079.00
    } else if size == 6 {
        $4_675.00
    } else if size == 7 {
        $5_271.00
    } else {
        $5_867.00
    }
}

// Note: States rounding directly from annual HHS Poverty Guidelines ($15,650 / $21,150 / $32,150
// for sizes 1/2/4) may compute 200% monthly FPL $1 lower than `2 * snap_net_income_limit(size)`.
#[cite("7 C.F.R. § 273.2(j)(2)(ii)(B) — 200% FPL Federal Regulatory Ceiling for State BBCE Categorical Eligibility")]
pure rule snap_bbce_max_gross_limit(size: Int in 1..=8) -> Money<USD>
    effective 2025-10-01..2026-09-30
{
    snap_net_income_limit(size) * 2
}
```

### 2.2 Countable Resource Limit (`7 U.S.C. § 2014(g)(1)`)

```juris
#[cite("7 U.S.C. § 2014(g)(1) & USDA FNS FY 2026 COLA — Countable Resource Limit")]
#[usc("/us/usc/t7/s2014/g/1")]
#[provision_hash("e5abe081f06b5b75")]
pure rule snap_asset_limit(has_elderly_or_disabled: Bool) -> Money<USD>
    effective 2025-10-01..2026-09-30
{
    if has_elderly_or_disabled {
        $4_500.00
    } else {
        $3_000.00
    }
}
```

### 2.3 Statutory Deductions (`7 U.S.C. § 2014(e)`)

```juris
#[cite("7 U.S.C. § 2014(e)(1) & USDA FNS FY 2026 COLA — Standard Deduction (48 States & D.C.)")]
#[usc("/us/usc/t7/s2014/e/1")]
#[provision_hash("6a79a6c6eff1adcd")]
pure rule snap_standard_deduction(size: Int in 1..=8) -> Money<USD>
    effective 2025-10-01..2026-09-30
{
    if size <= 3 {
        $209.00
    } else if size == 4 {
        $223.00
    } else if size == 5 {
        $261.00
    } else {
        $299.00
    }
}

#[cite("7 U.S.C. § 2014(e)(2) — 20% Earned Income Deduction")]
#[usc("/us/usc/t7/s2014/e/2")]
#[provision_hash("142685b5f9ddbc12")]
pure rule snap_earned_income_deduction(earned: Money<USD> in $0.00..=$20_000.00) -> Money<USD> {
    earned * 20%
}

#[cite("7 U.S.C. § 2014(e)(5) & 7 C.F.R. § 273.9(d)(3) — Elderly/Disabled Member Medical Deduction (over $35/mo)")]
#[usc("/us/usc/t7/s2014/e/5")]
#[provision_hash("d02dae50197a94f6")]
pure rule snap_medical_deduction(
    has_elderly_or_disabled: Bool,
    elderly_or_disabled_medical_expenses: Money<USD> in $0.00..=$5_000.00,
) -> Money<USD> {
    if has_elderly_or_disabled && elderly_or_disabled_medical_expenses > $35.00 {
        elderly_or_disabled_medical_expenses - $35.00
    } else {
        $0.00
    }
}

#[cite("7 U.S.C. § 2014(e)(6) & USDA FNS FY 2026 COLA — Excess Shelter ($744 Cap) & Homeless Shelter ($198.99) Deductions")]
#[usc("/us/usc/t7/s2014/e/6")]
#[provision_hash("8eaea0d9e1ee24c8")]
pure rule snap_excess_shelter_deduction(
    has_elderly_or_disabled: Bool,
    is_homeless: Bool,
    adjusted_income: Money<USD> in $0.00..=$40_000.00,
    shelter_costs: Money<USD> in $0.00..=$6_000.00,
) -> Money<USD>
    effective 2025-10-01..2026-09-30
{
    let half_adj = adjusted_income * 50%;
    let itemized = if shelter_costs <= half_adj {
        $0.00
    } else {
        let excess = shelter_costs - half_adj;
        if has_elderly_or_disabled || excess <= $744.00 {
            excess
        } else {
            $744.00
        }
    };
    // Under 7 U.S.C. § 2014(e)(6)(D)(i)(II) & 7 C.F.R. § 273.9(d)(6)(i), the $198.99 homeless
    // shelter deduction applies only to homeless households incurring shelter costs (not receiving
    // free shelter throughout the month).
    if is_homeless && shelter_costs > $0.00 && $198.99 > itemized {
        $198.99
    } else {
        itemized
    }
}
```

### 2.4 Maximum Monthly Thrifty Food Plan Allotment (`7 U.S.C. § 2017(a)`)

```juris
#[cite("7 U.S.C. § 2017(a) & USDA FNS FY 2026 COLA — Maximum Monthly SNAP Allotment (48 States & D.C.)")]
#[usc("/us/usc/t7/s2017/a")]
#[provision_hash("bcd8ff86bafbf74f")]
pure rule snap_max_allotment(size: Int in 1..=8) -> Money<USD>
    effective 2025-10-01..2026-09-30
{
    if size <= 1 {
        $298.00
    } else if size == 2 {
        $546.00
    } else if size == 3 {
        $785.00
    } else if size == 4 {
        $994.00
    } else if size == 5 {
        $1_183.00
    } else if size == 6 {
        $1_421.00
    } else if size == 7 {
        $1_571.00
    } else {
        $1_789.00
    }
}
```

---

## 3. Core Eligibility & Monthly Allotment Calculation

Notice the strict guard ordering (`require`): Kleene 3-valued Adaptive Intake checks categorical
eligibility, elderly/disabled status, asset ceiling, and gross income caps *before* ever asking about
child support, dependent care, medical costs, homelessness, shelter, or work quit.

```juris
#[cite("7 U.S.C. § 2014(e) — Statutory Deductions (incl. Child Support & Homeless Shelter) & Net Income")]
#[usc("/us/usc/t7/s2014/e")]
#[provision_hash("1750b466964693a2")]
pure rule snap_net_income(h: SnapHousehold) -> Money<USD>
    effective 2025-10-01..2026-09-30
{
    let gross_income = h.earned_income + h.unearned_income;
    let std_ded = snap_standard_deduction(h.household_size);
    let earned_ded = snap_earned_income_deduction(h.earned_income);
    let med_ded = snap_medical_deduction(
        h.has_elderly_or_disabled,
        h.elderly_or_disabled_medical_expenses,
    );
    let pre_shelter_deds =
        std_ded + earned_ded + h.legally_obligated_child_support + h.dependent_care + med_ded;
    let adjusted_income = if gross_income > pre_shelter_deds {
        gross_income - pre_shelter_deds
    } else {
        $0.00
    };
    let shelter_ded = snap_excess_shelter_deduction(
        h.has_elderly_or_disabled,
        h.is_homeless,
        adjusted_income,
        h.shelter_costs,
    );
    if adjusted_income > shelter_ded {
        adjusted_income - shelter_ded
    } else {
        $0.00
    }
}

#[cite("7 U.S.C. §§ 2014(a), 2014(c), 2014(e), 2017(a) & 7 C.F.R. § 273.2(j)(2) — Deterministic FY 2026 SNAP Allotment")]
#[usc("/us/usc/t7/s2014/a")]
#[provision_hash("d33db188efb3d555")]
pure rule snap_monthly_allotment(h: SnapHousehold) -> Money<USD>
    effective 2025-10-01..2026-09-30
{
    // 1. Fast asset short-circuit for non-categorically-eligible households (§ 2014(g)(1)):
    //    Evaluated first so Kleene intake skips income/deduction questions when over assets.
    require h.categorically_eligible || h.countable_assets <= snap_asset_limit(h.has_elderly_or_disabled)
        else return $0.00;

    // 2. Effective BBCE categorical eligibility (7 C.F.R. § 273.2(j)(2)(ii)(B)):
    //    BBCE categorical eligibility NEVER applies above 200% FPL—including for elderly/disabled
    //    households. Elderly/disabled households above 200% FPL may qualify only under regular
    //    SNAP rules (passing BOTH the $4,500 asset limit and the 100% FPL net-income test).
    let gross_income = h.earned_income + h.unearned_income;
    let bbce_effective = h.categorically_eligible
        && gross_income <= snap_bbce_max_gross_limit(h.household_size);

    // 3. Re-check asset test whenever categorical eligibility does not satisfy the 200% FPL BBCE cap
    require bbce_effective || h.countable_assets <= snap_asset_limit(h.has_elderly_or_disabled)
        else return $0.00;

    // 4. Gross monthly income test:
    //    - Standard non-elderly households: 130% FPL (§ 2014(c)(2))
    //    - BBCE categorically eligible households: 200% FPL regulatory ceiling (bbce_effective)
    //    - Elderly/disabled households: exempt from gross test (§ 2014(c))
    require bbce_effective
        || h.has_elderly_or_disabled
        || gross_income <= snap_gross_income_limit(h.household_size)
        else return $0.00;

    // 5. Net monthly income after statutory deductions (§ 2014(e))
    let net_income = snap_net_income(h);

    // 6. Net monthly income test (100% FPL; waived ONLY when bbce_effective holds)
    require bbce_effective || net_income <= snap_net_income_limit(h.household_size)
        else return $0.00;

    // 5. Benefit formula (§ 2017(a)): Max Allotment - ceil(30% * net_income), with FY 2026 $24 minimum for 1-2 persons
    let max_benefit = snap_max_allotment(h.household_size);
    let expected_contrib = ceil_dollars(net_income * 30%);
    let raw_allotment = if max_benefit > expected_contrib {
        max_benefit - expected_contrib
    } else {
        $0.00
    };

    if h.household_size <= 2 && raw_allotment < $24.00 {
        $24.00
    } else {
        raw_allotment
    }
}

#[cite("7 U.S.C. § 2015(d) & 7 C.F.R. § 273.7(f)(5), (i) — Head-of-Household Voluntary-Quit Good-Cause Discretion")]
rule snap_determination_with_good_cause(h: SnapHousehold) -> Money<USD> ! Discretionary<StateSnapAgency>
    effective 2025-10-01..2026-09-30
{
    let base_benefit = snap_monthly_allotment(h);
    require base_benefit > $0.00 else return $0.00;

    let eligible_work = discretionary("7 C.F.R. § 273.7(i) Good Cause for Voluntary Quit (Head-of-Household Sanction Model)")
        adjudicator StateSnapAgency
        returns Bool
        factors [
            "employer discrimination or unsafe working conditions",
            "household emergency or lack of adequate child care",
            "involuntary work schedule change or unreasonable commute"
        ]
    {
        safe_harbor "No Recent Voluntary Quit"
            when !h.recent_voluntary_quit
            => true;

        safe_harbor "Elderly, Disabled, or Statutory Work-Registration Exemption (7 C.F.R. § 273.7(b))"
            when h.has_elderly_or_disabled || h.has_work_registration_exemption
            => true;

        ask("Did the applicant have statutory good cause under 7 C.F.R. § 273.7(i) for leaving employment?")
    };

    if eligible_work { base_benefit } else { $0.00 }
}
```

---

## 4. Formal Verification Properties (Z3 + Zero-`sorry` Lean 4)

```juris
verify "SNAP maximum allotment always exceeds the FY 2026 $24 statutory minimum" {
    forall size: Int in 1..=8 {
        snap_max_allotment(size) >= $24.00
    }
}

verify "SNAP 200% FPL BBCE ceiling always exceeds the 130% FPL gross cap and 100% FPL net cap" {
    forall size: Int in 1..=8 {
        snap_bbce_max_gross_limit(size) >= snap_gross_income_limit(size)
            && snap_gross_income_limit(size) >= snap_net_income_limit(size)
    }
}

verify "SNAP countable net monthly income is always non-negative" {
    forall h: SnapHousehold {
        snap_net_income(h) >= $0.00
    }
}

verify "Elderly/disabled status never increases SNAP countable net monthly income" {
    forall size: Int in 1..=8,
           cat: Bool,
           assets: Money<USD> in $0.00..=$50_000.00,
           earned: Money<USD> in $0.00..=$20_000.00,
           unearned: Money<USD> in $0.00..=$20_000.00,
           cs: Money<USD> in $0.00..=$5_000.00,
           care: Money<USD> in $0.00..=$5_000.00,
           med: Money<USD> in $0.00..=$5_000.00,
           homeless: Bool,
           shelter: Money<USD> in $0.00..=$6_000.00 {
        snap_net_income(SnapHousehold {
            household_size: size,
            categorically_eligible: cat,
            has_elderly_or_disabled: true,
            countable_assets: assets,
            earned_income: earned,
            unearned_income: unearned,
            legally_obligated_child_support: cs,
            dependent_care: care,
            elderly_or_disabled_medical_expenses: med,
            is_homeless: homeless,
            shelter_costs: shelter,
            recent_voluntary_quit: false,
            has_work_registration_exemption: false,
        }) <= snap_net_income(SnapHousehold {
            household_size: size,
            categorically_eligible: cat,
            has_elderly_or_disabled: false,
            countable_assets: assets,
            earned_income: earned,
            unearned_income: unearned,
            legally_obligated_child_support: cs,
            dependent_care: care,
            elderly_or_disabled_medical_expenses: med,
            is_homeless: homeless,
            shelter_costs: shelter,
            recent_voluntary_quit: false,
            has_work_registration_exemption: false,
        })
    }
}

verify "SNAP monthly allotment is always non-negative and bounded by the maximum Thrifty Food Plan" {
    forall h: SnapHousehold {
        snap_monthly_allotment(h) >= $0.00
            && snap_monthly_allotment(h) <= snap_max_allotment(h.household_size)
    }
}

verify "Non-elderly, non-categorically-eligible households above 130% FPL gross cap receive $0" {
    forall h: SnapHousehold
        where !h.categorically_eligible
            && !h.has_elderly_or_disabled
            && (h.earned_income + h.unearned_income) > snap_gross_income_limit(h.household_size)
    {
        snap_monthly_allotment(h) == $0.00
    }
}

verify "Categorically eligible households above 200% FPL BBCE ceiling fail when non-elderly or over asset limit" {
    forall h: SnapHousehold
        where h.categorically_eligible
            && (h.earned_income + h.unearned_income) > snap_bbce_max_gross_limit(h.household_size)
            && (!h.has_elderly_or_disabled || h.countable_assets > snap_asset_limit(true))
    {
        snap_monthly_allotment(h) == $0.00
    }
}

verify "Elderly/disabled status never reduces SNAP eligibility or allotment for identical income and costs" {
    forall size: Int in 1..=8,
           cat: Bool,
           assets: Money<USD> in $0.00..=$50_000.00,
           earned: Money<USD> in $0.00..=$20_000.00,
           unearned: Money<USD> in $0.00..=$20_000.00,
           cs: Money<USD> in $0.00..=$5_000.00,
           care: Money<USD> in $0.00..=$5_000.00,
           med: Money<USD> in $0.00..=$5_000.00,
           homeless: Bool,
           shelter: Money<USD> in $0.00..=$6_000.00 {
        snap_monthly_allotment(SnapHousehold {
            household_size: size,
            categorically_eligible: cat,
            has_elderly_or_disabled: true,
            countable_assets: assets,
            earned_income: earned,
            unearned_income: unearned,
            legally_obligated_child_support: cs,
            dependent_care: care,
            elderly_or_disabled_medical_expenses: med,
            is_homeless: homeless,
            shelter_costs: shelter,
            recent_voluntary_quit: false,
            has_work_registration_exemption: false,
        }) >= snap_monthly_allotment(SnapHousehold {
            household_size: size,
            categorically_eligible: cat,
            has_elderly_or_disabled: false,
            countable_assets: assets,
            earned_income: earned,
            unearned_income: unearned,
            legally_obligated_child_support: cs,
            dependent_care: care,
            elderly_or_disabled_medical_expenses: med,
            is_homeless: homeless,
            shelter_costs: shelter,
            recent_voluntary_quit: false,
            has_work_registration_exemption: false,
        })
    }
}
```

---

## 5. Concrete Statutory Regression Tests

```juris
test "Working 4-person household with child support receives exact FY 2026 allotment" {
    // Gross = $2,800 (<= $3,483 130% FPL)
    // Deductions: $223 std + $560 (20% earned) + $100 child support + $200 care = $1,083 -> adj = $1,717
    // Shelter: $1,400 - 50%($1,717 = $858.50) = $541.50 (<= $744 cap)
    // Net = $1,717 - $541.50 = $1,175.50 (<= $2,680 100% FPL)
    // 30% * $1,175.50 = $352.65 -> ceil_dollars = $353.00
    // Allotment = $994.00 - $353.00 = $641.00
    let h = SnapHousehold {
        household_size: 4,
        categorically_eligible: false,
        has_elderly_or_disabled: false,
        countable_assets: $1_200.00,
        earned_income: $2_800.00,
        unearned_income: $0.00,
        legally_obligated_child_support: $100.00,
        dependent_care: $200.00,
        elderly_or_disabled_medical_expenses: $0.00,
        is_homeless: false,
        shelter_costs: $1_400.00,
        recent_voluntary_quit: false,
        has_work_registration_exemption: false,
    };
    assert_eq(snap_monthly_allotment(h), $641.00);
}

test "1-person household with high net income still receives FY 2026 $24 statutory minimum" {
    let h = SnapHousehold {
        household_size: 1,
        categorically_eligible: false,
        has_elderly_or_disabled: false,
        countable_assets: $500.00,
        earned_income: $1_500.00,
        unearned_income: $0.00,
        legally_obligated_child_support: $0.00,
        dependent_care: $0.00,
        elderly_or_disabled_medical_expenses: $0.00,
        is_homeless: false,
        shelter_costs: $400.00,
        recent_voluntary_quit: false,
        has_work_registration_exemption: false,
    };
    // Adjusted = $1,500 - $209 - $300 = $991; shelter $400 <= $495.50 -> net = $991 <= $1,305
    // 30% * $991 = $297.30 -> ceil = $298 >= $298 max -> FY 2026 $24 minimum applies!
    assert_eq(snap_monthly_allotment(h), $24.00);
}

test "High-income ($20k-$40k/mo) categorically eligible households (including elderly) are barred by 200% FPL BBCE ceiling" {
    let h_std = SnapHousehold {
        household_size: 1,
        categorically_eligible: true,
        has_elderly_or_disabled: false,
        countable_assets: $50_000.00,
        earned_income: $20_000.00,
        unearned_income: $0.00,
        legally_obligated_child_support: $0.00,
        dependent_care: $0.00,
        elderly_or_disabled_medical_expenses: $0.00,
        is_homeless: false,
        shelter_costs: $0.00,
        recent_voluntary_quit: false,
        has_work_registration_exemption: false,
    };
    assert_eq(snap_monthly_allotment(h_std), $0.00);

    // Elderly/disabled household earning $480k/yr cannot bypass asset & 100% net tests via BBCE
    let h_elderly = SnapHousehold {
        household_size: 1,
        categorically_eligible: true,
        has_elderly_or_disabled: true,
        countable_assets: $50_000.00,
        earned_income: $20_000.00,
        unearned_income: $20_000.00,
        legally_obligated_child_support: $0.00,
        dependent_care: $0.00,
        elderly_or_disabled_medical_expenses: $0.00,
        is_homeless: false,
        shelter_costs: $0.00,
        recent_voluntary_quit: false,
        has_work_registration_exemption: false,
    };
    assert_eq(snap_monthly_allotment(h_elderly), $0.00);
}

test "Elderly household bypasses 130% gross cap and $744 shelter cap" {
    let h = SnapHousehold {
        household_size: 1,
        categorically_eligible: false,
        has_elderly_or_disabled: true,
        countable_assets: $4_000.00,
        earned_income: $0.00,
        unearned_income: $2_100.00,
        legally_obligated_child_support: $0.00,
        dependent_care: $0.00,
        elderly_or_disabled_medical_expenses: $235.00,
        is_homeless: false,
        shelter_costs: $1_800.00,
        recent_voluntary_quit: false,
        has_work_registration_exemption: false,
    };
    // Gross $2,100 > $1,696, but elderly waives gross test; assets $4,000 <= $4,500
    // Medical ded = $235 - $35 = $200; std ded = $209 -> adjusted = $1,691
    // Excess shelter = $1,800 - $845.50 = $954.50 (uncapped because elderly!)
    // Net = $1,691 - $954.50 = $736.50 <= $1,305; 30% * $736.50 = $220.95 -> ceil = $221
    // Allotment = $298 - $221 = $77.00
    assert_eq(snap_monthly_allotment(h), $77.00);
}

test "Homeless 1-person household receives FY 2026 $198.99 deduction only when incurring shelter costs" {
    let h_incurred = SnapHousehold {
        household_size: 1,
        categorically_eligible: false,
        has_elderly_or_disabled: false,
        countable_assets: $100.00,
        earned_income: $1_000.00,
        unearned_income: $0.00,
        legally_obligated_child_support: $0.00,
        dependent_care: $0.00,
        elderly_or_disabled_medical_expenses: $0.00,
        is_homeless: true,
        shelter_costs: $50.00,
        recent_voluntary_quit: false,
        has_work_registration_exemption: false,
    };
    // Incurs $50 shelter cost -> eligible for $198.99 homeless deduction (7 U.S.C. § 2014(e)(6)(D))
    // Std ded = $209; 20% earned = $200 -> adj = $591; homeless ded = $198.99 -> net = $392.01
    // 30% * $392.01 = $117.603 -> ceil = $118 -> $298 - $118 = $180.00
    assert_eq(snap_monthly_allotment(h_incurred), $180.00);

    // Receiving free shelter all month ($0.00) -> disqualified from $198.99 homeless deduction
    // Net = $591 -> 30% * $591 = $177.30 -> ceil = $178 -> $298 - $178 = $120.00
    let h_free = SnapHousehold {
        household_size: 1,
        categorically_eligible: false,
        has_elderly_or_disabled: false,
        countable_assets: $100.00,
        earned_income: $1_000.00,
        unearned_income: $0.00,
        legally_obligated_child_support: $0.00,
        dependent_care: $0.00,
        elderly_or_disabled_medical_expenses: $0.00,
        is_homeless: true,
        shelter_costs: $0.00,
        recent_voluntary_quit: false,
        has_work_registration_exemption: false,
    };
    assert_eq(snap_monthly_allotment(h_free), $120.00);
}

test "Non-exempt applicant with recent voluntary quit suspends for StateSnapAgency good-cause review" {
    let h = SnapHousehold {
        household_size: 2,
        categorically_eligible: false,
        has_elderly_or_disabled: false,
        countable_assets: $500.00,
        earned_income: $0.00,
        unearned_income: $500.00,
        legally_obligated_child_support: $0.00,
        dependent_care: $0.00,
        elderly_or_disabled_medical_expenses: $0.00,
        is_homeless: false,
        shelter_costs: $800.00,
        recent_voluntary_quit: true,
        has_work_registration_exemption: false,
    };
    let r = snap_determination_with_good_cause(h);
    assert_needs_adjudication(r);
}
```
