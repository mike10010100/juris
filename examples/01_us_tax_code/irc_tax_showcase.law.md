# Title 26 — Internal Revenue Code Showcase (Literate `.law.md`)

This literate `juris` module interleaves statutory prose directly with formally checked executable rules, proving:
- **IRC § 121** principal residence gain exclusion (exact money + dates)
- **IRC § 162(a)** business expense deduction with `discretionary` `TaxCourt` boundary & deterministic `safe_harbor`s
- **Bitemporal retroactive amendment** with a `grandfather_if` clause
- **IRC § 318-style cyclic corporate ownership attribution** via bounded monotonic `fixpoint`
- **SMT formal proofs** of no-welfare-cliff monotonicity and worst-case bounded judicial penalties

## 26 U.S.C. § 121(a)–(b) — Exclusion of Gain from Sale of Principal Residence
Gross income shall not include gain from the sale or exchange of property if, during the 5-year period ending on the date of the sale or exchange, such property has been owned and used by the taxpayer as the taxpayer's principal residence for periods aggregating 2 years or more. The amount of gain excluded shall not exceed $250,000 ($500,000 for certain joint returns).

```juris
authority Statute(Federal);
domain Tax;
adjudicator TaxCourt;

enum FilingStatus {
    Single,
    MarriedFilingJointly,
    HeadOfHousehold,
}

struct HomeSale {
    gain: Money<USD>,
    months_owned_in_last_5yr: Int,
    months_lived_in_last_5yr: Int,
    status: FilingStatus,
    used_exclusion_in_last_2yr: Bool,
}

pure rule irc_121_exclusion(sale: HomeSale) -> Money<USD>
  effective 1997-05-07..
  enacted 1997-08-05
{
    require sale.gain > $0.00 else return $0.00;
    require !sale.used_exclusion_in_last_2yr else return $0.00;
    require sale.months_owned_in_last_5yr >= 24 else return $0.00;
    require sale.months_lived_in_last_5yr >= 24 else return $0.00;

    let cap = match sale.status {
        FilingStatus::MarriedFilingJointly => $500_000.00,
        _ => $250_000.00,
    };
    min(sale.gain, cap)
}
```

## 26 U.S.C. § 162(a) — Trade or Business Expenses
There shall be allowed as a deduction all the ordinary and necessary expenses paid or incurred during the taxable year in carrying on any trade or business.

```juris
enum ExpenseCategory {
    Payroll,
    CommercialRent,
    OfficeSupplies,
    Equipment,
    ClientEntertainment,
    Travel,
}

struct BusinessExpense {
    tax_year: Int,
    amount: Money<USD>,
    category: ExpenseCategory,
    is_personal_commute: Bool,
}

rule irc_162_deduction(exp: BusinessExpense, year: Int) -> Money<USD> ! Discretionary<TaxCourt>
  effective 1954-08-16..
  enacted 1954-08-16
{
    require exp.tax_year == year else return $0.00;
    require !exp.is_personal_commute else return $0.00;
    require exp.amount > $0.00 else return $0.00;

    let ordinary_and_necessary = discretionary("IRC §162(a)")
        adjudicator TaxCourt
        returns Bool
        factors [
            "customary and usual in the taxpayer's trade",
            "appropriate and helpful for developing the business",
            "not lavish or extravagant under the circumstances",
        ]
    {
        safe_harbor "Core Operating Costs"
            when exp.category in [ExpenseCategory::Payroll, ExpenseCategory::CommercialRent, ExpenseCategory::OfficeSupplies]
                 && exp.amount <= $250_000.00
            => true;

        safe_harbor "De Minimis Tangible Property (§1.263(a)-1(f))"
            when exp.category == ExpenseCategory::Equipment && exp.amount <= $2_500.00
            => true;

        ask("Is this expense ordinary and necessary in carrying on a trade or business?")
    };

    if ordinary_and_necessary { exp.amount } else { $0.00 }
}
```

## 26 U.S.C. § 6662 — Bounded Accuracy Penalty & Smooth Credit Phaseout
A statutory accuracy-related penalty assessed by the Tax Court is strictly capped between $0 and $10,000 for this tier, and the household credit phases out smoothly at 20% above $50,000 so earning an additional dollar never lowers after-credit income.

```juris
rule assessed_liability(base_tax: Money<USD>) -> Money<USD> ! Discretionary<TaxCourt>
  effective 2020-01-01..
  enacted 2019-12-20
{
    let penalty = discretionary("IRC §6662")
        adjudicator TaxCourt
        returns Money<USD> in $0.00..=$10_000.00
        factors ["negligence", "substantial understatement", "reasonable cause and good faith"]
    {
        safe_harbor "Zero Tax Base" when base_tax <= $0.00 => $0.00;
        ask("Determine accuracy-related penalty within statutory cap")
    };
    base_tax + penalty
}

pure rule net_income_with_credit(gross: Money<USD>) -> Money<USD>
  effective 2024-01-01..
  enacted 2023-12-15
{
    let phaseout = max($0.00, (gross - $50_000.00) * 20%);
    let credit = max($0.00, $5_000.00 - phaseout);
    gross + credit
}
```

