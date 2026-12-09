# Real-World Federal XML Stress-Test & Verified Findings

`juris ingest` and `juris lint` were stress-tested against **290 unmodified official U.S. federal legislative and regulatory XML files** (**769.3 MB total**) downloaded directly from OLRC (`uscode.house.gov`, complete Release Point `119-154` across **all 58 U.S. Code XML files**) and GovInfo Bulk Data (USLM 2.0 Public Laws, multi-volume eCFR XML, 25 119th Congress Session 1 bills, and **200 non-enrolled 119th Congress Session 2 advanced bills** — passed House `eh`, passed Senate `es`, committee-reported `rh`/`rs` — simulated via `juris lint --usc-dir ... --bills-dir ...`).

Every specific finding below was verified directly against the verbatim official XML text.

## Throughput Summary (Release Binary, Single Thread)

| Corpus | Files | Total Size | Provisions Indexed | In-Scope Refs Checked | Wall Time | Peak RSS |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| **Complete OLRC U.S. Code (All 53 Active Titles + 5 Appendices; RP `119-154`)** | 58 | 698.02 MB | 772,486 | 85,515 | 11.90 s | 170 MB |
| **200 Active 2026 Session 2 Bills (`eh`/`es`/`rh`/`rs`) vs. Full U.S. Code** | 200 | 8.89 MB | *(lazy-loaded)* | *(579 amends)* | 191.37 s | 1.59 GB |
| 119th Congress Public Laws (USLM 2.0 `<pLaw>`) | 5 | 20.69 MB | 20,261 | 199 | 0.32 s | — |
| Official 2026 eCFR Bulk XML (Titles 16 & 29) | 2 | 35.62 MB | 9,398 | 6,734 | 0.84 s | — |
| 119th Congress Session 1 House Bills (GPO Bill DTD) | 25 | 6.08 MB | 10,362 | 128 | 0.14 s | — |

Peak single-bill lazy-loading throughput (`juris lint --usc-dir usc_all --bill ...`):
- `BILLS-119hr930ih.xml` against all 58 OLRC files (auto-loaded `usc42.xml` + `usc45.xml`, 150,352 provisions): **2.92 s** (507 MB peak RSS)
- `BILLS-119hr185ih.xml` against all 58 OLRC files (auto-loaded all 7 amended titles, 26 collisions): **< 5 s**

## Verified Real-World Defects in Enacted Federal Law, Live Code & Pending Bills

### 1. Complete OLRC U.S. Code (All 58 XML Files, 698.02 MB, Release Point `119-154`)

Running `juris lint --usc-dir usc_all` across all 58 XML files (`usc01.xml`–`usc54.xml` plus `usc05A.xml`, `usc11a.xml`, `usc18a.xml`, `usc28a.xml`, `usc50A.xml`) checked **772,486 provisions** and **85,515 intra-title citations** in **11.90 s** (170 MB peak RSS), surfacing **1,526 findings** across 42 files (`L001`: 698, `L002`: 581, `L004`: 244, `L008`: 3; 0 panics).

Top 12 titles by findings:

| Title | File | Provisions | Refs Checked | Total Findings | Breakdown (`L001` / `L002` / `L004`) |
| --- | --- | ---: | ---: | ---: | --- |
| Title 42 — Public Health & Welfare | `usc42.xml` | 147,965 | 22,628 | 279 | `148` / `88` / `43` |
| Title 16 — Conservation | `usc16.xml` | 41,185 | 4,559 | 246 | `60` / `177` / `9` |
| Title 25 — Indians | `usc25.xml` | 13,203 | 1,315 | 99 | `12` / `83` / `4` |
| Title 7 — Agriculture | `usc07.xml` | 37,394 | 4,206 | 97 | `36` / `51` / `10` |
| Title 15 — Commerce & Trade | `usc15.xml` | 42,466 | 5,362 | 93 | `46` / `13` / `34` |
| Title 21 — Food & Drugs | `usc21.xml` | 17,614 | 3,080 | 87 | `79` / `0` / `8` |
| Title 12 — Banks & Banking | `usc12.xml` | 29,786 | 4,257 | 63 | `21` / `27` / `15` |
| Title 22 — Foreign Relations | `usc22.xml` | 31,759 | 3,243 | 50 | `27` / `12` / `11` |
| Title 10 — Armed Forces | `usc10.xml` | 44,891 | 3,985 | 42 | `28` / `6` / `8` |
| Title 20 — Education | `usc20.xml` | 30,144 | 3,837 | 39 | `32` / `6` / `1` |
| Title 19 — Customs Duties | `usc19.xml` | 14,679 | 2,470 | 37 | `17` / `14` / `6` |
| Title 29 — Labor | `usc29.xml` | 15,964 | 2,946 | 31 | `19` / `8` / `4` |

