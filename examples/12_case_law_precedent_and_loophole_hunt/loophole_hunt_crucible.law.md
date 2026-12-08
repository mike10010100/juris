# Automated Statutory Loophole & Dead-Law Hunt Crucible (`juris hunt`)

Notice that this statute contains **ZERO** hand-written `verify` or `optimize` blocks.
Running `juris hunt` automatically sweeps every rule via Z3 SAT and `MaxSMT` to expose:

- **`H001` (`DeadBranch`)** & **`H002` (`VacuousCondition`)** in `legacy_deduction_dead_clause`
- **`H003` (`ShadowedSafeHarbor`)** & **`H004` (`ShadowedDiscretionary`)** in `over_sheltered_variance`
- **`H005` (`BenefitCliff`)** & **`H007` (`SplittingArbitrage`)** in `startup_grant_cliff`
- **`H006` (`ExtremeMarginalRate`)** & **`H007` (`SplittingArbitrage`)** in `small_biz_surtax_notch`
- **Zero findings** on `clean_proportional_excise`!

```juris
authority Statute(State);
domain Tax;

adjudicator ZoningBoard;

// H002 (vacuous require on bounded type) + H001 (unreachable if-then branch)
pure rule legacy_deduction_dead_clause(
    qualified_spend: Money<USD> in $1_000.00..=$100_000.00
) -> Money<USD> {
    require qualified_spend >= $500.00 else return $0.00;
    if qualified_spend < $250.00 {
        $9_999.00
    } else {
        qualified_spend * 10%
    }
}

// H003 (subsumed safe harbor) + H004 (100% covered unreachable discretionary block)
rule over_sheltered_variance(lot_sqft: SqFt) -> Bool ! Discretionary<ZoningBoard> {
    discretionary("Muni Code § 14.2") adjudicator ZoningBoard returns Bool {
        safe_harbor "Standard Lot" when lot_sqft <= 5000.sqft => true;
        safe_harbor "Tiny Lot Subsumed" when lot_sqft <= 2000.sqft => true;
        safe_harbor "Large Lot Denied" when lot_sqft > 5000.sqft => false;
        ask("Should the board grant an unreachable discretionary variance?")
    }
}

// H005 (Benefit Cliff: -$15,000 drop on +$1 revenue) + H007 (Entity-splitting credit arbitrage)
pure rule startup_grant_cliff(annual_revenue: Money<USD>) -> Money<USD> {
    if annual_revenue <= $100_000.00 {
        $15_000.00
    } else {
        $0.00
    }
}

// H006 (Extreme Marginal Tax Spike: +$12,500 surtax notch on +$1) + H007 (Entity-splitting tax avoidance)
pure rule small_biz_surtax_notch(gross_receipts: Money<USD>) -> Money<USD> {
    if gross_receipts > $250_000.00 {
        gross_receipts * 12% + $12_500.00
    } else {
        gross_receipts * 5%
    }
}

// Clean proportional excise tax: 0 findings!
pure rule clean_proportional_excise(sales: Money<USD>) -> Money<USD> {
    sales * 4%
}
```
