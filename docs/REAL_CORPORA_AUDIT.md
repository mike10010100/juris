# Real-World Federal XML Stress-Test & Verified Findings

`juris ingest` and `juris lint` were stress-tested against **290 unmodified official U.S. federal legislative and regulatory XML files** (**769.3 MB total**) downloaded directly from OLRC (`uscode.house.gov`, complete Release Point `119-154` across **all 58 U.S. Code XML files**) and GovInfo Bulk Data (USLM 2.0 Public Laws, multi-volume eCFR XML, 25 119th Congress Session 1 bills, and **200 non-enrolled 119th Congress Session 2 advanced bills** — passed House `eh`, passed Senate `es`, committee-reported `rh`/`rs` — simulated via `juris lint --usc-dir ... --bills-dir ...`).

Every specific finding below was verified directly against the verbatim official XML text.

## Throughput Summary (Release Binary, Single Thread)

| Corpus | Files | Total Size | Provisions Indexed | In-Scope Refs Checked | Wall Time | Peak RSS |
| --- | ---: | ---: | ---: | ---: | ---: | ---: |
| **Complete OLRC U.S. Code — Intra-Title (All 58 XMLs; RP `119-154`)** | 58 | 698.02 MB | 772,486 | 85,515 | 11.90 s | 170 MB |
| **Complete OLRC U.S. Code — Cross-Title Two-Pass (`--cross-title`)** | 58 | 698.02 MB | 772,497 | 109,182 | 24.83 s | 241 MB |
| **Sharded Structural Index + `backrefs.jidx.json` (`juris index --sharded`)** | 58 | 698.02 MB → 184 MB | 772,497 | 89,214 explicit | 14.38 s | 314 MB |
| **Single-Bill Lint via Sharded Index (`H.R. 9086` → Title 22 + Backrefs)** | 1 shard | 7.6 MB + 5.5 MB | 31,941 | 2,755 (28 amends) | **0.43 s** | **75 MB** |
| **200 Active 2026 Session 2 Bills (`eh`/`es`/`rh`/`rs`) via Sharded Index + Backrefs** | 200 | 8.89 MB | *(indexed shards)* | *(1,059+ amends)* | 165.64 s | 1.32 GB |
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

### 1b. Two-Pass Cross-Title U.S. Code Sweep (`--cross-title`) & Surgical `L001` Triage

Running `juris lint --usc-dir usc_all --cross-title` across all 58 OLRC XML files (with OLRC italic-suffix reassembly, trailing `note` and D.C. Code filtering, and cross-title en-dash/truncated-range resolution) checked **109,182 references** (intra-title + cross-title) in **24.83 s** (240.7 MB peak RSS), reporting **2,040 findings** (`1,584` intra-title + `456` cross-title):

- **Surgical `L001` intra-title confidence triage**: splits intra-title `L001` findings into **516 Errors** and **178 Warnings** (explicit sibling context-carried shorthands and pre-1950 FDCA numeric-subparagraph conventions).
- **Cross-title `L002` (366 total: 220 Errors to repealed/omitted targets, 146 Warnings to transferred targets)**:
  - **`2 U.S.C. § 143a` → `22 U.S.C. § 889(a)` & `22 U.S.C. § 1136(9)` (`L002 Error`, verified verbatim)**: Live Library of Congress disbursement statute still cites Foreign Service Act of 1946 sections repealed on Oct. 17, 1980 (`Pub. L. 96–465 § 2205(1)`).
  - **`5 U.S.C. § 3132(a)(1)(B)` → `10 U.S.C. § 1590` (`L002 Error`, verified verbatim)**: Live Senior Executive Service exclusion clause cites `section 1590 of title 10`, repealed on Sept. 23, 1996 (`Pub. L. 104–201 § 1633(a)`).
  - **`2 U.S.C. § 8(b)(7)(A)–(G)` → `42 U.S.C. § 1973` et seq. (`L002 Warning`, verified verbatim)**: Live provision cites Voting Rights Act sections editorially transferred to Title 52 (`52 U.S.C. § 10301` et seq.), appropriately triaged as `Warning`.
- **Cross-title `L001` (90 total — reduced from 199 after resolving OLRC split italic suffixes like `15 U.S.C. 78<i>o</i>`, D.C. Code mis-links, and en-dash/truncated range hrefs like `42 U.S.C. 12112–121`)**:
  - **`4 U.S.C. § 110(a)` → `26 U.S.C. § 3797` (`L001 Error`, verified verbatim)**: Live Buck Act definition still cites `section 3797 of title 26` (the 1939 Internal Revenue Code definitions section; nonexistent in modern Title 26, now `26 U.S.C. § 7701`).
  - **`6 U.S.C. § 1143(d)(1)` → `49 U.S.C. § 70105(c)` (`L001 Error`, verified verbatim)**: Wrong-title statutory typo in enacted homeland security law—TWIC port-worker redress is codified at **`46 U.S.C. § 70105(c)`**, not Title 49 (corroborated by OLRC editorial footnote `fn002152`).