Selected primary-source-verified defects in live codified federal law:
- **Title 18 (`18 U.S.C.`, Federal Criminal Code) — 3/3 `L008` Enacted Drafting Typos (0 False Positives Across All 772,486 Provisions)**:
  - **`18 U.S.C. § 2421A(a)`**: Verbatim enacted text reads *"as such term is defined in defined in [So in original.] **section 230(f) the Communications Act** of 1934"* (both duplicated `"defined in"` and missing `"of"`).
  - **`18 U.S.C. § 2421A(b)`**: Identical copy-pasted missing `"of"` in *"section 230(f) the Communications Act of 1934"*.
  - **`18 U.S.C. § 3632(d)(4)(D)(lxvii)`**: Verbatim enacted text reads *"paragraph (1)(H) or (2)(H) of **section 1010(b) the Controlled Substances Import and Export Act** (21 U.S.C. 960(b))"* (missing `"of"`).
- **Title 26 (`26 U.S.C.`, Internal Revenue Code — 55.91 MB, 58,376 provisions, 19 findings)**:
  - **12/12 genuine duplicate sibling designations (`L004`)**: `26 U.S.C. § 1202(b)` (OLRC footnote verbatim: *"So in original. There are two pars. (4)."*), `§ 45X(d)(4)`, `§ 45Y(b)(1)(E)`, `§ 1563(f)(2)`, `§ 6011(e)(6)`, `§ 6055(c)(3)`, `§ 6056(c)(3)`, `§ 6225(c)(2)(F)`, `§ 7508A(f)`, `§ 7701(p)(1)` & `(2)`, and `§ 9816(a)(1)(C)(iv)`.
  - **`26 U.S.C. § 6110(j)(2)` (`L001`)**: Verbatim enacted text reads *"under the provisions of paragraph (1)(A) ... or in any suit brought under **subparagraph (1)(B)**"* (wrong level word; should be `paragraph (1)(B)`).
  - *Methodological caveat*: The other 6 `L001` findings in `usc26.xml` (`§ 108(b)(3)(B)`, `§ 1402(g)(2)(A)`/`(B)`, and `§ 851(c)(1)`) are context-carried abbreviated references where Congress omitted `"of paragraph (2)"` / `"of paragraph (1)"` / `"of subsection (b)(4)"` rather than links to deleted provisions. Similarly, some `L001` counts in `usc21.xml` reflect the 1938 FDCA's non-standard convention of calling numbered paragraphs `"subparagraphs"`.
- **Title 8 (`8 U.S.C. § 1182`, `L004`)**: Enacted with two sibling subsections `(t)` (OLRC footnote verbatim: *"So in original. Two subsecs. (t) have been enacted."*).
- **Title 20 (`20 U.S.C. § 6311(a)(1)(B)`, `L002`; `§ 10005(c)(2)`, `L001`)**:
  - `§ 6311(a)(1)(B)` cites `20 U.S.C. 701 et seq.` (an omitted Education section) for the Rehabilitation Act of 1973; OLRC footnote verbatim: *"So in original. Probably should be '(29 U.S.C. 701 et seq.),'."*
  - `§ 10005(c)(2)` retains stale citations to pre-ESSA `20 U.S.C. § 6311(b)(2)(C)(v)(II)` and `(vi)`.
- **Title 45 (`45 U.S.C. § 231a(a)(4)`, `L001`)**: Cites non-existent `section 231b(f)(3) of this title` (`45 U.S.C. § 231b(f)` has only `(1)` and `(2)`).

### 2. 200 Active 2026 Session 2 Bills (`eh`/`es`/`rh`/`rs`, Non-Enrolled) vs. Complete U.S. Code — 6/6 Verified Findings, 0 False Positives

Sweeping **200 non-enrolled 119th Congress Session 2 bills** (excluding every bill number with an enrolled `enr` file) via `juris lint --usc-dir usc_all --bills-dir active_bills` applied **579 structural amendments** in **191.37 s** (1.59 GB peak RSS). **196/200 bills passed cleanly**; all **6 findings across 4 House-passed bills** were verified verbatim:

1. **`BILLS-119hr9086eh.xml`** (*Foreign Service Modernization Act*, **Passed House Sept. 16, 2026**) — **2 Live Defects (`L010` + `L004`)**:
   - **`L010` (Silent Cross-Reference Redirection — `22 U.S.C. § 4341(4)` → `§ 3902(3)`)**: Section 101 redesignates `22 U.S.C. § 3902(3)`–`(12)` (`"chief of mission"` at `(3)`) as `(4)`–`(13)` and inserts a new `(3)` defining `"appropriate congressional committees"`. H.R. 9086 contains no conforming update to `22 U.S.C. § 4341(4)` (Foreign Missions Act), which reads *"The term 'chief of mission' has the meaning given such term by section 3902(3) of this title"* — silently redefining `"chief of mission"` as `"appropriate congressional committees"`.
   - **`L004` (Duplicate Subsection Designation — `22 U.S.C. § 4024(d)`)**: Section 606 adds subsection `(d)` (*Contracting officer's representative and agreement officer's representative training*) to `22 U.S.C. § 4024`, which already contains live subsection `(d)` (*Training and certification for employees performing consular functions*).
