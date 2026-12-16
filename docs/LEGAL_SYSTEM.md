# How `juris` Fits Into the Legal System: Jurisprudence, Constitutional Boundaries & Verification Scope

The most common objection to formal methods in law is straightforward: **"Law is not a programming language—what matters is how judges, juries, and agencies interpret text in real disputes."**

That objection is right about a large share of law, and `juris` is designed around accepting it rather than denying it. This document explains where formal verification and LLM-assisted tooling genuinely fit inside the U.S. legal system, where they do not, and how the architecture respects constitutional separation of powers.

---

## 1. The Core Premise (and Explicit Non-Goals)

`juris` does **not** claim that all law can be reduced to deductive axioms or that a theorem prover can replace courts, juries, or legislatures.

Consider **`35 U.S.C. § 101`** (patent subject-matter eligibility). Its entire statutory text is 36 words:

> *"Whoever invents or discovers any new and useful process, machine, manufacture, or composition of matter, or any new and useful improvement thereof, may obtain a patent therefor, subject to the conditions and requirements of this title."*

Words like `"software"`, `"abstract idea"`, and `"inventive concept"` appear nowhere in § 101. In practice, software patentability is governed by decades of judge-made exceptions (*Gottschalk v. Benson*, 409 U.S. 63 (1972); *Mayo Collaborative Services v. Prometheus Laboratories, Inc.*, 566 U.S. 66 (2012); *Alice Corp. Pty. Ltd. v. CLS Bank International*, 573 U.S. 208 (2014)) and fact-intensive balancing. Running raw § 101 text through `juris` (or any formal verifier) tells you almost nothing about whether a software claim is patentable—even with `holding` and `discretionary` blocks, the model would collapse into opaque human-judgment holes. Open-ended common-law doctrines (negligence, Fourth Amendment reasonableness, equitable fiduciary remedies) are **explicit non-goals**.

Instead, `juris` targets **two concrete jobs that operate on existing law today**:

1. **Mechanical Legislative & Regulatory Drafting Lint (`juris lint`, `juris index`, `juris watch`):** Checking Congress.gov Bill XML, OLRC U.S. Code XML, eCFR XML, Akoma Ntoso, and `.docx` drafts for broken cross-references, repealed targets, designation collisions, and silent cross-reference redirections (`L001`–`L017`). Catching structural drafting bugs in enacted statutory XML does not require law to be a programming language.
2. **Rule-Heavy Statutory & Regulatory Machinery Already Translated Into Software (`juris verify`, `juris hunt`, `juris serve`, `juris compile`):** Tax brackets and credits, SNAP and SSDI eligibility, wage-and-hour overtime formulas, municipal by-right permitting envelopes, and structured regulatory compliance specs like TTB alcohol labeling (`27 C.F.R. Parts 7 & 16`). Agencies, taxpayers, and compliance teams *already* convert these existing statutes into software—usually informally, with silent bugs and statutory drift. This is the same high-frequency rule domain pioneered in public administration by Inria's **Catala** and **Mlang** projects for French tax and social-benefit calculations.

---

## 2. Jurisprudence: Open Texture, Rules vs. Standards & Adversarial Gaming

Why can't drafters simply write tighter definitions until every legal dispute becomes pure math? Legal theory identifies three distinct forces—one of which better tooling genuinely reduces, and two of which remain irreducible:

### 2.1 Avoidable Vagueness vs. Irreducible Open Texture
- **Avoidable vagueness:** Legislatures routinely produce accidental ambiguity through rushed omnibus amendments, unreconciled cross-references, and unverified numeric formulas—or leave operational details fuzzy for political reasons. On high-volume technical regimes, formal specification and automated checking (`juris lint`, `juris hunt`, `juris exposure`) directly remove unnecessary ambiguity and hidden benefit cliffs before enactment.
- **Irreducible open texture:** As H.L.A. Hart (*The Concept of Law*, 1961) and Lon L. Fuller (*Positivism and Fidelity to Law—A Reply to Professor Hart*, 71 Harv. L. Rev. 630 (1958)) demonstrated with the classic *"no vehicles in the park"* example, human language operates against a changing physical and social world. Even if a 1955 ordinance formally defined `enum Vehicle { Car, Truck, Motorcycle, Bus }`, it could not anticipate motorized mobility scooters, 28 mph Class 3 e-bikes, or autonomous sidewalk delivery robots. When an unmodeled case arrives, a human decision-maker must resolve it normatively before any statute can be updated.

