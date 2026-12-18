# Reformed US Federal Tax & Benefit Stack (Smooth Phaseouts — Zero Cliffs)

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
  enacted 2025-09-01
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
  enacted 2025-09-01
{
    let gross = h.earned_income + h.investment_income;
    gross - net_federal_tax_and_aca(h)
}

verify "REFORMED STACK: +$1 investment income NEVER lowers working single parent's net income!" {
    forall earned: Money<USD> in $10_000.00..=$30_000.00,
           inv: Money<USD> in $0.00..=$30_000.00
    {
        let h1 = Household {
            status: irc1::FilingStatus::HeadOfHousehold,
            earned_income: earned,
            investment_income: inv,
            num_children: 2,
            household_size: 3,
            slcsp_annual_premium: $0.00,
        };
        let h2 = Household {
            status: irc1::FilingStatus::HeadOfHousehold,
            earned_income: earned,
            investment_income: inv + $1.00,
            num_children: 2,
            household_size: 3,
            slcsp_annual_premium: $0.00,
        };
        household_after_tax_income(h2) >= household_after_tax_income(h1)
    }
}

verify "REFORMED STACK: +$1 wages NEVER lowers family of 4's net income anywhere from $32.15k to $200k!" {
    forall earned: Money<USD> in $32_150.00..=$200_000.00 {
        let h1 = Household {
            status: irc1::FilingStatus::MarriedFilingJointly,
            earned_income: earned,
            investment_income: $0.00,
            num_children: 2,
            household_size: 4,
            slcsp_annual_premium: $24_000.00,
        };
        let h2 = Household {
            status: irc1::FilingStatus::MarriedFilingJointly,
            earned_income: earned + $1.00,
            investment_income: $0.00,
            num_children: 2,
            household_size: 4,
            slcsp_annual_premium: $24_000.00,
        };
        household_after_tax_income(h2) >= household_after_tax_income(h1)
    }
}
```