2. **`BILLS-119hr7726eh.xml`** (*Stop Child Care Scams Act of 2026*, **Passed House June 3, 2026**) — **1 Live Defect (`L010`)**:
   - **`L010` (Silent Cross-Reference Redirection — `42 U.S.C. § 1760(r)` → `§ 1766(d)(5)(E)`)**: Redesignates `42 U.S.C. § 1766(d)(5)(E)` (*List of disqualified institutions and individuals*) as `(F)` and inserts a new `(E)` (*Termination due to fraud*) without updating `42 U.S.C. § 1760(r)`, which bars participation by any institution *"on a list of disqualified institutions and individuals under section 1761 of this title or section 1766(d)(5)(E) of this title"*.
3. **`BILLS-119hr2406eh.xml`** (*NOAA Sexual Harassment and Assault Prevention Improvements Act of 2025*, **Passed House Sept. 14, 2026**) — **1 Live Defect (`L004`)**:
   - **`L004` (Duplicate Paragraph Designation — `33 U.S.C. § 3071(a)(27)`)**: Redesignates `33 U.S.C. § 3071(a)(26)` as `(27)` and inserts `(26)`, colliding with existing `33 U.S.C. § 3071(a)(27)` enacted in December 2022 (`Pub. L. 117-263`).
4. **`BILLS-119hr1011eh.xml`** (*Emergency Conservation Program Improvement Act of 2025*, **Passed House April 14, 2026**) — **2 Superseded-Law Collisions (`L004` x2)**:
   - Adds `16 U.S.C. § 2201(c)` and redesignates `16 U.S.C. § 2206(e)` as `(f)` — both already exist in Release Point `119-154`. *Timeline verification*: OLRC Editorial Notes show companion language was enacted as `Pub. L. 119-102` in 2026, superseding House-passed H.R. 1011 so that enacting H.R. 1011 against current law would now create duplicate `§ 2201(c)` and `§ 2206(f)`.

### 3. Selected Session 1 Pending Bills Simulated Against Complete U.S. Code (`--usc-dir usc_all`)

- **`BILLS-119hr930ih.xml`** (*Stop the Wait Act of 2025*): **2.92 s** (auto-loaded `usc42.xml` + `usc45.xml`, 150,352 provisions), applied 11 amendments, reported **exact 9/9 defects (0 false positives)**: `L001` (x2 in `42 U.S.C. § 423(a)(2)`), `L004` (`§ 1395p(o)`), `L005` (`§ 1395c(4)`), `L006` (`§ 1395c` paragraph `(2)`), `L007` (`§ 423(c)` `"matter following subparagraph (C)"`), `L008` (`"Section 226 the Social Security Act"`), `L010` (`45 U.S.C. § 231b(f)(2)` → `42 U.S.C. § 423(c)(2)`), and `L011` (calendar year 2029 phase-down vs. retroactive repeal overlap).
- **`BILLS-119hr185ih.xml`** (*Responsible Legislating Act*, introduced Jan. 2025): auto-loaded all referenced titles and caught **26/26 verified `L004` designation collisions across 7 U.S. Code titles (0 false positives)**:
  - **Title 26 (`16` collisions)**: `§ 45E(e)(4)`, `§ 403(b)(15)`/`(16)`, `§ 401(m)(4)(A)(iii)`, `§ 414(aa)`/`(bb)`/`(cc)`/`(b)(2)`, `§ 401(a)(9)(J)`, `§ 408(d)(8)(F)`, `§ 6501(l)(4)`, `§ 416(c)(2)(C)`, `§ 401(k)(14)(C)`, `§ 72(t)(2)(I)`, `§ 401(b)(3)`, and `§ 402A(a)(3)`.
  - **Title 29 (`4` collisions)**: `§ 1025(a)(2)(E)`, `§ 1052(c)`, `§ 1056(h)`, `§ 1108(b)(21)`.
  - **Titles 6, 12, 15, 22, 50 (`6` collisions)**: `6 U.S.C. § 609(f)(2)` & `(g)`, `12 U.S.C. § 1761b(b)`, `15 U.S.C. § 657b(h)`, `22 U.S.C. § 4046(a)(6)(D)`, and `50 U.S.C. § 2152(d)`.
