# Showcase 14: FY 2026 Federal SNAP Eligibility Crucible (`7 U.S.C. §§ 2014, 2017`)

End-to-end flagship civic/policy deployment proving the **XML → Formalized `.law.md` → Z3/Lean4 Verification → Attorney Attestation → Contestable API & SDKs** pipeline on official **FY 2026 USDA FNS SNAP COLA parameters** (48 contiguous States & D.C., closed-inclusive `effective 2025-10-01..2026-09-30`: `$209`–`$299` standard deductions, `$744` excess shelter cap, `$198.99` homeless shelter deduction when incurring shelter costs, `$298`–`$1,789` maximum allotments, `$24` 1–2 person minimum allotment, child-support deduction under `§ 2014(e)(4)`, and `200% FPL` BBCE regulatory ceiling under `7 C.F.R. § 273.2(j)(2)(ii)(B)`).

## Closed-Loop Statute Formalization Workflow

1. **Ingest & Hash-Pin Official Title 7 U.S. Code XML (with Bitemporal COLA Expiration):**
   ```bash
   juris ingest usc07.xml --section 2014 --domain PublicBenefits
   juris sync examples/14_federal_snap_eligibility/snap_2026_eligibility.law.md --corpus usc07.xml
   ```
   All 10 statutory formula rules carry `#[usc("/us/usc/t7/...")]` and 64-bit FNV-1a `#[provision_hash("...")]` pins so congressional edits to `7 U.S.C. § 2014` or `§ 2017` trigger immediate CI drift alerts. Because annual FY dollar tables are issued administratively by USDA FNS COLA memos every October 1 without modifying Title 7 XML, every FY 2026 table rule carries an explicit closed-inclusive bitemporal `effective 2025-10-01..2026-09-30` expiration window so `juris eval` / `juris serve` reject FY 2026 tables starting `2026-10-01` when given an explicit `event_date` (compiled SDKs from `juris compile` are static point-in-time snapshots and require external date guards or recompilation on FY rollover).

2. **Formal Proofs (8/8 Z3 SMT + Zero-`sorry` Lean 4 Kernel) & Automated Cliff Hunting:**
   ```bash
   juris test examples/14_federal_snap_eligibility/snap_2026_eligibility.law.md
   juris verify examples/14_federal_snap_eligibility/snap_2026_eligibility.law.md
   juris export examples/14_federal_snap_eligibility/snap_2026_eligibility.law.md --target lean4 --verify
   juris hunt examples/14_federal_snap_eligibility/snap_2026_eligibility.law.md --rule snap_monthly_allotment --max-domain 10000
   ```
   `juris hunt` automatically discovers the maximum global **200% FPL BBCE gross-income benefit cliff** (`$9,025 → $9,026`, `-$1,789` drop for an 8-person household) without hand-written queries, alongside standard `130% FPL` cliffs and splitting sensitivities.

3. **Attorney Sign-Off Worksheet & Plain-English Review Packet:**
   ```bash
   juris report examples/14_federal_snap_eligibility/snap_2026_eligibility.law.md --format html --output snap_brief.html
   juris attest examples/14_federal_snap_eligibility/snap_2026_eligibility.law.md --rule snap_monthly_allotment --format html --output snap_attestation.html
   ```

4. **Deploy as Contestable Adaptive-Intake API (`juris serve`) or Z3-Tested Production SDKs:**
   ```bash
   juris serve examples/14_federal_snap_eligibility/snap_2026_eligibility.law.md --bind 127.0.0.1:8080
   juris compile examples/14_federal_snap_eligibility/snap_2026_eligibility.law.md --target python --package ./sdk/snap-py
   juris compile examples/14_federal_snap_eligibility/snap_2026_eligibility.law.md --target typescript --package ./sdk/snap-ts
   juris compile examples/14_federal_snap_eligibility/snap_2026_eligibility.law.md --target rust --package ./sdk/snap-rs
   ```

## Upstream Classification & Scope Notice
Models post-classification federal 48-State/D.C. FY 2026 SNAP benefit math (`7 U.S.C. §§ 2014, 2017`) plus the head-of-household voluntary-quit sanction election (`7 C.F.R. § 273.7(f)(5), (i)`). Upstream household-composition determinations (`7 C.F.R. § 273.1`), statutory income/asset exclusions (`7 U.S.C. § 2014(d)`—including states opting for the `§ 2014(d)(6)` child-support exclusion rather than the `§ 2014(e)(4)` deduction), state-specific BBCE thresholds below 200% FPL, individual-only vs. household voluntary-quit sanctions (`7 C.F.R. § 273.7(f)(2)` vs. `(f)(5)`), Alaska/Hawaii/Guam/USVI tables, families of 9+, ABAWD time limits (`7 U.S.C. § 2015(o)`), and citizenship/student exemptions remain outside this standalone worksheet model.
