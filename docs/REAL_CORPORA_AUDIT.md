# Real-World Federal XML Stress-Test & Verified Findings

`juris ingest` and `juris lint` were stress-tested against **290 unmodified official U.S. federal legislative and regulatory XML files** (**769.3 MB total**) downloaded directly from OLRC (`uscode.house.gov`, complete Release Point `119-154` across **all 58 U.S. Code XML files**) and GovInfo Bulk Data (USLM 2.0 Public Laws, multi-volume eCFR XML, 25 119th Congress Session 1 bills, and **200 non-enrolled 119th Congress Session 2 advanced bills** — passed House `eh`, passed Senate `es`, committee-reported `rh`/`rs` — simulated via `juris lint --usc-dir ... --bills-dir ...`).

Every specific finding below was verified directly against the verbatim official XML text.

## Throughput Summary (Release Binary, Single Thread)

| Corpus | Files | Total Size | Provisions Indexed | In-Scope Refs Checked | Wall Time | Peak RSS |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| **Complete OLRC U.S. Code — Intra-Title (All 58 XMLs; RP `119-154`)** | 58 | 698.02 MB | 772,486 | 85,515 | 11.90 s | 170 MB |
| **Complete OLRC U.S. Code — Cross-Title Two-Pass (`--cross-title`, v1.3)** | 58 | 698.02 MB | 772,497 | 110,000 | 27.06 s | 241 MB |
| **Sharded Structural Index Build (`juris index --sharded`, v1.3)** | 58 | 698.02 MB → 179 MB | 772,497 | 90,032 explicit | 17.86 s | 305 MB |
| **Single-Bill Lint via Sharded Index (`H.R. 9086` → Title 22, v1.3)** | 1 shard | 7.6 MB shard | 31,941 | 2,755 (28 amends) | **0.43 s** | **75 MB** |
| **200 Active 2026 Session 2 Bills (`eh`/`es`/`rh`/`rs`) w/ Act Crosswalk (v1.3)** | 200 | 8.89 MB | *(lazy-loaded)* | *(1,004 amends)* | 313.05 s | 1.45 GB |
| 119th Congress Public Laws (USLM 2.0 `<pLaw>`) | 5 | 20.69 MB | 20,261 | 199 | 0.32 s | — |
| Official 2026 eCFR Bulk XML (Titles 16 & 29) | 2 | 35.62 MB | 9,398 | 6,734 | 0.84 s | — |
| 119th Congress Session 1 House Bills (GPO Bill DTD) | 25 | 6.08 MB | 10,362 | 128 | 0.14 s | — |

Peak single-bill throughput:
- `BILLS-119hr9086eh.xml` via pre-built sharded index (`juris lint --index ... --bill ...`): **0.43 s** (74.9 MB peak RSS, full Ramseyer Before/After diffs on `L004` + `L010`)
- `BILLS-119hr930ih.xml` directly against 58 raw OLRC XMLs (auto-loaded `usc42.xml` + `usc45.xml`, 150,352 provisions): **2.92 s** (507 MB peak RSS)
- `BILLS-119hr185ih.xml` directly against 58 raw OLRC XMLs (auto-loaded all 7 amended titles, 26 collisions): **< 5 s**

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

### 1b. `v1.3.0` Two-Pass Cross-Title U.S. Code Sweep (`--cross-title`) & Surgical `L001` Triage

Running `juris lint --usc-dir usc_all --cross-title` across all 58 OLRC XML files checked **110,000 references** (intra-title + cross-title) in **27.06 s** (240.8 MB peak RSS), reporting **2,190 findings** (`1,733` Errors, `457` Warnings; `L001`: 897, `L002`: 974, `L004`: 316, `L008`: 3):

- **Surgical `L001` intra-title confidence triage**: splits the 698 intra-title `L001` findings into **520 Errors** and **178 Warnings** (explicit sibling context-carried shorthands and pre-1950 FDCA numeric-subparagraph conventions).
- **Cross-title `L002` (393 total: 240 Errors to repealed/omitted targets, 153 Warnings to transferred targets)**:
  - **`2 U.S.C. § 143a` → `22 U.S.C. § 889(a)` & `22 U.S.C. § 1136(9)` (`L002 Error`, verified verbatim)**: Live Library of Congress disbursement statute still cites Foreign Service Act of 1946 sections repealed on Oct. 17, 1980 (`Pub. L. 96–465 § 2205(1)`).
  - **`5 U.S.C. § 3132(a)(1)(B)` → `10 U.S.C. § 1590` (`L002 Error`, verified verbatim)**: Live Senior Executive Service exclusion clause cites `section 1590 of title 10`, repealed on Sept. 23, 1996 (`Pub. L. 104–201 § 1633(a)`).
  - **`2 U.S.C. § 8(b)(7)(A)–(G)` → `42 U.S.C. § 1973` et seq. (`L002 Warning`, verified verbatim)**: Live provision cites Voting Rights Act sections editorially transferred to Title 52 (`52 U.S.C. § 10301` et seq.), appropriately triaged as `Warning`.
  - *Methodological caveat*: A subset of cross-title `L002` hits cite a still-valid statutory *note* to a repealed section where OLRC places the word `"note"` immediately after `</ref>` (e.g., `6 U.S.C. § 393(d)(3)` citing `<ref href="/us/usc/t10/s2304">10 U.S.C. 2304</ref> note`).