- **`BILLS-119hr1897ih.xml`** (*ESA Amendments Act of 2025*): applied 23 amendments cleanly against `usc16.xml`, catching **1/1 genuine `L008` typo**: `"Section 3(2) Endangered Species Act"` (missing `of the`).
- *Already-enacted bill caveat*: Bills enacted prior to OLRC Release Point `119-154` (`H.R. 1` → Pub. L. 119-21, `H.R. 29` → Pub. L. 119-1, `H.R. 1968` → Pub. L. 119-4) naturally trigger `L004` if re-applied against a Release Point that already incorporates them.

### 4. Enacted 119th Congress Public Laws (USLM 2.0) — 4/4 Findings Verified, 0 False Positives

- **Public Law 119-21 (One Big Beautiful Bill Act, 139 Stat. 372–373, codified at 8 U.S.C. §§ 1809–1811)**:
  - **`§ 100010(c)(2)`, `§ 100011(c)(2)`, `§ 100012(c)(2)` (`L001`)**: Paragraph `(2)` directs deposit of amounts *"not credited to U.S. Citizenship and Immigration Services pursuant to **subparagraph (A)**."* Paragraph `(2)` has no subparagraph `(A)` — the intended referent is `paragraph (1)(A)`.
- **Public Law 119-60 (FY2026 NDAA, 139 Stat. 1738, 14 U.S.C. § 522 note)**:
  - **`§ 7262(c)(2)` (`L001`)**: Requires a Coast Guard briefing on *"methods recommended under **subparagraph (A)**."* Section 7262 has no `subparagraph (A)` anywhere in the section.
- **`PLAW-119publ37.xml`, `PLAW-119publ75.xml`, `PLAW-119publ101.xml`**: 0 findings.

### 5. Live 2026 Code of Federal Regulations (Title 16 CFR — Commercial Practices) — 12/12 Findings Verified, 0 False Positives

- **Transposed / Typographical Broken Citations (`L001`)**:
  - **`16 CFR § 1304.5(b)`**: cites non-existent `§ 1034.3 (d), (e), (f)` instead of `§ 1304.3`.
  - **`16 CFR § 1616.4`**: cites non-existent `§ 1613.3(b)(2)` instead of `§ 1616.3(b)(2)`.
  - **`16 CFR § 1511.8`**: cites non-existent `§ 500.46`.
- **Stale Citations (`L001`)**: `§ 1012.2` → `§ 1012.8`, `§ 1211.2` → `§ 1211.32`, `§ 309.1` → `§ 309.22`, `§ 4.9` → `§ 1.32`, `§ 501.3` → `§ 500.15a`.
- **Citation to `[Reserved]` Section (`L002`)**: `16 CFR § 1115.13` → `§ 1115.9` (`[Reserved]`).
- **Drafting Typos (`L008`)**: `16 CFR § 1500.20` (`"section 24(c)of the"`), `§ 1610.39` (`"Section 11(c)of the"`), `§ 1610.40` (`"section 8 the Act."`).

### 6. Live 2026 Code of Federal Regulations (Title 29 CFR — Labor)

- **Live OSHA Citation Typo (`L001`)**: **`29 CFR § 1910.1052`** (Methylene Chloride Standard) cites non-existent **`§ 1910.13`** `(b) through (m)` instead of OSHA's Respiratory Protection standard `29 CFR § 1910.134`.
- **11 In-Force Citations to `[Reserved]` Sections (`L002`)**: `§ 553.211` & `§ 553.24` → `§ 553.215`, `§ 779.321` → `§ 779.320`, `§ 779.337`/`§ 779.354`/`§ 779.369` → `§ 779.317`, `§ 94.300` → `§ 94.301`, `§ 1472.300` → `§ 1472.301`, `§ 1910.6` → `§ 1910.108`, `§ 1928.21` → `§ 1910.501`, `§ 1960.38` → `§ 1960.74`.

## Reproducing Locally

Download `xml_uscAll@<release-point>.zip` from [OLRC U.S. Code Downloads](https://uscode.house.gov/download.html) and bill/law/eCFR XMLs from [GovInfo Bulk Data](https://www.govinfo.gov/bulkdata), then run:

```bash
# Sweep the entire 58-file U.S. Code (~10–12 s, ~170 MB RSS)
juris lint --usc-dir ./usc_all --report-md usc_audit.md

# Lint a single bill with automatic lazy title loading
juris lint --usc-dir ./usc_all --bill BILLS-119hr9086eh.xml
juris lint --usc-dir ./usc_all --bill BILLS-119hr930ih.xml --verify-lean

# Batch-lint a directory of pending bills against the full U.S. Code
juris lint --usc-dir ./usc_all --bills-dir ./active_bills --report-md active_bills_audit.md --json
```
