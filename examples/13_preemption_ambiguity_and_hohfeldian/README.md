# Showcase 13: 3D Preemption, Statutory Ambiguity Exposure & Hohfeldian Delegation Cascades

This showcase demonstrates three structural modeling primitives in `juris`:

1. **3D Federal Preemption (`floor`, `ceiling`, `field`) + Z3 `preemption_sound`**:
   - **Floor preemption** (`authority Statute(Federal) floor`): FLSA federal total minimum wage floor (`29 U.S.C. §§ 206(a)(1)(C), 203(m)(2)(A)(i)`, `$7.25/hr`), where California's 2026 `$16.90/hr` override (`Cal. Lab. Code § 1182.12`) is **universally proved sound** (`CA(x) >= Federal(x)`) by Z3 and Lean 4.
   - **Ceiling preemption** (`authority Statute(Federal) ceiling`): Federal Cable Franchise Fee cap (`47 U.S.C. § 542(b)`, `5%` of gross annual cable revenues), where a local `3%` municipal franchise fee ordinance is **universally proved sound** (`Local(x) <= Federal(x)`) by Z3 and Lean 4.
   - **Field preemption** (`authority Statute(Federal) field`): Atomic Energy Act occupying `domain RadiologicalReactorSafety` (`42 U.S.C. § 2021`, statically rejecting lower-authority rules in that domain with `E0304`, while noting *PG&E*, 461 U.S. 190 and *Silkwood*, 464 U.S. 238 preserve state economic moratoriums and tort remedies outside radiological licensing).
2. **First-Class Statutory Ambiguity (`interpretation`) & Z3 `juris exposure`**:
   - Real Fair Debt Collection Practices Act (`15 U.S.C. § 1692k(a)(2)(A)`) statutory-damages cap litigation: per-action (`$1,000` flat cap under *Harper v. Better Business Services, Inc.*, 961 F.2d 1561 (11th Cir. 1992) and *Wright v. Finance Service of Norwalk, Inc.*, 22 F.3d 647 (6th Cir. 1994) (en banc)) vs. the plaintiff per-violation reading (`$1,000 × violations`).
   - `juris exposure` uses Z3 SAT to synthesize an exact divergence witness and Z3 `Optimize` (`MaxSMT`) to quantify the exact cap-exposure delta (**`\$999,000.00`** across `0..=1,000` violations).
3. **Hohfeldian `power` / `immunity` & Structural Delegation Reachability (`juris cascade`)**:
   - Baseline constitutional `immunity` shielding citizens from `WarrantlessSearch` (absent recognized judicial exceptions; any lower-tier `power` attempting `WarrantlessSearch` is rejected statically with `E0306`).
   - Statutory `power` (`CleanAirActDelegation::emissions_rulemaking`, `42 U.S.C. § 7411(d)`) delegating authority to EPA's `40 C.F.R. pt. 60, subpt. Ba` framework, EPA's broad reading, and a federally delegated state § 111(d) SIP (`state_sip_111d_plan`)—while leaving the Challenger's post-*Loper Bright* textualist reading independent of EPA's delegation (though mooted if the target rule `epa_carbon_standard` itself is vacated). `juris cascade --vacate CleanAirActDelegation::emissions_rulemaking` traces structural dependency reachability (distinct from judicial severability or remand-without-vacatur remedies).

## Run It Yourself

```bash
juris check examples/13_preemption_ambiguity_and_hohfeldian/preemption_ambiguity_delegation.law.md
juris verify examples/13_preemption_ambiguity_and_hohfeldian/preemption_ambiguity_delegation.law.md
juris test examples/13_preemption_ambiguity_and_hohfeldian/preemption_ambiguity_delegation.law.md
juris exposure examples/13_preemption_ambiguity_and_hohfeldian/preemption_ambiguity_delegation.law.md
juris cascade examples/13_preemption_ambiguity_and_hohfeldian/preemption_ambiguity_delegation.law.md \
  --vacate CleanAirActDelegation::emissions_rulemaking
```
