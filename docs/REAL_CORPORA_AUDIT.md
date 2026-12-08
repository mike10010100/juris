# Real-World Federal XML Stress-Test & Verified Findings

`juris ingest` and `juris lint` were stress-tested against **32 unmodified official U.S. federal legislative and regulatory XML files** (54+ MB total) downloaded directly from GovInfo Bulk Data (USLM 2.0 Public Laws, multi-volume eCFR XML, and 119th Congress GPO Bill DTD XML).

Every finding below was verified directly against the verbatim official XML text.

## Throughput Summary (Release Binary, Single Thread)

| Corpus | Files | Total Size | Provisions Indexed | In-Scope Refs Checked | Wall Time |
| --- | ---: | ---: | ---: | ---: | ---: |
| 119th Congress Public Laws (USLM 2.0 `<pLaw>`) | 5 | 20.69 MB | 20,261 | 199 | 0.32 s |
| Official 2026 eCFR Bulk XML (Titles 16 & 29) | 2 | 35.62 MB | 9,398 | 6,734 | 0.84 s |
| 119th Congress House Bills (GPO Bill DTD) | 25 | 6.08 MB | 10,362 | 128 | 0.14 s |

Peak throughput on the largest single files:
- `ECFR-title29.xml` (28.88 MB, 7,262 sections, 5,267 intra-title citations): **0.72 s**
- `PLAW-119publ60.xml` (FY2026 NDAA, 12.36 MB, 12,414 provisions): **0.19 s**
- `ECFR-title16.xml` (6.74 MB, 2,136 sections, 1,467 intra-title citations): **0.12 s**

## Verified Real-World Defects in Enacted Federal Law & Live Regulations

### 1. Enacted 119th Congress Public Laws (USLM 2.0) — 4/4 Findings Verified, 0 False Positives

- **Public Law 119-21 (One Big Beautiful Bill Act, 139 Stat. 372–373, codified at 8 U.S.C. §§ 1809–1811)**:
  - **`§ 100010(c)(2)` (`L001`)**: Paragraph `(2)` directs deposit of *"any amounts collected pursuant to this section that are not credited to U.S. Citizenship and Immigration Services pursuant to **subparagraph (A)**."* Paragraph `(2)` has no subparagraph `(A)` — the intended referent is `paragraph (1)(A)`.
  - **`§ 100011(c)(2)` (`L001`)**: Identical copy-pasted dangling reference (`subparagraph (A)` instead of `paragraph (1)(A)`).
  - **`§ 100012(c)(2)` (`L001`)**: Identical copy-pasted dangling reference (`subparagraph (A)` instead of `paragraph (1)(A)`).
- **Public Law 119-60 (FY2026 National Defense Authorization Act, 139 Stat. 1738, 14 U.S.C. § 522 note)**:
  - **`§ 7262(c)(2)` (`L001`)**: Requires a Coast Guard briefing on *"methods recommended under **subparagraph (A)**."* Section 7262 contains no `subparagraph (A)` anywhere in the entire section (`(a)` has no paragraphs; `(b)` and `(c)` each have only paragraphs `(1)` and `(2)`).
- **`PLAW-119publ37.xml`, `PLAW-119publ75.xml`, `PLAW-119publ101.xml`**: 0 findings.

### 2. Live 2026 Code of Federal Regulations (Title 16 CFR — Commercial Practices) — 12/12 Findings Verified, 0 False Positives

