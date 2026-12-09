# Real-World Federal XML Stress-Test & Verified Findings

`juris ingest` and `juris lint` were stress-tested against **41 unmodified official U.S. federal legislative and regulatory XML files** (**394.5 MB total**) downloaded directly from OLRC (`uscode.house.gov`, Release Point `119-154`) and GovInfo Bulk Data (USLM 2.0 Public Laws, multi-volume eCFR XML, and 119th Congress GPO Bill DTD XML), plus **24 pending and enacted 119th Congress bills simulated (`--bill`) directly against the full multi-tens-of-MB U.S. Code titles they amend**.

Every finding below was verified directly against the verbatim official XML text.

## Throughput Summary (Release Binary, Single Thread)

| Corpus | Files | Total Size | Provisions Indexed | In-Scope Refs Checked | Wall Time |
| --- | ---: | ---: | ---: | ---: | ---: |
| Official OLRC U.S. Code XML (Titles 7, 8, 10, 16, 20, 26, 29, 42, 45; RP `119-154`) | 9 | 332.09 MB | 385,608 | 47,141 | 6.83 s |
| 119th Congress Public Laws (USLM 2.0 `<pLaw>`) | 5 | 20.69 MB | 20,261 | 199 | 0.32 s |
| Official 2026 eCFR Bulk XML (Titles 16 & 29) | 2 | 35.62 MB | 9,398 | 6,734 | 0.84 s |
| 119th Congress House Bills (GPO Bill DTD) | 25 | 6.08 MB | 10,362 | 128 | 0.14 s |

Peak single-title and full-code bill-amendment throughput:
- `usc42.xml` (Title 42 — Public Health & Welfare, 113.76 MB, 147,965 provisions, 22,618 intra-title refs): **2.61 s**
- `usc26.xml` (Title 26 — Internal Revenue Code, 55.91 MB, 58,376 provisions, 2,686 intra-title refs): **0.95 s**
- `usc10.xml` (Title 10 — Armed Forces, 55.66 MB, 44,891 provisions, 3,984 intra-title refs): **0.97 s**
- `BILLS-119hr930ih.xml` applied against full `usc42.xml` + `usc45.xml` (116.84 MB, 150,324 provisions): **3.20 s**
- `BILLS-119hr185ih.xml` applied against full `usc26.xml` (55.91 MB, 58,376 provisions): **1.26 s**
- `ECFR-title29.xml` (28.88 MB, 7,262 sections, 5,267 intra-title citations): **0.72 s**
- `PLAW-119publ60.xml` (FY2026 NDAA, 12.36 MB, 12,414 provisions): **0.19 s**

## Verified Real-World Defects in Enacted Federal Law, Live Code & Pending Bills

### 1. Official OLRC U.S. Code (9 Full Titles, 332.09 MB, Release Point `119-154`)

| Title | File | Size | Wall Time | Provisions | Refs Checked | Findings (`L001`/`L002`/`L004`) |
| --- | --- | ---: | ---: | ---: | ---: | --- |
| Title 7 — Agriculture | `usc07.xml` | 28.77 MB | 0.58 s | 37,394 | 4,202 | 108 (`46` / `52` / `10`) |
| Title 8 — Aliens and Nationality | `usc08.xml` | 7.38 MB | 0.12 s | 7,330 | 1,602 | 26 (`23` / `0` / `3`) |
| Title 10 — Armed Forces | `usc10.xml` | 55.66 MB | 0.97 s | 44,891 | 3,984 | 42 (`28` / `6` / `8`) |
| Title 16 — Conservation | `usc16.xml` | 33.30 MB | 0.71 s | 41,185 | 4,553 | 259 (`114` / `136` / `9`) |
| Title 20 — Education | `usc20.xml` | 22.54 MB | 0.51 s | 30,144 | 3,835 | 39 (`32` / `6` / `1`) |
| Title 26 — Internal Revenue Code | `usc26.xml` | 55.91 MB | 0.95 s | 58,376 | 2,686 | 19 (`7` / `0` / `12`) |
| Title 29 — Labor | `usc29.xml` | 11.70 MB | 0.33 s | 15,964 | 2,944 | 31 (`19` / `8` / `4`) |
| Title 42 — Public Health & Welfare | `usc42.xml` | 113.76 MB | 2.61 s | 147,965 | 22,618 | 342 (`200` / `99` / `43`) |
| Title 45 — Railroads | `usc45.xml` | 3.08 MB | 0.05 s | 2,359 | 717 | 30 (`9` / `21` / `0`) |

