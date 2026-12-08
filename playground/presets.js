export const PRESETS = [
  {
    id: "irc_tax",
    label: "1. IRC § 162(a) Tax Deduction & Safe Harbors (.law.md)",
    filename: "irc_tax.law.md",
    rule: "deductible_expense",
    asOf: "2026-01-01",
    court: "",
    facts: JSON.stringify({ exp: { amount: "$85000.00", category: "Payroll" } }, null, 2),
    events: "[]",
    defaultTab: "tab-eval",
    source: `# Internal Revenue Code § 162(a) — Trade or Business Expenses

Ordinary and necessary business expenses are deductible, with a deterministic
safe harbor for standard payroll and a discretionary boundary for entertainment.

\`\`\`juris
authority Statute(Federal);
domain Tax;
adjudicator TaxCourt;

enum ExpenseCategory { Payroll, Travel, Entertainment }

struct Expense {
    amount: Money<USD>,
    category: ExpenseCategory,
}

rule deductible_expense(exp: Expense) -> Money<USD> ! Discretionary<TaxCourt>
  effective 2025-01-01..
  enacted 2024-12-01
{
    require exp.amount > $0.00 else return $0.00;

    let ok = discretionary("IRC §162(a) Ordinary & Necessary")
        adjudicator TaxCourt
        returns Bool
        factors ["customary in trade", "directly connected to business"]
    {
        safe_harbor "Standard Payroll Safe Harbor"
            when exp.category == ExpenseCategory::Payroll && exp.amount <= $250_000.00
            => true;

        ask("Is this expense ordinary and necessary under IRC § 162(a)?")
    };

    if ok { exp.amount } else { $0.00 }
}

verify "Deduction never exceeds reported expense" {
    forall e: Expense {
        deductible_expense(e) <= e.amount
    }
}

test "Payroll bypasses TaxCourt purely" {
    let r = deductible_expense(Expense { amount: $85_000.00, category: ExpenseCategory::Payroll });
    assert_pure(r);
    assert_eq(r, $85_000.00);
}

test "Entertainment suspends for TaxCourt adjudication" {
    let r = deductible_expense(Expense { amount: $12_000.00, category: ExpenseCategory::Entertainment });
    assert_needs_adjudication(r);
}
\`\`\`
`,
  },
  {
    id: "adu_kleene",
    label: "2. ADU Zoning & Kleene 3-Valued Partial Facts (.law.md)",
    filename: "adu_zoning.law.md",
    rule: "adu_permit_decision",
    asOf: "2026-01-01",
    court: "",
    facts: JSON.stringify(
      {
        p: {
          height: "25.ft",
        },
      },
      null,
      2
    ),
    events: "[]",
    defaultTab: "tab-eval",
    source: `# Municipal Code § 14.20 — Accessory Dwelling Units

Try evaluating with ONLY \`{"p": {"height": "25.ft"}}\`: Kleene 3-valued logic
determines \`false\` immediately without asking for unknown lot area or setbacks.
Then try \`{"p": {"height": "19.ft", "lot_area": "5000.sqft", "adu_area": "650.sqft", "rear_setback": "4.ft", "side_setback": "4.ft"}}\` to trigger ZoningBoard review.

\`\`\`juris
authority Local(MetroCity);
domain Zoning;
adjudicator ZoningBoard;

struct AduProposal {
    lot_area: SqFt,
    adu_area: SqFt,
    height: Feet,
    rear_setback: Feet,
    side_setback: Feet,
}

pure rule adu_by_right(p: AduProposal) -> Bool {
    p.lot_area >= 4000.sqft
        && p.adu_area >= 200.sqft
        && p.adu_area <= 800.sqft
        && p.adu_area <= p.lot_area * 40%
        && p.height >= 8.ft
        && p.height <= 16.ft
        && p.rear_setback >= 4.ft
        && p.side_setback >= 4.ft
}

rule adu_permit_decision(p: AduProposal) -> Bool ! Discretionary<ZoningBoard> {
    require p.height <= 22.ft else return false;
    require p.rear_setback >= 2.ft else return false;
    require p.side_setback >= 2.ft else return false;
    require p.adu_area <= 1200.sqft else return false;

    discretionary("Muni §14.22 Variance")
        adjudicator ZoningBoard
        returns Bool
        factors ["unique lot topography", "neighborhood scale"]
    {
        safe_harbor "By-Right ADU (§14.20)"
            when adu_by_right(p)
            => true;

        ask("Does lot topography justify a variance?")
    }
}

test "By-right ADU approves purely" {
    let ok = adu_permit_decision(AduProposal {
        lot_area: 5000.sqft,
        adu_area: 650.sqft,
        height: 14.ft,
        rear_setback: 5.ft,
        side_setback: 5.ft,
    });
    assert_pure(ok);
    assert_eq(ok, true);
}
\`\`\`
`,
  },
  {
    id: "lease_deontic",
    label: "3. Residential Lease Deontic State Machine (.law)",
    filename: "residential_lease.law",
    rule: "residential_lease",
    asOf: "2026-02-20",
    court: "",
    facts: JSON.stringify({ tenant: "Tenant", landlord: "Landlord", rent: "$2400.00" }, null, 2),
    events: JSON.stringify(
      [
        { date: "2026-02-01", action: "MonthStart" },
        { date: "2026-02-09", actor: "Landlord", action: "LockoutTenantWithoutCourtOrder" },
      ],
      null,
      2
    ),
    defaultTab: "tab-simulate",
    source: `authority Statute(State) non_derogable;
domain Housing;
party Landlord, Tenant;

#[cite("State Civil Code § 1941.1")]
deontic state_housing_floor()
  effective 2020-01-01..
  enacted 2019-09-01
{
    prohibition ban_self_help_lockout:
        bearer Landlord
        must_not LockoutTenantWithoutCourtOrder
        on_breach => remedy InjunctiveRelief + StatutoryDamages($2_500.00)
}

authority Contract;

#[cite("Standard Residential Lease § 4")]
deontic residential_lease(tenant: Party, landlord: Party, rent: Money<USD>)
  effective 2026-01-01..
  enacted 2025-12-15
{
    obligation pay_monthly_rent:
        bearer tenant
        beneficiary landlord
        must Pay(rent) within 5.days of MonthStart
        on_breach => {
            obligation pay_late_fee:
                bearer tenant
                beneficiary landlord
                must Pay(min(rent * 5%, $75.00)) within 10.days of Breach
                on_breach => permission evict:
                    bearer landlord
                    may InitiateEvictionNotice
        }
}
`,
  },
  {
    id: "precedent_loper",
    label: "4. Case-Law Precedent (Chevron -> Loper Bright) & Zombie Check (.law)",
    filename: "precedent_loper_bright.law",
    rule: "apa_deference_required",
    asOf: "2026-01-01",
    court: "CA2",
    facts: JSON.stringify({ statute_ambiguous: true, agency_reasonable: true }, null, 2),
    events: "[]",
    defaultTab: "tab-check",
    source: `authority Statute(Federal);
domain AdministrativeLaw;

holding chevron_1984
  court SupremeCourt
  decided 1984-06-25
  interprets "5 U.S.C. §706"
  (statute_ambiguous: Bool, agency_reasonable: Bool) -> Bool
{
    statute_ambiguous && agency_reasonable
}

holding loper_bright_2024
  court SupremeCourt
  decided 2024-06-28
  overrules chevron_1984
  interprets "5 U.S.C. §706"
  (statute_ambiguous: Bool, agency_reasonable: Bool) -> Bool
{
    false
}

// Stale circuit holding still citing overruled Chevron triggers lint L012 (ZombiePrecedent):
holding stale_circuit_ruling
  court Appellate(CA2)
  decided 2018-05-01
  follows chevron_1984;

rule apa_deference_required(statute_ambiguous: Bool, agency_reasonable: Bool) -> Bool ! Discretionary<FederalCourt> {
    discretionary("5 U.S.C. §706")
        adjudicator FederalCourt
        returns Bool
    {
        ask("Does the court defer to the agency's statutory interpretation?")
    }
}
`,
  },
  {
    id: "real_xml_lint",
    label: "5. Live Federal XML Lint (Pub. L. 119-21 § 100010(c)(2)) (.xml)",
    filename: "PLAW-119publ21-excerpt.xml",
    rule: "",
    asOf: "2026-01-01",
    court: "",
    facts: "{}",
    events: "[]",
    defaultTab: "tab-check",
    source: `<?xml version="1.0" encoding="UTF-8"?>
<!-- Verbatim excerpt from enacted Public Law 119-21, 139 Stat. 372 (8 U.S.C. § 1809) -->
<pLaw xmlns="http://schemas.gpo.gov/xml/uslm">
  <main>
    <section identifier="/us/pl/119/21/tX/stA/ptI/s100010">
      <num value="100010">SEC. 100010.</num>
      <heading>FEE RELATING TO RENEWAL AND EXTENSION OF EMPLOYMENT AUTHORIZATION FOR PAROLEES.</heading>
      <subsection identifier="/us/pl/119/21/tX/stA/ptI/s100010/c">
        <num value="c">(c)</num>
        <heading>Disposition of Fees</heading>
        <chapeau>During each fiscal year—</chapeau>
        <paragraph identifier="/us/pl/119/21/tX/stA/ptI/s100010/c/1">
          <num value="1">(1)</num>
          <chapeau>25 percent of the fees collected pursuant to this section—</chapeau>
          <subparagraph identifier="/us/pl/119/21/tX/stA/ptI/s100010/c/1/A">
            <num value="A">(A)</num>
            <content>shall be credited to U.S. Citizenship and Immigration Services;</content>
          </subparagraph>
        </paragraph>
        <paragraph identifier="/us/pl/119/21/tX/stA/ptI/s100010/c/2">
          <num value="2">(2)</num>
          <content>any amounts collected pursuant to this section that are not credited to U.S. Citizenship and Immigration Services pursuant to subparagraph (A) shall be deposited into the general fund of the Treasury.</content>
        </paragraph>
      </subsection>
    </section>
  </main>
</pLaw>
`,
  },
];
