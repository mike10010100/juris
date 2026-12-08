# Harmonized Post-*Loper Bright* Precedent Corpus (Verified Clean — Z3 & Lean 4.36)

This entry module models a clean, audited post-*Loper Bright* legal codebase where:
1. All live appellate holdings follow controlling Supreme Court precedent (`loper_bright_2024`) with
   **zero zombie citations** to overruled *Chevron* (1984) or abrogated *Smith* (1990).
2. Two circuits (`Appellate(CA2)` and `Appellate(CA9)`) interpret `"IRC §162(a)"` using distinct
   wording that Z3 and Lean 4.36 formally prove to be **semantically harmonized** across every input.

```juris
import "statutes" as statutes;
import "scotus" as scotus;

authority Statute(Federal);
domain Tax;

#[cite("2d Cir. (2025) — Harmonized § 162(a) Test")]
holding ca2_harmonized_162
  court Appellate(CA2)
  decided 2025-01-15
  interprets "IRC §162(a)"
  follows scotus::loper_bright_2024
  (expense: Money<USD>, dedicated_space: Bool, primary_workplace: Bool) -> Bool
{
    dedicated_space && primary_workplace && expense <= $15_000.00
}

#[cite("9th Cir. (2025) — Harmonized § 162(a) Test")]
holding ca9_harmonized_162
  court Appellate(CA9)
  decided 2025-02-01
  interprets "IRC §162(a)"
  follows scotus::loper_bright_2024
  (expense: Money<USD>, dedicated_space: Bool, primary_workplace: Bool) -> Bool
{
    if expense > $15_000.00 {
        false
    } else {
        primary_workplace && dedicated_space
    }
}

verify "Zero zombie precedent citations in harmonized corpus" {
    no_zombie_precedent
}

verify "CA2 and CA9 IRC § 162(a) standards are semantically harmonized (0 circuit splits)" {
    no_circuit_split on "IRC §162(a)"
}

verify "Loper Bright never defers to agency ambiguity unless best reading matches" {
    forall amb: Bool, reas: Bool, best: Bool {
        scotus::loper_bright_2024(amb, reas, best) == best
    }
}

test "Harmonized holdings and Supreme Court deference" {
    assert_eq(scotus::chevron_1984(true, true, false), true);
    assert_eq(scotus::loper_bright_2024(true, true, false), false);
    assert_eq(ca2_harmonized_162($8_000.00, true, true), true);
    assert_eq(ca9_harmonized_162($8_000.00, true, true), true);
    assert_eq(ca2_harmonized_162($20_000.00, true, true), false);
}
```
