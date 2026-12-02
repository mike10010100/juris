# 26 U.S.C. §§ 1 & 63 — Federal Individual Income Tax Brackets & Standard Deduction (2025)

## Statutory Source: IRS Rev. Proc. 2024-40 (Tax Year 2025)

Under **26 U.S.C. § 63(c)** as inflation-adjusted by **Rev. Proc. 2024-40**, the 2025 standard
deduction is:
- **Single** or **Married Filing Separately**: $15,000
- **Head of Household**: $22,500
- **Married Filing Jointly**: $30,000

Under **26 U.S.C. § 1(j)** (TCJA rate structure, 2025 brackets), ordinary taxable income is taxed
progressively at **10%, 12%, 22%, 24%, 32%, 35%, and 37%**. Notice that while the first five
brackets for Married Filing Jointly are exact 2x multiples of Single, the **35% bracket caps at
$751,600 for MFJ** versus **$626,350 for Single** (2x Single = $1,252,700), creating an authentic
statutory **marriage penalty** for dual-earner couples above ~$750k combined taxable income.

```juris
authority Statute(Federal);
domain Tax;

enum FilingStatus {
    Single,
    MarriedFilingJointly,
    HeadOfHousehold,
    MarriedFilingSeparately,
}

pure rule irc_63_standard_deduction(status: FilingStatus) -> Money<USD>
  effective 2025-01-01..
  enacted 2024-10-22
{
    match status {
        FilingStatus::Single => $15_000.00,
        FilingStatus::MarriedFilingJointly => $30_000.00,
        FilingStatus::HeadOfHousehold => $22_500.00,
        FilingStatus::MarriedFilingSeparately => $15_000.00,
    }
}

pure rule irc_1_tax_from_taxable(status: FilingStatus, taxable: Money<USD>) -> Money<USD>
  effective 2025-01-01..
  enacted 2024-10-22
{
    let t = max($0.00, taxable);
    // Verbatim IRS Rev. Proc. 2024-40 Section 3.01 statutory bracket ladders
    match status {
        FilingStatus::Single => {
            if t <= $11_925.00 {
                t * 10%
            } else if t <= $48_475.00 {
                $1_192.50 + (t - $11_925.00) * 12%
            } else if t <= $103_350.00 {
                $5_578.50 + (t - $48_475.00) * 22%
            } else if t <= $197_300.00 {
                $17_651.00 + (t - $103_350.00) * 24%
            } else if t <= $250_525.00 {
                $40_199.00 + (t - $197_300.00) * 32%
            } else if t <= $626_350.00 {
                $57_231.00 + (t - $250_525.00) * 35%
            } else {
                $188_769.75 + (t - $626_350.00) * 37%
            }
        },
        FilingStatus::MarriedFilingJointly => {
            if t <= $23_850.00 {
                t * 10%
            } else if t <= $96_950.00 {
                $2_385.00 + (t - $23_850.00) * 12%
            } else if t <= $206_700.00 {
                $11_157.00 + (t - $96_950.00) * 22%
            } else if t <= $394_600.00 {
                $35_302.00 + (t - $206_700.00) * 24%
            } else if t <= $501_050.00 {
                $80_398.00 + (t - $394_600.00) * 32%
            } else if t <= $751_600.00 {
                $114_462.00 + (t - $501_050.00) * 35%
            } else {
                $202_154.50 + (t - $751_600.00) * 37%
            }
        },
        FilingStatus::HeadOfHousehold => {
            if t <= $17_000.00 {
                t * 10%
            } else if t <= $64_850.00 {
                $1_700.00 + (t - $17_000.00) * 12%
            } else if t <= $103_350.00 {
                $7_442.00 + (t - $64_850.00) * 22%
            } else if t <= $197_300.00 {
                $15_912.00 + (t - $103_350.00) * 24%
            } else if t <= $250_525.00 {
                $38_460.00 + (t - $197_300.00) * 32%
            } else if t <= $626_350.00 {
                $55_492.00 + (t - $250_525.00) * 35%
            } else {
                $187_030.75 + (t - $626_350.00) * 37%
            }
        },
        FilingStatus::MarriedFilingSeparately => {
            if t <= $11_925.00 {
                t * 10%
            } else if t <= $48_475.00 {
                $1_192.50 + (t - $11_925.00) * 12%
            } else if t <= $103_350.00 {
                $5_578.50 + (t - $48_475.00) * 22%
            } else if t <= $197_300.00 {
                $17_651.00 + (t - $103_350.00) * 24%
            } else if t <= $250_525.00 {
                $40_199.00 + (t - $197_300.00) * 32%
            } else if t <= $375_800.00 {
                $57_231.00 + (t - $250_525.00) * 35%
            } else {
                $101_077.25 + (t - $375_800.00) * 37%
            }
        },
    }
}

pure rule irc_1_regular_tax(status: FilingStatus, agi: Money<USD>) -> Money<USD>
  effective 2025-01-01..
  enacted 2024-10-22
{
    let taxable = max($0.00, agi - irc_63_standard_deduction(status));
    irc_1_tax_from_taxable(status, taxable)
}

verify "IRC § 1 regular income tax is always non-negative" {
    forall status: FilingStatus, agi: Money<USD> in $0.00..=$5_000_000.00 {
        irc_1_regular_tax(status, agi) >= $0.00
    }
}

verify "IRC § 1 regular income tax alone has no cliffs: marginal tax never exceeds 37%" {
    forall status: FilingStatus, agi: Money<USD> in $0.00..=$2_000_000.00 {
        irc_1_regular_tax(status, agi + $1.00) - irc_1_regular_tax(status, agi) <= $0.37
        && irc_1_regular_tax(status, agi + $1.00) >= irc_1_regular_tax(status, agi)
    }
}
```