In `juris`, this boundary is made explicit in the type system:
- **`discretionary(...)` blocks (`! Discretionary<Adjudicator>`)** quarantine subjective standards (`"good cause"`, `"misleading"`, `"ordinary and necessary"`) so automated execution visibly halts (`NeedsAdjudication`) and names the responsible human decision-maker instead of burying discretion inside opaque code.
- **`interpretation` blocks (`juris exposure`)** model competing agency, textualist, or litigant readings side by side and quantify exact fact patterns where they diverge.

### 2.2 Rules vs. Standards and What LLMs Actually Change
In *Rules Versus Standards: An Economic Analysis*, 42 Duke L.J. 557 (1992), Louis Kaplow modeled the classic cost tradeoff: specifying clear ex-ante **rules** is expensive up front and cheap to apply repeatedly, while flexible ex-post **standards** are cheap up front and costlier per dispute. More recently, Anthony J. Casey & Anthony Niblett (*The Death of Rules and Standards*, 92 Ind. L.J. 1401 (2017)) argued that falling computational and drafting costs shift that frontier significantly toward granular rules.

LLMs paired with formal verifiers **genuinely collapse the drafting, cross-checking, and maintenance cost** of detailed rules—especially in technical regulatory compliance. However, they do **not** eliminate two non-typing costs:

1. **Democratic sign-off cost:** An LLM can generate 500 crisp edge-case definitions in seconds, but every edge case embeds a policy value judgment (who pays, who qualifies, who bears risk). Elected lawmakers or accountable rulemakers must still understand and legitimately approve those choices—otherwise rulemaking is silently delegated to model priors. That is why `juris` prioritizes human-auditable outputs (**`juris report`** plain-English decision tables, **`juris diff`** winner/loser impact witnesses, and **`juris attest`** minimal concrete boundary worksheets) so humans sign off on concrete outcomes rather than opaque code.
2. **Future epistemic uncertainty:** Neither humans nor LLMs can exhaustively enumerate technologies or financial instruments that have not yet been invented.

### 2.3 In-Model Loophole Fuzzing vs. Off-Model Adversarial Gaming
Unlike physics, regulated actors respond strategically to closed rules (Goodhart's Law). It helps to split loopholes into two distinct classes:

- **In-model loopholes** arise from interactions among variables already represented in a statute's schema—accidental `> 100%` marginal tax cliffs, entity/income-splitting arbitrage (`f(a + b) != f(a) + f(b)`), dead branches, or date inversions (like H.R. 930's 2029 waiting-period bug). **`juris hunt`** and **`juris optimize`** (Z3 SAT / `MaxSMT`) exhaustively catch these *before* enactment.
- **Off-model loopholes** arise when clever actors construct an economically equivalent transaction *outside* the statute's existing type schema (e.g., synthetic derivatives, recharacterized prepaid forwards, or novel asset classes omitted from wash-sale definitions). No closed-domain prover can search outside its own schema.

Here, combining **probabilistic LLM red-teaming** (brainstorming known classes of off-model legal arbitrage against a draft via `juris mcp`) with **deterministic Z3/Lean verification** (proving zero in-model holes once the schema is expanded) covers far more ground than manual review—while **broad judicial anti-abuse standards** (such as the statutory economic substance doctrine, `26 U.S.C. § 7701(o)`) remain the necessary runtime backstop for genuinely novel structures.

---

## 3. The Judge-in-the-Loop Codification Architecture

Rather than replacing courts, `juris` fits into a four-part institutional loop where each actor handles the job it is actually suited for:

```mermaid
flowchart LR
    A["Drafters + LLM Red-Team\n(Prose, off-model arbitrage checks,\neCFR/USLM pinning via juris sync)"]
    B["juris Verification & Audit\n(Z3 hunt/verify, Lean 4 proofs,\nE0126 exhaustive match, juris attest)"]
    C["Rule-Heavy Execution\n(juris serve / SDKs: deterministic\nsafe harbors, citations, /recourse)"]
    D["Courts & Agencies\n(Resolve novel/off-model cases,\ndiscretionary boundaries & gaps)"]

    A --> B
    B -->|"Enacted by legislature\nor promulgated via APA"| C
    C -->|"NeedsAdjudication or\nlive legal challenge"| D
    D -->|"Decided holding /\nstatutory-gap signal"| A
```

