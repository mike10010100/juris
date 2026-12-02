# Proposed Reform to 26 U.S.C. § 32(i) — Smooth EITC Investment-Income Phaseout

Instead of destroying 100% of EITC at `$11,950.01` of investment income (an 800,000% marginal tax
spike), this reform bill replaces the binary `§ 32(i)` cliff with a smooth **25% phaseout** of any
investment income exceeding `$11,950.00`—strictly non-decreasing for every taxpayer while keeping
all other § 32 parameters identical.

```juris
import "irc1" as irc1;

authority Statute(Federal);
domain Tax;

pure rule irc_32_eitc(
    status: irc1::FilingStatus,
    earned_income: Money<USD>,
    agi: Money<USD>,
    investment_income: Money<USD>,
    num_children: Int
) -> Money<USD>
  effective 2026-01-01..
  enacted 2025-09-01
{
    require status != irc1::FilingStatus::MarriedFilingSeparately else return $0.00;
    require earned_income >= $0.00 else return $0.00;

    let is_mfj = status == irc1::FilingStatus::MarriedFilingJointly;
    let phaseout_base = max(earned_income, agi);

    let base_eitc = if num_children <= 0 {
        let phase_in = min(earned_income, $8_490.00) * 7.65%;
        let po_start = if is_mfj { $17_730.00 } else { $10_620.00 };
        let phase_out = max($0.00, phaseout_base - po_start) * 7.65%;
        max($0.00, phase_in - phase_out)
    } else if num_children == 1 {
        let phase_in = min(earned_income, $12_730.00) * 34%;
        let po_start = if is_mfj { $30_470.00 } else { $23_350.00 };
        let phase_out = max($0.00, phaseout_base - po_start) * 15.98%;
        max($0.00, phase_in - phase_out)
    } else if num_children == 2 {
        let phase_in = min(earned_income, $17_880.00) * 40%;
        let po_start = if is_mfj { $30_470.00 } else { $23_350.00 };
        let phase_out = max($0.00, phaseout_base - po_start) * 21.06%;
        max($0.00, phase_in - phase_out)
    } else {
        let phase_in = min(earned_income, $17_880.00) * 45%;
        let po_start = if is_mfj { $30_470.00 } else { $23_350.00 };
        let phase_out = max($0.00, phaseout_base - po_start) * 21.06%;
        max($0.00, phase_in - phase_out)
    };

    // Reform: smooth 25% phaseout above $11,950 instead of binary 100% cliff!
    let inv_phaseout = max($0.00, investment_income - $11_950.00) * 25%;
    max($0.00, base_eitc - inv_phaseout)
}

verify "REFORMED § 32(i): +$1 investment income NEVER drops EITC by more than $0.47 (cliff eliminated!)" {
    forall status: irc1::FilingStatus,
           earned: Money<USD> in $0.00..=$100_000.00,
           inv: Money<USD> in $0.00..=$50_000.00,
           kids: Int in 0..=4
    {
        irc_32_eitc(status, earned, earned + inv, inv, kids)
            - irc_32_eitc(status, earned, earned + inv + $1.00, inv + $1.00, kids)
            <= $0.47
    }
}
```
