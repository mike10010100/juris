# How `juris` Fits Into the Legal System: Jurisprudence, Constitutional Boundaries & Verification Scope

The most common objection to formal methods in law is straightforward: **"Law is not a programming language—what matters is how judges, juries, and agencies interpret text in real disputes."**

That objection is right about a large share of law, and `juris` is designed around accepting it rather than denying it. This document explains where formal verification and LLM-assisted tooling genuinely fit inside the U.S. legal system, where they do not, and how the architecture respects constitutional separation of powers.

---

## 1. The Core Premise (and Explicit Non-Goals)

`juris` does **not** claim that all law can be reduced to deductive axioms or that a theorem prover can replace courts, juries, or legislatures.

Consider **`35 U.S.C. § 101`** (patent subject-matter eligibility). Its entire statutory text is 36 words:

> *"Whoever invents or discovers any new and useful process, machine, manufacture, or composition of matter, or any new and useful improvement thereof, may obtain a patent therefor, subject to the conditions and requirements of this title."*

Words like `"software"`, `"abstract idea"`, and `"inventive concept"` appear nowhere in § 101. In practice, software patentability is governed by decades of judge-made exceptions (*Gottschalk v. Benson*, 409 U.S. 63 (1972); *Mayo Collaborative Services v. Prometheus Laboratories, Inc.*, 566 U.S. 66 (2012); *Alice Corp. Pty. Ltd. v. CLS Bank International*, 573 U.S. 208 (2014)) and fact-intensive balancing. Running raw § 101 text through `juris` (or any formal verifier) tells you almost nothing about whether a software claim is patentable—even with `holding` and `discretionary` blocks, the model would collapse into opaque human-judgment holes. Open-ended common-law doctrines (negligence, Fourth Amendment reasonableness, equitable fiduciary remedies) and factual/credibility disputes are **explicit non-goals**.

Instead, `juris` targets **two concrete jobs that operate on existing law today**:

1. **Mechanical Legislative & Regulatory Drafting Lint (`juris lint`, `juris index`, `juris watch`):** Checking Congress.gov Bill XML, OLRC U.S. Code XML, eCFR XML, Akoma Ntoso, and `.docx` drafts for broken cross-references, repealed targets, designation collisions, and silent cross-reference redirections (`L001`–`L017`). Catching structural drafting bugs in enacted statutory XML does not require law to be a programming language. *(Note: under `1 U.S.C. § 204(a)`, roughly half of U.S. Code titles are non-positive-law prima facie compilations; the underlying Statutes at Large control whenever they conflict with OLRC XML.)*
2. **Post-Classification QA & Compilation for Rule-Heavy Statutory Machinery (`juris verify`, `juris hunt`, `juris serve`, `juris compile`):** Tax brackets and credits, SNAP and SSDI benefit worksheets, wage-and-hour overtime formulas, municipal by-right permitting envelopes, and structured regulatory compliance checks like TTB alcohol labeling (`27 C.F.R. Parts 7 & 16`). Agencies, taxpayers, and compliance teams *already* translate these arithmetic-heavy tails into software—usually informally, with silent bugs and stale tables. This is the same high-frequency rule domain pioneered in public administration by Inria's **Catala** and **Mlang** projects for French tax and social-benefit calculations.

---

## 2. Jurisprudence: Upstream Classification, Open Texture, Rules vs. Standards & Loopholes

Why can't drafters simply write tighter definitions until every legal dispute becomes pure math? Legal theory and practice identify four hard boundaries—some of which better tooling genuinely shrinks, and others of which remain irreducible:

### 2.1 The Upstream Classification Boundary
Even in arithmetic-heavy domains like SNAP or alcohol labeling, **a huge share of the legal work happens upstream of `juris`**: deciding who belongs to a SNAP household (`7 C.F.R. § 273.1`), what counts as excluded income (`7 U.S.C. § 2014(d)`), or whether a beer label's brand name is visually legible and non-misleading (`27 C.F.R. §§ 7.52, 7.64`).
- `juris` verifies and executes **post-classification** rules over typed inputs supplied by qualified reviewers, lab measurements, or structured intake forms.
- Formal proofs (`Z3` / `Lean 4`) certify internal consistency of the **encoded model**—never that the model faithfully captures every nuance of the English statute, nor that upstream inputs were classified correctly.

