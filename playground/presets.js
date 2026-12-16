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
  {
    id: "hr9086_ramseyer",
    label: "6. Live Bill vs. U.S. Code Ramseyer Redline (H.R. 9086 → 22 U.S.C.) (.xml)",
    filename: "BILLS-119hr9086eh-excerpt.xml",
    rule: "",
    asOf: "2026-01-01",
    court: "",
    facts: "{}",
    events: "[]",
    defaultTab: "tab-check",
    baseXml: `<?xml version="1.0" encoding="UTF-8"?>
<uscDoc xmlns="http://xml.house.gov/schemas/uslm/1.0">
  <main>
    <title identifier="/us/usc/t22">
      <section identifier="/us/usc/t22/s3902">
        <num value="3902">§ 3902.</num><heading>Definitions</heading>
        <paragraph identifier="/us/usc/t22/s3902/3">
          <num value="3">(3)</num>
          <content>"chief of mission" means the principal officer in charge of a diplomatic mission of the United States;</content>
        </paragraph>
        <paragraph identifier="/us/usc/t22/s3902/4">
          <num value="4">(4)</num>
          <content>"Department" means the Department of State;</content>
        </paragraph>
      </section>
      <section identifier="/us/usc/t22/s4024">
        <num value="4024">§ 4024.</num><heading>Functions of Secretary</heading>
        <subsection identifier="/us/usc/t22/s4024/d">
          <num value="d">(d)</num><heading>Training and certification for employees performing consular functions</heading>
          <content>The Secretary shall establish training and certification standards for consular officers.</content>
        </subsection>
      </section>
      <section identifier="/us/usc/t22/s4341">
        <num value="4341">§ 4341.</num><heading>Definitions (Foreign Missions Act)</heading>
        <paragraph identifier="/us/usc/t22/s4341/4">
          <num value="4">(4)</num>
          <content>The term "chief of mission" has the meaning given such term by <ref href="/us/usc/t22/s3902/3">section 3902(3) of this title</ref>.</content>
        </paragraph>
      </section>
    </title>
  </main>
</uscDoc>`,
    source: `<?xml version="1.0" encoding="UTF-8"?>
<!-- Verbatim structural excerpt of H.R. 9086 (Foreign Service Modernization Act, Passed House Sept. 16, 2026) -->
<!-- Notice: amends the Foreign Service Act of 1980 by Act name (resolved via Act crosswalk) and triggers L010 + L004 with Ramseyer Before/After diffs! -->
<bill>
  <form><legis-num>H.R. 9086</legis-num></form>
  <legis-body>
    <section>
      <enum>101.</enum>
      <header>Definitions</header>
      <text>Section 102 of the Foreign Service Act of 1980 is amended by redesignating paragraphs (3) and (4) as paragraphs (4) and (5), respectively, and by inserting after paragraph (2) the following:
        <quoted-block>
          <paragraph><enum>(3)</enum><text>"appropriate congressional committees" means the Committee on Foreign Affairs of the House and the Committee on Foreign Relations of the Senate;</text></paragraph>
        </quoted-block>
      </text>
    </section>
    <section>
      <enum>606.</enum>
      <header>Contracting officer training</header>
      <text>Section 704 of the Foreign Service Act of 1980 is amended by adding at the end the following:
        <quoted-block>
          <subsection><enum>(d)</enum><header>Contracting officer's representative training</header><text>The Secretary shall provide training for contracting officer's representatives.</text></subsection>
        </quoted-block>
      </text>
    </section>
  </legis-body>
</bill>
`,
  },
  {
    id: "akoma_ntoso_demo",
    label: "7. Akoma Ntoso International / State Bill XML (.xml)",
    filename: "akoma_ntoso_act.xml",
    rule: "",
    asOf: "2026-01-01",
    court: "",
    facts: "{}",
    events: "[]",
    defaultTab: "tab-check",
    source: `<?xml version="1.0" encoding="UTF-8"?>
<!-- OASIS LegalDocML Akoma Ntoso 3.0 example (EU / UK / State Legislature XML) -->
<akomaNtoso xmlns="http://docs.oasis-open.org/legaldocml/ns/akn/3.0">
  <act name="DigitalTransparencyAct">
    <meta><identification source="#legislature"/></meta>
    <body>
      <article eId="art_1">
        <num>Article 1</num>
        <heading>Scope and Applicability</heading>
        <p>Providers shall maintain compliance records pursuant to <ref href="#art_2">Article 2</ref> and subject to the exemptions in <ref href="#art_99">Article 99</ref>.</p>
      </article>
      <article eId="art_2">
        <num>Article 2</num>
        <heading>Recordkeeping Obligations</heading>
        <p>Automated decisions affecting natural persons shall log exact statutory citations.</p>
      </article>
    </body>
  </act>
</akomaNtoso>
`,
  },
  {
    id: "snap_2026",
    label: "8. FY 2026 Federal SNAP Eligibility & Adaptive Intake (.law.md)",
    filename: "snap_2026_eligibility.law.md",
    rule: "snap_determination_with_good_cause",
    asOf: "2026-01-01",
    court: "",
    facts: "{}",
    events: "[]",
    defaultTab: "tab-intake",
    source: `# Showcase 14: FY 2026 Federal SNAP Eligibility & Monthly Allotment (7 U.S.C. §§ 2014, 2017)

Try the **Adaptive Intake** tab: enter \`categorically_eligible = false\`, \`has_elderly_or_disabled = false\`, \`countable_assets = $5000.00\` — Kleene 3-valued logic resolves \`$0.00\` immediately and skips 10 remaining fields! (Uses verified FY 2026 USDA FNS COLA tables with bitemporal \`effective 2025-10-01..2026-10-01\` expiration.)

## 1. Household Fact Schema & Adjudicator

\`\`\`juris
authority Statute(Federal);
domain PublicBenefits;
adjudicator StateSnapAgency;

struct SnapHousehold {
    household_size: Int in 1..=8,
    categorically_eligible: Bool,
    has_elderly_or_disabled: Bool,
    countable_assets: Money<USD> in $0.00..=$50_000.00,
    earned_income: Money<USD> in $0.00..=$20_000.00,
    unearned_income: Money<USD> in $0.00..=$20_000.00,
    legally_obligated_child_support: Money<USD> in $0.00..=$5_000.00,
    dependent_care: Money<USD> in $0.00..=$5_000.00,
    elderly_or_disabled_medical_expenses: Money<USD> in $0.00..=$5_000.00,
    is_homeless: Bool,
    shelter_costs: Money<USD> in $0.00..=$6_000.00,
    recent_voluntary_quit: Bool,
    has_work_registration_exemption: Bool,
}
\`\`\`

---

## 2. FY 2026 Federal Poverty Line, Deductions & Maximum Allotments (\`2025-10-01..2026-10-01\`)

### 2.1 Monthly Federal Poverty Level (100% FPL), 130% Gross Cap & 200% BBCE Ceiling

\`\`\`juris
#[cite("7 U.S.C. § 2014(c)(1) & USDA FNS FY 2026 COLA — 100% Monthly FPL (48 States & D.C.)")]
#[usc("/us/usc/t7/s2014/c/1")]
#[provision_hash("e0904ec76b6f55d1")]
pure rule snap_net_income_limit(size: Int in 1..=8) -> Money<USD>
    effective 2025-10-01..2026-10-01
{
    if size <= 1 {
        $1_305.00
    } else if size == 2 {
        $1_763.00
    } else if size == 3 {
        $2_221.00
    } else if size == 4 {
        $2_680.00
    } else if size == 5 {
        $3_138.00
    } else if size == 6 {
        $3_596.00
    } else if size == 7 {
        $4_055.00
    } else {
        $4_513.00
    }
}

#[cite("7 U.S.C. § 2014(c)(2) & USDA FNS FY 2026 COLA — 130% Gross Monthly Income Cap (48 States & D.C.)")]
#[usc("/us/usc/t7/s2014/c/2")]
#[provision_hash("8a0820b05a5bdb54")]
pure rule snap_gross_income_limit(size: Int in 1..=8) -> Money<USD>
    effective 2025-10-01..2026-10-01
{
    if size <= 1 {
        $1_696.00
    } else if size == 2 {
        $2_292.00
    } else if size == 3 {
        $2_888.00
    } else if size == 4 {
        $3_483.00
    } else if size == 5 {
        $4_079.00
    } else if size == 6 {
        $4_675.00
    } else if size == 7 {
        $5_271.00
    } else {
        $5_867.00
    }
}

#[cite("7 C.F.R. § 273.2(j)(2) — 200% FPL Federal Statutory Ceiling for State BBCE Categorical Eligibility")]
pure rule snap_bbce_max_gross_limit(size: Int in 1..=8) -> Money<USD>
    effective 2025-10-01..2026-10-01
{
    snap_net_income_limit(size) * 2
}
\`\`\`

### 2.2 Countable Resource Limit (\`7 U.S.C. § 2014(g)(1)\`)

\`\`\`juris
#[cite("7 U.S.C. § 2014(g)(1) & USDA FNS FY 2026 COLA — Countable Resource Limit")]
#[usc("/us/usc/t7/s2014/g/1")]
#[provision_hash("e5abe081f06b5b75")]
pure rule snap_asset_limit(has_elderly_or_disabled: Bool) -> Money<USD>
    effective 2025-10-01..2026-10-01
{
    if has_elderly_or_disabled {
        $4_500.00
    } else {
        $3_000.00
    }
}
\`\`\`

### 2.3 Statutory Deductions (\`7 U.S.C. § 2014(e)\`)

\`\`\`juris
#[cite("7 U.S.C. § 2014(e)(1) & USDA FNS FY 2026 COLA — Standard Deduction (48 States & D.C.)")]
#[usc("/us/usc/t7/s2014/e/1")]
#[provision_hash("6a79a6c6eff1adcd")]
pure rule snap_standard_deduction(size: Int in 1..=8) -> Money<USD>
    effective 2025-10-01..2026-10-01
{
    if size <= 3 {
        $209.00
    } else if size == 4 {
        $223.00
    } else if size == 5 {
        $261.00
    } else {
        $299.00
    }
}

#[cite("7 U.S.C. § 2014(e)(2) — 20% Earned Income Deduction")]
#[usc("/us/usc/t7/s2014/e/2")]
#[provision_hash("142685b5f9ddbc12")]
pure rule snap_earned_income_deduction(earned: Money<USD> in $0.00..=$20_000.00) -> Money<USD> {
    earned * 20%
}

#[cite("7 U.S.C. § 2014(e)(5) & 7 C.F.R. § 273.9(d)(3) — Elderly/Disabled Member Medical Deduction (over $35/mo)")]
#[usc("/us/usc/t7/s2014/e/5")]
#[provision_hash("d02dae50197a94f6")]
pure rule snap_medical_deduction(
    has_elderly_or_disabled: Bool,
    elderly_or_disabled_medical_expenses: Money<USD> in $0.00..=$5_000.00,
) -> Money<USD> {
    if has_elderly_or_disabled && elderly_or_disabled_medical_expenses > $35.00 {
        elderly_or_disabled_medical_expenses - $35.00
    } else {
        $0.00
    }
}

#[cite("7 U.S.C. § 2014(e)(6) & USDA FNS FY 2026 COLA — Excess Shelter ($744 Cap) & Homeless Shelter ($198.99) Deductions")]
#[usc("/us/usc/t7/s2014/e/6")]
#[provision_hash("8eaea0d9e1ee24c8")]
pure rule snap_excess_shelter_deduction(
    has_elderly_or_disabled: Bool,
    is_homeless: Bool,
    adjusted_income: Money<USD> in $0.00..=$40_000.00,
    shelter_costs: Money<USD> in $0.00..=$6_000.00,
) -> Money<USD>
    effective 2025-10-01..2026-10-01
{
    let half_adj = adjusted_income * 50%;
    let itemized = if shelter_costs <= half_adj {
        $0.00
    } else {
        let excess = shelter_costs - half_adj;
        if has_elderly_or_disabled || excess <= $744.00 {
            excess
        } else {
            $744.00
        }
    };
    if is_homeless && $198.99 > itemized {
        $198.99
    } else {
        itemized
    }
}
\`\`\`

### 2.4 Maximum Monthly Thrifty Food Plan Allotment (\`7 U.S.C. § 2017(a)\`)

\`\`\`juris
#[cite("7 U.S.C. § 2017(a) & USDA FNS FY 2026 COLA — Maximum Monthly SNAP Allotment (48 States & D.C.)")]
#[usc("/us/usc/t7/s2017/a")]
#[provision_hash("bcd8ff86bafbf74f")]
pure rule snap_max_allotment(size: Int in 1..=8) -> Money<USD>
    effective 2025-10-01..2026-10-01
{
    if size <= 1 {
        $298.00
    } else if size == 2 {
        $546.00
    } else if size == 3 {
        $785.00
    } else if size == 4 {
        $994.00
    } else if size == 5 {
        $1_183.00
    } else if size == 6 {
        $1_421.00
    } else if size == 7 {
        $1_571.00
    } else {
        $1_789.00
    }
}
\`\`\`

---

## 3. Core Eligibility & Monthly Allotment Calculation

Notice the strict guard ordering (\`require\`): Kleene 3-valued Adaptive Intake checks categorical
eligibility, elderly/disabled status, asset ceiling, and gross income caps *before* ever asking about
child support, dependent care, medical costs, homelessness, shelter, or work quit.

\`\`\`juris
#[cite("7 U.S.C. § 2014(e) — Statutory Deductions (incl. Child Support & Homeless Shelter) & Net Income")]
#[usc("/us/usc/t7/s2014/e")]
#[provision_hash("1750b466964693a2")]
pure rule snap_net_income(h: SnapHousehold) -> Money<USD>
    effective 2025-10-01..2026-10-01
{
    let gross_income = h.earned_income + h.unearned_income;
    let std_ded = snap_standard_deduction(h.household_size);
    let earned_ded = snap_earned_income_deduction(h.earned_income);
    let med_ded = snap_medical_deduction(
        h.has_elderly_or_disabled,
        h.elderly_or_disabled_medical_expenses,
    );
    let pre_shelter_deds =
        std_ded + earned_ded + h.legally_obligated_child_support + h.dependent_care + med_ded;
    let adjusted_income = if gross_income > pre_shelter_deds {
        gross_income - pre_shelter_deds
    } else {
        $0.00
    };
    let shelter_ded = snap_excess_shelter_deduction(
        h.has_elderly_or_disabled,
        h.is_homeless,
        adjusted_income,
        h.shelter_costs,
    );
    if adjusted_income > shelter_ded {
        adjusted_income - shelter_ded
    } else {
        $0.00
    }
}

#[cite("7 U.S.C. §§ 2014(a), 2014(c), 2014(e), 2017(a) & 7 C.F.R. § 273.2(j)(2) — Deterministic FY 2026 SNAP Allotment")]
#[usc("/us/usc/t7/s2014/a")]
#[provision_hash("d33db188efb3d555")]
pure rule snap_monthly_allotment(h: SnapHousehold) -> Money<USD>
    effective 2025-10-01..2026-10-01
{
    // 1. Asset test (waived for categorically eligible TANF/SSI/BBCE households under § 2014(a))
    require h.categorically_eligible || h.countable_assets <= snap_asset_limit(h.has_elderly_or_disabled)
        else return $0.00;

    // 2. Gross monthly income test:
    //    - Standard households: 130% FPL (waived if elderly/disabled)
    //    - Categorically eligible (BBCE): bounded by 200% FPL federal BBCE ceiling (7 C.F.R. § 273.2(j)(2))
    let gross_income = h.earned_income + h.unearned_income;
    require (h.categorically_eligible && gross_income <= snap_bbce_max_gross_limit(h.household_size))
        || h.has_elderly_or_disabled
        || (!h.categorically_eligible && gross_income <= snap_gross_income_limit(h.household_size))
        else return $0.00;

    // 3. Net monthly income after statutory deductions (§ 2014(e))
    let net_income = snap_net_income(h);

    // 4. Net monthly income test (100% FPL; waived for categorically eligible households within BBCE cap)
    require h.categorically_eligible || net_income <= snap_net_income_limit(h.household_size)
        else return $0.00;

    // 5. Benefit formula (§ 2017(a)): Max Allotment - ceil(30% * net_income), with FY 2026 $24 minimum for 1-2 persons
    let max_benefit = snap_max_allotment(h.household_size);
    let expected_contrib = ceil_dollars(net_income * 30%);
    let raw_allotment = if max_benefit > expected_contrib {
        max_benefit - expected_contrib
    } else {
        $0.00
    };

    if h.household_size <= 2 && raw_allotment < $24.00 {
        $24.00
    } else {
        raw_allotment
    }
}

#[cite("7 U.S.C. § 2015(d) & 7 C.F.R. § 273.7(f)(2)(ii), (i) — Head-of-Household Voluntary-Quit Good-Cause Discretion")]
rule snap_determination_with_good_cause(h: SnapHousehold) -> Money<USD> ! Discretionary<StateSnapAgency>
    effective 2025-10-01..2026-10-01
{
    let base_benefit = snap_monthly_allotment(h);
    require base_benefit > $0.00 else return $0.00;

    let eligible_work = discretionary("7 C.F.R. § 273.7(i) Good Cause for Voluntary Quit (Head-of-Household Sanction Model)")
        adjudicator StateSnapAgency
        returns Bool
        factors [
            "employer discrimination or unsafe working conditions",
            "household emergency or lack of adequate child care",
            "involuntary work schedule change or unreasonable commute"
        ]
    {
        safe_harbor "No Recent Voluntary Quit"
            when !h.recent_voluntary_quit
            => true;

        safe_harbor "Elderly, Disabled, or Statutory Work-Registration Exemption (7 C.F.R. § 273.7(b))"
            when h.has_elderly_or_disabled || h.has_work_registration_exemption
            => true;

        ask("Did the applicant have statutory good cause under 7 C.F.R. § 273.7(i) for leaving employment?")
    };

    if eligible_work { base_benefit } else { $0.00 }
}
\`\`\`

---

---

## 4. Concrete Statutory Regression Tests

\`\`\`juris
test "Working 4-person household with child support receives exact FY 2026 allotment" {
    // Gross = $2,800 (<= $3,483 130% FPL)
    // Deductions: $223 std + $560 (20% earned) + $100 child support + $200 care = $1,083 -> adj = $1,717
    // Shelter: $1,400 - 50%($1,717 = $858.50) = $541.50 (<= $744 cap)
    // Net = $1,717 - $541.50 = $1,175.50 (<= $2,680 100% FPL)
    // 30% * $1,175.50 = $352.65 -> ceil_dollars = $353.00
    // Allotment = $994.00 - $353.00 = $641.00
    let h = SnapHousehold {
        household_size: 4,
        categorically_eligible: false,
        has_elderly_or_disabled: false,
        countable_assets: $1_200.00,
        earned_income: $2_800.00,
        unearned_income: $0.00,
        legally_obligated_child_support: $100.00,
        dependent_care: $200.00,
        elderly_or_disabled_medical_expenses: $0.00,
        is_homeless: false,
        shelter_costs: $1_400.00,
        recent_voluntary_quit: false,
        has_work_registration_exemption: false,
    };
    assert_eq(snap_monthly_allotment(h), $641.00);
}

test "1-person household with high net income still receives FY 2026 $24 statutory minimum" {
    let h = SnapHousehold {
        household_size: 1,
        categorically_eligible: false,
        has_elderly_or_disabled: false,
        countable_assets: $500.00,
        earned_income: $1_500.00,
        unearned_income: $0.00,
        legally_obligated_child_support: $0.00,
        dependent_care: $0.00,
        elderly_or_disabled_medical_expenses: $0.00,
        is_homeless: false,
        shelter_costs: $400.00,
        recent_voluntary_quit: false,
        has_work_registration_exemption: false,
    };
    // Adjusted = $1,500 - $209 - $300 = $991; shelter $400 <= $495.50 -> net = $991 <= $1,305
    // 30% * $991 = $297.30 -> ceil = $298 >= $298 max -> FY 2026 $24 minimum applies!
    assert_eq(snap_monthly_allotment(h), $24.00);
}

test "High-income ($20k/mo) categorically eligible household is barred by 200% FPL BBCE ceiling" {
    let h = SnapHousehold {
        household_size: 1,
        categorically_eligible: true,
        has_elderly_or_disabled: false,
        countable_assets: $50_000.00,
        earned_income: $20_000.00,
        unearned_income: $0.00,
        legally_obligated_child_support: $0.00,
        dependent_care: $0.00,
        elderly_or_disabled_medical_expenses: $0.00,
        is_homeless: false,
        shelter_costs: $0.00,
        recent_voluntary_quit: false,
        has_work_registration_exemption: false,
    };
    assert_eq(snap_monthly_allotment(h), $0.00);
}

test "Elderly household bypasses 130% gross cap and $744 shelter cap" {
    let h = SnapHousehold {
        household_size: 1,
        categorically_eligible: false,
        has_elderly_or_disabled: true,
        countable_assets: $4_000.00,
        earned_income: $0.00,
        unearned_income: $2_100.00,
        legally_obligated_child_support: $0.00,
        dependent_care: $0.00,
        elderly_or_disabled_medical_expenses: $235.00,
        is_homeless: false,
        shelter_costs: $1_800.00,
        recent_voluntary_quit: false,
        has_work_registration_exemption: false,
    };
    // Gross $2,100 > $1,696, but elderly waives gross test; assets $4,000 <= $4,500
    // Medical ded = $235 - $35 = $200; std ded = $209 -> adjusted = $1,691
    // Excess shelter = $1,800 - $845.50 = $954.50 (uncapped because elderly!)
    // Net = $1,691 - $954.50 = $736.50 <= $1,305; 30% * $736.50 = $220.95 -> ceil = $221
    // Allotment = $298 - $221 = $77.00
    assert_eq(snap_monthly_allotment(h), $77.00);
}

test "Homeless 1-person household receives FY 2026 $198.99 homeless shelter deduction" {
    let h = SnapHousehold {
        household_size: 1,
        categorically_eligible: false,
        has_elderly_or_disabled: false,
        countable_assets: $100.00,
        earned_income: $1_000.00,
        unearned_income: $0.00,
        legally_obligated_child_support: $0.00,
        dependent_care: $0.00,
        elderly_or_disabled_medical_expenses: $0.00,
        is_homeless: true,
        shelter_costs: $0.00,
        recent_voluntary_quit: false,
        has_work_registration_exemption: false,
    };
    // Std ded = $209; 20% earned = $200 -> adj = $591; homeless ded = $198.99 -> net = $392.01
    // 30% * $392.01 = $117.603 -> ceil = $118 -> $298 - $118 = $180.00
    assert_eq(snap_monthly_allotment(h), $180.00);
}

test "Non-exempt applicant with recent voluntary quit suspends for StateSnapAgency good-cause review" {
    let h = SnapHousehold {
        household_size: 2,
        categorically_eligible: false,
        has_elderly_or_disabled: false,
        countable_assets: $500.00,
        earned_income: $0.00,
        unearned_income: $500.00,
        legally_obligated_child_support: $0.00,
        dependent_care: $0.00,
        elderly_or_disabled_medical_expenses: $0.00,
        is_homeless: false,
        shelter_costs: $800.00,
        recent_voluntary_quit: true,
        has_work_registration_exemption: false,
    };
    let r = snap_determination_with_good_cause(h);
    assert_needs_adjudication(r);
}
\`\`\`
`,
  },
  {
    id: "ttb_cola",
    label: "9. TTB Malt Beverage COLA Pre-Flight & Specialist Review (.law.md)",
    filename: "ttb_cola_malt_beverage.law.md",
    rule: "cola_preflight_review",
    asOf: "2026-01-01",
    court: "",
    facts: "{\n  \"label\": {\n    \"interstate_commerce\": true,\n    \"destination_state_requires_cola\": true,\n    \"container_ml\": 473,\n    \"has_mandatory_core_info\": true,\n    \"mandatory_font_mm\": \"2.5\",\n    \"actual_abv\": \"6.2%\",\n    \"abv_stated\": true,\n    \"stated_abv\": \"6.0%\",\n    \"abv_font_mm\": \"2.5\",\n    \"has_nonbeverage_flavor_alcohol\": false,\n    \"uses_beer_class_name\": true,\n    \"has_verbatim_health_warning\": true,\n    \"warning_header_bold_only\": true,\n    \"warning_font_mm\": \"2.0\",\n    \"warning_chars_per_inch\": 20,\n    \"sulfites_ppm\": 12,\n    \"declares_sulfites\": true,\n    \"ingredient_profile\": \"NonExemptSpecialty\",\n    \"has_adjunct_modifier\": false,\n    \"has_approved_formula\": true,\n    \"has_statement_of_composition\": true,\n    \"geo_claim\": \"NonGenericRegional\",\n    \"has_geo_qualifier_or_origin\": true,\n    \"has_explicit_disease_claim\": false,\n    \"has_implied_wellness_claim\": false,\n    \"has_calorie_or_carb_claim\": false,\n    \"has_serving_facts_panel\": false,\n    \"implies_contains_spirits\": false,\n    \"references_barrel_or_cocktail\": false,\n    \"spirits_term_overshadows_class\": false,\n    \"llm_cola_precedent_flag\": true\n  }\n}",
    events: "[]",
    defaultTab: "tab-intake",
    source: `# Showcase 15: TTB Malt Beverage COLA Pre-Flight Compliance & Specialist Review (27 C.F.R. Parts 7 & 16)

Try the **Adaptive Intake** tab: enter \`actual_abv = 0.4%\` and \`interstate_commerce = false\` (or \`destination_state_requires_cola = false\`) to resolve \`NoFederalColaRequired\` immediately, or switch to **Evaluate** to see a clean 16 oz specialty label with \`llm_cola_precedent_flag: true\` escalate to \`TtbAlfdSpecialist\` (flip it to \`false\` for advisory \`ColaOutcome::PreFlightPassedNoFlags\`).

## 1. Regulatory Authority, Fact Schema & Adjudicator

\`\`\`juris
authority Regulation(Federal);
domain AlcoholLabeling;
adjudicator TtbAlfdSpecialist;

enum IngredientProfile {
    Traditional,
    ExemptAdjunct,
    NonExemptSpecialty,
}

enum GeoOriginClaim {
    NoGeoClaim,
    GenericStyle,
    UsPilsnerException,
    NonGenericRegional,
}

enum ColaOutcome {
    PreFlightPassedNoFlags,
    NoFederalColaRequired,
    DeterministicViolation,
}

struct MaltBeverageLabel {
    interstate_commerce: Bool,
    destination_state_requires_cola: Bool,
    container_ml: Int in 50..=50_000,
    has_mandatory_core_info: Bool,
    mandatory_font_mm: Decimal in 0.0..=20.0,
    actual_abv: Percent in 0.0%..=25.0%,
    abv_stated: Bool,
    stated_abv: Percent in 0.0%..=25.0%,
    abv_font_mm: Decimal in 0.0..=20.0,
    has_nonbeverage_flavor_alcohol: Bool,
    uses_beer_class_name: Bool,
    has_verbatim_health_warning: Bool,
    warning_header_bold_only: Bool,
    warning_font_mm: Decimal in 0.0..=20.0,
    warning_chars_per_inch: Int in 1..=60,
    sulfites_ppm: Int in 0..=500,
    declares_sulfites: Bool,
    ingredient_profile: IngredientProfile,
    has_adjunct_modifier: Bool,
    has_approved_formula: Bool,
    has_statement_of_composition: Bool,
    geo_claim: GeoOriginClaim,
    has_geo_qualifier_or_origin: Bool,
    has_explicit_disease_claim: Bool,
    has_implied_wellness_claim: Bool,
    has_calorie_or_carb_claim: Bool,
    has_serving_facts_panel: Bool,
    implies_contains_spirits: Bool,
    references_barrel_or_cocktail: Bool,
    spirits_term_overshadows_class: Bool,
    llm_cola_precedent_flag: Bool,
}
\`\`\`

---

## 2. Alcoholic Beverage Health Warning Statement (27 C.F.R. Part 16)

Under the Alcoholic Beverage Labeling Act (\`27 U.S.C. § 215\` and \`27 C.F.R. §§ 16.10, 16.21, 16.22\`),
**every** domestic or imported beverage with \`actual_abv >= 0.5%\` must display the verbatim Surgeon
General warning—even if no federal Part 7 COLA is required. Under \`§ 16.22(a)(2)\`,
\`"GOVERNMENT WARNING:"\` must be ALL CAPS and **bold**, while the remainder of the warning text
**may not** appear in bold type.

\`\`\`juris
#[cite("27 C.F.R. § 16.22(b) — Health Warning Minimum Type Size by Container Volume")]
#[cfr("/us/cfr/t27/s16.22")]
#[provision_hash("189f9e013d9409a2")]
pure rule warning_min_font_mm(container_ml: Int in 50..=50_000) -> Decimal {
    if container_ml <= 237 {
        1.0
    } else if container_ml <= 3_000 {
        2.0
    } else {
        3.0
    }
}

#[cite("27 C.F.R. § 16.22(a)(4) — Health Warning Maximum Characters Per Inch")]
#[cfr("/us/cfr/t27/s16.22")]
#[provision_hash("189f9e013d9409a2")]
pure rule warning_max_chars_per_inch(container_ml: Int in 50..=50_000) -> Int {
    if container_ml <= 237 {
        40
    } else if container_ml <= 3_000 {
        25
    } else {
        12
    }
}

#[cite("27 C.F.R. §§ 16.21, 16.22 — Mandatory Health Warning Compliance")]
#[cfr("/us/cfr/t27/s16.21")]
#[provision_hash("89bb61cd13243656")]
pure rule health_warning_compliant(label: MaltBeverageLabel) -> Bool {
    if label.actual_abv < 0.5% {
        true
    } else {
        label.has_verbatim_health_warning
            && label.warning_header_bold_only
            && label.warning_font_mm >= warning_min_font_mm(label.container_ml)
            && label.warning_chars_per_inch <= warning_max_chars_per_inch(label.container_ml)
    }
}
\`\`\`

---

## 3. Type Size Bounds, ABV Tolerances & Mandatory Disclosures (27 C.F.R. Part 7)

### 3.1 Minimum Mandatory Type Size & Maximum ABV Type Size (\`27 C.F.R. § 7.53\`)

\`\`\`juris
#[cite("27 C.F.R. § 7.53(a) — Minimum Type Size for Mandatory Label Information")]
#[cfr("/us/cfr/t27/s7.53")]
#[provision_hash("e2967a49a8612dce")]
pure rule mandatory_min_font_mm(container_ml: Int in 50..=50_000) -> Decimal {
    if container_ml <= 237 {
        1.0
    } else {
        2.0
    }
}

#[cite("27 C.F.R. § 7.53(b) — Maximum Type Size Ceiling for Alcohol Content Statements")]
#[cfr("/us/cfr/t27/s7.53")]
#[provision_hash("e2967a49a8612dce")]
pure rule abv_max_font_mm(container_ml: Int in 50..=50_000) -> Decimal {
    if container_ml <= 1_183 {
        3.0
    } else {
        4.0
    }
}
\`\`\`

### 3.2 Alcohol Content Statements, Asymmetric Tolerances & \`< 0.5%\` Class Ban (\`27 C.F.R. §§ 7.65, 7.145\`)

\`\`\`juris
#[cite("27 C.F.R. § 7.65(b)-(c) — Alcohol Content Statement & Asymmetric Tolerance Rules")]
#[cfr("/us/cfr/t27/s7.65")]
#[provision_hash("a88eec5e7c75c0b4")]
pure rule abv_statement_compliant(label: MaltBeverageLabel) -> Bool {
    if label.has_nonbeverage_flavor_alcohol && !label.abv_stated {
        false
    } else if !label.abv_stated {
        true
    } else if label.abv_font_mm < mandatory_min_font_mm(label.container_ml)
        || label.abv_font_mm > abv_max_font_mm(label.container_ml)
    {
        false
    } else if label.stated_abv >= 0.5% {
        label.actual_abv >= 0.5%
            && (label.actual_abv - label.stated_abv) <= 0.3%
            && (label.stated_abv - label.actual_abv) <= 0.3%
    } else {
        label.actual_abv < 0.5% && label.actual_abv == label.stated_abv
    }
}

#[cite("27 C.F.R. § 7.145(c) — Prohibition on Beer/Ale/Lager Class Names Below 0.5% ABV")]
#[cfr("/us/cfr/t27/s7.145")]
#[provision_hash("ccc79a444c5f0ab3")]
pure rule sub_half_percent_class_compliant(label: MaltBeverageLabel) -> Bool {
    if label.actual_abv < 0.5% {
        !label.uses_beer_class_name
    } else {
        true
    }
}
\`\`\`

### 3.3 Mandatory Core Info, Sulfites, Exempt Adjuncts vs. Specialty Formulas & Geo Names

Under **TTB Ruling 2015-1** and \`27 C.F.R. § 7.144\`, malt beverages fermented or flavored *only* with
exempt traditional ingredients (such as whole fruit, honey, or listed spices) do **not** require a
TTB formula—only a descriptive ingredient modifier (\`has_adjunct_modifier\`, e.g., \`"Cherry Ale"\`).
Only **\`NonExemptSpecialty\`** products require both an approved formula (\`§ 7.28\` / \`27 C.F.R. § 25.55\`)
and a statement of composition (\`§ 7.147\`).

\`\`\`juris
#[cite("27 C.F.R. § 7.63(a)-(b) — Mandatory Core Info & Sulfite Disclosure (>= 10 ppm)")]
#[cfr("/us/cfr/t27/s7.63")]
#[provision_hash("bae03df976848680")]
pure rule mandatory_disclosures_compliant(label: MaltBeverageLabel) -> Bool {
    label.has_mandatory_core_info
        && label.mandatory_font_mm >= mandatory_min_font_mm(label.container_ml)
        && (label.sulfites_ppm < 10 || label.declares_sulfites)
}

#[cite("27 C.F.R. §§ 7.28, 7.144, 7.147 — Exempt Adjunct Modifiers vs. Specialty Formula & Composition")]
#[cfr("/us/cfr/t27/s7.147")]
#[provision_hash("e6528e8099a8e33f")]
pure rule formula_and_composition_compliant(label: MaltBeverageLabel) -> Bool {
    match label.ingredient_profile {
        IngredientProfile::Traditional => true,
        IngredientProfile::ExemptAdjunct => label.has_adjunct_modifier,
        IngredientProfile::NonExemptSpecialty => {
            label.has_approved_formula && label.has_statement_of_composition
        }
    }
}

#[cite("27 C.F.R. § 7.146 — Geographical Names & U.S. Pilsner Proviso")]
#[cfr("/us/cfr/t27/s7.146")]
#[provision_hash("fd53a0bb75c1f84d")]
pure rule geographical_claim_compliant(label: MaltBeverageLabel) -> Bool {
    match label.geo_claim {
        GeoOriginClaim::NoGeoClaim => true,
        GeoOriginClaim::GenericStyle => true,
        GeoOriginClaim::UsPilsnerException => true,
        GeoOriginClaim::NonGenericRegional => label.has_geo_qualifier_or_origin,
    }
}
\`\`\`

---

## 4. Health & Spirits Claims + Competing TTB Specialist Interpretations (\`juris exposure\`)

Both \`health_claim_compliant\` (\`27 C.F.R. § 7.129\`) and \`spirits_reference_compliant\` (\`27 C.F.R. § 7.128\`)
are wired directly into \`cola_deterministic_compliant\` below. Their paired \`interpretation\` blocks model
stricter TTB ALFD specialist Needs Correction practice (TTB Rulings 2004-1 / 2013-2 and BAM Ch. 4) so
\`juris exposure\` quantifies exact fact patterns where literal regulatory text diverges from known
specialist pushback.

\`\`\`juris
#[cite("27 C.F.R. § 7.129 — Health-Related Statements (Literal Regulatory Baseline)")]
#[cfr("/us/cfr/t27/s7.129")]
#[provision_hash("9660f8ecb5afb516")]
pure rule health_claim_compliant(
    has_explicit_disease_claim: Bool,
    has_implied_wellness_claim: Bool,
    has_calorie_or_carb_claim: Bool,
    has_serving_facts_panel: Bool,
) -> Bool {
    // Literal § 7.129(a)(1) excludes numerical calorie/carb/protein/fat statements from nutritional claims
    // and § 7.129(b)(2) bars unsubstantiated disease/therapeutic claims.
    !has_explicit_disease_claim
}

#[cite("27 C.F.R. § 7.129 & TTB Rulings 2004-1 / 2013-2 — Strict Specialist Review")]
#[cfr("/us/cfr/t27/s7.129")]
#[provision_hash("9660f8ecb5afb516")]
interpretation ttb_specialist_health_review of health_claim_compliant
  by "TTB ALFD Specialist Practice (Rulings 2004-1 & 2013-2)"
(
    has_explicit_disease_claim: Bool,
    has_implied_wellness_claim: Bool,
    has_calorie_or_carb_claim: Bool,
    has_serving_facts_panel: Bool,
) -> Bool
{
    !has_explicit_disease_claim
        && !has_implied_wellness_claim
        && (!has_calorie_or_carb_claim || has_serving_facts_panel)
}

#[cite("27 C.F.R. § 7.128 — Distilled Spirits & Barrel-Aged References (Literal Regulatory Baseline)")]
#[cfr("/us/cfr/t27/s7.128")]
#[provision_hash("00f46a7a1cca29e8")]
pure rule spirits_reference_compliant(
    implies_contains_spirits: Bool,
    references_barrel_or_cocktail: Bool,
    spirits_term_overshadows_class: Bool,
) -> Bool {
    // Literal § 7.128(b)(3)-(4) permits cocktail fanciful names and truthful barrel-aging statements
    // provided the label does not falsely imply the malt beverage contains distilled spirits.
    !implies_contains_spirits
}

#[cite("27 C.F.R. § 7.128 & TTB BAM Ch. 4 — Strict Specialist Prominence Review")]
#[cfr("/us/cfr/t27/s7.128")]
#[provision_hash("00f46a7a1cca29e8")]
interpretation ttb_specialist_barrel_review of spirits_reference_compliant
  by "TTB ALFD Specialist Practice (BAM Ch. 4 Prominence)"
(
    implies_contains_spirits: Bool,
    references_barrel_or_cocktail: Bool,
    spirits_term_overshadows_class: Bool,
) -> Bool
{
    !implies_contains_spirits
        && (!references_barrel_or_cocktail || !spirits_term_overshadows_class)
}
\`\`\`

---

## 5. Master Deterministic Gate & Advisory Pre-Flight Screen (\`27 C.F.R. §§ 7.4, 7.21\`)

Under the penultimate paragraph of \`27 U.S.C. § 205(e)\` (codified at \`27 C.F.R. §§ 7.4, 7.21(b)-(c)\`),
federal Part 7 COLA requirements apply to domestically bottled malt beverages **only** when shipped in
interstate commerce **and** the destination state imposes identical-in-effect labeling requirements
(\`label.interstate_commerce && label.destination_state_requires_cola\`). Part 16 Health Warnings still
apply to all beverages \`>= 0.5% ABV\` regardless of state law.

Notice that \`!label.llm_cola_precedent_flag\` yields **\`ColaOutcome::PreFlightPassedNoFlags\`**—explicitly
an advisory pre-flight signal (NOT TTB approval), because an LLM false negative never confers legal
safe harbor with TTB.

\`\`\`juris
#[cite("27 C.F.R. §§ 7.4, 7.21 & Part 16 — Deterministic Federal Label Compliance Gate")]
#[cfr("/us/cfr/t27/s7.21")]
#[provision_hash("6c7ffebd9c6c0003")]
pure rule cola_deterministic_compliant(label: MaltBeverageLabel) -> Bool {
    require health_warning_compliant(label) else return false;
    if !label.interstate_commerce || !label.destination_state_requires_cola {
        true
    } else {
        mandatory_disclosures_compliant(label)
            && abv_statement_compliant(label)
            && sub_half_percent_class_compliant(label)
            && formula_and_composition_compliant(label)
            && geographical_claim_compliant(label)
            && health_claim_compliant(
                label.has_explicit_disease_claim,
                label.has_implied_wellness_claim,
                label.has_calorie_or_carb_claim,
                label.has_serving_facts_panel,
            )
            && spirits_reference_compliant(
                label.implies_contains_spirits,
                label.references_barrel_or_cocktail,
                label.spirits_term_overshadows_class,
            )
    }
}

#[cite("27 C.F.R. §§ 7.21, 7.28, 7.122 — Advisory Pre-Flight COLA Screen with Specialist Escalation")]
#[cfr("/us/cfr/t27/s7.28")]
#[provision_hash("0c2c17f1ad91b0ba")]
rule cola_preflight_review(label: MaltBeverageLabel) -> ColaOutcome ! Discretionary<TtbAlfdSpecialist> {
    require cola_deterministic_compliant(label) else return ColaOutcome::DeterministicViolation;
    require label.interstate_commerce && label.destination_state_requires_cola
        else return ColaOutcome::NoFederalColaRequired;

    discretionary("TTB ALFD Specialist & LLM COLA Registry Risk Screen (27 C.F.R. § 7.122)")
        adjudicator TtbAlfdSpecialist
        returns ColaOutcome
        factors [
            "LLM comparison against approved/rejected labels in the TTB Public COLA Registry",
            "implied health/wellness or misleading consumer impression under 27 C.F.R. § 7.122",
            "fanciful name or artwork prominence relative to mandatory class designation"
        ]
    {
        safe_harbor "No LLM Precedent Warning Fired (Advisory Pre-Flight Only — Not Legal Approval)"
            when !label.llm_cola_precedent_flag
            => ColaOutcome::PreFlightPassedNoFlags;

        ask("LLM COLA Registry scan flagged a potential specialist issue—does this label pass TTB ALFD discretionary review?")
    }
}
\`\`\`

---

---

## 6. Concrete TTB COLA Regression Tests

\`\`\`juris
test "Compliant 16 oz (473 mL) U.S. craft Pilsner clears deterministic and advisory pre-flight screen" {
    let label = MaltBeverageLabel {
        interstate_commerce: true,
        destination_state_requires_cola: true,
        container_ml: 473,
        has_mandatory_core_info: true,
        mandatory_font_mm: 2.5,
        actual_abv: 5.1%,
        abv_stated: true,
        stated_abv: 5.0%,
        abv_font_mm: 2.5,
        has_nonbeverage_flavor_alcohol: false,
        uses_beer_class_name: true,
        has_verbatim_health_warning: true,
        warning_header_bold_only: true,
        warning_font_mm: 2.0,
        warning_chars_per_inch: 22,
        sulfites_ppm: 4,
        declares_sulfites: false,
        ingredient_profile: IngredientProfile::Traditional,
        has_adjunct_modifier: false,
        has_approved_formula: false,
        has_statement_of_composition: false,
        geo_claim: GeoOriginClaim::UsPilsnerException,
        has_geo_qualifier_or_origin: false,
        has_explicit_disease_claim: false,
        has_implied_wellness_claim: false,
        has_calorie_or_carb_claim: false,
        has_serving_facts_panel: false,
        implies_contains_spirits: false,
        references_barrel_or_cocktail: false,
        spirits_term_overshadows_class: false,
        llm_cola_precedent_flag: false,
    };
    assert_eq(cola_deterministic_compliant(label), true);
    assert_eq(cola_preflight_review(label), ColaOutcome::PreFlightPassedNoFlags);
}

test "TTB Ruling 2015-1 exempt cherry ale clears without a TTB formula when ingredient modifier is stated" {
    let label = MaltBeverageLabel {
        interstate_commerce: true,
        destination_state_requires_cola: true,
        container_ml: 355,
        has_mandatory_core_info: true,
        mandatory_font_mm: 2.0,
        actual_abv: 5.4%,
        abv_stated: true,
        stated_abv: 5.5%,
        abv_font_mm: 2.5,
        has_nonbeverage_flavor_alcohol: false,
        uses_beer_class_name: true,
        has_verbatim_health_warning: true,
        warning_header_bold_only: true,
        warning_font_mm: 2.0,
        warning_chars_per_inch: 20,
        sulfites_ppm: 0,
        declares_sulfites: false,
        ingredient_profile: IngredientProfile::ExemptAdjunct,
        has_adjunct_modifier: true,
        has_approved_formula: false,
        has_statement_of_composition: false,
        geo_claim: GeoOriginClaim::NoGeoClaim,
        has_geo_qualifier_or_origin: false,
        has_explicit_disease_claim: false,
        has_implied_wellness_claim: false,
        has_calorie_or_carb_claim: false,
        has_serving_facts_panel: false,
        implies_contains_spirits: false,
        references_barrel_or_cocktail: false,
        spirits_term_overshadows_class: false,
        llm_cola_precedent_flag: false,
    };
    assert_eq(cola_deterministic_compliant(label), true);
    assert_eq(cola_preflight_review(label), ColaOutcome::PreFlightPassedNoFlags);
}

test "Bold health warning body fails 27 CFR 16.22(a)(2) even when text and size are valid" {
    let label = MaltBeverageLabel {
        interstate_commerce: true,
        destination_state_requires_cola: true,
        container_ml: 355,
        has_mandatory_core_info: true,
        mandatory_font_mm: 2.0,
        actual_abv: 6.5%,
        abv_stated: true,
        stated_abv: 6.5%,
        abv_font_mm: 2.5,
        has_nonbeverage_flavor_alcohol: false,
        uses_beer_class_name: true,
        has_verbatim_health_warning: true,
        warning_header_bold_only: false,
        warning_font_mm: 2.0,
        warning_chars_per_inch: 20,
        sulfites_ppm: 0,
        declares_sulfites: false,
        ingredient_profile: IngredientProfile::Traditional,
        has_adjunct_modifier: false,
        has_approved_formula: false,
        has_statement_of_composition: false,
        geo_claim: GeoOriginClaim::NoGeoClaim,
        has_geo_qualifier_or_origin: false,
        has_explicit_disease_claim: false,
        has_implied_wellness_claim: false,
        has_calorie_or_carb_claim: false,
        has_serving_facts_panel: false,
        implies_contains_spirits: false,
        references_barrel_or_cocktail: false,
        spirits_term_overshadows_class: false,
        llm_cola_precedent_flag: false,
    };
    assert_eq(cola_deterministic_compliant(label), false);
    assert_eq(cola_preflight_review(label), ColaOutcome::DeterministicViolation);
}

test "Oversized 4.5 mm ABV font on a 16 oz can fails 27 CFR 7.53(b)(2) 3 mm ceiling" {
    let label = MaltBeverageLabel {
        interstate_commerce: true,
        destination_state_requires_cola: true,
        container_ml: 473,
        has_mandatory_core_info: true,
        mandatory_font_mm: 2.5,
        actual_abv: 7.0%,
        abv_stated: true,
        stated_abv: 7.0%,
        abv_font_mm: 4.5,
        has_nonbeverage_flavor_alcohol: false,
        uses_beer_class_name: true,
        has_verbatim_health_warning: true,
        warning_header_bold_only: true,
        warning_font_mm: 2.0,
        warning_chars_per_inch: 20,
        sulfites_ppm: 0,
        declares_sulfites: false,
        ingredient_profile: IngredientProfile::Traditional,
        has_adjunct_modifier: false,
        has_approved_formula: false,
        has_statement_of_composition: false,
        geo_claim: GeoOriginClaim::GenericStyle,
        has_geo_qualifier_or_origin: false,
        has_explicit_disease_claim: false,
        has_implied_wellness_claim: false,
        has_calorie_or_carb_claim: false,
        has_serving_facts_panel: false,
        implies_contains_spirits: false,
        references_barrel_or_cocktail: false,
        spirits_term_overshadows_class: false,
        llm_cola_precedent_flag: false,
    };
    assert_eq(cola_deterministic_compliant(label), false);
}

test "Asymmetric 0.5% ABV cliff rejects 0.6% stated / 0.4% actual despite 0.2% delta" {
    let label = MaltBeverageLabel {
        interstate_commerce: true,
        destination_state_requires_cola: true,
        container_ml: 355,
        has_mandatory_core_info: true,
        mandatory_font_mm: 2.0,
        actual_abv: 0.4%,
        abv_stated: true,
        stated_abv: 0.6%,
        abv_font_mm: 2.0,
        has_nonbeverage_flavor_alcohol: false,
        uses_beer_class_name: false,
        has_verbatim_health_warning: false,
        warning_header_bold_only: false,
        warning_font_mm: 0.0,
        warning_chars_per_inch: 20,
        sulfites_ppm: 0,
        declares_sulfites: false,
        ingredient_profile: IngredientProfile::Traditional,
        has_adjunct_modifier: false,
        has_approved_formula: false,
        has_statement_of_composition: false,
        geo_claim: GeoOriginClaim::NoGeoClaim,
        has_geo_qualifier_or_origin: false,
        has_explicit_disease_claim: false,
        has_implied_wellness_claim: false,
        has_calorie_or_carb_claim: false,
        has_serving_facts_panel: false,
        implies_contains_spirits: false,
        references_barrel_or_cocktail: false,
        spirits_term_overshadows_class: false,
        llm_cola_precedent_flag: false,
    };
    assert_eq(cola_deterministic_compliant(label), false);
}

test "Intrastate or non-conforming-destination-state shipment requires no federal COLA when Part 16 passes" {
    let label = MaltBeverageLabel {
        interstate_commerce: true,
        destination_state_requires_cola: false,
        container_ml: 473,
        has_mandatory_core_info: false,
        mandatory_font_mm: 0.0,
        actual_abv: 5.5%,
        abv_stated: false,
        stated_abv: 0.0%,
        abv_font_mm: 0.0,
        has_nonbeverage_flavor_alcohol: false,
        uses_beer_class_name: true,
        has_verbatim_health_warning: true,
        warning_header_bold_only: true,
        warning_font_mm: 2.0,
        warning_chars_per_inch: 22,
        sulfites_ppm: 0,
        declares_sulfites: false,
        ingredient_profile: IngredientProfile::NonExemptSpecialty,
        has_adjunct_modifier: false,
        has_approved_formula: false,
        has_statement_of_composition: false,
        geo_claim: GeoOriginClaim::NonGenericRegional,
        has_geo_qualifier_or_origin: false,
        has_explicit_disease_claim: false,
        has_implied_wellness_claim: false,
        has_calorie_or_carb_claim: false,
        has_serving_facts_panel: false,
        implies_contains_spirits: false,
        references_barrel_or_cocktail: false,
        spirits_term_overshadows_class: false,
        llm_cola_precedent_flag: true,
    };
    assert_eq(cola_preflight_review(label), ColaOutcome::NoFederalColaRequired);
}

test "Deterministically clean label with LLM COLA Registry precedent risk suspends for specialist review" {
    let label = MaltBeverageLabel {
        interstate_commerce: true,
        destination_state_requires_cola: true,
        container_ml: 473,
        has_mandatory_core_info: true,
        mandatory_font_mm: 2.5,
        actual_abv: 6.2%,
        abv_stated: true,
        stated_abv: 6.0%,
        abv_font_mm: 2.5,
        has_nonbeverage_flavor_alcohol: false,
        uses_beer_class_name: true,
        has_verbatim_health_warning: true,
        warning_header_bold_only: true,
        warning_font_mm: 2.0,
        warning_chars_per_inch: 20,
        sulfites_ppm: 12,
        declares_sulfites: true,
        ingredient_profile: IngredientProfile::NonExemptSpecialty,
        has_adjunct_modifier: false,
        has_approved_formula: true,
        has_statement_of_composition: true,
        geo_claim: GeoOriginClaim::NonGenericRegional,
        has_geo_qualifier_or_origin: true,
        has_explicit_disease_claim: false,
        has_implied_wellness_claim: false,
        has_calorie_or_carb_claim: false,
        has_serving_facts_panel: false,
        implies_contains_spirits: false,
        references_barrel_or_cocktail: false,
        spirits_term_overshadows_class: false,
        llm_cola_precedent_flag: true,
    };
    assert_eq(cola_deterministic_compliant(label), true);
    let r = cola_preflight_review(label);
    assert_needs_adjudication(r);
}
\`\`\`
`,
  },
];
