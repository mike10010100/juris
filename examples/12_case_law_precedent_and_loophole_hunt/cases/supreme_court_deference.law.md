# Supreme Court Precedent: *Chevron* (1984) -> *Loper Bright* (2024) & Statutory Abrogation

This module encodes landmark U.S. Supreme Court holdings demonstrating:
- **Explicit Supreme Court overruling**: *Loper Bright Enterprises v. Raimondo*, 603 U.S. 369 (2024)
  overruling *Chevron U.S.A. Inc. v. Natural Resources Defense Council*, 467 U.S. 837 (1984).
- **Bitemporal stare decisis**: evaluating `"5 U.S.C. §706"` under `--court SupremeCourt` uses
  *Chevron* deference when `--as-of 2020-01-01`, and independent judicial judgment under
  *Loper Bright* when `--as-of 2025-01-01`.
- **Statutory abrogation**: *Employment Division v. Smith*, 494 U.S. 872 (1990), superseded in the
  federal context by the Religious Freedom Restoration Act (`RFRA`, Pub. L. 103-141, 1993-11-16).

```juris
#[cite("467 U.S. 837 (1984)")]
holding chevron_1984
  court SupremeCourt
  decided 1984-06-25
  interprets "5 U.S.C. §706"
  (statute_ambiguous: Bool, agency_reasonable: Bool, best_reading_matches: Bool) -> Bool
{
    if statute_ambiguous {
        agency_reasonable
    } else {
        best_reading_matches
    }
}

#[cite("603 U.S. 369 (2024)")]
holding loper_bright_2024
  court SupremeCourt
  decided 2024-06-28
  interprets "5 U.S.C. §706"
  overrules chevron_1984
  (statute_ambiguous: Bool, agency_reasonable: Bool, best_reading_matches: Bool) -> Bool
{
    best_reading_matches
}

#[cite("494 U.S. 872 (1990)")]
holding smith_1990_free_exercise
  court SupremeCourt
  decided 1990-04-17
  interprets "42 U.S.C. §2000bb"
  abrogated_by "RFRA Pub. L. 103-141" on 1993-11-16;
```
