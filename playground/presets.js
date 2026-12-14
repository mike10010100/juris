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
    label: "8. 2026 Federal SNAP Eligibility & Adaptive Intake (.law.md)",
    filename: "snap_2026_eligibility.law.md",
    rule: "snap_determination_with_good_cause",
    asOf: "2026-01-01",
    court: "",
    facts: "{}",
    events: "[]",
    defaultTab: "tab-intake",
    source: `# Showcase 14: 2026 Federal SNAP Eligibility & Monthly Allotment (7 U.S.C. §§ 2014, 2017)

Try the **Adaptive Intake** tab: leave answers blank or enter \`categorically_eligible = false\`,
\`has_elderly_or_disabled = false\`, \`countable_assets = $5000.00\` — Kleene 3-valued logic resolves
\`$0.00\` immediately and skips 7 remaining questions (income, shelter, dependent care, medical, work quit).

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
    dependent_care: Money<USD> in $0.00..=$5_000.00,
    medical_expenses: Money<USD> in $0.00..=$5_000.00,
    shelter_costs: Money<USD> in $0.00..=$6_000.00,
    voluntary_quit_without_good_cause: Bool,
}

#[cite("7 U.S.C. § 2014(c)(1) — FY 2026 100% Monthly FPL (48 States & D.C.)")]
#[usc("/us/usc/t7/s2014/c/1")]
#[provision_hash("e0904ec76b6f55d1")]
pure rule snap_net_income_limit(size: Int in 1..=8) -> Money<USD> {
    if size <= 1 { $1_305.00 }
    else if size == 2 { $1_763.00 }
    else if size == 3 { $2_221.00 }
    else if size == 4 { $2_680.00 }
    else if size == 5 { $3_138.00 }
    else if size == 6 { $3_596.00 }
    else if size == 7 { $4_055.00 }
    else { $4_513.00 }
}

#[cite("7 U.S.C. § 2014(c)(2) — FY 2026 130% Gross Monthly Income Cap (48 States & D.C.)")]
#[usc("/us/usc/t7/s2014/c/2")]
#[provision_hash("8a0820b05a5bdb54")]
pure rule snap_gross_income_limit(size: Int in 1..=8) -> Money<USD> {
    if size <= 1 { $1_696.00 }
    else if size == 2 { $2_292.00 }
    else if size == 3 { $2_888.00 }
    else if size == 4 { $3_483.00 }
    else if size == 5 { $4_079.00 }
    else if size == 6 { $4_675.00 }
    else if size == 7 { $5_271.00 }
    else { $5_867.00 }
}

#[cite("7 U.S.C. § 2014(g)(1) — FY 2026 Countable Resource Limit")]
#[usc("/us/usc/t7/s2014/g/1")]
#[provision_hash("e5abe081f06b5b75")]
pure rule snap_asset_limit(has_elderly_or_disabled: Bool) -> Money<USD> {
    if has_elderly_or_disabled { $4_500.00 } else { $3_000.00 }
}

#[cite("7 U.S.C. § 2014(e)(1) — FY 2026 Standard Deduction (48 States & D.C.)")]
#[usc("/us/usc/t7/s2014/e/1")]
#[provision_hash("6a79a6c6eff1adcd")]
pure rule snap_standard_deduction(size: Int in 1..=8) -> Money<USD> {
    if size <= 3 { $204.00 }
    else if size == 4 { $217.00 }
    else if size == 5 { $254.00 }
    else { $291.00 }
}

#[cite("7 U.S.C. § 2014(e)(2) — 20% Earned Income Deduction")]
#[usc("/us/usc/t7/s2014/e/2")]
#[provision_hash("142685b5f9ddbc12")]
pure rule snap_earned_income_deduction(earned: Money<USD> in $0.00..=$20_000.00) -> Money<USD> {
    earned * 20%
}

#[cite("7 U.S.C. § 2014(e)(5) — Elderly/Disabled Excess Medical Deduction (over $35/mo)")]
#[usc("/us/usc/t7/s2014/e/5")]
#[provision_hash("d02dae50197a94f6")]
pure rule snap_medical_deduction(
    has_elderly_or_disabled: Bool,
    medical_expenses: Money<USD> in $0.00..=$5_000.00,
) -> Money<USD> {
    if has_elderly_or_disabled && medical_expenses > $35.00 {
        medical_expenses - $35.00
    } else {
        $0.00
    }
}

#[cite("7 U.S.C. § 2014(e)(6) — FY 2026 Excess Shelter Deduction (Capped at $712 unless Elderly/Disabled)")]
#[usc("/us/usc/t7/s2014/e/6")]
#[provision_hash("8eaea0d9e1ee24c8")]
pure rule snap_excess_shelter_deduction(
    has_elderly_or_disabled: Bool,
    adjusted_income: Money<USD> in $0.00..=$40_000.00,
    shelter_costs: Money<USD> in $0.00..=$6_000.00,
) -> Money<USD> {
    let half_adj = adjusted_income * 50%;
    if shelter_costs <= half_adj {
        $0.00
    } else {
        let excess = shelter_costs - half_adj;
        if has_elderly_or_disabled || excess <= $712.00 { excess } else { $712.00 }
    }
}

#[cite("7 U.S.C. § 2017(a) — FY 2026 Maximum Monthly SNAP Allotment (48 States & D.C.)")]
#[usc("/us/usc/t7/s2017/a")]
#[provision_hash("bcd8ff86bafbf74f")]
pure rule snap_max_allotment(size: Int in 1..=8) -> Money<USD> {
    if size <= 1 { $292.00 }
    else if size == 2 { $536.00 }
    else if size == 3 { $768.00 }
    else if size == 4 { $975.00 }
    else if size == 5 { $1_158.00 }
    else if size == 6 { $1_390.00 }
    else if size == 7 { $1_536.00 }
    else { $1_756.00 }
}

#[cite("7 U.S.C. § 2014(e) — Statutory Deductions & Net Monthly Income")]
#[usc("/us/usc/t7/s2014/e")]
#[provision_hash("1750b466964693a2")]
pure rule snap_net_income(h: SnapHousehold) -> Money<USD> {
    let gross_income = h.earned_income + h.unearned_income;
    let std_ded = snap_standard_deduction(h.household_size);
    let earned_ded = snap_earned_income_deduction(h.earned_income);
    let med_ded = snap_medical_deduction(h.has_elderly_or_disabled, h.medical_expenses);
    let pre_shelter_deds = std_ded + earned_ded + h.dependent_care + med_ded;
    let adjusted_income = if gross_income > pre_shelter_deds {
        gross_income - pre_shelter_deds
    } else {
        $0.00
    };
    let shelter_ded = snap_excess_shelter_deduction(
        h.has_elderly_or_disabled,
        adjusted_income,
        h.shelter_costs,
    );
    if adjusted_income > shelter_ded {
        adjusted_income - shelter_ded
    } else {
        $0.00
    }
}

#[cite("7 U.S.C. §§ 2014(a), 2014(c), 2014(e), 2017(a) — Deterministic SNAP Monthly Allotment")]
#[usc("/us/usc/t7/s2014/a")]
#[provision_hash("d33db188efb3d555")]
pure rule snap_monthly_allotment(h: SnapHousehold) -> Money<USD> {
    require h.categorically_eligible || h.countable_assets <= snap_asset_limit(h.has_elderly_or_disabled)
        else return $0.00;

    let gross_income = h.earned_income + h.unearned_income;
    require h.categorically_eligible
        || h.has_elderly_or_disabled
        || gross_income <= snap_gross_income_limit(h.household_size)
        else return $0.00;

    let net_income = snap_net_income(h);
    require h.categorically_eligible || net_income <= snap_net_income_limit(h.household_size)
        else return $0.00;

    let max_benefit = snap_max_allotment(h.household_size);
    let expected_contrib = ceil_dollars(net_income * 30%);
    let raw_allotment = if max_benefit > expected_contrib {
        max_benefit - expected_contrib
    } else {
        $0.00
    };

    if h.household_size <= 2 && raw_allotment < $23.00 {
        $23.00
    } else {
        raw_allotment
    }
}

#[cite("7 U.S.C. § 2015(d) & 7 C.F.R. § 273.7(i) — SNAP Allotment with Good-Cause Work Discretion")]
rule snap_determination_with_good_cause(h: SnapHousehold) -> Money<USD> ! Discretionary<StateSnapAgency> {
    let base_benefit = snap_monthly_allotment(h);
    require base_benefit > $0.00 else return $0.00;

    let eligible_work = discretionary("7 C.F.R. § 273.7(i) Good Cause for Voluntary Quit")
        adjudicator StateSnapAgency
        returns Bool
        factors [
            "employer discrimination or unsafe working conditions",
            "household emergency or lack of adequate child care",
            "involuntary work schedule change or unreasonable commute"
        ]
    {
        safe_harbor "No Recent Voluntary Quit"
            when !h.voluntary_quit_without_good_cause
            => true;

        safe_harbor "Elderly or Disabled Work-Registration Exemption (7 C.F.R. § 273.7(b))"
            when h.has_elderly_or_disabled
            => true;

        ask("Did the applicant have statutory good cause under 7 C.F.R. § 273.7(i) for leaving employment?")
    };

    if eligible_work { base_benefit } else { $0.00 }
}

test "Working 4-person household receives exact FY 2026 allotment" {
    let h = SnapHousehold {
        household_size: 4,
        categorically_eligible: false,
        has_elderly_or_disabled: false,
        countable_assets: $1_200.00,
        earned_income: $2_800.00,
        unearned_income: $0.00,
        dependent_care: $200.00,
        medical_expenses: $0.00,
        shelter_costs: $1_400.00,
        voluntary_quit_without_good_cause: false,
    };
    assert_eq(snap_monthly_allotment(h), $574.00);
}

test "1-person household with high net income still receives $23 statutory minimum" {
    let h = SnapHousehold {
        household_size: 1,
        categorically_eligible: false,
        has_elderly_or_disabled: false,
        countable_assets: $500.00,
        earned_income: $1_500.00,
        unearned_income: $0.00,
        dependent_care: $0.00,
        medical_expenses: $0.00,
        shelter_costs: $400.00,
        voluntary_quit_without_good_cause: false,
    };
    assert_eq(snap_monthly_allotment(h), $23.00);
}

test "Elderly household bypasses 130% gross cap and $712 shelter cap" {
    let h = SnapHousehold {
        household_size: 1,
        categorically_eligible: false,
        has_elderly_or_disabled: true,
        countable_assets: $4_000.00,
        earned_income: $0.00,
        unearned_income: $2_100.00,
        dependent_care: $0.00,
        medical_expenses: $235.00,
        shelter_costs: $1_800.00,
        voluntary_quit_without_good_cause: false,
    };
    assert_eq(snap_monthly_allotment(h), $68.00);
}

test "Non-elderly voluntary quit suspends for StateSnapAgency good-cause review" {
    let h = SnapHousehold {
        household_size: 2,
        categorically_eligible: false,
        has_elderly_or_disabled: false,
        countable_assets: $500.00,
        earned_income: $0.00,
        unearned_income: $500.00,
        dependent_care: $0.00,
        medical_expenses: $0.00,
        shelter_costs: $800.00,
        voluntary_quit_without_good_cause: true,
    };
    let r = snap_determination_with_good_cause(h);
    assert_needs_adjudication(r);
}
\`\`\`
`,
  },
];