Selected primary-source-verified defects in live codified law:
- **Live Internal Revenue Code (`26 U.S.C.`) — 12/12 `L004` Duplicate Sibling Designations + 1 Unambiguous Level-Word Error**:
  - **12 genuine duplicate sibling designations (`L004`)**: `26 U.S.C. § 1202(b)` (OLRC editorial footnote verbatim: *"So in original. There are two pars. (4)."*), `§ 45X(d)(4)`, `§ 45Y(b)(1)(E)`, `§ 1563(f)(2)`, `§ 6011(e)(6)`, `§ 6055(c)(3)`, `§ 6056(c)(3)`, `§ 6225(c)(2)(F)`, `§ 7508A(f)`, `§ 7701(p)(1)` & `(2)`, and `§ 9816(a)(1)(C)(iv)`.
  - **`26 U.S.C. § 6110(j)(2)` (`L001`)**: Verbatim enacted text reads *"under the provisions of paragraph (1)(A) ... or in any suit brought under **subparagraph (1)(B)**"* — wrong subdivision level word (`subparagraph (1)(B)` instead of `paragraph (1)(B)`).
  - *Methodological caveat*: The other 6 `L001` findings in `usc26.xml` (`§ 108(b)(3)(B)`, `§ 1402(g)(2)(A)`/`(B)`, and `§ 851(c)(1)`) are context-carried abbreviated references where Congress omitted `"of paragraph (2)"`, `"of paragraph (1)"`, or `"of subsection (b)(4)"` after an earlier sentence or chapeau established that scope—structurally underspecified for a purely local resolver rather than pointing at deleted law.
- **Title 8 (`8 U.S.C. § 1182`, `L004`)**: Enacted with two sibling subsections `(t)` (OLRC footnote verbatim: *"So in original. Two subsecs. (t) have been enacted."*).
- **Title 20 (`20 U.S.C. § 6311(a)(1)(B)` & `§ 6312(a)(1)(B)`, `L002`; `§ 10005(c)(2)`, `L001`)**:
  - `§ 6311(a)(1)(B)` cites `20 U.S.C. 701 et seq.` (an omitted Education section) for the Rehabilitation Act of 1973; OLRC footnote verbatim: *"So in original. Probably should be '(29 U.S.C. 701 et seq.),'."*
  - `§ 10005(c)(2)` (plus `(c)(3)`, `(d)(2)`, `(d)(4)(A)`) retains stale citations to pre-ESSA `20 U.S.C. § 6311(b)(2)(C)(v)(II)` and `§ 6311(b)(2)(C)(vi)` that no longer exist in rewritten `§ 6311`.
- **Title 45 (`45 U.S.C. § 231a(a)(4)`, `L001`)**: Cites `section 231b(f)(3) of this title`, which does not exist (`45 U.S.C. § 231b(f)` has only paragraphs `(1)` and `(2)`).

### 2. Pending 119th Congress Bills Simulated (`--bill`) Against Full OLRC U.S. Code Titles

Baseline-diff filtering in `juris lint <usc.xml> --bill <bill.xml>` suppresses pre-existing baseline defects in the target U.S. Code title and surfaces **only** bill-specific and newly-introduced defects:

