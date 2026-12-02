# 26 U.S.C. § 24 — Child Tax Credit (CTC) & Additional Child Tax Credit (ACTC)

## Bitemporal Modeling of Real 2025 Federal Legislation

- **TCJA 2025 baseline** (`effective 2018-01-01..2025-12-31`, `enacted 2017-12-22`): **$2,000** per
  qualifying child, phaseout starting at **$200,000** (Single/HoH/MFS) or **$400,000** (MFJ) at
  **$50 per $1,000 (or fraction thereof)** of excess MAGI (`26 U.S.C. § 24(b)(1)`), and refundable
  Additional Child Tax Credit (ACTC) up to **$1,700 per child** (15% of earned income over $2,500).
- **One Big Beautiful Bill Act (P.L. 119-21)** (`amends irc_24_credit_per_child`,
  `effective 2025-01-01..`, `enacted 2025-07-04`): retroactively increases the 2025 base credit from
  **$2,000 to $2,200** per qualifying child while keeping the $200k/$400k thresholds and $1,700
  refundable ACTC cap. Because `effective_start < enacted`, `juris` tracks both law-time snapshots
  (`--as-of 2025-04-15` -> $2,000 vs `--as-of 2025-08-01` -> $2,200) and flags the retroactivity
  explicitly in `juris audit`.

```juris
import "irc1" as irc1;

authority Statute(Federal);
domain Tax;

pure rule irc_24_credit_per_child() -> Money<USD>
  effective 2018-01-01..2025-12-31
  enacted 2017-12-22
{
    $2_000.00
}

pure rule irc_24_credit_per_child_obbba() -> Money<USD>
  amends irc_24_credit_per_child
  effective 2025-01-01..
  enacted 2025-07-04
{
    $2_200.00
}

pure rule irc_24_phaseout_threshold(status: irc1::FilingStatus) -> Money<USD>
  effective 2018-01-01..
  enacted 2017-12-22
{
    match status {
        irc1::FilingStatus::MarriedFilingJointly => $400_000.00,
        _ => $200_000.00,
    }
}

pure rule irc_24_total_ctc(
    status: irc1::FilingStatus,
    agi: Money<USD>,
    earned_income: Money<USD>,
    regular_tax: Money<USD>,
    num_children: Int
) -> Money<USD>
  effective 2025-01-01..
  enacted 2025-07-04
{
    require num_children > 0 else return $0.00;
    let per_child = irc_24_credit_per_child();
    let max_credit = per_child * num_children;
    let threshold = irc_24_phaseout_threshold(status);
    let excess = max($0.00, agi - threshold);

    // 26 U.S.C. § 24(b)(1): $50 reduction for each $1,000 (or fraction thereof) above threshold
    let thousand_steps = ceil_dollars(excess / $1_000.00);
    let after_phaseout = max($0.00, max_credit - thousand_steps * $50.00);

    // Split into nonrefundable CTC (offsets regular tax) + refundable ACTC (§ 24(h)(5))
    let nonrefundable = min(after_phaseout, max($0.00, regular_tax));
    let unused = max($0.00, after_phaseout - nonrefundable);
    let actc_cap = $1_700.00 * num_children;
    let actc_earned_formula = max($0.00, (earned_income - $2_500.00) * 15%);
    let refundable_actc = min(unused, min(actc_cap, actc_earned_formula));

    nonrefundable + refundable_actc
}

verify "IRC § 24 total Child Tax Credit is always non-negative and never exceeds statutory cap" {
    forall status: irc1::FilingStatus,
           agi: Money<USD> in $0.00..=$600_000.00,
           earned: Money<USD> in $0.00..=$600_000.00,
           reg_tax: Money<USD> in $0.00..=$200_000.00,
           kids: Int in 0..=4
    {
        irc_24_total_ctc(status, agi, earned, reg_tax, kids) >= $0.00
        && irc_24_total_ctc(status, agi, earned, reg_tax, kids) <= $2_200.00 * kids
    }
}
```
