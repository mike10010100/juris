# H.R. 930 (As Introduced) — Formal Z3 Proof of the 2029 Waiting-Period Contradiction

Verbatim statutory semantics of H.R. 930 (119th Congress, *Stop the Wait Act of 2025*)
**as introduced on February 4, 2025**:

- **Section 2(b) (Phase-Down)**: Applies to applications filed on or after enactment and
  before January 1, 2030:
  - `(1)` 2025–2027: `3` months
  - `(2)` 2028: `2` months
  - `(3)` 2029: `1` month
- **Section 2(c) (Effective Date of Full Repeal)**: *"The amendments made by subsection (a)
  shall take effect on January 1, 2030, and apply with respect to applications for disability
  insurance benefits filed on or after January 1, 2029."*

**Semantic Defect Proved Here by Z3:**
While structural XML linting detects the overlap pattern (`L011`), `juris verify` goes
further and **mathematically disproves** consistency between § 2(b) and § 2(c),
synthesizing a concrete counterexample date in calendar year 2029 where § 2(b)(3)
mandates a `1`-month wait while § 2(c) mandates `0` months!

```juris
authority Statute(Federal);
domain SocialSecurity;

pure rule hr930_sec2b_phasedown_wait(app_date: Date, has_als: Bool) -> Int
  effective 2025-02-04..2030-01-01
  enacted 2025-02-04
{
    if has_als {
        0
    } else if app_date < 2028-01-01 {
        3
    } else if app_date < 2029-01-01 {
        2
    } else if app_date < 2030-01-01 {
        1
    } else {
        0
    }
}

pure rule hr930_sec2c_repeal_wait(app_date: Date, has_als: Bool) -> Int
  effective 2029-01-01..
  enacted 2030-01-01
{
    if has_als || app_date >= 2029-01-01 {
        0
    } else {
        5
    }
}

verify "H.R. 930 §2(b) and §2(c) agree on every 2029 application (REFUTED BY Z3 — Error #3!)" {
    forall app_date: Date
        where app_date >= 2029-01-01 && app_date < 2030-01-01
    {
        hr930_sec2b_phasedown_wait(app_date, false) == hr930_sec2c_repeal_wait(app_date, false)
    }
}
```