- **`BILLS-119hr930ih.xml` (*Stop the Wait Act of 2025*) vs. full `usc42.xml` + `usc45.xml` (116.84 MB, 150,324 provisions)**:
  - Ran in **3.20 s**, applied 11 amendments, and reported **exact 9/9 defects (0 false positives)**: `L001` (x2 dangling `subparagraph (A)` / `(B)` in `42 U.S.C. § 423(a)(2)`), `L004` (duplicate `§ 1395p(o)`), `L005` (skipped paragraph `(4)` in `§ 1395c`), `L006` (non-existent `paragraph (2)` in `§ 1395c`), `L007` (orphaned `"matter following subparagraph (C)"` in `§ 423(c)`), `L008` (`"Section 226 the Social Security Act"`), `L010` (silent redirection of `45 U.S.C. § 231b(f)(2)`'s live citation to `42 U.S.C. § 423(c)(2)`), and `L011` (calendar year 2029 phase-down vs. retroactive repeal overlap).
- **`BILLS-119hr185ih.xml` (*Responsible Legislating Act*, introduced Jan. 2025) vs. full `usc26.xml` (55.91 MB)**:
  - Ran in **1.26 s**, applied 35 amendments, and caught **16/16 genuine `L004` designation collisions (0 false positives)** against live `26 U.S.C.` (`§ 45E(e)(4)`, `§ 403(b)(15)`, `§ 401(m)(4)(A)(iii)`, `§ 414(aa)`, `§ 401(a)(9)(J)`, `§ 414(bb)`, `§ 414(cc)`, `§ 408(d)(8)(F)`, `§ 6501(l)(4)`, `§ 416(c)(2)(C)`, `§ 401(k)(14)(C)`, `§ 72(t)(2)(I)`, `§ 414(b)(2)`, `§ 401(b)(3)`, `§ 403(b)(16)`, and redesignating `§ 402A(a)(2)` as `(3)` where `(3)` already exists). Title IV of H.R. 185 carried over pre-SECURE-2.0 statutory designations that were already enacted in December 2022.
- **`BILLS-119hr1897ih.xml` (*ESA Amendments Act of 2025*) vs. full `usc16.xml` (33.30 MB)**:
  - Ran in **0.97 s**, applied 23 amendments cleanly (including `paragraphs (5) through (10)` redesignation into vacated `[Repealed]` `16 U.S.C. § 1532(11)`), and caught **1/1 genuine `L008` typo**: `"Section 3(2) Endangered Species Act"` (missing `of the`).
- **Clean Pending Bills Against Full U.S. Code (0 Findings)**:
  - `BILLS-119hr471eh.xml` (*Fix Our Forests Act*, 19 amendments vs. `usc16.xml`, 0.97 s): **0 findings**.
  - `BILLS-119hr353ih.xml` (29 amendments vs. `usc26.xml`, 1.18 s): **0 findings**.
  - `BILLS-119hr1048eh.xml` (1 amendment vs. `usc20.xml`, 0.58 s): **0 findings**.
  - `BILLS-119hr25ih.xml` (3 amendments vs. `usc26.xml`, 1.25 s) & `BILLS-119hr7ih.xml` (5 amendments vs. `usc42.xml`, 3.10 s): **0 findings**.
- *Already-enacted bill caveat*: Bills already enacted prior to OLRC Release Point `119-154` (`H.R. 1` → Pub. L. 119-21, `H.R. 29` → Pub. L. 119-1, `H.R. 1968` → Pub. L. 119-4) naturally trigger `L004` collisions if re-applied against a Release Point that already incorporates their own amendments; diff them against the prior Release Point when auditing retrospectively.

### 3. Enacted 119th Congress Public Laws (USLM 2.0) — 4/4 Findings Verified, 0 False Positives

- **Public Law 119-21 (One Big Beautiful Bill Act, 139 Stat. 372–373, codified at 8 U.S.C. §§ 1809–1811)**:
  - **`§ 100010(c)(2)` (`L001`)**: Paragraph `(2)` directs deposit of *"any amounts collected pursuant to this section that are not credited to U.S. Citizenship and Immigration Services pursuant to **subparagraph (A)**."* Paragraph `(2)` has no subparagraph `(A)` — the intended referent is `paragraph (1)(A)`.
  - **`§ 100011(c)(2)` (`L001`)**: Identical copy-pasted dangling reference (`subparagraph (A)` instead of `paragraph (1)(A)`).
  - **`§ 100012(c)(2)` (`L001`)**: Identical copy-pasted dangling reference (`subparagraph (A)` instead of `paragraph (1)(A)`).
- **Public Law 119-60 (FY2026 National Defense Authorization Act, 139 Stat. 1738, 14 U.S.C. § 522 note)**:
  - **`§ 7262(c)(2)` (`L001`)**: Requires a Coast Guard briefing on *"methods recommended under **subparagraph (A)**."* Section 7262 contains no `subparagraph (A)` anywhere in the entire section (`(a)` has no paragraphs; `(b)` and `(c)` each have only paragraphs `(1)` and `(2)`).
- **`PLAW-119publ37.xml`, `PLAW-119publ75.xml`, `PLAW-119publ101.xml`**: 0 findings.

### 4. Live 2026 Code of Federal Regulations (Title 16 CFR — Commercial Practices) — 12/12 Findings Verified, 0 False Positives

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

### 5. Live 2026 Code of Federal Regulations (Title 29 CFR — Labor)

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

### 6. Standalone 119th Congress Bills (GPO Bill DTD) — 6/6 Findings Verified, 0 False Positives Across 25 Bills

- **`BILLS-119hr1eh.xml`** (Engrossed in House): `§ 30021(c)(1)` (`L008`) — `"section 455 the Higher Education Act"` (missing `of`; fixed before enrollment in `BILLS-119hr1enr.xml`).
- **`BILLS-119hr1enr.xml`** (Enrolled Bill): `§ 100010(c)(2)`, `§ 100011(c)(2)`, `§ 100012(c)(2)` (`L001`) — the exact three dangling `subparagraph (A)` references carried into Pub. L. 119-21.
- **`BILLS-119hr930ih.xml`** (Introduced in House): `§ 3(a)(1)` (`L008`) — `"Section 226 the Social Security Act"` (plus all 9 structural defects when linted with `--bill` against full `usc42.xml` + `usc45.xml`).
- **`BILLS-119hr1897ih.xml`** (Introduced in House): `§ 2(b)` (`L008`) — `"Section 3(2) Endangered Species Act"` (missing `of the`).

## Reproducing Locally

Download any official XML file from [OLRC U.S. Code Downloads](https://uscode.house.gov/download.html) or [GovInfo Bulk Data](https://www.govinfo.gov/bulkdata) (`ECFR`, `PLAW`, `BILLS`, or `USLM`) and run:

```bash
juris lint usc26.xml
juris lint usc42.xml usc45.xml --bill BILLS-119hr930ih.xml
juris lint usc26.xml --bill BILLS-119hr185ih.xml
juris lint PLAW-119publ21.xml
juris lint ECFR-title16.xml
juris ingest PLAW-119publ21.xml --section 100010 -o /tmp/sec100010.law.md && juris check /tmp/sec100010.law.md
```
