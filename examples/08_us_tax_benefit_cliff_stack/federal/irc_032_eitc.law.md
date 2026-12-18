# 26 U.S.C. § 32 — Earned Income Tax Credit (EITC) & § 32(i) Investment-Income Cliff (2025)

## Statutory Source: IRS Rev. Proc. 2024-40 (Tax Year 2025)

The EITC follows a trapezoid in earned income and AGI (`max(earned_income, agi)` governs phaseout):
- **0 children**: 7.65% up to $8,490 (max $649.49); phaseout 7.65% above $10,620 (Single/HoH) or $17,730 (MFJ)
- **1 child**: 34.00% up to $12,730 (max $4,328.20); phaseout 15.98% above $23,350 (Single/HoH) or $30,470 (MFJ)
- **2 children**: 40.00% up to $17,880 (max $7,152.00); phaseout 21.06% above $23,350 (Single/HoH) or $30,470 (MFJ)
- **3+ children**: 45.00% up to $17,880 (max $8,046.00); phaseout 21.06% above $23,350 (Single/HoH) or $30,470 (MFJ)

### Real Statutory Cliff — 26 U.S.C. § 32(i)
If a taxpayer's **disqualified investment income** exceeds **$11,950** (2025 inflation-adjusted limit),
the taxpayer is **100% disqualified** from the EITC—a sudden up to **$8,046 drop** triggered by a
single extra dollar of interest, dividends, or capital gains. Married Filing Separately is generally
disqualified under **26 U.S.C. § 32(d)** unless the taxpayer qualifies for the permanent ARPA
separated-spouse exception (`26 U.S.C. § 32(d)(2)(B)`, living apart for the last 6 months or under a
separation agreement with a qualifying child; this baseline filing-status model covers non-separated
MFS filers).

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
  effective 2025-01-01..
  enacted 2024-10-22
{
    // 26 U.S.C. § 32(d): Non-separated Married Filing Separately is ineligible
    // (absent the § 32(d)(2)(B) separated-spouse-with-child exception).
    require status != irc1::FilingStatus::MarriedFilingSeparately else return $0.00;
    // 26 U.S.C. § 32(i): Disqualified investment income cliff ($11,950 in 2025)
    require investment_income <= $11_950.00 else return $0.00;
    require earned_income >= $0.00 else return $0.00;

    let is_mfj = status == irc1::FilingStatus::MarriedFilingJointly;
    let phaseout_base = max(earned_income, agi);

    if num_children <= 0 {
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
    }
}

verify "IRC § 32 EITC is always bounded between $0 and $8,046.00" {
    forall status: irc1::FilingStatus,
           earned: Money<USD> in $0.00..=$250_000.00,
           inv: Money<USD> in $0.00..=$50_000.00,
           kids: Int in 0..=5
    {
        irc_32_eitc(status, earned, earned + inv, inv, kids) >= $0.00
        && irc_32_eitc(status, earned, earned + inv, inv, kids) <= $8_046.00
    }
}

verify "IRC § 32(d) bars non-separated Married Filing Separately filers from EITC" {
    forall earned: Money<USD> in $0.00..=$100_000.00,
           inv: Money<USD> in $0.00..=$20_000.00,
           kids: Int in 0..=4
    {
        irc_32_eitc(irc1::FilingStatus::MarriedFilingSeparately, earned, earned + inv, inv, kids) == $0.00
    }
}

verify "IRC § 32(i) strictly disqualifies any taxpayer with investment income above $11,950" {
    forall status: irc1::FilingStatus,
           earned: Money<USD> in $0.00..=$100_000.00,
           inv: Money<USD> in $11_950.01..=$100_000.00,
           kids: Int in 0..=4
    {
        irc_32_eitc(status, earned, earned + inv, inv, kids) == $0.00
    }
}
```