### 1c. Zero-Hand-Encoding Semantic Lints (`L013`–`L017`, `v2.1+`) & Live 150-Bill Radar (`v2.4.2`)

Extending the 58-title sweep with semantic drafting lints (`L013`–`L017`, 772,497 provisions in **14.07 s**, 177 MB peak RSS) surfaced additional verbatim-verified defects in codified federal law:
- **`L013` Broken Defined-Term Incorporation (26 hits across all 58 titles):** e.g., **`10 U.S.C. § 4872(f)(3)`** cites `§ 4863(m)` for the definition of `"end item"` (when `§ 4863(m)` defines `"specialty metal"`), and **`7 U.S.C. § 1627c(a)(3)`** cites `§ 1632a(a)` for `"family farm"` (absent in `§ 1632a(a)`).
- **`L016` Mixed `; and` / `; or` Boolean Precedence Ambiguity (23 hits across all 58 titles):** e.g., **`5 U.S.C. § 557(c)`** and **`15 U.S.C. § 2821(17)`**.
- **Automated Live 119th Congress Session 2 Radar (`juris watch`, `v2.4.2`, https://mike10010100.github.io/juris/watch/):** Sweeps **150 balanced House + Senate pending bills** (74 House / 76 Senate, excluding enrolled `enr` bills and deduplicating to latest active stage, **2,166 amendments simulated**), flagging **29 errors across 3 active bills**: `H.R. 8800 EH` (FY 2027 NDAA, 15 errors including `L010` on `37 U.S.C. § 502(b)` → `10 U.S.C. § 701(g)`, cross-title `L001` breaks on `15 U.S.C. § 9901` & `26 U.S.C. § 7701`, and `L013` on `10 U.S.C. § 4664(c)(3)`), `H.R. 11270 EH` (2026 Farm Bill, 11 errors including 4 `L010` redirects on `7 U.S.C. § 950bb(b)(3)` `"Rural area"` → `"Reconnect program"`), and `H.R. 9086 EH` (Foreign Service Modernization Act, 3 errors).

### 2. 200 Active 2026 Session 2 Bills (`eh`/`es`/`rh`/`rs`, Non-Enrolled) vs. Complete U.S. Code — 11 Live Defects Across 6 House-Passed Bills (0 Partial-Patch False Positives)

Sweeping all 200 non-enrolled 119th Congress Session 2 bills via the sharded index + full-Code reverse citation table (`juris lint --index ./usc_index --bills-dir ./active_bills`, **165.64 s**, **1,059+ amendments**) eliminated every partial-patch false positive (`H.R. 4465` `§ 405(c)(5)`, `H.R. 6028`/`H.R. 10204`, `H.R. 6047`, `S. 874`/`S. 4631`, and `H.R. 8340` `§ 902(a)(5)(A)(i)`) and uncovered **11 verbatim-verified live drafting defects across 6 House-passed bills**—including **cross-title `L010` redirections inside U.S. Code titles the bills never touched** (via `backrefs.jidx.json`):

1. **`BILLS-119hr4465eh.xml`** (*To amend chapters 4, 10, and 131 of title 5, United States Code, as necessary to keep those chapters current and to correct related technical errors*, **Passed House Aug. 31, 2026**) — **4 Live `L010` Defects Across 3 U.S. Code Titles (`5 U.S.C. § 402(a)(1)`, `5 U.S.C. § 402(b)(1)`, `39 U.S.C. § 1003(b)`, and `42 U.S.C. § 8262f(a)` → `5 U.S.C. § 401(1)`)**:
   - Section 3(a)(1)(A) redesignates `5 U.S.C. § 401(1)` (*"Establishment"*, listing federal cabinet departments and agencies) through `(5)` as `(2)` through `(6)` and inserts a new paragraph `(1)` defining **`"Appropriate congressional committees"`**.
   - **Verbatim check across the entire 245 KB engrossed bill**: H.R. 4465 contains **zero conforming amendments** to `5 U.S.C. § 402(a)(1)` (*"in each of the establishments listed in section 401(1) of this title, there is established an Office of Inspector General"*), `5 U.S.C. § 402(b)(1)`, **`39 U.S.C. § 1003(b)`** (untouched Title 39 Postal Service IG clause caught automatically via `backrefs.jidx.json`!), or **`42 U.S.C. § 8262f(a)`** (cross-title Energy Policy Act IG audit mandate)—silently redirecting all four to `"Appropriate congressional committees"`. (Section 5(a) of the same bill even inserts a new citation to `section 401(1)` for *"Establishment"*.)
2. **`BILLS-119hr9086eh.xml`** (*Foreign Service Modernization Act*, **Passed House Sept. 16, 2026**) — **3 Live Defects Across 2 U.S. Code Titles (`L010` x2 + `L004`)**:
   - **`L010` (Silent Cross-Reference Redirection — `22 U.S.C. § 4341(4)` → `§ 3902(3)`)**: Section 101 redesignates `22 U.S.C. § 3902(3)`–`(12)` (`"chief of mission"` at `(3)`) as `(4)`–`(13)` and inserts a new `(3)` defining `"appropriate congressional committees"`. H.R. 9086 contains no conforming update to `22 U.S.C. § 4341(4)` (Foreign Missions Act).
   - **`L010` (Untouched Cross-Title Redirection — `50 U.S.C. § 3052(c)(2)` → `22 U.S.C. § 3902(3)`)**: Caught automatically via `backrefs.jidx.json` even though H.R. 9086 never mentions Title 50—`50 U.S.C. § 3052(c)(2)` (National Security Act) defines `"chief of mission"` by citing `section 3902(3) of title 22`, silently redefining it as `"appropriate congressional committees"`.
   - **`L004` (Duplicate Subsection Designation — `22 U.S.C. § 4024(d)`)**: Section 606 adds subsection `(d)` (*Contracting officer's representative and agreement officer's representative training*) to `22 U.S.C. § 4024`, which already contains live subsection `(d)` (*Training and certification for employees performing consular functions*).
3. **`BILLS-119hr7726eh.xml`** (*Stop Child Care Scams Act of 2026*, **Passed House June 3, 2026**) — **1 Live Defect (`L010`)**:
   - **`L010` (Silent Cross-Reference Redirection — `42 U.S.C. § 1760(r)` → `§ 1766(d)(5)(E)`)**: Redesignates `42 U.S.C. § 1766(d)(5)(E)` (*List of disqualified institutions and individuals*) as `(F)` and inserts a new `(E)` (*Termination due to fraud*) without updating `42 U.S.C. § 1760(r)`.
4. **`BILLS-119hr8340eh.xml`** (*Taxpayer Funds Oversight and Accountability Act*, **Passed House June 10, 2026**) — **1 Live Defect (`L001`)**:
   - **`L001` (Broken Cross-Reference — `31 U.S.C. § 3521(h)` → `§ 3512(a)(3)(B)(viii)`)**: Moves OMB's financial management plan from `31 U.S.C. § 3512(a)(3)` to `§ 3512(a)(2)` and replaces `§ 3512(a)(3)` with a status report without updating `31 U.S.C. § 3521(h)` (*"the plan required by section 3512(a)(3)(B)(viii) of this title"*).
5. **`BILLS-119hr8463eh.xml`** (*Pre-Payment Fraud Prevention and Treasury Data Access Act*, **Engrossed in House**) — **1 Live Defect (`L004`)**:
   - **`L004` (Duplicate Subparagraph `(D)` Inside Bill's Own `<quoted-block>` — `31 U.S.C. § 3351(9)(D)`)**: Literally contains two consecutive `<subparagraph><enum>(D)</enum>` clauses (`(A)`, `(B)`, `(C)`, `(D)`, `(D)`).
6. **`BILLS-119hr2406eh.xml`** (*NOAA Sexual Harassment and Assault Prevention Improvements Act of 2025*, **Passed House Sept. 14, 2026**) — **1 Live Defect (`L004`)**:
   - **`L004` (Duplicate Paragraph Designation — `33 U.S.C. § 3071(a)(27)`)**: Redesignates `33 U.S.C. § 3071(a)(26)` as `(27)` and inserts `(26)`, colliding with existing `33 U.S.C. § 3071(a)(27)` enacted in December 2022 (`Pub. L. 117-263`).
7. **Already-Enacted Baseline-Drift Collisions (`L004`, Immediately Identifiable via Ramseyer Diff)**:
   - `H.R. 1011` (`16 U.S.C. § 2201(c)` / `§ 2206(f)`, companion enacted via `Pub. L. 119-102`), `H.R. 3074` (`31 U.S.C. § 5112(bb)`), and `S. 1525` (*Common Cents Act*, `31 U.S.C. § 5112(bb)` / `§ 5111(a)(5)` / `§ 5111(e)`) are bills whose companion text was already codified into our later OLRC Release Point—immediately evident from their Ramseyer Before/After headings (`"Ceasing Production of One-Cent Coin"` vs. `"Ceasing production of one-cent coin"`).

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
juris lint --index ./usc_index --congress 119-hr-4465-eh

# Sweep the entire 58-file U.S. Code (intra-title ~12 s, or full cross-title two-pass ~27 s)
juris lint --usc-dir ./usc_all --report-md usc_audit.md
juris lint --usc-dir ./usc_all --cross-title --report-md usc_crosstitle_audit.md

# Lint a single bill directly against raw XMLs with automatic lazy title loading
juris lint --usc-dir ./usc_all --bill BILLS-119hr9086eh.xml
juris lint --usc-dir ./usc_all --bill BILLS-119hr930ih.xml --verify-lean

# Batch-lint a directory of pending bills against the full U.S. Code
juris lint --usc-dir ./usc_all --bills-dir ./active_bills --report-md active_bills_audit.md --json
```