A concrete example of the feedback loop in action:
1. A municipality encodes its park rules with `enum Vehicle { Car, Truck, Motorcycle, Bus }`.
2. Years later, a dispute arises over an autonomous sidewalk delivery robot. Because the robot is unmodeled, a court or hearing officer resolves the live dispute normatively—and notes the statutory gap.
3. Drafters propose appending `DeliveryRobot` to `enum Vehicle`. Immediately, `juris check` enforces **exhaustive `match` checking (`E0126`)** across every linked ordinance in the package (parks, sidewalks, bike lanes, crosswalks), flagging every downstream rule that must decide how to treat the new category.
4. `juris diff` and `juris attest` summarize concrete behavioral changes so elected lawmakers—not the compiler and not an LLM—vote on whether to adopt the codification.

---

## 4. Constitutional Boundaries (U.S. System)

Used as advisory drafting, verification, and transparent execution tooling, this architecture stays squarely inside U.S. constitutional boundaries—provided three hard lines are never crossed:

1. **Article I, § 7 — Bicameralism and Presentment (*INS v. Chadha*, 462 U.S. 919 (1983)):**
   Federal statutes become law only through passage by both chambers of Congress and presentment to the President. Neither a court ruling nor an LLM-generated patch may ever *auto-amend* enacted statutory code. Proposed enum extensions or redlines remain strictly advisory until formally enacted by the legislature (or promulgated by an agency under delegated authority).
2. **Article III — Cases or Controversies & Ban on Advisory Opinions (*Hayburn's Case*, 2 U.S. (2 Dall.) 409 (1792); *Muskrat v. United States*, 219 U.S. 346 (1911)):**
   Federal courts cannot serve as a pre-enactment code-review board for Congress. They *can*—and routinely do—highlight statutory ambiguities or drafting omissions when deciding live disputes (e.g., *Ledbetter v. Goodyear Tire & Rubber Co.*, 550 U.S. 618 (2007), followed by the Lilly Ledbetter Fair Pay Act of 2009, Pub. L. 111-2). `juris` consumes *decided* holdings (`holding`) and post-adjudication amendment proposals without asking courts for advisory opinions.
3. **Administrative Procedure Act (`5 U.S.C. § 553`) & Procedural Due Process (*Mathews v. Eldridge*, 424 U.S. 319 (1976)):**
   Agencies deploying compiled decision engines (`juris serve` or compiled SDKs) must ground binding criteria in validly promulgated regulations—never allowing an unreviewed LLM to silently alter eligibility rules at runtime. Compared to opaque legacy agency code, deterministic execution backed by controlling statutory citations, explicit `NeedsAdjudication` human escalation, and Z3 counterfactual `/recourse` (showing an applicant the exact factual delta that would change an adverse determination) strengthens procedural notice and contestability.
4. **External Constitutional & Interpretive Review:**
   Formal proofs certify properties *within* an encoded statutory model. They never immunize a statute from constitutional invalidation (First Amendment, Due Process, Separation of Powers) or external canons of judicial construction.

---

## 5. Division of Labor Summary

| Legal Task | `juris` Primitive | Institutional / Human Owner |
| :--- | :--- | :--- |
| Catching broken citations, repealed targets & amendment collisions in XML / `.docx` | `juris lint`, `juris index`, `juris watch` | Legislative Counsel / Drafting Staff |
| Detecting accidental numeric cliffs, dead branches & in-model splitting arbitrage | `juris verify`, `juris hunt`, `juris optimize`, Lean 4 | Policy Analysts, drafters & attorneys auditing `juris attest` |
| Brainstorming off-model loopholes & extracting facts from unstructured documents | External LLMs via `juris mcp` (21 tools) | Human attorneys / compliance reviewers verifying outputs |
| Auditing prose-to-model fidelity & competing statutory readings | `juris sync`, `juris report`, `juris exposure` | Legal counsel & accountable lawmakers / rulemakers |
| Executing high-volume deterministic rules with transparent appeal paths | `juris serve` (`/intake`, `/decide`, `/recourse`), SDKs | Administering agency (under APA & Due Process) |
| Resolving novel facts, open-textured standards, anti-abuse & constitutional limits | `discretionary` escalation (`NeedsAdjudication`), `holding` | Judges, juries, and agency adjudicators; legislatures for codification |