- **Transposed / Typographical Broken Citations (`L001`)**:
  - **`16 CFR § 1304.5(b)`** (Ban of Consumer Patching Compounds Containing Respirable Free-Form Asbestos): cites `§ 1034.3 (d), (e), (f)` (non-existent) instead of `§ 1304.3` (transposed digits).
  - **`16 CFR § 1616.4`** (Standard for the Flammability of Children's Sleepwear): cites `§ 1613.3(b)(2)` (non-existent) instead of `§ 1616.3(b)(2)`.
  - **`16 CFR § 1511.8`** (Requirements for Pacifiers): refers to *"the test procedure prescribed by this **§ 500.46**"* (non-existent section in Part 500).
- **Stale Citations to Removed/Renumbered Sections (`L001`)**:
  - `16 CFR § 1012.2` → non-existent `§ 1012.8`
  - `16 CFR § 1211.2` → non-existent `§ 1211.32`
  - `16 CFR § 309.1` → non-existent `§ 309.22`
  - `16 CFR § 4.9` → non-existent `§ 1.32`
  - `16 CFR § 501.3` → non-existent `§ 500.15a`
- **Citation to `[Reserved]` Section (`L002`)**:
  - `16 CFR § 1115.13` → `§ 1115.9` (`[Reserved]`).
- **Drafting Typos (`L008`)**:
  - `16 CFR § 1500.20`: `"section 24(c)of the"` (missing space)
  - `16 CFR § 1610.39`: `"Section 11(c)of the"` (missing space)
  - `16 CFR § 1610.40`: `"section 8 the Act."` (missing `of`)

### 3. Live 2026 Code of Federal Regulations (Title 29 CFR — Labor)

- **Live OSHA Citation Typo (`L001`)**:
  - **`29 CFR § 1910.1052`** (OSHA Methylene Chloride Standard): requires employers to *"implement a respiratory protection program in accordance with **§ 1910.13**(b) through (m)"* — `29 CFR § 1910.13` does not exist; OSHA's Respiratory Protection standard is `29 CFR § 1910.134` (dropped trailing digit `4`).
- **11 In-Force Citations to `[Reserved]` Sections (`L002`)**:
  - `29 CFR § 553.211` and `§ 553.24` → `§ 553.215` (`[Reserved]`)
  - `29 CFR § 779.321` → `§ 779.320` (`[Reserved]`)
  - `29 CFR § 779.337`, `§ 779.354`, `§ 779.369` → `§ 779.317` (`[Reserved]`)
  - `29 CFR § 94.300` → `§ 94.301` (`[Reserved]`)
  - `29 CFR § 1472.300` → `§ 1472.301` (`[Reserved]`)
  - `29 CFR § 1910.6` → `§ 1910.108` (`[Reserved]`)
  - `29 CFR § 1928.21` → `§ 1910.501` (`[Reserved]`)
  - `29 CFR § 1960.38` → `§ 1960.74` (`[Reserved]`)

### 4. 119th Congress Bills (GPO Bill DTD) — 5/5 Findings Verified, 0 False Positives Across 25 Bills

- **`BILLS-119hr1eh.xml`** (Engrossed in House): `§ 30021(c)(1)` (`L008`) — `"section 455 the Higher Education Act"` (missing `of`; fixed before enrollment in `BILLS-119hr1enr.xml`).
- **`BILLS-119hr1enr.xml`** (Enrolled Bill): `§ 100010(c)(2)`, `§ 100011(c)(2)`, `§ 100012(c)(2)` (`L001`) — the exact three dangling `subparagraph (A)` references carried into Pub. L. 119-21.
- **`BILLS-119hr930ih.xml`** (Introduced in House): `§ 3(a)(1)` (`L008`) — `"Section 226 the Social Security Act"` (plus all 9 structural defects when linted with `--bill` against the Social Security Act / Railroad Retirement Act USLM extract).

## Reproducing Locally

Download any official XML file from [GovInfo Bulk Data](https://www.govinfo.gov/bulkdata) (`ECFR`, `PLAW`, `BILLS`, or `USLM`) and run:

```bash
juris lint PLAW-119publ21.xml
juris lint PLAW-119publ60.xml --json
juris lint ECFR-title16.xml
juris ingest PLAW-119publ21.xml --section 100010 -o /tmp/sec100010.law.md && juris check /tmp/sec100010.law.md
```
