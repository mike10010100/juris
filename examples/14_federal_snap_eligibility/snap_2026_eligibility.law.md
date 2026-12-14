# Showcase 14: 2026 Federal SNAP Eligibility & Monthly Allotment (7 U.S.C. §§ 2014, 2017)

This literate `.law.md` specification encodes the core 48-contiguous-States Federal Supplemental
Nutrition Assistance Program (SNAP) eligibility and monthly allotment rules under the Food and
Nutrition Act of 2008 (`7 U.S.C. §§ 2014, 2017`) and USDA FNS regulations (`7 C.F.R. §§ 273.8–273.10`),
using FY 2026 FNS statutory parameters (48 States & D.C., effective October 1, 2025 – September 30, 2026).

Every statutory rule is pinned directly to its live OLRC U.S. Code USLM URI (`#[usc("...")]`)
and 64-bit FNV-1a text hash (`#[provision_hash("...")]`), verifiable against official Title 7 XML
via `juris sync`.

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
    dependent_care: Money<USD> in $0.00..=$5_000.00,
    medical_expenses: Money<USD> in $0.00..=$5_000.00,
    shelter_costs: Money<USD> in $0.00..=$6_000.00,
    voluntary_quit_without_good_cause: Bool,
}
```

---

## 2. FY 2026 Federal Poverty Line, Deductions & Maximum Allotments

### 2.1 Monthly Federal Poverty Level (100% FPL) & 130% Gross Income Cap

```juris
#[cite("7 U.S.C. § 2014(c)(1) — FY 2026 100% Monthly FPL (48 States & D.C.)")]
#[usc("/us/usc/t7/s2014/c/1")]
#[provision_hash("e0904ec76b6f55d1")]
pure rule snap_net_income_limit(size: Int in 1..=8) -> Money<USD> {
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

#[cite("7 U.S.C. § 2014(c)(2) — FY 2026 130% Gross Monthly Income Cap (48 States & D.C.)")]
#[usc("/us/usc/t7/s2014/c/2")]
#[provision_hash("8a0820b05a5bdb54")]
pure rule snap_gross_income_limit(size: Int in 1..=8) -> Money<USD> {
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
```

### 2.2 Countable Resource Limit (7 U.S.C. § 2014(g)(1))

```juris
#[cite("7 U.S.C. § 2014(g)(1) — FY 2026 Countable Resource Limit")]
#[usc("/us/usc/t7/s2014/g/1")]
#[provision_hash("e5abe081f06b5b75")]
pure rule snap_asset_limit(has_elderly_or_disabled: Bool) -> Money<USD> {
    if has_elderly_or_disabled {
        $4_500.00
    } else {
        $3_000.00
    }
}
```

### 2.3 Statutory Deductions (7 U.S.C. § 2014(e))

```juris
#[cite("7 U.S.C. § 2014(e)(1) — FY 2026 Standard Deduction (48 States & D.C.)")]
#[usc("/us/usc/t7/s2014/e/1")]
#[provision_hash("6a79a6c6eff1adcd")]
pure rule snap_standard_deduction(size: Int in 1..=8) -> Money<USD> {
    if size <= 3 {
        $204.00
    } else if size == 4 {
        $217.00
    } else if size == 5 {
        $254.00
    } else {
        $291.00
    }
}

#[cite("7 U.S.C. § 2014(e)(2) — 20% Earned Income Deduction")]
#[usc("/us/usc/t7/s2014/e/2")]
#[provision_hash("142685b5f9ddbc12")]
pure rule snap_earned_income_deduction(earned: Money<USD> in $0.00..=$20_000.00) -> Money<USD> {
    earned * 20%
}

#[cite("7 U.S.C. § 2014(e)(5) — Elderly/Disabled Excess Medical Deduction (over $35/mo)")]
#[usc("/us/usc/t7/s2014/e/5")]
#[provision_hash("d02dae50197a94f6")]
pure rule snap_medical_deduction(
    has_elderly_or_disabled: Bool,
    medical_expenses: Money<USD> in $0.00..=$5_000.00,
) -> Money<USD> {
    if has_elderly_or_disabled && medical_expenses > $35.00 {
        medical_expenses - $35.00
    } else {
        $0.00
    }
}

#[cite("7 U.S.C. § 2014(e)(6) — FY 2026 Excess Shelter Deduction (Capped at $712 unless Elderly/Disabled)")]
#[usc("/us/usc/t7/s2014/e/6")]
#[provision_hash("8eaea0d9e1ee24c8")]
pure rule snap_excess_shelter_deduction(
    has_elderly_or_disabled: Bool,
    adjusted_income: Money<USD> in $0.00..=$40_000.00,
    shelter_costs: Money<USD> in $0.00..=$6_000.00,
) -> Money<USD> {
    let half_adj = adjusted_income * 50%;
    if shelter_costs <= half_adj {
        $0.00
    } else {
        let excess = shelter_costs - half_adj;
        if has_elderly_or_disabled || excess <= $712.00 {
            excess
        } else {
            $712.00
        }
    }
}
```

### 2.4 Maximum Monthly Thrifty Food Plan Allotment (7 U.S.C. § 2017(a))

```juris
#[cite("7 U.S.C. § 2017(a) — FY 2026 Maximum Monthly SNAP Allotment (48 States & D.C.)")]
#[usc("/us/usc/t7/s2017/a")]
#[provision_hash("bcd8ff86bafbf74f")]
pure rule snap_max_allotment(size: Int in 1..=8) -> Money<USD> {
    if size <= 1 {
        $292.00
    } else if size == 2 {
        $536.00
    } else if size == 3 {
        $768.00
    } else if size == 4 {
        $975.00
    } else if size == 5 {
        $1_158.00
    } else if size == 6 {
        $1_390.00
    } else if size == 7 {
        $1_536.00
    } else {
        $1_756.00
    }
}
```

---

## 3. Core Eligibility & Monthly Allotment Calculation

Notice the strict guard ordering (`require`): Kleene 3-valued Adaptive Intake checks categorical
eligibility, elderly/disabled status, asset ceiling, and 130% gross income *before* ever asking
about dependent care, medical costs, or rent/utilities.

```juris
#[cite("7 U.S.C. § 2014(e) — Statutory Deductions & Net Monthly Income")]
#[usc("/us/usc/t7/s2014/e")]
#[provision_hash("1750b466964693a2")]
pure rule snap_net_income(h: SnapHousehold) -> Money<USD> {
    let gross_income = h.earned_income + h.unearned_income;
    let std_ded = snap_standard_deduction(h.household_size);
    let earned_ded = snap_earned_income_deduction(h.earned_income);
    let med_ded = snap_medical_deduction(h.has_elderly_or_disabled, h.medical_expenses);
    let pre_shelter_deds = std_ded + earned_ded + h.dependent_care + med_ded;
    let adjusted_income = if gross_income > pre_shelter_deds {
        gross_income - pre_shelter_deds
    } else {
        $0.00
    };
    let shelter_ded = snap_excess_shelter_deduction(
        h.has_elderly_or_disabled,
        adjusted_income,
        h.shelter_costs,
    );
    if adjusted_income > shelter_ded {
        adjusted_income - shelter_ded
    } else {
        $0.00
    }
}

#[cite("7 U.S.C. §§ 2014(a), 2014(c), 2014(e), 2017(a) — Deterministic SNAP Monthly Allotment")]
#[usc("/us/usc/t7/s2014/a")]
#[provision_hash("d33db188efb3d555")]
pure rule snap_monthly_allotment(h: SnapHousehold) -> Money<USD> {
    // 1. Asset test (waived for categorically eligible TANF/SSI households under § 2014(a))
    require h.categorically_eligible || h.countable_assets <= snap_asset_limit(h.has_elderly_or_disabled)
        else return $0.00;

    // 2. Gross monthly income test (130% FPL; waived if elderly/disabled or categorically eligible)
    let gross_income = h.earned_income + h.unearned_income;
    require h.categorically_eligible
        || h.has_elderly_or_disabled
        || gross_income <= snap_gross_income_limit(h.household_size)
        else return $0.00;

    // 3. Net monthly income after statutory deductions (§ 2014(e))
    let net_income = snap_net_income(h);

    // 4. Net monthly income test (100% FPL; waived for categorically eligible households)
    require h.categorically_eligible || net_income <= snap_net_income_limit(h.household_size)
        else return $0.00;

    // 5. Benefit formula (§ 2017(a)): Max Allotment - ceil(30% * net_income), with $23 minimum for 1-2 person households
    let max_benefit = snap_max_allotment(h.household_size);
    let expected_contrib = ceil_dollars(net_income * 30%);
    let raw_allotment = if max_benefit > expected_contrib {
        max_benefit - expected_contrib
    } else {
        $0.00
    };

    if h.household_size <= 2 && raw_allotment < $23.00 {
        $23.00
    } else {
        raw_allotment
    }
}

#[cite("7 U.S.C. § 2015(d) & 7 C.F.R. § 273.7(i) — SNAP Allotment with Good-Cause Work Discretion")]
rule snap_determination_with_good_cause(h: SnapHousehold) -> Money<USD> ! Discretionary<StateSnapAgency> {
    let base_benefit = snap_monthly_allotment(h);
    require base_benefit > $0.00 else return $0.00;

    let eligible_work = discretionary("7 C.F.R. § 273.7(i) Good Cause for Voluntary Quit")
        adjudicator StateSnapAgency
        returns Bool
        factors [
            "employer discrimination or unsafe working conditions",
            "household emergency or lack of adequate child care",
            "involuntary work schedule change or unreasonable commute"
        ]
    {
        safe_harbor "No Recent Voluntary Quit"
            when !h.voluntary_quit_without_good_cause
            => true;

        safe_harbor "Elderly or Disabled Work-Registration Exemption (7 C.F.R. § 273.7(b))"
            when h.has_elderly_or_disabled
            => true;

        ask("Did the applicant have statutory good cause under 7 C.F.R. § 273.7(i) for leaving employment?")
    };

    if eligible_work { base_benefit } else { $0.00 }
}
```

---

## 4. Formal Verification Properties (Z3 + Zero-`sorry` Lean 4.36)

```juris
verify "SNAP maximum allotment always exceeds the $23 statutory minimum" {
    forall size: Int in 1..=8 {
        snap_max_allotment(size) >= $23.00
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
           care: Money<USD> in $0.00..=$5_000.00,
           med: Money<USD> in $0.00..=$5_000.00,
           shelter: Money<USD> in $0.00..=$6_000.00 {
        snap_net_income(SnapHousehold {
            household_size: size,
            categorically_eligible: cat,
            has_elderly_or_disabled: true,
            countable_assets: assets,
            earned_income: earned,
            unearned_income: unearned,
            dependent_care: care,
            medical_expenses: med,
            shelter_costs: shelter,
            voluntary_quit_without_good_cause: false,
        }) <= snap_net_income(SnapHousehold {
            household_size: size,
            categorically_eligible: cat,
            has_elderly_or_disabled: false,
            countable_assets: assets,
            earned_income: earned,
            unearned_income: unearned,
            dependent_care: care,
            medical_expenses: med,
            shelter_costs: shelter,
            voluntary_quit_without_good_cause: false,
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

verify "Elderly/disabled status never reduces SNAP eligibility or allotment for identical income and costs" {
    forall size: Int in 1..=8,
           cat: Bool,
           assets: Money<USD> in $0.00..=$50_000.00,
           earned: Money<USD> in $0.00..=$20_000.00,
           unearned: Money<USD> in $0.00..=$20_000.00,
           care: Money<USD> in $0.00..=$5_000.00,
           med: Money<USD> in $0.00..=$5_000.00,
           shelter: Money<USD> in $0.00..=$6_000.00 {
        snap_monthly_allotment(SnapHousehold {
            household_size: size,
            categorically_eligible: cat,
            has_elderly_or_disabled: true,
            countable_assets: assets,
            earned_income: earned,
            unearned_income: unearned,
            dependent_care: care,
            medical_expenses: med,
            shelter_costs: shelter,
            voluntary_quit_without_good_cause: false,
        }) >= snap_monthly_allotment(SnapHousehold {
            household_size: size,
            categorically_eligible: cat,
            has_elderly_or_disabled: false,
            countable_assets: assets,
            earned_income: earned,
            unearned_income: unearned,
            dependent_care: care,
            medical_expenses: med,
            shelter_costs: shelter,
            voluntary_quit_without_good_cause: false,
        })
    }
}
```

---

## 5. Concrete Statutory Regression Tests

```juris
test "Working 4-person household receives exact FY 2026 allotment" {
    // Gross = $2,800 (<= $3,483 130% FPL)
    // Deductions: $217 std + $560 (20% earned) + $200 care = $977 -> adjusted = $1,823
    // Shelter: $1,400 - 50%($1,823 = $911.50) = $488.50 (<= $712 cap)
    // Net = $1,823 - $488.50 = $1,334.50 (<= $2,680 100% FPL)
    // 30% * $1,334.50 = $400.35 -> ceil_dollars = $401.00
    // Allotment = $975.00 - $401.00 = $574.00
    let h = SnapHousehold {
        household_size: 4,
        categorically_eligible: false,
        has_elderly_or_disabled: false,
        countable_assets: $1_200.00,
        earned_income: $2_800.00,
        unearned_income: $0.00,
        dependent_care: $200.00,
        medical_expenses: $0.00,
        shelter_costs: $1_400.00,
        voluntary_quit_without_good_cause: false,
    };
    assert_eq(snap_monthly_allotment(h), $574.00);
}

test "1-person household with high net income still receives $23 statutory minimum" {
    let h = SnapHousehold {
        household_size: 1,
        categorically_eligible: false,
        has_elderly_or_disabled: false,
        countable_assets: $500.00,
        earned_income: $1_500.00,
        unearned_income: $0.00,
        dependent_care: $0.00,
        medical_expenses: $0.00,
        shelter_costs: $400.00,
        voluntary_quit_without_good_cause: false,
    };
    // Adjusted = $1,500 - $204 - $300 = $996; shelter $400 <= $498 -> net = $996 <= $1,305
    // 30% * $996 = $298.80 -> ceil = $299 >= $292 max -> $23 minimum applies!
    assert_eq(snap_monthly_allotment(h), $23.00);
}

test "Elderly household bypasses 130% gross cap and $712 shelter cap" {
    let h = SnapHousehold {
        household_size: 1,
        categorically_eligible: false,
        has_elderly_or_disabled: true,
        countable_assets: $4_000.00,
        earned_income: $0.00,
        unearned_income: $2_100.00,
        dependent_care: $0.00,
        medical_expenses: $235.00,
        shelter_costs: $1_800.00,
        voluntary_quit_without_good_cause: false,
    };
    // Gross $2,100 > $1,696, but elderly waives gross test; assets $4,000 <= $4,500
    // Medical ded = $235 - $35 = $200; std ded = $204 -> adjusted = $1,696
    // Excess shelter = $1,800 - $848 = $952 (uncapped because elderly!)
    // Net = $1,696 - $952 = $744 <= $1,305; 30% * $744 = $223.20 -> ceil = $224
    // Allotment = $292 - $224 = $68.00
    assert_eq(snap_monthly_allotment(h), $68.00);
}

test "Non-elderly voluntary quit suspends for StateSnapAgency good-cause review" {
    let h = SnapHousehold {
        household_size: 2,
        categorically_eligible: false,
        has_elderly_or_disabled: false,
        countable_assets: $500.00,
        earned_income: $0.00,
        unearned_income: $500.00,
        dependent_care: $0.00,
        medical_expenses: $0.00,
        shelter_costs: $800.00,
        voluntary_quit_without_good_cause: true,
    };
    let r = snap_determination_with_good_cause(h);
    assert_needs_adjudication(r);
}
```
