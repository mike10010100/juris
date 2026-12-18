# Combined US Federal Tax & Benefit Stack (26 U.S.C. §§ 1, 24, 32, 36B & 63)

This entry module composes four real, independently enacted chapters of the Internal Revenue Code—
ordinary progressive brackets (`§ 1`/`§ 63`), the Child Tax Credit (`§ 24` with bitemporal 2025
TCJA-to-OBBBA enactment), the Earned Income Tax Credit (`§ 32`), and the Affordable Care Act
Premium Tax Credit (`§ 36B`, 2026 post-ARPA schedule)—into a single household net-income model.

Each section looks benign in isolation; stacking them reveals real statutory cliffs, marriage
penalties, marriage bonuses, and hidden effective marginal tax spikes.

```juris
import "irc1" as irc1;
import "irc24" as irc24;
import "irc32" as irc32;
import "irc36b" as irc36b;

authority Statute(Federal);
domain Tax;

struct Household {
    status: irc1::FilingStatus,
    earned_income: Money<USD>,
    investment_income: Money<USD>,
    num_children: Int,
    household_size: Int,
    slcsp_annual_premium: Money<USD>,
}

pure rule net_federal_tax_and_aca(h: Household) -> Money<USD>
  effective 2026-01-01..
  enacted 2025-07-18
{
    let agi = h.earned_income + h.investment_income;
    let reg_tax = irc1::irc_1_regular_tax(h.status, agi);
    let ctc = irc24::irc_24_total_ctc(h.status, agi, h.earned_income, reg_tax, h.num_children);
    let eitc = irc32::irc_32_eitc(h.status, h.earned_income, agi, h.investment_income, h.num_children);
    let ptc = irc36b::irc_36b_aca_ptc(h.status, agi, h.household_size, h.slcsp_annual_premium);
    reg_tax - ctc - eitc - ptc
}

pure rule household_after_tax_income(h: Household) -> Money<USD>
  effective 2026-01-01..
  enacted 2025-07-18
{
    let gross = h.earned_income + h.investment_income;
    gross - net_federal_tax_and_aca(h)
}

test "Real US Tax & Benefit Cliff Stack — concrete authentic 2025-2026 scenarios" {
    // 1. REAL CLIFF #1: 26 U.S.C. § 32(i) EITC Investment Income Cliff ($11,950 -> $11,951)
    //    Head of Household, 2 children, $18,000 wages:
    //    - At $11,950 investment income (AGI = $29,950): EITC = $7,152 - ($29,950 - $23,350)*21.06% = $5,762.04!
    //    - At $11,951 investment income (AGI = $29,951): EITC = $0.00!
    let below_eitc_cliff = Household {
        status: irc1::FilingStatus::HeadOfHousehold,
        earned_income: $18_000.00,
        investment_income: $11_950.00,
        num_children: 2,
        household_size: 3,
        slcsp_annual_premium: $0.00,
    };
    let above_eitc_cliff = Household {
        status: irc1::FilingStatus::HeadOfHousehold,
        earned_income: $18_000.00,
        investment_income: $11_951.00,
        num_children: 2,
        household_size: 3,
        slcsp_annual_premium: $0.00,
    };
    assert_eq(
        irc32::irc_32_eitc(irc1::FilingStatus::HeadOfHousehold, $18_000.00, $29_950.00, $11_950.00, 2),
        $5_762.04
    );
    assert_eq(
        irc32::irc_32_eitc(irc1::FilingStatus::HeadOfHousehold, $18_000.00, $29_951.00, $11_951.00, 2),
        $0.00
    );
    // Earning $1 more drops net after-tax income by more than $5,760!
    assert(household_after_tax_income(above_eitc_cliff) < household_after_tax_income(below_eitc_cliff) - $5_760.00);

    // 2. REAL CLIFF #2: 26 U.S.C. § 36B ACA 400% FPL Subsidy Cliff ($128,600 -> $128,601)
    //    Family of 4 (official 2025 HHS FPL = $32,150; 400% FPL = $128,600), $24,000 annual SLCSP premium:
    //    - At $128,600: required contribution = 9.96% * $128,600 = $12,808.56 -> PTC = $11,191.44!
    //    - At $128,601: > 400% FPL -> PTC = $0.00!
    let at_400_fpl = Household {
        status: irc1::FilingStatus::MarriedFilingJointly,
        earned_income: $128_600.00,
        investment_income: $0.00,
        num_children: 2,
        household_size: 4,
        slcsp_annual_premium: $24_000.00,
    };
    let over_400_fpl = Household {
        status: irc1::FilingStatus::MarriedFilingJointly,
        earned_income: $128_601.00,
        investment_income: $0.00,
        num_children: 2,
        household_size: 4,
        slcsp_annual_premium: $24_000.00,
    };
    assert_eq(
        irc36b::irc_36b_aca_ptc(irc1::FilingStatus::MarriedFilingJointly, $128_600.00, 4, $24_000.00),
        $11_191.44
    );
    assert_eq(
        irc36b::irc_36b_aca_ptc(irc1::FilingStatus::MarriedFilingJointly, $128_601.00, 4, $24_000.00),
        $0.00
    );
    // Earning $1 more collapses household after-tax-and-healthcare income by over $11,180!
    assert(household_after_tax_income(over_400_fpl) < household_after_tax_income(at_400_fpl) - $11_180.00);

    // 3. REAL MARRIAGE PENALTY (§ 1 top 37% bracket compression):
    //    Two Singles each earning $465,000 ($450,000 taxable each, capped at 35% bracket)
    //    vs MFJ earning $930,000 ($900,000 taxable -> $148,400 taxed at 37% instead of 35%):
    //    Exact statutory marriage penalty = $148,400 * 2% = $2,968.00!
    let single_tax = irc1::irc_1_regular_tax(irc1::FilingStatus::Single, $465_000.00);
    let mfj_tax = irc1::irc_1_regular_tax(irc1::FilingStatus::MarriedFilingJointly, $930_000.00);
    assert_eq(mfj_tax - (single_tax + single_tax), $2_968.00);

    // 4. REAL MARRIAGE BONUS (single-earner couple: $120,000 + $0):
    let one_earner_single = irc1::irc_1_regular_tax(irc1::FilingStatus::Single, $120_000.00)
        + irc1::irc_1_regular_tax(irc1::FilingStatus::Single, $0.00);
    let one_earner_mfj = irc1::irc_1_regular_tax(irc1::FilingStatus::MarriedFilingJointly, $120_000.00);
    assert(one_earner_mfj < one_earner_single - $5_000.00);
}
```
