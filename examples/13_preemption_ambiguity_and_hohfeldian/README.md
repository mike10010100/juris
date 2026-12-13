# Showcase 13: 3D Preemption, Statutory Ambiguity Exposure & Hohfeldian Delegation Cascades

This showcase demonstrates the deep legal ontology primitives introduced in `juris v1.5.0`:

1. **3D Federal Preemption (`floor`, `ceiling`, `field`) + Z3 `preemption_sound`**:
   - **Floor preemption** (`authority Statute(Federal) floor`): FLSA federal minimum wage baseline (`$7.25/hr`), where California's `$16.50/hr` override is **universally proved sound** (`CA(x) >= Federal(x)`) by Z3.
   - **Ceiling preemption** (`authority Statute(Federal) ceiling`): federal statutory fee cap (`$500.00`), where a state rule capping fees at `min(amount * 5%, $250.00)` is **universally proved sound** (`State(x) <= Federal(x)`) by Z3.
   - **Field preemption** (`authority Statute(Federal) field`): Atomic Energy Act occupying `domain NuclearSafety` (any state or local rule in `domain NuclearSafety` is statically rejected with `E0304`).
2. **First-Class Statutory Ambiguity (`interpretation`) & Z3 `juris exposure`**:
   - Competing readings of TCPA statutory damages (`47 U.S.C. § 227(b)(3)`): per-call (`$500 × calls`, trebled if willful) vs. per-action (`$500` flat, trebled if willful).
   - `juris exposure` uses Z3 SAT to synthesize an exact divergence witness and Z3 `Optimize` (`MaxSMT`) to quantify the exact worst-case liability delta (**`\$14,998,500.00`** across `0..=10,000` calls).
3. **Hohfeldian `power` / `immunity` & Transitive Delegation Cascades (`juris cascade`)**:
   - Constitutional `immunity` shielding citizens from `WarrantlessSearch` (any lower-tier `power` attempting `WarrantlessSearch` is rejected at compile time with `E0306`).
   - Statutory `power` (`CleanAirActDelegation::emissions_rulemaking`) delegating authority to EPA rules and agency interpretations; `juris cascade --vacate CleanAirActDelegation::emissions_rulemaking` computes the exact multi-hop vacatur blast radius (modeling *Loper Bright* / Major Questions invalidation).

## Run It Yourself

```bash
juris check examples/13_preemption_ambiguity_and_hohfeldian/preemption_ambiguity_delegation.law.md
juris verify examples/13_preemption_ambiguity_and_hohfeldian/preemption_ambiguity_delegation.law.md
juris test examples/13_preemption_ambiguity_and_hohfeldian/preemption_ambiguity_delegation.law.md
juris exposure examples/13_preemption_ambiguity_and_hohfeldian/preemption_ambiguity_delegation.law.md
juris cascade examples/13_preemption_ambiguity_and_hohfeldian/preemption_ambiguity_delegation.law.md \
  --vacate CleanAirActDelegation::emissions_rulemaking
```
