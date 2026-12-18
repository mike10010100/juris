# Automated Z3 Anomaly Hunt on Authentic US Federal Tax & Benefit Law

This module imports the unedited 2025-2026 US IRC stack (`§§ 1, 24, 32, 36B, 63`) and asks Z3 to
"prove" six fairness and monotonicity properties that policymakers often assume federal tax law
satisfies. **Every single property below is FALSE under real US law**—so `juris verify` turns Z3
into an automated statutory bug-finder that synthesizes concrete American households witnessing:

1. **The 26 U.S.C. § 32(i) EITC Investment-Income Cliff** (earning $1 more drops net income)
2. **The 26 U.S.C. § 36B ACA 400% FPL Subsidy Cliff** (earning $1 more drops net income)
3. **The 26 U.S.C. § 36B 133% FPL Contribution Jump** (crossing 133% FPL drops net income)
4. **A Statutory Marriage Penalty Couple** (married filing jointly pays more than two singles)
5. **A Statutory Marriage Bonus Couple** (married filing jointly pays less than two singles)
6. **A Stacked >45% Effective Marginal Tax Rate Zone** (no cliffs—pure stacked phaseouts of § 1 + § 32 + § 36B!)

```juris
import "../combined/household_net_income.law.md" as stack;
import "../federal/irc_001_063_brackets.law.md" as irc1;
import "../federal/irc_032_eitc.law.md" as irc32;
import "../federal/irc_036b_aca_ptc.law.md" as irc36b;

authority Statute(Federal);
domain Tax;

pure rule single_parent_2kids_after_tax(earned: Money<USD>, inv: Money<USD>) -> Money<USD> {
    stack::household_after_tax_income(stack::Household {
        status: irc1::FilingStatus::HeadOfHousehold,
        earned_income: earned,
        investment_income: inv,
        num_children: 2,
        household_size: 3,
        slcsp_annual_premium: $0.00,
    })
}

pure rule family_of_4_after_tax_and_aca(earned: Money<USD>) -> Money<USD> {
    stack::household_after_tax_income(stack::Household {
        status: irc1::FilingStatus::MarriedFilingJointly,
        earned_income: earned,
        investment_income: $0.00,
        num_children: 2,
        household_size: 4,
        slcsp_annual_premium: $24_000.00,
    })
}

pure rule couple_marriage_delta(income_a: Money<USD>, income_b: Money<USD>) -> Money<USD> {
    let single_a = irc1::irc_1_regular_tax(irc1::FilingStatus::Single, income_a);
    let single_b = irc1::irc_1_regular_tax(irc1::FilingStatus::Single, income_b);
    let joint = irc1::irc_1_regular_tax(irc1::FilingStatus::MarriedFilingJointly, income_a + income_b);
    joint - (single_a + single_b)
}

// HUNT 1: Should FAIL with a concrete counterexample right at the § 32(i) $11,950 cliff!
verify "NO INVESTMENT CLIFF: +$1 of investment income never lowers a working parent's after-tax income" {
    forall earned: Money<USD> in $10_000.00..=$30_000.00,
           inv: Money<USD> in $0.00..=$15_000.00
    {
        single_parent_2kids_after_tax(earned, inv + $1.00)
            >= single_parent_2kids_after_tax(earned, inv)
    }
}

// HUNT 2: Should FAIL with a concrete counterexample right at the § 36B 400% FPL ($128,600) cliff!
verify "NO ACA 400% CLIFF: +$1 of wages never lowers a family of 4's after-tax-and-ACA income" {
    forall earned: Money<USD> in $100_000.00..=$140_000.00 {
        family_of_4_after_tax_and_aca(earned + $1.00)
            >= family_of_4_after_tax_and_aca(earned)
    }
}

// HUNT 3: Should FAIL with a concrete counterexample right at the § 36B 133% FPL ($42,759.50) jump!
verify "NO ACA 133% JUMP: +$1 of wages near 133% FPL never lowers a family of 4's net income" {
    forall earned: Money<USD> in $35_000.00..=$50_000.00 {
        family_of_4_after_tax_and_aca(earned + $1.00)
            >= family_of_4_after_tax_and_aca(earned)
    }
}

// HUNT 4A: Should FAIL by synthesizing a real-world MARRIAGE PENALTY couple!
verify "NO MARRIAGE PENALTY: Filing Married Filing Jointly never increases § 1 tax vs two Singles" {
    forall a: Money<USD> in $0.00..=$600_000.00,
           b: Money<USD> in $0.00..=$600_000.00
    {
        couple_marriage_delta(a, b) <= $0.00
    }
}

// HUNT 4B: Should FAIL by synthesizing a real-world MARRIAGE BONUS couple!
verify "NO MARRIAGE BONUS: Filing Married Filing Jointly never decreases § 1 tax vs two Singles" {
    forall a: Money<USD> in $0.00..=$600_000.00,
           b: Money<USD> in $0.00..=$600_000.00
    {
        couple_marriage_delta(a, b) >= $0.00
    }
}

// HUNT 5: Should FAIL by discovering a real stacked >45% Effective Marginal Tax Rate (NO CLIFFS!)
//         where 12% § 1 bracket + 21.06% § 32 EITC phaseout + § 36B ACA climb stack above 45%!
verify "EMTR <= 45% IN SMOOTH ZONE: Earning +$100 in $48k..$60k always leaves at least +$55 net" {
    forall earned: Money<USD> in $48_000.00..=$60_000.00 {
        family_of_4_after_tax_and_aca(earned + $100.00)
            - family_of_4_after_tax_and_aca(earned) >= $55.00
    }
}

// =========================================================================
// Z3 MAXSMT WORST-CASE STATUTORY OPTIMIZATION (`juris optimize`)
// Beyond merely finding *a* counterexample, solve for the EXACT GLOBAL
// worst cliff drop, peak smooth-zone EMTR, max marriage penalty, and max bonus!
// =========================================================================

optimize "EXACT WORST § 32(i) INVESTMENT CLIFF DROP: max net loss from +$1 of investment income" {
    maximize forall earned: Money<USD> in $10_000.00..=$30_000.00,
                    inv: Money<USD> in $0.00..=$15_000.00
    {
        single_parent_2kids_after_tax(earned, inv)
            - single_parent_2kids_after_tax(earned, inv + $1.00)
    }
}

optimize "EXACT WORST § 36B 400% FPL ACA CLIFF DROP: max net loss from +$1 of wages" {
    maximize forall earned: Money<USD> in $100_000.00..=$140_000.00 {
        family_of_4_after_tax_and_aca(earned)
            - family_of_4_after_tax_and_aca(earned + $1.00)
    }
}

optimize "EXACT WORST § 36B 133% FPL CLIFF DROP: max net loss from +$1 of wages" {
    maximize forall earned: Money<USD> in $35_000.00..=$50_000.00 {
        family_of_4_after_tax_and_aca(earned)
            - family_of_4_after_tax_and_aca(earned + $1.00)
    }
}

optimize "EXACT PEAK SMOOTH-ZONE EMTR: max combined tax + benefit loss on +$100 wages in $48k..=$60k" {
    maximize forall earned: Money<USD> in $48_000.00..=$60_000.00 {
        $100.00 - (family_of_4_after_tax_and_aca(earned + $100.00)
            - family_of_4_after_tax_and_aca(earned))
    }
}

optimize "EXACT MAX § 1 MARRIAGE PENALTY: largest extra tax paid by MFJ vs two Singles (each <= $600k)" {
    maximize forall a: Money<USD> in $0.00..=$600_000.00,
                    b: Money<USD> in $0.00..=$600_000.00
    {
        couple_marriage_delta(a, b)
    }
}

optimize "EXACT MAX § 1 MARRIAGE BONUS: largest tax savings from MFJ vs two Singles (each <= $600k)" {
    minimize forall a: Money<USD> in $0.00..=$600_000.00,
                    b: Money<USD> in $0.00..=$600_000.00
    {
        couple_marriage_delta(a, b)
    }
}
```