- **Cross-title `L001` (199 total) — genuine broken cross-title citations vs. OLRC XML publishing markup bugs**:
  - **`4 U.S.C. § 110(a)` → `26 U.S.C. § 3797` (`L001 Error`, verified verbatim)**: Live Buck Act definition still cites `section 3797 of title 26` (the 1939 Internal Revenue Code definitions section; nonexistent in modern Title 26, now `26 U.S.C. § 7701`).
  - **`6 U.S.C. § 1143(d)(1)` → `49 U.S.C. § 70105(c)` (`L001 Error`, verified verbatim)**: Wrong-title statutory typo in enacted homeland security law—TWIC port-worker redress is codified at **`46 U.S.C. § 70105(c)`**, not Title 49 (corroborated by OLRC editorial footnote `fn002152`).
  - *OLRC XML publishing artifact caveat*: Out of the 199 cross-title `L001` findings, **85** are OLRC USLM auto-linker range truncations where OLRC split digits outside `</ref>` (e.g., `usc02.xml` literally encodes `<ref href="/us/usc/t42/s12112–121">42 U.S.C. 12112–121</ref>14` instead of `12112–12114`), and several more are italicized-letter splits (e.g., `usc07.xml` literally encodes `<ref href="/us/usc/t15/s78">15 U.S.C. 78</ref><i>o</i>(b)` instead of `78o(b)`). These are genuine defects in OLRC's published XML markup rather than defects in enacted statutory text.

### 2. 200 Active 2026 Session 2 Bills (`eh`/`es`/`rh`/`rs`, Non-Enrolled) vs. Complete U.S. Code

In `v1.2.0` (without popular-Act crosswalk resolution), sweeping 200 non-enrolled 119th Congress Session 2 bills applied **579 amendments** and surfaced **6 verified findings across 4 bills**. Enabling `v1.3.0`'s built-in **popular-Act → U.S. Code crosswalk** and **Ramseyer Before/After diffs** increased coverage to **1,004 structural amendments (+73%)** across the same 200 bills (313.05 s, 1.45 GB peak RSS, 14 bills / 23 raw findings) and uncovered a **major additional cross-title `L010` bug in a House-passed Title 5 technical-corrections bill**:

1. **`BILLS-119hr4465eh.xml`** (*To amend chapters 4, 10, and 131 of title 5, United States Code, as necessary to keep those chapters current and to correct related technical errors*, **Passed House Aug. 31, 2026**) — **3 Live `L010` Defects Including Cross-Title Redirection (`5 U.S.C. § 402(a)(1)`, `§ 402(b)(1)`, and `42 U.S.C. § 8262f(a)` → `5 U.S.C. § 401(1)`)**:
   - Section 3(a)(1)(A) redesignates `5 U.S.C. § 401(1)` (*"Establishment"*, listing federal cabinet departments and agencies) through `(5)` as `(2)` through `(6)` and inserts a new paragraph `(1)` defining **`"Appropriate congressional committees"`**.
   - **Verbatim check across the entire 245 KB engrossed bill**: H.R. 4465 contains **zero conforming amendments** to `5 U.S.C. § 402(a)(1)` (*"in each of the establishments listed in section 401(1) of this title, there is established an Office of Inspector General"*), `5 U.S.C. § 402(b)(1)`, or **`42 U.S.C. § 8262f(a)`** (cross-title Energy Policy Act IG audit mandate)—silently redirecting the Inspector General Act's core establishment list to `"Appropriate congressional committees"`. (In fact, Section 5(a) of the very same bill strikes `"section 12(2) of the Inspector General Act of 1978"`—meaning *Establishment*—and inserts `"section 401(1) of title 5"`, pointing to the pre-redesignation slot.)
   - *Triage note*: H.R. 4465 also triggered 1 `L004` on `5 U.S.C. § 405(c)(5)`, which is a partial-patch artifact on a full-section `"amended to read as follows"` rewrite rather than a drafting error.