### 2.2 Avoidable Vagueness vs. Irreducible Open Texture & Purposive Context
- **Avoidable vagueness:** Legislatures routinely produce accidental defects through rushed omnibus amendments, unreconciled cross-references, and unverified numeric formulas—or leave operational details fuzzy for political coalition reasons. On high-volume technical regimes, structural linting and SMT checking (`juris lint`, `juris hunt`, `juris exposure`) catch accidental cliffs and broken references before enactment.
- **Irreducible open texture & purposive context:** As H.L.A. Hart (*The Concept of Law*, 1961) and Lon L. Fuller (*Positivism and Fidelity to Law—A Reply to Professor Hart*, 71 Harv. L. Rev. 630, 663 (1958)) demonstrated with the *"no vehicles in the park"* debate, legal categories resist closed global enumerations in two distinct ways:
  1. **Unforeseen reality:** A 1955 ordinance defining `enum Vehicle { Car, Truck, Motorcycle, Bus }` could not anticipate Class 3 e-bikes or autonomous sidewalk delivery robots.
  2. **Purposive context (Fuller's actual counterexample):** Fuller pointed to a working **WWII military truck mounted on a pedestal as a park war memorial**. `Truck` is *already* inside `enum Vehicle`, yet banning a war memorial (or an ambulance responding to a heart attack) defeats the ordinance's purpose. Legal categories are relational and context-dependent, not universal cross-statutory sum types.

In `juris`, explicit typing helps where statutory categories *are* enumerated (`E0126` exhaustive `match` flags downstream rules when drafters explicitly add a new statutory category), while **`discretionary(...)` blocks (`! Discretionary<Adjudicator>`)** mark modeled pockets of subjective judgment so automated execution visibly halts (`NeedsAdjudication`) and names the human decision-maker.

### 2.3 Rules vs. Standards and Democratic Sign-Off Cost
In *Rules Versus Standards: An Economic Analysis*, 42 Duke L.J. 557 (1992), Louis Kaplow modeled the tradeoff between ex-ante **rules** (expensive to draft, cheap to apply repeatedly) and ex-post **standards** (cheap to draft, costlier per dispute). Anthony J. Casey & Anthony Niblett (*The Death of Rules and Standards*, 92 Ind. L.J. 1401 (2017)) argued that falling computational and drafting costs shift that frontier toward granular rules.

LLMs paired with formal verifiers genuinely reduce the **drafting, cross-checking, and regression-testing cost** of detailed rules—especially in technical regulatory compliance. However, they do **not** eliminate two deeper institutional realities:

1. **Democratic & coalition sign-off cost:** Every edge-case definition embeds a policy value judgment, and legislatures frequently leave statutory text ambiguous *deliberately* to assemble a voting coalition when factions disagree on edge cases. If an LLM auto-generates 500 edge-case definitions without genuine human scrutiny, rulemaking is silently delegated to model priors. `juris` therefore emphasizes human-auditable outputs (**`juris report`** decision tables, **`juris diff`** behavioral deltas, and **`juris attest`** concrete boundary sign-off sheets) so attorneys and lawmakers audit concrete consequences rather than opaque code.
2. **Future epistemic uncertainty:** Neither humans nor LLMs can exhaustively enumerate technologies or financial instruments that have not yet been invented.

### 2.4 In-Model Loophole Fuzzing vs. Off-Model Adversarial Gaming
Regulated actors respond strategically to closed rules (Goodhart's Law), splitting loopholes into two classes:

- **In-model loopholes** arise among variables already represented in a model's schema—accidental `> 100%` marginal tax cliffs, entity/income-splitting arbitrage (`f(a + b) != f(a) + f(b)`), dead branches, or date inversions (like H.R. 930's 2029 waiting-period bug). **`juris hunt`** and **`juris optimize`** (Z3 SAT / `MaxSMT`) systematically search for these inside the modeled domain.
- **Off-model loopholes** arise when actors construct an economically equivalent transaction *outside* the statute's existing type schema (e.g., synthetic derivatives, prepaid forwards, or novel asset classes omitted from wash-sale definitions). No closed-domain prover can search outside its own schema.

External LLM red-teaming (calling `juris mcp` tools to brainstorm known classes of legal arbitrage against a draft) can complement manual review by surfacing familiar off-model patterns before enactment—while **broad judicial anti-abuse standards** (such as the statutory economic substance doctrine, `26 U.S.C. § 7701(o)`) remain the essential runtime backstop for genuinely novel structures.

### 2.5 Transparency on Technical Verification Limits
`juris` explicitly surfaces the boundaries of its own formal backends rather than over-claiming mathematical omniscience (full matrix in [SPEC.md](SPEC.md#9-backend-soundness-precision--boundedness-matrix)):
- **Lean 4 `axiom`s & non-Lean properties:** Every `discretionary` block exports to Lean 4 as an explicit parameterized `axiom` over the enclosing rule's inputs (auditable via `#print axioms`), marking callers `noncomputable def`—zero `sorry`s means deterministic proofs are complete modulo those explicit human-judgment axioms. Properties verified by Z3/core rather than Lean (`deontic_consistent`, `no_conflicts`, `forbid_retroactive`, non-executable doctrinal splits) are explicitly tagged `-- [JURIS_NON_LEAN_PROPERTY]` and listed in `LeanVerifyReport.non_lean_properties`.
- **Bounded SMT checks:** In Z3, `List<T>` / `Map<K, V>` capacity (default $k = 4$), `fixpoint` unrolling (default depth $4$), and `deontic_consistent` step horizons ($K \ge 6$) are finitely bounded and reported explicitly as bounded caveats unless proved unbounded via Lean 4 induction.
- **`juris sync` & compiled SDK scope:** Provision-hash pinning detects verbatim XML text edits to bound statutory/regulatory sections. It does **not** detect annual administrative COLA adjustments that occur outside the XML (e.g., USDA FNS Oct. 1 SNAP tables, which must use closed-inclusive bitemporal `effective` expiration bounds such as `2025-10-01..2026-09-30` and explicit `event_date`s at runtime), judicial invalidations, sub-regulatory guidance changes, or prose-to-model translation bugs. Generated Python/TypeScript/Rust SDKs (`juris compile`) are static point-in-time snapshots and do not enforce bitemporal `effective`/`enacted` date windows at runtime.
- **Structural models vs. legal remedies:** `juris cascade --vacate` computes structural reachability over declared `delegated_by` edges (not judicial severability, party-limited remedies, or remand without vacatur under *Allied-Signal v. NRC*), and `Proven<T, S>` tracks static minimum-certification provenance tags (not holistic factfinder probability weighing).

---

## 3. The Judge-in-the-Loop Codification Architecture

Rather than replacing courts, `juris` fits into a four-part institutional loop where each actor handles the job it is suited for:

```mermaid
flowchart LR
    A["Drafters + LLM Review\n(Prose, off-model arbitrage checks,\neCFR/USLM pinning via juris sync)"]
    B["juris Verification & QA\n(Z3 hunt/verify, Lean 4 proofs,\nE0126 exhaustive match, juris attest)"]
    C["Post-Classification Execution\n(juris serve / SDKs: deterministic\nworksheets, citations, /recourse)"]
    D["Courts & Agencies\n(Resolve factual disputes, novel\ncases, discretionary & legal limits)"]

    A --> B
    B -->|"Enacted by legislature\nor promulgated via APA"| C
    C -->|"NeedsAdjudication or\nlive legal challenge"| D
    D -->|"Decided holding /\nstatutory-gap signal"| A
```

Note the realistic institutional constraint: even when courts flag a statutory gap and formal tooling (`E0126` exhaustive `match` + `juris diff`) makes the downstream amendment impact crystal clear, legislatures still frequently decline to codify updates due to political gridlock or competing priorities. Formal tooling lowers mechanical friction; it does not manufacture political consensus.

---

## 4. Constitutional Boundaries (U.S. System)

Used as advisory drafting, verification, and transparent software-QA tooling, this architecture stays inside U.S. constitutional boundaries—provided four hard lines are never crossed:

1. **Article I, § 7 — Bicameralism and Presentment (*INS v. Chadha*, 462 U.S. 919 (1983)):**
   Federal statutes become law only through passage by both chambers of Congress and presentment to the President. Neither a court ruling nor an LLM-generated patch may ever *auto-amend* enacted statutory code. Proposed schema updates or redlines remain strictly advisory until formally enacted by the legislature (or validly promulgated by an agency).
2. **Article III — Cases or Controversies & Ban on Advisory Opinions (*Hayburn's Case*, 2 U.S. (2 Dall.) 409 (1792); *Muskrat v. United States*, 219 U.S. 346 (1911)):**
   Federal courts cannot act as a pre-enactment code-review board for Congress. They *can*—and routinely do—highlight statutory ambiguities or drafting omissions when deciding live disputes (e.g., *Ledbetter v. Goodyear Tire & Rubber Co.*, 550 U.S. 618 (2007), followed by the Lilly Ledbetter Fair Pay Act of 2009, Pub. L. 111-2). `juris` consumes *decided* holdings (`holding`) and post-adjudication proposals without asking courts for advisory opinions.
3. **Administrative Procedure Act (`5 U.S.C. § 553`), Post-*Loper Bright* Review & Procedural Due Process (*Mathews v. Eldridge*, 424 U.S. 319 (1976)):**
   Agencies deploying compiled decision engines must ground binding criteria in validly promulgated regulations—never allowing an unreviewed LLM to silently alter binding eligibility rules or grant authoritative legal clearance at runtime (any LLM risk check must remain strictly advisory). Under *Loper Bright Enterprises v. Raimondo*, 603 U.S. 369 (2024), courts independently determine statutory meaning without deferring to agency simplifications baked into code. Deterministic proof traces, controlling statutory citations, explicit `NeedsAdjudication` human escalation, and algebraic `/recourse` complement—never replace—evidentiary fair hearings over disputed historical facts and classifications.
4. **External Constitutional & Interpretive Review:**
   Formal proofs certify internal properties of an encoded model. They never immunize a statute from constitutional invalidation (First Amendment, Due Process, Separation of Powers) or external judicial canons of construction.

---

## 5. Division of Labor Summary

| Legal Task | `juris` Primitive | Institutional / Human Owner |
| :--- | :--- | :--- |
| Catching broken citations, repealed targets & amendment collisions in XML / `.docx` | `juris lint`, `juris index`, `juris watch` | Legislative Counsel / Drafting Staff (subject to `1 U.S.C. § 204(a)` Statutes at Large primacy) |
| Detecting accidental numeric cliffs, dead branches & in-model splitting arbitrage | `juris verify`, `juris hunt`, `juris optimize`, Lean 4 | Policy analysts, drafters & attorneys auditing `juris attest` |
| Brainstorming off-model arbitrage patterns & advisory document pre-screening | External LLMs via `juris mcp` (21 tools) | Human attorneys / compliance specialists (advisory only—never legal safe harbor) |
| Auditing XML text drift, bitemporal COLA expiry & competing readings | `juris sync`, `effective` windows, `juris report`, `juris exposure` | Legal counsel & accountable lawmakers / rulemakers |
| Executing post-classification arithmetic rules with citations & algebraic recourse | `juris serve` (`/intake`, `/decide`, `/recourse`), SDKs | Administering agency (under APA § 553, *Loper Bright*, & Due Process) |
| Resolving disputed facts, purposive context, novel cases & constitutional limits | `discretionary` escalation (`NeedsAdjudication`), `holding` | Judges, juries, and agency adjudicators; legislatures for codification |
