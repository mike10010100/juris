# Showcase 9: Symbolic Collections (`List<T>`) & Worst-Case Statutory Optimization (`juris optimize`)

This showcase demonstrates two major `juris` v0.5.0 capabilities working together—backed by both
**Z3 `MaxSMT` / bounded symbolic collections** and **unbounded zero-`sorry` Lean 4.36 induction**:

1. **Corporate Liquidation Preference Waterfall (`List<PrefTranche>`)**: Models senior vs. junior
   preferred stock liquidation stacks using `sum`, `filter`, `len`, `any`, `all`, and `fold`,
   formally proving dollar-for-dollar proceeds conservation and pool partitioning across arbitrary
   cap tables—and solving via `juris optimize` for the exact maximum exit value at which common
   shareholders are still wiped out.
2. **Multi-Dependent Child & Other Dependent Tax Credit (`26 U.S.C. § 24`, `List<Dependent>`)**:
   Models dependent-by-dependent credit aggregation (`$2,000` qualifying child under 17 with SSN,
   `$500` other dependent) with the 5% phaseout above `$200,000` MAGI—proving universal per-child
   credit caps and solving via `juris optimize` for both the maximum household credit and the exact
   MAGI phaseout elimination threshold.

```juris
authority Statute(Federal);
domain CorporateAndTax;

// =========================================================================
// PART I: Venture Capital Liquidation Preference Waterfall (`List<Struct>`)
// =========================================================================

struct PrefTranche {
    invested: Money<USD>,
    is_senior: Bool,
    participating: Bool,
}

pure rule senior_preference_pool(tranches: List<PrefTranche>) -> Money<USD> {
    sum(filter(tranches, |t| t.is_senior), |t| t.invested)
}

pure rule junior_preference_pool(tranches: List<PrefTranche>) -> Money<USD> {
    sum(filter(tranches, |t| !t.is_senior), |t| t.invested)
}

pure rule total_preference_pool(tranches: List<PrefTranche>) -> Money<USD> {
    sum(tranches, |t| t.invested)
}

pure rule folded_preference_pool(tranches: List<PrefTranche>) -> Money<USD> {
    fold(tranches, $0.00, |acc, t| acc + t.invested)
}

pure rule senior_tranche_count(tranches: List<PrefTranche>) -> Int {
    len(filter(tranches, |t| t.is_senior))
}

pure rule has_participating_preferred(tranches: List<PrefTranche>) -> Bool {
    any(tranches, |t| t.participating)
}

pure rule senior_payout(exit_proceeds: Money<USD>, tranches: List<PrefTranche>) -> Money<USD> {
    min(exit_proceeds, senior_preference_pool(tranches))
}

pure rule junior_payout(exit_proceeds: Money<USD>, tranches: List<PrefTranche>) -> Money<USD> {
    let rem = max($0.00, exit_proceeds - senior_payout(exit_proceeds, tranches));
    min(rem, junior_preference_pool(tranches))
}

pure rule common_residual(exit_proceeds: Money<USD>, tranches: List<PrefTranche>) -> Money<USD> {
    max(
        $0.00,
        exit_proceeds - senior_payout(exit_proceeds, tranches) - junior_payout(exit_proceeds, tranches)
    )
}

// =========================================================================
// PART II: Multi-Dependent IRC § 24 Tax Credit (`List<Dependent>`)
// =========================================================================

struct Dependent {
    age: Int,
    has_ssn: Bool,
    is_qualifying_child: Bool,
}

pure rule single_dependent_credit(d: Dependent) -> Money<USD> {
    if d.is_qualifying_child && d.age < 17 && d.has_ssn {
        $2_000.00
    } else {
        $500.00
    }
}

pure rule raw_dependent_credits(deps: List<Dependent>) -> Money<USD> {
    sum(deps, |d| single_dependent_credit(d))
}

pure rule household_dependent_credits(deps: List<Dependent>, magi: Money<USD>) -> Money<USD> {
    let raw = raw_dependent_credits(deps);
    let phaseout = max($0.00, (magi - $200_000.00) * 5%);
    max($0.00, raw - phaseout)
}

// =========================================================================
// FORMAL INVARIANTS (Z3 bounded `len <= 4` + Lean 4.36 unbounded `∀ List`)
// =========================================================================

verify "Senior liquidation preference pool never exceeds total preference stack" {
    forall tranches: List<PrefTranche>
    where len(tranches) <= 4 && all(tranches, |t| t.invested >= $0.00)
    {
        senior_preference_pool(tranches) <= total_preference_pool(tranches)
    }
}

verify "Senior + Junior preference pools exactly partition the full cap table" {
    forall tranches: List<PrefTranche>
    where len(tranches) <= 4
    {
        senior_preference_pool(tranches) + junior_preference_pool(tranches)
            == total_preference_pool(tranches)
    }
}

verify "Senior tranche count never exceeds total tranche count" {
    forall tranches: List<PrefTranche>
    where len(tranches) <= 4
    {
        senior_tranche_count(tranches) <= len(tranches)
    }
}

verify "Liquidation waterfall conserves every dollar of exit proceeds across senior, junior, and common" {
    forall proceeds: Money<USD> in $0.00..=$100_000_000.00,
           tranches: List<PrefTranche>
    where len(tranches) <= 4 && all(tranches, |t| t.invested >= $0.00)
    {
        senior_payout(proceeds, tranches)
            + junior_payout(proceeds, tranches)
            + common_residual(proceeds, tranches)
            == proceeds
    }
}

verify "Folded preference accumulation matches sum aggregation on every cap table" {
    forall tranches: List<PrefTranche>
    where len(tranches) <= 4
    {
        folded_preference_pool(tranches) == total_preference_pool(tranches)
    }
}

verify "Raw IRC § 24 dependent credits are always capped at $2,000 per dependent" {
    forall deps: List<Dependent>
    where len(deps) <= 4
    {
        raw_dependent_credits(deps) <= len(deps) * $2_000.00
    }
}

verify "Phased-out IRC § 24 credits are non-negative and never exceed $2,000 per dependent" {
    forall deps: List<Dependent>,
           magi: Money<USD> in $0.00..=$500_000.00
    where len(deps) <= 4
    {
        household_dependent_credits(deps, magi) >= $0.00
            && household_dependent_credits(deps, magi) <= len(deps) * $2_000.00
    }
}

// =========================================================================
// DECLARATIVE Z3 MAXSMT OPTIMIZATION OVER SYMBOLIC LISTS (`juris optimize`)
// =========================================================================

optimize "MAX COMMON WIPEOUT EXIT: largest sale price leaving common founders $0 (up to 3 tranches <= $10M each)" {
    maximize forall proceeds: Money<USD> in $0.00..=$50_000_000.00,
                    tranches: List<PrefTranche>
    where len(tranches) <= 3
        && all(tranches, |t| t.invested >= $0.00 && t.invested <= $10_000_000.00)
        && common_residual(proceeds, tranches) == $0.00
    {
        proceeds
    }
}

optimize "MAX IRC § 24 CREDIT: maximum legal dependent credit for up to 4 dependents" {
    maximize forall deps: List<Dependent>,
                    magi: Money<USD> in $0.00..=$500_000.00
    where len(deps) <= 4
    {
        household_dependent_credits(deps, magi)
    }
}

optimize "EXACT § 24 PHASEOUT ELIMINATION THRESHOLD: lowest MAGI that zeroes out 3 qualifying children" {
    minimize forall deps: List<Dependent>,
                    magi: Money<USD> in $0.00..=$500_000.00
    where len(deps) == 3
        && all(deps, |d| d.is_qualifying_child && d.age < 17 && d.has_ssn)
        && household_dependent_credits(deps, magi) == $0.00
    {
        magi
    }
}

test "Concrete cap-table waterfall and multi-dependent IRC § 24 scenarios" {
    let cap_table = [
        PrefTranche { invested: $12_000_000.00, is_senior: true, participating: false },
        PrefTranche { invested: $8_000_000.00, is_senior: false, participating: true },
        PrefTranche { invested: $5_000_000.00, is_senior: true, participating: false }
    ];
    assert_eq(senior_preference_pool(cap_table), $17_000_000.00);
    assert_eq(junior_preference_pool(cap_table), $8_000_000.00);
    assert_eq(total_preference_pool(cap_table), $25_000_000.00);
    assert_eq(folded_preference_pool(cap_table), $25_000_000.00);
    assert_eq(senior_tranche_count(cap_table), 2);
    assert_eq(has_participating_preferred(cap_table), true);

    // $20M exit: Senior takes full $17M, Junior takes remaining $3M, Common gets $0
    assert_eq(senior_payout($20_000_000.00, cap_table), $17_000_000.00);
    assert_eq(junior_payout($20_000_000.00, cap_table), $3_000_000.00);
    assert_eq(common_residual($20_000_000.00, cap_table), $0.00);

    // $40M exit: Senior $17M, Junior $8M, Common $15M
    assert_eq(common_residual($40_000_000.00, cap_table), $15_000_000.00);

    let family = [
        Dependent { age: 6, has_ssn: true, is_qualifying_child: true },
        Dependent { age: 12, has_ssn: true, is_qualifying_child: true },
        Dependent { age: 19, has_ssn: true, is_qualifying_child: true }
    ];
    assert_eq(raw_dependent_credits(family), $4_500.00);
    assert_eq(household_dependent_credits(family, $180_000.00), $4_500.00);
    assert_eq(household_dependent_credits(family, $240_000.00), $2_500.00);
}
```
