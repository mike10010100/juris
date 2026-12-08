# Diagnostic Crucible: Zombie Precedent & Live Appellate Circuit Split

This diagnostic file intentionally combines two real-world doctrinal failures so `juris audit`,
`juris lint`, `juris verify`, and `juris eval --court` can expose and prove them:

1. **Zombie Precedent (`L012` / `no_zombie_precedent`)**:
   - `legacy_chevron_agency_rule` (an agency regulation declaring `follows scotus::chevron_1984`)
   - `sdny_zombie_deference_2025` (a district court holding following overruled `chevron_1984`)
   - `transitive_zombie_panel` (an appellate holding following `sdny_zombie_deference_2025`, proving
     transitive zombie taint propagation!)
2. **Live Appellate Circuit Split (`no_circuit_split`)**:
   - `ca2_strict_remote` (`Appellate(CA2)`): requires BOTH `dedicated_space` AND `expense <= $10,000`
   - `ca9_broad_remote` (`Appellate(CA9)`): allows EITHER `dedicated_space` OR `primary_workplace`
   - Z3 synthesizes a concrete fact witness where CA2 denies (`false`) and CA9 grants (`true`)!

```juris
import "statutes" as statutes;
import "scotus" as scotus;

authority Regulation(IRS);
domain Tax;

// Zombie agency regulation still relying on overruled Chevron (1984)!
pure rule legacy_chevron_agency_rule(ambiguous: Bool, reasonable: Bool) -> Bool
  follows scotus::chevron_1984
  effective 2020-01-01..
  enacted 2020-01-01
{
    ambiguous && reasonable
}

// Zombie district court ruling directly following overruled Chevron (1984)!
#[cite("S.D.N.Y. (2025) — Erroneous Chevron Reliance")]
holding sdny_zombie_deference_2025
  court Trial(SDNY)
  decided 2025-01-20
  interprets "5 U.S.C. §706"
  follows scotus::chevron_1984;

// Transitive zombie holding (follows sdny_zombie_deference_2025 -> chevron_1984)!
holding transitive_zombie_panel
  court Trial(EDNY)
  decided 2025-03-01
  follows sdny_zombie_deference_2025;

// Live Appellate Circuit Split on 26 U.S.C. § 162(a)!
#[cite("2d Cir. (2024) — Strict Home-Office Test")]
holding ca2_strict_remote
  court Appellate(CA2)
  decided 2024-09-15
  interprets "IRC §162(a)"
  follows scotus::loper_bright_2024
  (expense: Money<USD>, dedicated_space: Bool, primary_workplace: Bool) -> Bool
{
    dedicated_space && primary_workplace && expense <= $10_000.00
}

#[cite("9th Cir. (2024) — Broad Hybrid-Work Test")]
holding ca9_broad_remote
  court Appellate(CA9)
  decided 2024-11-02
  interprets "IRC §162(a)"
  follows scotus::loper_bright_2024
  (expense: Money<USD>, dedicated_space: Bool, primary_workplace: Bool) -> Bool
{
    (dedicated_space || primary_workplace) && expense <= $25_000.00
}

verify "Audit detects zombie precedent taint chains" {
    no_zombie_precedent
}

verify "Z3 synthesizes concrete fact pattern proving CA2 vs CA9 circuit split" {
    no_circuit_split on "IRC §162(a)"
}
```
