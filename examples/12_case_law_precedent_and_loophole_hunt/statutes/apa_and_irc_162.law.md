# Federal Statutes: APA 5 U.S.C. § 706 & IRC 26 U.S.C. § 162(a)

This statutory baseline encodes two real federal provisions whose discretionary boundaries are
governed by judicial precedent:

1. **5 U.S.C. § 706** (Administrative Procedure Act judicial review of agency statutory interpretations)
2. **26 U.S.C. § 162(a)** (Ordinary and necessary trade or business expense deduction, with a
   deterministic `$2,500` *de minimis* safe harbor mirroring Treas. Reg. § 1.263(a)-1(f))

```juris
authority Statute(Federal);
domain Administrative;

adjudicator FederalCourt;
adjudicator TaxCourt;

#[cite("5 U.S.C. § 706")]
rule apa_706_agency_review(
    statute_ambiguous: Bool,
    agency_reasonable: Bool,
    best_reading_matches: Bool
) -> Bool ! Discretionary<FederalCourt>
  effective 1946-06-11..
  enacted 1946-06-11
{
    discretionary("5 U.S.C. §706")
        adjudicator FederalCourt
        returns Bool
    {
        safe_harbor "Unambiguous Text Matches Best Reading"
            when !statute_ambiguous && best_reading_matches => true;
        safe_harbor "Unambiguous Text Contradicts Agency"
            when !statute_ambiguous && !best_reading_matches => false;
        ask("Does the reviewing court uphold the agency's statutory construction under 5 U.S.C. § 706?")
    }
}

#[cite("26 U.S.C. § 162(a)")]
rule irc_162_remote_office_deduction(
    expense: Money<USD>,
    dedicated_space: Bool,
    primary_workplace: Bool
) -> Money<USD> ! Discretionary<TaxCourt>
  effective 1954-08-16..
  enacted 1954-08-16
{
    require expense >= $0.00 else return $0.00;
    let allowed = discretionary("IRC §162(a)")
        adjudicator TaxCourt
        returns Bool
    {
        safe_harbor "De Minimis Equipment" when expense <= $2_500.00 && dedicated_space => true;
        ask("Is the remote-office expense ordinary and necessary under 26 U.S.C. § 162(a)?")
    };
    if allowed { expense } else { $0.00 }
}
```
