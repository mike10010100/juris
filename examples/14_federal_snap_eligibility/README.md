# Showcase 14: 2026 Federal SNAP Eligibility Crucible (`7 U.S.C. §§ 2014, 2017`)

End-to-end flagship civic/policy deployment proving the closed-loop **XML → Formalized `.law.md` → Z3/Lean4 Verification → Attorney Attestation → Contestable API & SDKs** pipeline on authentic FY 2026 Federal SNAP eligibility and allotment rules (48 contiguous States & D.C.).

## Closed-Loop Statute Formalization Workflow

1. **Ingest & Hash-Pin Official Title 7 U.S. Code XML:**
   ```bash
   juris ingest usc07.xml --section 2014 --domain PublicBenefits
   juris sync examples/14_federal_snap_eligibility/snap_2026_eligibility.law.md --corpus usc07.xml
   ```
   Every statutory rule (10/10 OLRC-bound rules) in `snap_2026_eligibility.law.md` carries exact `#[usc("/us/usc/t7/...")]` and 64-bit FNV-1a `#[provision_hash("...")]` pins so Congress amending `7 U.S.C. § 2014` or `§ 2017` triggers an immediate CI drift alert (`TextDrifted` / `BillImpacted`).

2. **Formal Proofs (6/6 Z3 SMT + Zero-`sorry` Lean 4.36 Kernel) & Automated Cliff Hunting:**
   ```bash
   juris test examples/14_federal_snap_eligibility/snap_2026_eligibility.law.md
   juris verify examples/14_federal_snap_eligibility/snap_2026_eligibility.law.md
   juris export examples/14_federal_snap_eligibility/snap_2026_eligibility.law.md --target lean4 --verify
   juris hunt examples/14_federal_snap_eligibility/snap_2026_eligibility.law.md --rule snap_monthly_allotment --max-domain 10000
   ```
   `juris hunt` automatically discovers the real **130% FPL gross-income benefit cliff** (`$1,696 → $1,697` for a 1-person non-elderly household) without hand-written queries.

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

## Scope Notice
Models core federal 48-State/D.C. FY 2026 SNAP financial eligibility and benefit math (`7 U.S.C. §§ 2014, 2017`) plus `7 C.F.R. § 273.7(i)` voluntary-quit good-cause discretion. State-specific Broad-Based Categorical Eligibility (BBCE) waivers, Alaska/Hawaii/Guam/USVI tables, ABAWD time limits, and citizenship/student exemptions are intentionally out of scope of this standalone showcase.