2. **`BILLS-119hr9086eh.xml`** (*Foreign Service Modernization Act*, **Passed House Sept. 16, 2026**) — **2 Live Defects (`L010` + `L004`)**:
   - **`L010` (Silent Cross-Reference Redirection — `22 U.S.C. § 4341(4)` → `§ 3902(3)`)**: Section 101 redesignates `22 U.S.C. § 3902(3)`–`(12)` (`"chief of mission"` at `(3)`) as `(4)`–`(13)` and inserts a new `(3)` defining `"appropriate congressional committees"`. H.R. 9086 contains no conforming update to `22 U.S.C. § 4341(4)` (Foreign Missions Act), which reads *"The term 'chief of mission' has the meaning given such term by section 3902(3) of this title"* — silently redefining `"chief of mission"` as `"appropriate congressional committees"`.
   - **`L004` (Duplicate Subsection Designation — `22 U.S.C. § 4024(d)`)**: Section 606 adds subsection `(d)` (*Contracting officer's representative and agreement officer's representative training*) to `22 U.S.C. § 4024`, which already contains live subsection `(d)` (*Training and certification for employees performing consular functions*).
3. **`BILLS-119hr7726eh.xml`** (*Stop Child Care Scams Act of 2026*, **Passed House June 3, 2026**) — **1 Live Defect (`L010`)**:
   - **`L010` (Silent Cross-Reference Redirection — `42 U.S.C. § 1760(r)` → `§ 1766(d)(5)(E)`)**: Redesignates `42 U.S.C. § 1766(d)(5)(E)` (*List of disqualified institutions and individuals*) as `(F)` and inserts a new `(E)` (*Termination due to fraud*) without updating `42 U.S.C. § 1760(r)`, which bars participation by any institution *"on a list of disqualified institutions and individuals under section 1761 of this title or section 1766(d)(5)(E) of this title"*.
4. **`BILLS-119hr2406eh.xml`** (*NOAA Sexual Harassment and Assault Prevention Improvements Act of 2025*, **Passed House Sept. 14, 2026**) — **1 Live Defect (`L004`)**:
   - **`L004` (Duplicate Paragraph Designation — `33 U.S.C. § 3071(a)(27)`)**: Redesignates `33 U.S.C. § 3071(a)(26)` as `(27)` and inserts `(26)`, colliding with existing `33 U.S.C. § 3071(a)(27)` enacted in December 2022 (`Pub. L. 117-263`).
5. **Honest Triage of Remaining `v1.3.0` 200-Bill Findings (Baseline Drift & Partial-Patch Artifacts)**:
   - **Superseded-law baseline drift (`L004`)**: `H.R. 1011` (`16 U.S.C. § 2201(c)` / `§ 2206(f)`, companion enacted via `Pub. L. 119-102`), `H.R. 3074` (`31 U.S.C. § 5112(bb)`), and `S. 1525` (*Common Cents Act*, `31 U.S.C. § 5112(bb)` / `§ 5111(a)(5)` / `§ 5111(e)`) are immediately distinguishable via their **Ramseyer Before/After headings**, which show identical or near-identical subject matter already codified into our later OLRC Release Point (`"Ceasing Production of One-Cent Coin"` vs. `"Ceasing production of one-cent coin"`).
   - **Partial-patch false positives**: `H.R. 8340` (`L010` on `31 U.S.C. § 902(a)(5)(A)(i)`) *does* include a conforming update to `section 3512(a)(2)` inside a full-subsection strike-and-replace of `§ 902(a)` that the structural patch engine does not yet model; similarly, `H.R. 4465` `§ 405(c)(5)`, `H.R. 6028`/`H.R. 10204` (`5 U.S.C. § 4301(1)`), `H.R. 8463` (`31 U.S.C. § 3351(9)(D)`), `H.R. 6047`, and `S. 874`/`S. 4631` (`10 U.S.C. § 4701(f)`) stem from unmodeled full-subsection replacements or baseline drift. Every reported bill defect should therefore be verified against the Ramseyer diff and raw bill XML before filing.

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
# Build a compact sharded structural index once (~18 s), then lint any bill in < 0.5 s
juris index --usc-dir ./usc_all --output ./usc_index --sharded
juris lint --index ./usc_index --bill BILLS-119hr9086eh.xml
juris lint --index ./usc_index --congress 119/hr/4465/eh

# Sweep the entire 58-file U.S. Code (intra-title ~12 s, or full cross-title two-pass ~27 s)
juris lint --usc-dir ./usc_all --report-md usc_audit.md
juris lint --usc-dir ./usc_all --cross-title --report-md usc_crosstitle_audit.md

# Lint a single bill directly against raw XMLs with automatic lazy title loading
juris lint --usc-dir ./usc_all --bill BILLS-119hr9086eh.xml
juris lint --usc-dir ./usc_all --bill BILLS-119hr930ih.xml --verify-lean

# Batch-lint a directory of pending bills against the full U.S. Code
juris lint --usc-dir ./usc_all --bills-dir ./active_bills --report-md active_bills_audit.md --json
```