## Bitemporal Retroactive Credit Amendment with Grandfather Clause
Congress enacted a $7,500 clean energy credit in 2022 effective 2023-01-01, then enacted a retroactive reduction to $3,750 on 2024-07-01 applying back to 2023-01-01—while grandfathering taxpayers who filed before 2024-04-15.

```juris
pure rule clean_energy_credit(filing_date: Date) -> Money<USD>
  effective 2023-01-01..
  enacted 2022-08-16
{
    $7_500.00
}

pure rule clean_energy_credit_2024_amendment(filing_date: Date) -> Money<USD>
  effective 2023-01-01..
  enacted 2024-07-01
  amends clean_energy_credit
  grandfather_if filing_date < 2024-04-15
{
    $3_750.00
}
```

## 26 U.S.C. § 318 — Cyclic Corporate Ownership Attribution (`fixpoint`)
Constructive ownership across circular corporate holdings (A owns B, B owns A, B owns Target) converges deterministically via bounded monotonic fixed-point iteration instead of looping infinitely.

```juris
struct OwnershipEdge {
    from: String,
    to: String,
    share: Percent,
}

fixpoint constructive_ownership(owner: String, target: String, edges: List<OwnershipEdge>) -> Percent
  max_iters 100
  tolerance 0.0001
{
    let direct = sum(filter(edges, |e| e.from == owner && e.to == target), |e| e.share);
    let indirect = sum(filter(edges, |e| e.from == owner && e.to != target), |e| {
        e.share * constructive_ownership(e.to, target, edges)
    });
    min(100%, direct + indirect)
}
```

## Formal Verification Properties & Regression Tests

```juris
verify "Smooth credit phaseout has zero welfare cliffs" {
    forall a: Money<USD> in $0.00..=$200_000.00, b: Money<USD> in $0.00..=$200_000.00
    where a < b {
        net_income_with_credit(a) <= net_income_with_credit(b)
    }
}

verify "Total liability never exceeds base + $10k under ANY TaxCourt penalty ruling" {
    forall base: Money<USD> in $0.00..=$1_000_000.00 {
        assessed_liability(base) <= base + $10_000.00
    }
}

verify "Zero unresolved same-tier statutory conflicts" {
    no_conflicts
}

test "IRC §121 married joint exclusion caps at $500k" {
    let excl = irc_121_exclusion(HomeSale {
        gain: $620_000.00,
        months_owned_in_last_5yr: 36,
        months_lived_in_last_5yr: 30,
        status: FilingStatus::MarriedFilingJointly,
        used_exclusion_in_last_2yr: false,
    });
    assert_pure(excl);
    assert_eq(excl, $500_000.00);
}

test "IRC §162 payroll safe harbor runs purely without TaxCourt" {
    let d = irc_162_deduction(BusinessExpense {
        tax_year: 2026,
        amount: $120_000.00,
        category: ExpenseCategory::Payroll,
        is_personal_commute: false,
    }, 2026);
    assert_pure(d);
    assert_eq(d, $120_000.00);
}

test "IRC §162 client entertainment suspends for TaxCourt then resolves via oracle" {
    let exp = BusinessExpense {
        tax_year: 2026,
        amount: $18_000.00,
        category: ExpenseCategory::ClientEntertainment,
        is_personal_commute: false,
    };
    let suspended = irc_162_deduction(exp, 2026);
    assert_needs_adjudication(suspended);

    let disallowed = with_oracle("IRC §162(a)", false, || irc_162_deduction(exp, 2026));
    assert_eq(disallowed, $0.00);
}

test "Bitemporal credit respects enactment date and grandfather clause" {
    let before_amend = as_of(2023-06-01, 2024-03-01, || clean_energy_credit(2024-05-01));
    assert_eq(before_amend, $7_500.00);

    let after_late = as_of(2023-06-01, 2024-09-01, || clean_energy_credit(2024-05-01));
    assert_eq(after_late, $3_750.00);

    let after_grandfathered = as_of(2023-06-01, 2024-09-01, || clean_energy_credit(2024-03-10));
    assert_eq(after_grandfathered, $7_500.00);
}

test "Cyclic ownership A <-> B -> Target converges to 33.33%" {
    let edges = [
        OwnershipEdge { from: "A", to: "B", share: 50% },
        OwnershipEdge { from: "B", to: "A", share: 50% },
        OwnershipEdge { from: "B", to: "Target", share: 50% },
    ];
    let pct = constructive_ownership("A", "Target", edges);
    assert(pct >= 33% && pct <= 34%);
}
```
