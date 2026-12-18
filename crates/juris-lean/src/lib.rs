#![forbid(unsafe_code)]
#![deny(
    clippy::all,
    clippy::pedantic,
    clippy::nursery,
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::todo,
    clippy::unimplemented,
    missing_docs,
    rust_2018_idioms
)]
#![allow(
    clippy::missing_errors_doc,
    clippy::too_many_lines,
    clippy::must_use_candidate
)]

//! # `juris-lean`: Zero-`sorry` Lean 4 Formalization Exporter & Kernel Verifier
//!
//! Exports checked `juris` legal programs into self-contained **Lean 4.36+** source modules:
//! - Evidentiary standards and `Proven` wrappers are emitted as Lean 4 inductive types.
//! - `discretionary` boundaries are emitted as explicit Lean 4 `axiom` declarations (along with
//!   statutory bound axioms), and rules invoking them are marked `noncomputable def`—mirroring
//!   `juris audit` directly inside Lean's `#print axioms` kernel audit.
//! - `verify` universal invariants receive automatically synthesized Lean 4 tactic proofs
//!   (`dsimp only [...]` + `grind` / `omega` / `decide`) pulling in only transitively reachable
//!   rule definitions and `discretionary_*_bounds` axioms—discharging linear, piecewise, safe-harbor,
//!   and bounded-discretionary theorems with **zero `sorry`s**.
//!
//! ## Example
//!
//! ```rust
//! use juris_core::check_program;
//! use juris_lean::export_lean4;
//! use juris_syntax::parse_source;
//!
//! let src = "pure rule double_tax(x: Money<USD>) -> Money<USD> { x + x }";
//! let parsed = parse_source(src, "example.law").expect("parse");
//! let checked = check_program(&parsed).expect("check");
//! let lean_code = export_lean4(&checked);
//! assert!(lean_code.contains("def double_tax"));
//! ```

use juris_core::calendar::{
    BUILTIN_CALENDAR_NAMES, ResolvedCalendar, builtin_calendar, holiday_epoch_days_in_range,
    max_non_business_streak,
};
use juris_core::date::days_from_civil;
use juris_core::decimal::ExactDecimal;
use juris_core::ir::{CheckedHolding, CheckedProgram, CheckedRule, PrecedentStatus};
use juris_core::precedent::find_appellate_split_candidates;
use juris_core::types::Ty;
use juris_syntax::ast::{
    BinaryOp, Block, CourtTier, DateValue, Expr, ExprKind, HolidayRule, MatchArm, ObservedPolicy,
    Pattern, PreemptionMode, Stmt, TypeExpr, UnaryOp, VerifyKind,
};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::process::Command;

/// Result of kernel-checking an exported Lean 4 module using the local `lean` toolchain.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct LeanVerifyReport {
    /// `true` iff `lean` exited 0 with zero errors and zero `sorry` warnings.
    pub verified: bool,
    /// `true` iff a `lean` binary was located on `PATH` or `~/.elan/bin/lean`.
    pub lean_available: bool,
    /// Detected `lean --version` line, if available.
    pub lean_version: Option<String>,
    /// Number of `sorry` warnings emitted by the Lean kernel.
    pub sorry_count: usize,
    /// Non-`sorry` warnings reported by Lean.
    pub warnings: Vec<String>,
    /// Errors reported by the Lean kernel.
    pub errors: Vec<String>,
    /// Properties in the source `juris` program that are verified by Z3/core rather than Lean 4
    /// (e.g., `deontic_consistent`, `no_conflicts`, `forbid_retroactive`, non-executable splits).
    #[serde(default)]
    pub non_lean_properties: Vec<String>,
}

/// Metadata tracking each emitted `discretionary` axiom for proof synthesis.
#[derive(Debug, Clone)]
struct DiscAxiomInfo {
    rule_name: String,
    ax_name: String,
    param_names: Vec<String>,
    has_bounds_axiom: bool,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ArithProofStrategy {
    Standard,
    BilinearAndNonnegFirst,
}

#[derive(Debug, Clone, Copy)]
struct ProofShape {
    has_hyps: bool,
    body_is_conj: bool,
    uses_list_ops: bool,
    arith: ArithProofStrategy,
}

/// Program-wide type & fixpoint context for accurate Lean 4 codegen (`Int` vs `ExactNum`,
/// `Date`/`Duration` day-vs-hour arithmetic, `Map` dispatch, enum payload binders, and fuel recursion).
#[derive(Debug, Clone)]
struct LeanEmitCtx {
    int_fields: BTreeSet<String>,
    int_rules: BTreeSet<String>,
    date_fields: BTreeSet<String>,
    date_rules: BTreeSet<String>,
    date_vars: BTreeSet<String>,
    dur_fields: BTreeSet<String>,
    dur_rules: BTreeSet<String>,
    dur_vars: BTreeSet<String>,
    map_fields: BTreeSet<String>,
    map_rules: BTreeSet<String>,
    map_vars: BTreeSet<String>,
    enum_payloads: BTreeMap<(String, String), Ty>,
    active_fixpoint: Option<String>,
}

/// Export a checked `juris` program to a self-contained Lean 4.36+ source module
/// with automatically synthesized zero-`sorry` theorem proofs.
pub fn export_lean4(program: &CheckedProgram) -> String {
    let mut out = String::new();
    let raw_title = program.package.as_ref().map_or_else(
        || {
            program
                .source_name
                .rsplit('/')
                .next()
                .unwrap_or(&program.source_name)
        },
        |pkg| pkg.name.as_str(),
    );
    let module_title = sanitize_lean_id(raw_title);

    let _ = writeln!(
        out,
        "/-!\n  Auto-generated Lean 4 formalization from `{}`\n  Generated by `juris export --target lean4`",
        program.source_name
    );
    if let Some(pkg) = &program.package {
        let _ = writeln!(out, "  Package: {} v{}", pkg.name, pkg.version);
    }
    if program.modules.len() > 1 {
        let _ = writeln!(out, "  Linked modules ({}):", program.modules.len());
        for m in &program.modules {
            let _ = writeln!(out, "    - {}", m.path);
        }
    }
    out.push_str("-/\n");
    out.push_str("set_option linter.unusedVariables false\n");
    out.push_str("set_option linter.unusedSimpArgs false\n");
    out.push_str("set_option maxHeartbeats 800000\n\n");
    let _ = writeln!(out, "namespace Juris.{module_title}\n");

    // Standard prelude: exact scaled integers, evidentiary lattice, and statutory combinators
    out.push_str(
        "inductive EvidenceStandard where
  | Unproven
  | Alleged
  | ReasonableSuspicion
  | ProbableCause
  | Preponderance
  | ClearAndConvincing
  | BeyondReasonableDoubt
  | Stipulated
  deriving DecidableEq, Repr

def EvidenceStandard.rank : EvidenceStandard → Nat
  | .Unproven => 0
  | .Alleged => 1
  | .ReasonableSuspicion => 2
  | .ProbableCause => 3
  | .Preponderance => 4
  | .ClearAndConvincing => 5
  | .BeyondReasonableDoubt => 6
  | .Stipulated => 7

/-- Exact fixed-point scalar (1_000_000 = 1.000000) for Money, Decimal, Percent, and Units. -/
abbrev ExactNum := Int

structure Proven (α : Type) (s : EvidenceStandard) where
  val : α
  deriving DecidableEq, Repr

/-- Explicit unknown-fact axiom used when lowering Kleene 3-valued `unknown` literals. -/
axiom jurisUnknown {α : Type} : α

def jurisMin (a b : ExactNum) : ExactNum := min a b
def jurisMax (a b : ExactNum) : ExactNum := max a b
def jurisClamp (x lo hi : ExactNum) : ExactNum := jurisMin (jurisMax x lo) hi
def jurisAbs (x : ExactNum) : ExactNum := if x < 0 then -x else x
def jurisMulScaled (a b : ExactNum) : ExactNum := (a * b) / 1000000
def jurisDivScaled (a b : ExactNum) : ExactNum := (a * 1000000) / b
theorem jurisMulScaled_nonneg (a b : Int) (ha : 0 ≤ a) (hb : 0 ≤ b) :
    0 ≤ jurisMulScaled a b := Int.ediv_nonneg (Int.mul_nonneg ha hb) (by decide)
grind_pattern jurisMulScaled_nonneg => jurisMulScaled a b
theorem jurisDivScaled_nonneg (a b : Int) (ha : 0 ≤ a) (hb : 0 ≤ b) :
    0 ≤ jurisDivScaled a b := Int.ediv_nonneg (Int.mul_nonneg ha (by decide)) hb
grind_pattern jurisDivScaled_nonneg => jurisDivScaled a b
theorem jurisScaledProd_mono {a₁ b₁ a₂ b₂ : Int}
    (ha₂ : 0 ≤ a₂) (hb₂ : 0 ≤ b₂) (ha : a₂ ≤ a₁) (hb : b₂ ≤ b₁) :
    (a₂ * b₂) / 1000000 ≤ (a₁ * b₁) / 1000000 :=
  Int.ediv_le_ediv (by decide) (Int.mul_le_mul ha hb hb₂ (Int.le_trans ha₂ ha))
theorem jurisScaledProd_mono_comm {a₁ b₁ a₂ b₂ : Int}
    (ha₂ : 0 ≤ a₂) (hb₂ : 0 ≤ b₂) (ha : a₂ ≤ b₁) (hb : b₂ ≤ a₁) :
    (a₂ * b₂) / 1000000 ≤ (a₁ * b₁) / 1000000 := by
  rw [Int.mul_comm a₁ b₁]
  exact jurisScaledProd_mono ha₂ hb₂ ha hb
theorem jurisMulScaled_mono {a₁ b₁ a₂ b₂ : Int}
    (ha₂ : 0 ≤ a₂) (hb₂ : 0 ≤ b₂) (ha : a₂ ≤ a₁) (hb : b₂ ≤ b₁) :
    jurisMulScaled a₂ b₂ ≤ jurisMulScaled a₁ b₁ :=
  jurisScaledProd_mono ha₂ hb₂ ha hb
def jurisFloorDollars (x : ExactNum) : ExactNum := (x / 1000000) * 1000000
def jurisCeilDollars (x : ExactNum) : ExactNum := ((x + 999999) / 1000000) * 1000000
theorem jurisFloorDollars_nonneg (x : Int) (hx : 0 ≤ x) :
    0 ≤ jurisFloorDollars x := by
  unfold jurisFloorDollars
  exact Int.mul_nonneg (Int.ediv_nonneg hx (by decide)) (by decide)
grind_pattern jurisFloorDollars_nonneg => jurisFloorDollars x
theorem jurisFloorDollars_mono {a b : Int} (h : a ≤ b) :
    jurisFloorDollars a ≤ jurisFloorDollars b := by
  unfold jurisFloorDollars
  exact Int.mul_le_mul_of_nonneg_right (Int.ediv_le_ediv (by decide) h) (by decide)
grind_pattern jurisFloorDollars_mono => jurisFloorDollars a, jurisFloorDollars b
theorem jurisCeilDollars_nonneg (x : Int) (hx : 0 ≤ x) :
    0 ≤ jurisCeilDollars x := by
  unfold jurisCeilDollars
  exact Int.mul_nonneg (Int.ediv_nonneg (by omega) (by decide)) (by decide)
grind_pattern jurisCeilDollars_nonneg => jurisCeilDollars x
theorem jurisCeilDollars_mono {a b : Int} (h : a ≤ b) :
    jurisCeilDollars a ≤ jurisCeilDollars b := by
  unfold jurisCeilDollars
  exact Int.mul_le_mul_of_nonneg_right (Int.ediv_le_ediv (by decide) (by omega)) (by decide)
grind_pattern jurisCeilDollars_mono => jurisCeilDollars a, jurisCeilDollars b
def jurisRoundHalfUp (x : ExactNum) : ExactNum :=
  if 0 ≤ x then ((x + 500000) / 1000000) * 1000000 else -(((-x + 500000) / 1000000) * 1000000)
def jurisDaysBetween (a b : Int) : Int := b - a
def jurisLen {α : Type} (xs : List α) : Int := (xs.length : Int)
def jurisSum {α : Type} (xs : List α) (f : α → ExactNum) : ExactNum :=
  xs.foldl (fun acc x => acc + f x) 0
def jurisFilter {α : Type} (xs : List α) (p : α → Bool) : List α := xs.filter p
def jurisAny {α : Type} (xs : List α) (p : α → Bool) : Bool := xs.any p
def jurisAll {α : Type} (xs : List α) (p : α → Bool) : Bool := xs.all p
def jurisFold {α β : Type} (xs : List α) (init : β) (f : β → α → β) : β :=
  xs.foldl f init
theorem jurisLen_nonneg {α : Type} (xs : List α) : 0 ≤ jurisLen xs :=
  Int.natCast_nonneg xs.length
grind_pattern jurisLen_nonneg => jurisLen xs
theorem jurisLen_filter_le {α : Type} (xs : List α) (p : α → Bool) :
    jurisLen (jurisFilter xs p) ≤ jurisLen xs := by
  unfold jurisLen jurisFilter
  exact Int.ofNat_le.mpr (List.length_filter_le p xs)
grind_pattern jurisLen_filter_le => jurisLen (jurisFilter xs p)
theorem jurisLen_filter_add_not {α : Type} (xs : List α) (p : α → Bool) :
    jurisLen (jurisFilter xs p) + jurisLen (jurisFilter xs (fun x => !p x)) = jurisLen xs := by
  induction xs with
  | nil => rfl
  | cons x xs ih =>
    unfold jurisLen jurisFilter at *
    cases hp : p x <;> simp only [List.filter_cons, hp, Bool.not_false, Bool.not_true, Bool.false_eq_true, ↓reduceIte, List.length_cons] <;> omega
grind_pattern jurisLen_filter_add_not => jurisLen (jurisFilter xs p)
private theorem jurisFoldl_add_shift {α : Type} (xs : List α) (f : α → ExactNum) (init : ExactNum) :
    xs.foldl (fun acc x => acc + f x) init = init + xs.foldl (fun acc x => acc + f x) 0 := by
  induction xs generalizing init with
  | nil => simp
  | cons x xs ih =>
    simp only [List.foldl_cons, Int.zero_add]
    rw [ih (init + f x), ih (f x), Int.add_assoc]
theorem jurisSum_cons {α : Type} (x : α) (xs : List α) (f : α → ExactNum) :
    jurisSum (x :: xs) f = f x + jurisSum xs f := by
  unfold jurisSum
  simp only [List.foldl_cons, Int.zero_add]
  exact jurisFoldl_add_shift xs f (f x)
theorem jurisSum_nonneg {α : Type} (xs : List α) (f : α → ExactNum)
    (h : ∀ x ∈ xs, 0 ≤ f x) : 0 ≤ jurisSum xs f := by
  induction xs with
  | nil => exact Int.le_refl 0
  | cons x xs ih =>
    rw [jurisSum_cons]
    exact Int.add_nonneg (h x (by simp)) (ih (fun y hy => h y (by simp [hy])))
theorem jurisSum_nonneg_of_all {α : Type} (xs : List α) (f : α → ExactNum)
    (h : jurisAll xs (fun x => decide (f x ≥ 0)) = true) : 0 ≤ jurisSum xs f :=
  jurisSum_nonneg xs f (fun x hx => by
    have h1 := List.all_eq_true.mp h x hx
    simp only [decide_eq_true_eq] at h1
    exact h1)
grind_pattern jurisSum_nonneg_of_all => jurisSum xs f, jurisAll xs (fun x => decide (f x ≥ 0))
theorem jurisSum_filter_nonneg_of_all {α : Type} (xs : List α) (p : α → Bool) (f : α → ExactNum)
    (h : jurisAll xs (fun x => decide (f x ≥ 0)) = true) : 0 ≤ jurisSum (jurisFilter xs p) f :=
  jurisSum_nonneg (jurisFilter xs p) f (fun x hx => by
    unfold jurisFilter at hx
    have hmem : x ∈ xs := (List.mem_filter.mp hx).1
    have h1 := List.all_eq_true.mp h x hmem
    simp only [decide_eq_true_eq] at h1
    exact h1)
grind_pattern jurisSum_filter_nonneg_of_all => jurisSum (jurisFilter xs p) f, jurisAll xs (fun x => decide (f x ≥ 0))
theorem jurisSum_filter_le {α : Type} (xs : List α) (p : α → Bool) (f : α → ExactNum)
    (h : ∀ x ∈ xs, 0 ≤ f x) : jurisSum (jurisFilter xs p) f ≤ jurisSum xs f := by
  induction xs with
  | nil => exact Int.le_refl 0
  | cons x xs ih =>
    unfold jurisFilter at *
    have hx : 0 ≤ f x := h x (by simp)
    have hxs := ih (fun y hy => h y (by simp [hy]))
    cases hp : p x <;> simp only [List.filter_cons, hp, Bool.false_eq_true, ↓reduceIte, jurisSum_cons]
    · dsimp only [ExactNum] at *; omega
    · dsimp only [ExactNum] at *; omega
theorem jurisSum_filter_le_of_all {α : Type} (xs : List α) (p : α → Bool) (f : α → ExactNum)
    (h : jurisAll xs (fun x => decide (f x ≥ 0)) = true) :
    jurisSum (jurisFilter xs p) f ≤ jurisSum xs f :=
  jurisSum_filter_le xs p f (fun x hx => by
    have h1 := List.all_eq_true.mp h x hx
    simp only [decide_eq_true_eq] at h1
    exact h1)
grind_pattern jurisSum_filter_le_of_all => jurisSum (jurisFilter xs p) f, jurisAll xs (fun x => decide (f x ≥ 0))
theorem jurisSum_mono {α : Type} (xs : List α) (f g : α → ExactNum)
    (h : ∀ x ∈ xs, f x ≤ g x) : jurisSum xs f ≤ jurisSum xs g := by
  induction xs with
  | nil => exact Int.le_refl 0
  | cons x xs ih =>
    simp only [jurisSum_cons]
    exact Int.add_le_add (h x (by simp)) (ih (fun y hy => h y (by simp [hy])))
theorem jurisSum_le_mul_len {α : Type} (xs : List α) (f : α → ExactNum) (cap : ExactNum)
    (h : ∀ x ∈ xs, f x ≤ cap) : jurisSum xs f ≤ jurisLen xs * cap := by
  induction xs with
  | nil =>
    unfold jurisLen jurisSum
    simp
  | cons x xs ih =>
    rw [jurisSum_cons]
    have hx := h x (by simp)
    have hxs := ih (fun y hy => h y (by simp [hy]))
    have hlen : jurisLen (x :: xs) = jurisLen xs + 1 := by
      unfold jurisLen
      simp [Int.natCast_succ]
    rw [hlen, Int.add_mul, Int.one_mul]
    dsimp only [ExactNum] at *; omega
theorem jurisSum_le_cap_mul_len {α : Type} (xs : List α) (f : α → ExactNum) (cap : ExactNum)
    (h : ∀ x ∈ xs, f x ≤ cap) : jurisSum xs f ≤ cap * jurisLen xs := by
  rw [Int.mul_comm]
  exact jurisSum_le_mul_len xs f cap h
theorem jurisSum_filter_add_not {α : Type} (xs : List α) (p : α → Bool) (f : α → ExactNum) :
    jurisSum (jurisFilter xs p) f + jurisSum (jurisFilter xs (fun x => !p x)) f = jurisSum xs f := by
  induction xs with
  | nil => rfl
  | cons x xs ih =>
    unfold jurisFilter at *
    cases hp : p x <;> simp only [List.filter_cons, hp, Bool.not_false, Bool.not_true, Bool.false_eq_true, ↓reduceIte, jurisSum_cons]
    · dsimp only [ExactNum] at *; omega
    · dsimp only [ExactNum] at *; omega
grind_pattern jurisSum_filter_add_not => jurisSum (jurisFilter xs p) f
def jurisPresumed (defaultVal rebuttal : Bool) : Bool :=
  if rebuttal then !defaultVal else defaultVal
def jurisMapGetOr {α β : Type} [DecidableEq α] (m : List (α × β)) (k : α) (defaultVal : β) : β :=
  m.foldl (fun acc kv => if kv.1 = k then kv.2 else acc) defaultVal
def jurisMapContains {α β : Type} [DecidableEq α] (m : List (α × β)) (k : α) : Bool :=
  m.any (fun kv => decide (kv.1 = k))
def jurisMapInsert {α β : Type} (m : List (α × β)) (k : α) (v : β) : List (α × β) :=
  m ++ [(k, v)]
theorem jurisMapGetOr_insert_self {α β : Type} [DecidableEq α] (m : List (α × β)) (k : α) (v d : β) :
    jurisMapGetOr (jurisMapInsert m k v) k d = v := by
  unfold jurisMapGetOr jurisMapInsert
  simp [List.foldl_append]
grind_pattern jurisMapGetOr_insert_self => jurisMapGetOr (jurisMapInsert m k v) k d
theorem jurisMapContains_insert_self {α β : Type} [DecidableEq α] (m : List (α × β)) (k : α) (v : β) :
    jurisMapContains (jurisMapInsert m k v) k = true := by
  unfold jurisMapContains jurisMapInsert
  simp [List.any_append]
grind_pattern jurisMapContains_insert_self => jurisMapContains (jurisMapInsert m k v) k
noncomputable def jurisIndex {α : Type} (xs : List α) (i : Int) : α :=
  xs.getD i.toNat jurisUnknown

",
    );

    if program_uses_calendars_lean(program) {
        emit_calendar_section_lean(&mut out, program);
    }

    // Emit Enums
    for einfo in program.enums.values() {
        if let Some(cite) = &einfo.decl.cite {
            let _ = writeln!(out, "/-- Citation: {cite} -/");
        }
        let _ = writeln!(out, "inductive {} where", sanitize_lean_id(&einfo.name));
        for (vname, payload) in &einfo.variants {
            if let Some(pty) = payload {
                let _ = writeln!(
                    out,
                    "  | {} : {} → {}",
                    sanitize_lean_id(vname),
                    ty_to_lean(pty),
                    sanitize_lean_id(&einfo.name)
                );
            } else {
                let _ = writeln!(out, "  | {}", sanitize_lean_id(vname));
            }
        }
        out.push_str("  deriving DecidableEq, Repr\n\n");
    }

    // Emit Structs in topological dependency order so nested structs always compile cleanly
    for sname in topo_order_structs(program) {
        if let Some(sinfo) = program.structs.get(&sname) {
            if let Some(cite) = &sinfo.decl.cite {
                let _ = writeln!(out, "/-- Citation: {cite} -/");
            }
            if program.modules.len() > 1 && !sinfo.source_file.is_empty() {
                let _ = writeln!(out, "-- Source: {}", sinfo.source_file);
            }
            let _ = writeln!(out, "structure {} where", sanitize_lean_id(&sinfo.name));
            for (fname, fty) in &sinfo.fields {
                let _ = writeln!(out, "  {} : {}", sanitize_lean_id(fname), ty_to_lean(fty));
            }
            out.push_str("  deriving DecidableEq, Repr\n\n");
        }
    }

    // Emit explicit Lean 4 `axiom`s for every `discretionary` block (auditable via `#print axioms`!),
    // parameterized over the enclosing rule's inputs so distinct inputs never collapse to one constant.
    let rule_params_map: BTreeMap<&str, Vec<(String, String)>> = program
        .rules
        .iter()
        .map(|r| {
            let ps = r
                .decl
                .params
                .iter()
                .map(|p| (sanitize_lean_id(&p.name), type_expr_to_lean(&p.ty)))
                .collect();
            (r.name.as_str(), ps)
        })
        .collect();
    let mut disc_index = 0usize;
    let mut disc_map: Vec<DiscAxiomInfo> = Vec::new();
    for site in program.all_discretionary_sites() {
        disc_index += 1;
        let ax_name = format!(
            "discretionary_{}_{}",
            sanitize_lean_id(&site.adjudicator),
            disc_index
        );
        let ret_lean = lean_type_from_str(&site.return_type, program);
        let params = rule_params_map
            .get(site.rule_name.as_str())
            .cloned()
            .unwrap_or_default();
        let param_names: Vec<String> = params.iter().map(|(n, _)| n.clone()).collect();
        let _ = writeln!(
            out,
            "/-- Discretionary boundary [{}] adjudicated by `{}`.\n    Prompt: \"{}\"\n    Safe harbors: {} -/",
            site.citation,
            site.adjudicator,
            site.prompt,
            if site.safe_harbor_names.is_empty() {
                "none".to_string()
            } else {
                site.safe_harbor_names.join(", ")
            }
        );
        if params.is_empty() {
            let _ = writeln!(out, "axiom {ax_name} : {ret_lean}");
        } else {
            let arg_sig = params
                .iter()
                .map(|(_, t)| t.as_str())
                .collect::<Vec<_>>()
                .join(" → ");
            let _ = writeln!(out, "axiom {ax_name} : {arg_sig} → {ret_lean}");
        }

        let has_bounds_axiom = parse_bounded_display(&site.return_type).is_some_and(|(lo, hi)| {
            if params.is_empty() {
                let _ = writeln!(
                    out,
                    "axiom {ax_name}_bounds : ({lo} : ExactNum) ≤ {ax_name} ∧ {ax_name} ≤ ({hi} : ExactNum)"
                );
            } else {
                let binders = params
                    .iter()
                    .map(|(n, t)| format!("({n} : {t})"))
                    .collect::<Vec<_>>()
                    .join(" ");
                let args = param_names.join(" ");
                let _ = writeln!(
                    out,
                    "axiom {ax_name}_bounds : ∀ {binders}, ({lo} : ExactNum) ≤ {ax_name} {args} ∧ {ax_name} {args} ≤ ({hi} : ExactNum)"
                );
                let _ = writeln!(out, "grind_pattern {ax_name}_bounds => {ax_name} {args}");
            }
            true
        });
        out.push('\n');
        disc_map.push(DiscAxiomInfo {
            rule_name: site.rule_name.clone(),
            ax_name,
            param_names,
            has_bounds_axiom,
        });
    }

    // Track which rules are noncomputable (directly or transitively invoke a discretionary axiom or unknown/index)
    let noncomputable_rules: BTreeSet<String> = program
        .rules
        .iter()
        .filter(|r| {
            !r.inferred_effects.discretionary_adjudicators.is_empty()
                || block_uses_unknown_or_index(&r.decl.body)
        })
        .map(|r| r.name.clone())
        .collect();

    // Collect unscaled integer-valued struct fields and rules so Lean codegen never divides
    // unscaled `Int` quantities by 10^6 when multiplying by `ExactNum`.
    let int_fields: BTreeSet<String> = program
        .structs
        .values()
        .flat_map(|s| s.fields.iter())
        .filter(|(_, fty)| matches!(fty.base_type(), Ty::Int | Ty::Date | Ty::Duration))
        .map(|(fname, _)| fname.clone())
        .collect();
    let mut int_rules: BTreeSet<String> = program
        .rules
        .iter()
        .filter(|r| matches!(r.return_type.base_type(), Ty::Int | Ty::Date | Ty::Duration))
        .map(|r| r.name.clone())
        .collect();
    let date_fields: BTreeSet<String> = program
        .structs
        .values()
        .flat_map(|s| s.fields.iter())
        .filter(|(_, fty)| *fty.base_type() == Ty::Date)
        .map(|(fname, _)| fname.clone())
        .collect();
    let mut date_rules: BTreeSet<String> = program
        .rules
        .iter()
        .filter(|r| *r.return_type.base_type() == Ty::Date)
        .map(|r| r.name.clone())
        .collect();
    let dur_fields: BTreeSet<String> = program
        .structs
        .values()
        .flat_map(|s| s.fields.iter())
        .filter(|(_, fty)| *fty.base_type() == Ty::Duration)
        .map(|(fname, _)| fname.clone())
        .collect();
    let mut dur_rules: BTreeSet<String> = program
        .rules
        .iter()
        .filter(|r| *r.return_type.base_type() == Ty::Duration)
        .map(|r| r.name.clone())
        .collect();
    let map_fields: BTreeSet<String> = program
        .structs
        .values()
        .flat_map(|s| s.fields.iter())
        .filter(|(_, fty)| matches!(fty.base_type(), Ty::Map(_, _)))
        .map(|(fname, _)| fname.clone())
        .collect();
    let mut map_rules: BTreeSet<String> = program
        .rules
        .iter()
        .filter(|r| matches!(r.return_type.base_type(), Ty::Map(_, _)))
        .map(|r| r.name.clone())
        .collect();
    for h in &program.holdings {
        if let Some(rt) = &h.return_type {
            if matches!(rt.base_type(), Ty::Int | Ty::Date | Ty::Duration) {
                int_rules.insert(h.name.clone());
            }
            if *rt.base_type() == Ty::Date {
                date_rules.insert(h.name.clone());
            }
            if *rt.base_type() == Ty::Duration {
                dur_rules.insert(h.name.clone());
            }
            if matches!(rt.base_type(), Ty::Map(_, _)) {
                map_rules.insert(h.name.clone());
            }
        }
    }
    let mut enum_payloads = BTreeMap::new();
    for einfo in program.enums.values() {
        for (vname, pty_opt) in &einfo.variants {
            if let Some(pty) = pty_opt {
                enum_payloads.insert((einfo.name.clone(), vname.clone()), pty.base_type().clone());
            }
        }
    }
    let lean_ctx = LeanEmitCtx {
        int_fields,
        int_rules,
        date_fields,
        date_rules,
        date_vars: BTreeSet::new(),
        dur_fields,
        dur_rules,
        dur_vars: BTreeSet::new(),
        map_fields,
        map_rules,
        map_vars: BTreeSet::new(),
        enum_payloads,
        active_fixpoint: None,
    };

    // Emit Rules
    let mut disc_cursor = 0usize;
    for rule in &program.rules {
        if program.modules.len() > 1 && !rule.source_file.is_empty() {
            let _ = writeln!(out, "-- Source: {}", rule.source_file);
        }
        emit_rule(
            &mut out,
            rule,
            noncomputable_rules.contains(&rule.name),
            &disc_map,
            &mut disc_cursor,
            &lean_ctx,
        );
    }

    // Emit Case-Law Precedent Holdings (metadata ontology + executable holding definitions)
    if !program.holdings.is_empty() {
        emit_precedent_section(&mut out, program, &disc_map, &mut disc_cursor, &lean_ctx);
    }

    // Build rule call-graph for transitive proof unfolding and bound-axiom selection
    let rule_map: BTreeMap<&str, &CheckedRule> =
        program.rules.iter().map(|r| (r.name.as_str(), r)).collect();
    let holding_map: BTreeMap<&str, &CheckedHolding> = program
        .holdings
        .iter()
        .filter(|h| h.decl.body.is_some())
        .map(|h| (h.name.as_str(), h))
        .collect();

    // Emit Verification Theorems with synthesized zero-`sorry` Lean 4 tactic proofs,
    // tracking earlier helper theorems so later composite theorems can chain them via `grind [...]`.
    let mut prior_theorems: Vec<(String, BTreeSet<String>)> = Vec::new();
    for (idx, v) in program.verifies.iter().enumerate() {
        if let VerifyKind::Forall { vars, guard, body } = &v.kind {
            let thm_name = format!("verify_{}_{}", idx + 1, sanitize_lean_id(&v.name));
            let _ = writeln!(out, "/-- Verification property: \"{}\" -/", v.name);
            let _ = write!(out, "theorem {thm_name}");

            let mut int_vars = BTreeSet::new();
            let mut verify_ctx = lean_ctx.clone();
            let mut enum_vars = Vec::new();
            let mut bound_hyps = Vec::new();
            for qv in vars {
                let vname = sanitize_lean_id(&qv.name);
                let ltype = type_expr_to_lean(&qv.ty);
                if ltype == "Int" {
                    int_vars.insert(qv.name.clone());
                }
                match unwrap_type_expr(&qv.ty) {
                    TypeExpr::Named(n, _) if n == "Date" => {
                        verify_ctx.date_vars.insert(qv.name.clone());
                    }
                    TypeExpr::Named(n, _) if n == "Duration" => {
                        verify_ctx.dur_vars.insert(qv.name.clone());
                    }
                    TypeExpr::Map(..) => {
                        verify_ctx.map_vars.insert(qv.name.clone());
                    }
                    _ => {}
                }
                if let TypeExpr::Named(ename, _) = &qv.ty
                    && program.enums.contains_key(ename)
                {
                    enum_vars.push(vname.clone());
                }
                let _ = write!(out, " ({vname} : {ltype})");
                collect_type_bound_hyps(
                    &qv.ty,
                    &vname,
                    program,
                    &disc_map,
                    &mut disc_cursor,
                    &int_vars,
                    &verify_ctx,
                    &mut bound_hyps,
                );
            }
            if let Some(g) = guard {
                for conjunct in flatten_and_conjuncts(g) {
                    bound_hyps.push(emit_expr_lean(
                        conjunct,
                        &disc_map,
                        &mut disc_cursor,
                        true,
                        &int_vars,
                        &verify_ctx,
                    ));
                }
            }
            let body_prop = emit_expr_lean(
                body,
                &disc_map,
                &mut disc_cursor,
                true,
                &int_vars,
                &verify_ctx,
            );

            // Compute transitively referenced non-fixpoint rules and discretionary bound axioms
            let mut direct_calls = BTreeSet::new();
            if let Some(g) = guard {
                collect_expr_calls(g, &mut direct_calls);
            }
            collect_expr_calls(body, &mut direct_calls);
            let mut transitive_rules = collect_transitive_rules(&direct_calls, &rule_map);
            for c in &direct_calls {
                if let Some(h) = holding_map.get(c.as_str()) {
                    transitive_rules.insert(h.name.clone());
                    if let Some(hbody) = &h.decl.body {
                        let mut hcalls = BTreeSet::new();
                        collect_block_calls(hbody, &mut hcalls);
                        transitive_rules.extend(collect_transitive_rules(&hcalls, &rule_map));
                    }
                }
            }

            // Identify earlier verified theorems that characterize helper rules reachable from
            // this theorem so Lean's `grind` can reuse them modularly without unfolding big tables.
            let direct_rule_calls: BTreeSet<String> = direct_calls
                .iter()
                .filter(|c| rule_map.contains_key(c.as_str()))
                .cloned()
                .collect();
            let mut body_only_calls = BTreeSet::new();
            collect_expr_calls(body, &mut body_only_calls);
            let mut body_callees = BTreeSet::new();
            for c in &body_only_calls {
                if let Some(r) = rule_map.get(c.as_str()) {
                    let mut sub = BTreeSet::new();
                    collect_block_calls(&r.decl.body, &mut sub);
                    body_callees.extend(collect_transitive_rules(&sub, &rule_map));
                }
            }
            let root_body_rules: BTreeSet<String> = body_only_calls
                .iter()
                .filter(|c| rule_map.contains_key(c.as_str()) && !body_callees.contains(*c))
                .cloned()
                .collect();
            let mut helper_lemmas: Vec<String> = Vec::new();
            let mut abstracted_helpers: BTreeSet<String> = BTreeSet::new();
            for (prior_name, prior_rules) in &prior_theorems {
                if prior_rules.is_empty()
                    || !prior_rules.iter().all(|r| transitive_rules.contains(r))
                    || prior_rules.iter().any(|r| root_body_rules.contains(r))
                {
                    continue;
                }
                let strictly_indirect = prior_rules.iter().all(|r| !direct_rule_calls.contains(r));
                let auxiliary_direct = direct_rule_calls.len() > 1
                    && prior_rules.iter().any(|r| direct_rule_calls.contains(r))
                    && !direct_rule_calls.iter().all(|r| prior_rules.contains(r));
                if strictly_indirect || auxiliary_direct {
                    helper_lemmas.push(prior_name.clone());
                    abstracted_helpers.extend(prior_rules.iter().cloned());
                }
            }

            // Compute compact non-abstracted transitive helpers (<= 3 `if` branches, excluding
            // constant-return statutory lookup tables with >= 3 branches) reachable without
            // descending through `abstracted_helpers`, avoiding combinatorial case-split explosion
            // on multi-tier schedules (e.g., 4- to 8-tier FPL/deduction/allotment tables).
            let mut compact_rules: BTreeSet<String> = direct_rule_calls
                .iter()
                .filter(|r| !abstracted_helpers.contains(*r))
                .cloned()
                .collect();
            if compact_rules.is_empty() {
                compact_rules.clone_from(&direct_rule_calls);
            }
            let mut worklist: Vec<String> = compact_rules.iter().cloned().collect();
            let mut visited: BTreeSet<String> = compact_rules.clone();
            while let Some(rname) = worklist.pop() {
                if let Some(rule) = rule_map.get(rname.as_str()) {
                    let mut inner = BTreeSet::new();
                    collect_block_calls(&rule.decl.body, &mut inner);
                    for callee in inner {
                        if !rule_map.contains_key(callee.as_str())
                            || abstracted_helpers.contains(&callee)
                            || !visited.insert(callee.clone())
                        {
                            continue;
                        }
                        if let Some(callee_rule) = rule_map.get(callee.as_str())
                            && !is_constant_lookup_table(&callee_rule.decl.body)
                            && count_block_ifs(&callee_rule.decl.body) <= 3
                        {
                            compact_rules.insert(callee.clone());
                            worklist.push(callee);
                        }
                    }
                }
            }

            let bound_axioms: Vec<&str> = disc_map
                .iter()
                .filter(|d| d.has_bounds_axiom && transitive_rules.contains(&d.rule_name))
                .map(|d| d.ax_name.as_str())
                .collect();

            if bound_hyps.is_empty() {
                let _ = writeln!(out, " :\n    {body_prop} := by");
            } else {
                let hyps = bound_hyps.join(" → ");
                let _ = writeln!(out, " :\n    {hyps} → {body_prop} := by");
            }
            let touches_calendar = direct_calls.iter().any(|c| is_calendar_builtin_name(c))
                || transitive_rules.iter().any(|rname| {
                    rule_map.get(rname.as_str()).is_some_and(|r| {
                        let mut inner = BTreeSet::new();
                        collect_block_calls(&r.decl.body, &mut inner);
                        inner.iter().any(|c| is_calendar_builtin_name(c))
                    })
                });
            let uses_noncomputable = transitive_rules
                .iter()
                .any(|r| noncomputable_rules.contains(r));
            if touches_calendar
                && !uses_noncomputable
                && vars.len() == 1
                && let Some((lo_day, hi_day_incl, vname)) =
                    extract_single_bounded_date_var(&vars[0])
                && hi_day_incl >= lo_day
                && (hi_day_incl - lo_day) <= 4095
            {
                let count = (hi_day_incl - lo_day + 1).cast_unsigned();
                let mut fuel = 0_u32;
                while (1_u64 << fuel) < count {
                    fuel += 1;
                }
                let pred_prop = if bound_hyps.len() > 1 {
                    format!("{} → {body_prop}", bound_hyps[1..].join(" → "))
                } else {
                    body_prop.clone()
                };
                let _ = writeln!(out, "  intro h_rng");
                let _ = writeln!(
                    out,
                    "  have h_all := jurisForallIntRange_bisect {lo_day} {hi_day_incl} (fun {vname} => decide ({pred_prop})) {fuel} (by decide) (by decide) {vname} h_rng.1 (by omega)"
                );
                out.push_str("  exact of_decide_eq_true h_all\n\n");
                prior_theorems.push((thm_name, direct_rule_calls));
                continue;
            }
            let body_is_conj = matches!(
                &body.kind,
                ExprKind::Binary {
                    op: BinaryOp::And,
                    ..
                }
            );
            let needs_nonneg_first = expr_has_nonlinear_scaled_op(body)
                || transitive_rules.iter().any(|rname| {
                    rule_map
                        .get(rname.as_str())
                        .is_some_and(|r| block_has_nonlinear_scaled_op(&r.decl.body))
                });
            let uses_list_ops = vars.iter().any(|qv| matches!(qv.ty, TypeExpr::List(..)))
                || direct_calls.iter().any(|c| {
                    matches!(
                        c.as_str(),
                        "sum" | "filter" | "len" | "any" | "all" | "fold"
                    )
                })
                || transitive_rules.iter().any(|rname| {
                    rule_map.get(rname.as_str()).is_some_and(|r| {
                        let mut inner = BTreeSet::new();
                        collect_block_calls(&r.decl.body, &mut inner);
                        inner.iter().any(|c| {
                            matches!(
                                c.as_str(),
                                "sum" | "filter" | "len" | "any" | "all" | "fold"
                            )
                        })
                    })
                });
            let shape = ProofShape {
                has_hyps: !bound_hyps.is_empty(),
                body_is_conj,
                uses_list_ops,
                arith: if needs_nonneg_first {
                    ArithProofStrategy::BilinearAndNonnegFirst
                } else {
                    ArithProofStrategy::Standard
                },
            };
            emit_synthesized_proof(
                &mut out,
                shape,
                &enum_vars,
                &direct_rule_calls,
                &compact_rules,
                &transitive_rules,
                &abstracted_helpers,
                &helper_lemmas,
                &bound_axioms,
            );

            // If this theorem characterizes a rule applied directly to all quantified variables
            // (e.g., `raw_dependent_credits(deps) <= ...`), register a `grind_pattern` so later
            // composite theorems automatically instantiate this helper without unfolding it.
            let qvar_names: BTreeSet<&str> = vars.iter().map(|qv| qv.name.as_str()).collect();
            if let Some(pat) = find_grind_pattern_call(body, &qvar_names, &rule_map) {
                let _ = writeln!(out, "grind_pattern {thm_name} => {pat}\n");
            }

            prior_theorems.push((thm_name, direct_rule_calls));
        } else if matches!(&v.kind, VerifyKind::NoZombiePrecedent) {
            let thm_name = format!("verify_{}_{}", idx + 1, sanitize_lean_id(&v.name));
            let _ = writeln!(out, "/-- Precedent verification: \"{}\" -/", v.name);
            if program.holdings.is_empty() {
                let _ = writeln!(out, "theorem {thm_name} : True := trivial\n");
            } else {
                let _ = writeln!(
                    out,
                    "theorem {thm_name} : zombiePrecedents = [] := by decide\n"
                );
            }
        } else if let VerifyKind::NoCircuitSplit { target } = &v.kind {
            let candidates = find_appellate_split_candidates(program, target.as_deref());
            let base_thm = format!("verify_{}_{}", idx + 1, sanitize_lean_id(&v.name));
            if candidates.is_empty() {
                let _ = writeln!(out, "/-- Circuit-split verification: \"{}\" -/", v.name);
                let _ = writeln!(out, "theorem {base_thm} : True := trivial\n");
            } else {
                for (cidx, cand) in candidates.iter().enumerate() {
                    if !cand.executable_compatible {
                        let _ = writeln!(
                            out,
                            "-- [JURIS_NON_LEAN_PROPERTY] doctrinal_circuit_split `{}` vs `{}`: \"{}\" (non-executable doctrinal holdings; not Lean-verified)\n",
                            cand.holding_a, cand.holding_b, v.name
                        );
                        continue;
                    }
                    let (Some(ha), Some(hb)) = (
                        program.find_holding(&cand.holding_a),
                        program.find_holding(&cand.holding_b),
                    ) else {
                        continue;
                    };
                    let thm_name = format!(
                        "{base_thm}_{}_{}_vs_{}",
                        cidx + 1,
                        sanitize_lean_id(&cand.circuit_a),
                        sanitize_lean_id(&cand.circuit_b)
                    );
                    let _ = writeln!(
                        out,
                        "/-- Circuit-split harmonization: `{}` ({}) vs `{}` ({}) on `{}` -/",
                        cand.holding_a, cand.circuit_a, cand.holding_b, cand.circuit_b, cand.target
                    );
                    let _ = write!(out, "theorem {thm_name}");
                    let mut pnames = Vec::new();
                    let mut enum_vars = Vec::new();
                    let mut bound_hyps = Vec::new();
                    let int_vars = BTreeSet::new();
                    for p in &ha.decl.params {
                        let pn = sanitize_lean_id(&p.name);
                        let lt = type_expr_to_lean(&p.ty);
                        if let TypeExpr::Named(n, _) = unwrap_type_expr(&p.ty)
                            && program.enums.contains_key(n)
                        {
                            enum_vars.push(pn.clone());
                        }
                        collect_type_bound_hyps(
                            &p.ty,
                            &pn,
                            program,
                            &disc_map,
                            &mut disc_cursor,
                            &int_vars,
                            &lean_ctx,
                            &mut bound_hyps,
                        );
                        let _ = write!(out, " ({pn} : {lt})");
                        pnames.push(pn);
                    }
                    let first_id = sanitize_lean_id(&ha.name);
                    let second_id = sanitize_lean_id(&hb.name);
                    let arg_list = if pnames.is_empty() {
                        String::new()
                    } else {
                        format!(" {}", pnames.join(" "))
                    };
                    let eq_goal = format!("{first_id}{arg_list} = {second_id}{arg_list}");
                    if bound_hyps.is_empty() {
                        let _ = writeln!(out, " :\n    {eq_goal} := by");
                    } else {
                        let _ =
                            writeln!(out, " :\n    {} → {eq_goal} := by", bound_hyps.join(" → "));
                    }
                    let mut unfold = BTreeSet::new();
                    unfold.insert(ha.name.clone());
                    unfold.insert(hb.name.clone());
                    if let Some(b) = &ha.decl.body {
                        let mut calls = BTreeSet::new();
                        collect_block_calls(b, &mut calls);
                        unfold.extend(collect_transitive_rules(&calls, &rule_map));
                    }
                    if let Some(b) = &hb.decl.body {
                        let mut calls = BTreeSet::new();
                        collect_block_calls(b, &mut calls);
                        unfold.extend(collect_transitive_rules(&calls, &rule_map));
                    }
                    let shape = ProofShape {
                        has_hyps: !bound_hyps.is_empty(),
                        body_is_conj: false,
                        uses_list_ops: false,
                        arith: ArithProofStrategy::Standard,
                    };
                    emit_synthesized_proof(
                        &mut out,
                        shape,
                        &enum_vars,
                        &unfold,
                        &unfold,
                        &unfold,
                        &BTreeSet::new(),
                        &[],
                        &[],
                    );
                }
            }
        } else if let VerifyKind::PreemptionSound { target } = &v.kind {
            let base_thm = format!("verify_{}_{}", idx + 1, sanitize_lean_id(&v.name));
            let mut pairs: Vec<(&CheckedRule, &CheckedRule, PreemptionMode)> = Vec::new();
            for lower in &program.rules {
                for base_name in lower.decl.overrides.iter().chain(lower.decl.amends.iter()) {
                    if target.as_deref().is_some_and(|t| t != base_name) {
                        continue;
                    }
                    for higher in &program.rules {
                        if &higher.name != base_name
                            || lower.authority.rank() >= higher.authority.rank()
                        {
                            continue;
                        }
                        let mode = higher.preemption.normalize(higher.non_derogable);
                        if matches!(mode, PreemptionMode::Floor | PreemptionMode::Ceiling) {
                            pairs.push((lower, higher, mode));
                        }
                    }
                }
            }
            if pairs.is_empty() {
                let label = target
                    .as_deref()
                    .map_or_else(|| "all floor/ceiling rules".to_string(), str::to_string);
                let _ = writeln!(
                    out,
                    "/-- 3D Preemption soundness verification ({label}, 0 overrides): \"{}\" -/",
                    v.name
                );
                let _ = writeln!(out, "theorem {base_thm} : True := trivial\n");
            } else {
                for (pidx, (lower, higher, mode)) in pairs.iter().enumerate() {
                    let thm_name = format!(
                        "{base_thm}_{}_{}_vs_{}",
                        pidx + 1,
                        sanitize_lean_id(&lower.name),
                        sanitize_lean_id(&higher.name)
                    );
                    let _ = writeln!(
                        out,
                        "/-- 3D Preemption soundness ({mode}): `{}` ({}) vs `{}` ({}) -/",
                        lower.name, lower.authority, higher.name, higher.authority
                    );
                    let params_compatible = lower.param_types.len() == higher.param_types.len()
                        && lower
                            .param_types
                            .iter()
                            .zip(&higher.param_types)
                            .all(|((_, ta), (_, tb))| ta.base_type() == tb.base_type());
                    let ret_compatible =
                        lower.return_type.base_type() == higher.return_type.base_type();
                    if !params_compatible || !ret_compatible {
                        let _ = writeln!(
                            out,
                            "theorem {thm_name} : False := by decide -- signature mismatch between `{}` and `{}`\n",
                            lower.name, higher.name
                        );
                        continue;
                    }
                    let _ = write!(out, "theorem {thm_name}");
                    let mut pnames = Vec::new();
                    let mut enum_vars = Vec::new();
                    let mut bound_hyps = Vec::new();
                    let mut int_vars = BTreeSet::new();
                    for (hp, lp) in higher.decl.params.iter().zip(&lower.decl.params) {
                        let pn = sanitize_lean_id(&hp.name);
                        let lt = type_expr_to_lean(&hp.ty);
                        if lt == "Int" {
                            int_vars.insert(hp.name.clone());
                        }
                        if let TypeExpr::Named(n, _) = unwrap_type_expr(&hp.ty)
                            && program.enums.contains_key(n)
                        {
                            enum_vars.push(pn.clone());
                        }
                        let widened_ty = widen_type_expr(&hp.ty, &lp.ty);
                        collect_type_bound_hyps(
                            &widened_ty,
                            &pn,
                            program,
                            &disc_map,
                            &mut disc_cursor,
                            &int_vars,
                            &lean_ctx,
                            &mut bound_hyps,
                        );
                        let _ = write!(out, " ({pn} : {lt})");
                        pnames.push(pn);
                    }
                    let lower_id = sanitize_lean_id(&lower.name);
                    let higher_id = sanitize_lean_id(&higher.name);
                    let arg_list = if pnames.is_empty() {
                        String::new()
                    } else {
                        format!(" {}", pnames.join(" "))
                    };
                    let op = if *mode == PreemptionMode::Floor {
                        "≥"
                    } else {
                        "≤"
                    };
                    let goal = format!("({lower_id}{arg_list}) {op} ({higher_id}{arg_list})");
                    if bound_hyps.is_empty() {
                        let _ = writeln!(out, " :\n    {goal} := by");
                    } else {
                        let _ = writeln!(out, " :\n    {} → {goal} := by", bound_hyps.join(" → "));
                    }
                    let mut direct = BTreeSet::new();
                    direct.insert(lower.name.clone());
                    direct.insert(higher.name.clone());
                    let transitive = collect_transitive_rules(&direct, &rule_map);
                    let bound_axioms: Vec<&str> = disc_map
                        .iter()
                        .filter(|d| d.has_bounds_axiom && transitive.contains(&d.rule_name))
                        .map(|d| d.ax_name.as_str())
                        .collect();
                    let shape = ProofShape {
                        has_hyps: !bound_hyps.is_empty(),
                        body_is_conj: false,
                        uses_list_ops: false,
                        arith: ArithProofStrategy::Standard,
                    };
                    emit_synthesized_proof(
                        &mut out,
                        shape,
                        &enum_vars,
                        &direct,
                        &transitive,
                        &transitive,
                        &BTreeSet::new(),
                        &[],
                        &bound_axioms,
                    );
                }
            }
        } else if let VerifyKind::DeonticConsistent { target } = &v.kind {
            let _ = writeln!(
                out,
                "-- [JURIS_NON_LEAN_PROPERTY] deontic_consistent `{target}`: \"{}\" (verified by Z3 K-step model checker, not Lean 4)\n",
                v.name
            );
        } else if matches!(&v.kind, VerifyKind::NoConflicts) {
            let _ = writeln!(
                out,
                "-- [JURIS_NON_LEAN_PROPERTY] no_conflicts: \"{}\" (verified by juris-core bitemporal analyzer, not Lean 4)\n",
                v.name
            );
        } else if let VerifyKind::ForbidRetroactive { domain } = &v.kind {
            let dlabel = domain.as_deref().unwrap_or("all");
            let _ = writeln!(
                out,
                "-- [JURIS_NON_LEAN_PROPERTY] forbid_retroactive `{dlabel}`: \"{}\" (verified by juris-core bitemporal analyzer, not Lean 4)\n",
                v.name
            );
        }
    }

    let _ = writeln!(out, "end Juris.{module_title}");
    out
}

fn emit_precedent_section(
    out: &mut String,
    program: &CheckedProgram,
    disc_map: &[DiscAxiomInfo],
    disc_cursor: &mut usize,
    lean_ctx: &LeanEmitCtx,
) {
    out.push_str(
        "inductive CourtTier where
  | Trial (district : String)
  | Appellate (circuit : String)
  | SupremeCourt
  deriving DecidableEq, Repr

inductive PrecedentStatus where
  | GoodLaw
  | Overruled (byHolding : String)
  | AbrogatedByStatute (byStatute : String)
  deriving DecidableEq, Repr

structure HoldingMeta where
  name : String
  court : CourtTier
  status : PrecedentStatus
  follows : List String
  overrules : List String
  deriving DecidableEq, Repr

",
    );

    out.push_str("def allHoldings : List HoldingMeta := [\n");
    for (idx, h) in program.holdings.iter().enumerate() {
        let court_expr = match &h.court {
            CourtTier::SupremeCourt => "CourtTier.SupremeCourt".to_string(),
            CourtTier::Appellate(c) => {
                format!("CourtTier.Appellate \"{}\"", c.as_deref().unwrap_or(""))
            }
            CourtTier::Trial(d) => {
                format!("CourtTier.Trial \"{}\"", d.as_deref().unwrap_or(""))
            }
        };
        let status_expr = match &h.status {
            PrecedentStatus::GoodLaw => "PrecedentStatus.GoodLaw".to_string(),
            PrecedentStatus::Overruled { by, .. } => {
                format!("PrecedentStatus.Overruled \"{}\"", by.replace('"', "\\\""))
            }
            PrecedentStatus::AbrogatedByStatute { by, .. } => {
                format!(
                    "PrecedentStatus.AbrogatedByStatute \"{}\"",
                    by.replace('"', "\\\"")
                )
            }
        };
        let follows_list = h
            .follows
            .iter()
            .map(|s| format!("\"{}\"", s.replace('"', "\\\"")))
            .collect::<Vec<_>>()
            .join(", ");
        let overrules_list = h
            .overrules
            .iter()
            .map(|s| format!("\"{}\"", s.replace('"', "\\\"")))
            .collect::<Vec<_>>()
            .join(", ");
        let comma = if idx + 1 < program.holdings.len() {
            ","
        } else {
            ""
        };
        let _ = writeln!(
            out,
            "  {{ name := \"{}\", court := {court_expr}, status := {status_expr}, follows := [{follows_list}], overrules := [{overrules_list}] }}{comma}",
            h.name.replace('"', "\\\"")
        );
    }
    out.push_str("]\n\n");

    out.push_str("def allPrecedentDependents : List (String × String × List String) := [\n");
    let mut deps: Vec<(&str, &str, &[String])> = Vec::new();
    for r in &program.rules {
        if !r.decl.follows.is_empty() {
            deps.push(("rule", &r.name, &r.decl.follows));
        }
    }
    for interp in &program.interpretations {
        if !interp.follows.is_empty() {
            deps.push(("interpretation", &interp.name, &interp.follows));
        }
    }
    for (idx, (kind, name, follows)) in deps.iter().enumerate() {
        let flist = follows
            .iter()
            .map(|s| format!("\"{}\"", s.replace('"', "\\\"")))
            .collect::<Vec<_>>()
            .join(", ");
        let comma = if idx + 1 < deps.len() { "," } else { "" };
        let _ = writeln!(
            out,
            "  (\"{kind}\", \"{}\", [{flist}]){comma}",
            name.replace('"', "\\\"")
        );
    }
    out.push_str("]\n\n");
    out.push_str(
        "def isDeadPrecedentStatus : PrecedentStatus → Bool
  | PrecedentStatus.GoodLaw => false
  | PrecedentStatus.Overruled _ => true
  | PrecedentStatus.AbrogatedByStatute _ => true

def findHoldingMeta (target : String) : Option HoldingMeta :=
  allHoldings.find? (fun h => h.name == target)

def reachesDeadHolding : Nat → List String → Bool
  | 0, _ => false
  | fuel + 1, targets =>
    targets.any (fun t =>
      match findHoldingMeta t with
      | none => false
      | some hm => isDeadPrecedentStatus hm.status || reachesDeadHolding fuel hm.follows)

def zombiePrecedents : List String :=
  let fuel := allHoldings.length + 1
  let holdingZombies := allHoldings.filterMap (fun h =>
    if !isDeadPrecedentStatus h.status && reachesDeadHolding fuel h.follows then
      some s!\"holding::{h.name}\"
    else
      none)
  let depZombies := allPrecedentDependents.filterMap (fun (kind, name, follows) =>
    if reachesDeadHolding fuel follows then
      some s!\"{kind}::{name}\"
    else
      none)
  holdingZombies ++ depZombies

",
    );

    // Emit executable judicial holdings as total Lean 4 defs
    for h in &program.holdings {
        let (Some(body), Some(ret_expr)) = (&h.decl.body, &h.decl.return_type) else {
            continue;
        };
        if let Some(c) = &h.decl.cite {
            let _ = writeln!(out, "/-- Case-law holding ({}) — Citation: {c} -/", h.court);
        } else {
            let _ = writeln!(out, "/-- Case-law holding ({}) -/", h.court);
        }
        let mut h_ctx = lean_ctx.clone();
        let mut int_vars = BTreeSet::new();
        let hid = sanitize_lean_id(&h.name);
        let _ = write!(out, "def {hid}");
        for p in &h.decl.params {
            let pn = sanitize_lean_id(&p.name);
            let lt = type_expr_to_lean(&p.ty);
            if lt == "Int" {
                int_vars.insert(p.name.clone());
            }
            match unwrap_type_expr(&p.ty) {
                TypeExpr::Named(n, _) if n == "Date" => {
                    h_ctx.date_vars.insert(p.name.clone());
                }
                TypeExpr::Named(n, _) if n == "Duration" => {
                    h_ctx.dur_vars.insert(p.name.clone());
                }
                TypeExpr::Map(_, _, _) => {
                    h_ctx.map_vars.insert(p.name.clone());
                }
                _ => {}
            }
            let _ = write!(out, " ({pn} : {lt})");
        }
        let ret_lean = type_expr_to_lean(ret_expr);
        let _ = writeln!(out, " : {ret_lean} :=");
        let body_str = emit_block_lean(body, disc_map, disc_cursor, false, &int_vars, &h_ctx);
        let _ = writeln!(out, "  {body_str}\n");
    }
}

/// Kernel-verify a generated Lean 4 source module using the local `lean` binary (if installed).
///
/// Never claims `verified == true` when `lean` is unavailable or when any `sorry` warning appears.
pub fn verify_lean4(lean_source: &str) -> LeanVerifyReport {
    let non_lean_properties: Vec<String> = lean_source
        .lines()
        .filter_map(|line| {
            line.trim()
                .strip_prefix("-- [JURIS_NON_LEAN_PROPERTY]")
                .map(|rest| rest.trim().to_string())
        })
        .collect();
    let Some(lean_bin) = find_lean_binary() else {
        return LeanVerifyReport {
            verified: false,
            lean_available: false,
            lean_version: None,
            sorry_count: 0,
            warnings: Vec::new(),
            errors: vec!["`lean` binary not found on PATH or in ~/.elan/bin/lean".to_string()],
            non_lean_properties,
        };
    };

    let lean_version = Command::new(&lean_bin)
        .arg("--version")
        .output()
        .ok()
        .filter(|o| o.status.success())
        .map(|o| String::from_utf8_lossy(&o.stdout).trim().to_string());

    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    let temp_path = std::env::temp_dir().join(format!(
        "juris_lean_check_{}_{nanos}.lean",
        std::process::id()
    ));
    if let Err(e) = std::fs::write(&temp_path, lean_source) {
        return LeanVerifyReport {
            verified: false,
            lean_available: true,
            lean_version,
            sorry_count: 0,
            warnings: Vec::new(),
            errors: vec![format!("failed to write temporary Lean file: {e}")],
            non_lean_properties,
        };
    }

    let output = Command::new(&lean_bin).arg(&temp_path).output();
    let _ = std::fs::remove_file(&temp_path);

    let output = match output {
        Ok(o) => o,
        Err(e) => {
            return LeanVerifyReport {
                verified: false,
                lean_available: true,
                lean_version,
                sorry_count: 0,
                warnings: Vec::new(),
                errors: vec![format!("failed to invoke `{lean_bin}`: {e}")],
                non_lean_properties,
            };
        }
    };

    let combined = format!(
        "{}\n{}",
        String::from_utf8_lossy(&output.stdout),
        String::from_utf8_lossy(&output.stderr)
    );

    let mut sorry_count = 0usize;
    let mut warnings = Vec::new();
    let mut errors = Vec::new();

    for line in combined.lines().map(str::trim).filter(|l| !l.is_empty()) {
        if line.contains("declaration uses `sorry`") || line.contains("declaration uses 'sorry'") {
            sorry_count += 1;
        } else if line.contains(": warning:") {
            warnings.push(line.to_string());
        } else if line.contains(": error:") {
            errors.push(line.to_string());
        }
    }

    if !output.status.success() && errors.is_empty() {
        errors.push(format!(
            "lean exited with status {}: {}",
            output.status,
            combined.trim()
        ));
    }

    let verified = output.status.success() && errors.is_empty() && sorry_count == 0;
    LeanVerifyReport {
        verified,
        lean_available: true,
        lean_version,
        sorry_count,
        warnings,
        errors,
        non_lean_properties,
    }
}

fn find_lean_binary() -> Option<String> {
    if Command::new("lean")
        .arg("--version")
        .output()
        .is_ok_and(|o| o.status.success())
    {
        return Some("lean".to_string());
    }
    if let Ok(home) = std::env::var("HOME") {
        let elan_lean = format!("{home}/.elan/bin/lean");
        if Command::new(&elan_lean)
            .arg("--version")
            .output()
            .is_ok_and(|o| o.status.success())
        {
            return Some(elan_lean);
        }
    }
    None
}

#[allow(clippy::too_many_arguments)]
fn emit_synthesized_proof(
    out: &mut String,
    shape: ProofShape,
    enum_vars: &[String],
    direct_rules: &BTreeSet<String>,
    compact_rules: &BTreeSet<String>,
    transitive_rules: &BTreeSet<String>,
    abstracted_helpers: &BTreeSet<String>,
    helper_lemmas: &[String],
    bound_axioms: &[&str],
) {
    if shape.has_hyps {
        out.push_str("  intros\n");
    }
    for (i, ax) in bound_axioms.iter().enumerate() {
        let _ = writeln!(out, "  have h_disc_bound_{} := {ax}_bounds", i + 1);
    }
    let opaque_builtins = [
        "jurisMin",
        "jurisMax",
        "jurisClamp",
        "jurisAbs",
        "jurisDaysBetween",
        "jurisPresumed",
        "ExactNum",
    ];
    let linear_builtins = [
        "jurisMin",
        "jurisMax",
        "jurisClamp",
        "jurisAbs",
        "jurisFloorDollars",
        "jurisCeilDollars",
        "jurisRoundHalfUp",
        "jurisDaysBetween",
        "jurisPresumed",
        "ExactNum",
    ];
    let mut full_targets: Vec<String> = Vec::new();
    let mut nonneg_targets: Vec<String> = Vec::new();
    for r in transitive_rules {
        let sid = sanitize_lean_id(r);
        full_targets.push(sid.clone());
        nonneg_targets.push(sid);
    }
    full_targets.extend(linear_builtins.iter().map(|s| (*s).to_string()));
    full_targets.push("jurisMulScaled".to_string());
    full_targets.push("jurisDivScaled".to_string());
    nonneg_targets.extend(linear_builtins.iter().map(|s| (*s).to_string()));

    let mut compact_opaque_targets: Vec<String> =
        compact_rules.iter().map(|r| sanitize_lean_id(r)).collect();
    compact_opaque_targets.extend(opaque_builtins.iter().map(|s| (*s).to_string()));
    let compact_opaque_joined = compact_opaque_targets.join(", ");

    let mut direct_opaque_targets: Vec<String> = direct_rules
        .iter()
        .filter(|r| !abstracted_helpers.contains(*r))
        .map(|r| sanitize_lean_id(r))
        .collect();
    if direct_opaque_targets.is_empty() {
        direct_opaque_targets.extend(direct_rules.iter().map(|r| sanitize_lean_id(r)));
    }
    direct_opaque_targets.extend(opaque_builtins.iter().map(|s| (*s).to_string()));
    let direct_opaque_joined = direct_opaque_targets.join(", ");

    let mut open_groups = 0usize;
    for ev in enum_vars {
        let _ = writeln!(out, "  cases {ev} <;> (");
        open_groups += 1;
    }
    if shape.body_is_conj {
        let pad = "  ".repeat(open_groups + 1);
        let _ = writeln!(out, "{pad}constructor <;> (");
        open_groups += 1;
    }
    let indent = "  ".repeat(open_groups + 1);

    let emit_list_arms = |out: &mut String, indent: &str, targets: &str| {
        if shape.uses_list_ops {
            let _ = writeln!(out, "{indent}| rfl");
            let _ = writeln!(
                out,
                "{indent}| (dsimp only [{targets}] at *; apply jurisSum_nonneg; intro _x _hx; simp only [jurisAll, List.all_eq_true, Bool.and_eq_true, decide_eq_true_eq] at *; grind)"
            );
            let _ = writeln!(
                out,
                "{indent}| (dsimp only [{targets}] at *; apply jurisSum_filter_le; intro _x _hx; simp only [jurisAll, List.all_eq_true, Bool.and_eq_true, decide_eq_true_eq] at *; grind)"
            );
            let _ = writeln!(
                out,
                "{indent}| (dsimp only [{targets}] at *; apply jurisSum_mono; intro _x _hx; simp only [jurisAll, List.all_eq_true, Bool.and_eq_true, decide_eq_true_eq] at *; grind)"
            );
            let _ = writeln!(
                out,
                "{indent}| (dsimp only [{targets}] at *; apply jurisSum_le_mul_len; intro _x _hx; simp only [jurisAll, List.all_eq_true, Bool.and_eq_true, decide_eq_true_eq] at *; grind)"
            );
            let _ = writeln!(
                out,
                "{indent}| (dsimp only [{targets}] at *; apply jurisSum_le_cap_mul_len; intro _x _hx; simp only [jurisAll, List.all_eq_true, Bool.and_eq_true, decide_eq_true_eq] at *; grind)"
            );
        }
    };

    let full_joined = full_targets.join(", ");
    let nonneg_joined = nonneg_targets.join(", ");

    if !helper_lemmas.is_empty() && !abstracted_helpers.is_empty() {
        let mut modular_targets: Vec<String> = transitive_rules
            .iter()
            .filter(|r| !abstracted_helpers.contains(*r))
            .map(|r| sanitize_lean_id(r))
            .collect();
        modular_targets.extend(linear_builtins.iter().map(|s| (*s).to_string()));
        modular_targets.push("jurisMulScaled".to_string());
        modular_targets.push("jurisDivScaled".to_string());
        let mod_joined = modular_targets.join(", ");
        let helpers_joined = helper_lemmas.join(", ");
        let _ = writeln!(out, "{indent}first");
        let _ = writeln!(out, "{indent}| rfl");
        if transitive_rules.is_empty() {
            let _ = writeln!(out, "{indent}| grind");
        }
        let _ = writeln!(
            out,
            "{indent}| (dsimp only [{direct_opaque_joined}] at *; grind (splits := 16) [{helpers_joined}])"
        );
        if compact_opaque_joined != direct_opaque_joined {
            let _ = writeln!(
                out,
                "{indent}| (dsimp only [{compact_opaque_joined}] at *; grind (splits := 16) [{helpers_joined}])"
            );
        }
        let _ = writeln!(
            out,
            "{indent}| (dsimp only [{mod_joined}] at *; grind [{helpers_joined}])"
        );
        if shape.arith == ArithProofStrategy::BilinearAndNonnegFirst {
            let mut helper_apply_arms = String::new();
            for h in helper_lemmas {
                let _ = write!(helper_apply_arms, " | (apply {h} <;> grind)");
            }
            let subgoal_solver = format!(
                "(first | grind [{helpers_joined}]{helper_apply_arms} | (try dsimp only [{full_joined}] at *; grind [{helpers_joined}]))"
            );
            let _ = writeln!(
                out,
                "{indent}| (dsimp only [{mod_joined}] at *; apply jurisScaledProd_mono <;> {subgoal_solver})"
            );
            let _ = writeln!(
                out,
                "{indent}| (dsimp only [{mod_joined}] at *; apply jurisScaledProd_mono_comm <;> {subgoal_solver})"
            );
        }
        let _ = writeln!(out, "{indent}| (dsimp only [{nonneg_joined}] at *; grind)");
        if shape.arith == ArithProofStrategy::BilinearAndNonnegFirst {
            let _ = writeln!(
                out,
                "{indent}| (dsimp only [{full_joined}] at *; apply jurisScaledProd_mono <;> grind)"
            );
            let _ = writeln!(
                out,
                "{indent}| (dsimp only [{full_joined}] at *; apply jurisScaledProd_mono_comm <;> grind)"
            );
        }
        emit_list_arms(out, &indent, &nonneg_joined);
        let _ = writeln!(
            out,
            "{indent}| (simp only [{full_joined}, jurisMapGetOr, jurisMapContains, jurisMapInsert, jurisAny, jurisAll, jurisFilter, List.any, List.foldl] at *; first | rfl | grind | (simp_all; omega))"
        );
        let _ = writeln!(
            out,
            "{indent}| (dsimp only [{full_joined}] at *; first | grind | (simp_all; omega) | decide)"
        );
    } else if shape.arith == ArithProofStrategy::BilinearAndNonnegFirst {
        let _ = writeln!(out, "{indent}first");
        let _ = writeln!(out, "{indent}| rfl");
        if transitive_rules.is_empty() {
            let _ = writeln!(out, "{indent}| grind");
        }
        let _ = writeln!(out, "{indent}| (dsimp only [{nonneg_joined}] at *; grind)");
        let _ = writeln!(
            out,
            "{indent}| (dsimp only [{full_joined}] at *; apply jurisScaledProd_mono <;> grind)"
        );
        let _ = writeln!(
            out,
            "{indent}| (dsimp only [{full_joined}] at *; apply jurisScaledProd_mono_comm <;> grind)"
        );
        let _ = writeln!(out, "{indent}| (dsimp only [{full_joined}] at *; grind)");
        emit_list_arms(out, &indent, &nonneg_joined);
        let _ = writeln!(
            out,
            "{indent}| (dsimp only [{full_joined}] at *; simp_all; omega)"
        );
        let _ = writeln!(out, "{indent}| (dsimp only [{full_joined}] at *; decide)");
    } else {
        let _ = writeln!(out, "{indent}first");
        let _ = writeln!(out, "{indent}| rfl");
        if transitive_rules.is_empty() {
            let _ = writeln!(out, "{indent}| grind");
        }
        if compact_rules.len() < transitive_rules.len() {
            let _ = writeln!(
                out,
                "{indent}| (dsimp only [{direct_opaque_joined}] at *; grind)"
            );
            if compact_opaque_joined != direct_opaque_joined {
                let _ = writeln!(
                    out,
                    "{indent}| (dsimp only [{compact_opaque_joined}] at *; grind)"
                );
            }
        }
        let _ = writeln!(out, "{indent}| (dsimp only [{full_joined}] at *; grind)");
        let _ = writeln!(out, "{indent}| (dsimp only [{nonneg_joined}] at *; grind)");
        let _ = writeln!(
            out,
            "{indent}| (simp only [{full_joined}, jurisMapGetOr, jurisMapContains, jurisMapInsert, jurisAny, jurisAll, jurisFilter, List.any, List.foldl] at *; first | rfl | grind | (simp_all; omega))"
        );
        emit_list_arms(out, &indent, &nonneg_joined);
        let _ = writeln!(
            out,
            "{indent}| (dsimp only [{full_joined}] at *; simp_all; omega)"
        );
        let _ = writeln!(out, "{indent}| (dsimp only [{full_joined}] at *; decide)");
    }

    for i in (0..open_groups).rev() {
        let pad = "  ".repeat(i + 1);
        let _ = writeln!(out, "{pad})");
    }
    out.push('\n');
}

fn widen_type_expr(higher: &TypeExpr, lower: &TypeExpr) -> TypeExpr {
    match (higher, lower) {
        (
            TypeExpr::Bounded {
                inner: h_inner,
                min: h_min,
                max: h_max,
                inclusive: h_inc,
                span,
            },
            TypeExpr::Bounded {
                min: l_min,
                max: l_max,
                inclusive: l_inc,
                ..
            },
        ) => {
            let (Some(hv_lo), Some(lv_lo), Some(hv_hi), Some(lv_hi)) = (
                expr_scaled_bound(h_min),
                expr_scaled_bound(l_min),
                expr_scaled_bound(h_max),
                expr_scaled_bound(l_max),
            ) else {
                return (**h_inner).clone();
            };
            let min = if lv_lo < hv_lo {
                l_min.clone()
            } else {
                h_min.clone()
            };
            let (max, inclusive) = match lv_hi.cmp(&hv_hi) {
                std::cmp::Ordering::Greater => (l_max.clone(), *l_inc),
                std::cmp::Ordering::Less => (h_max.clone(), *h_inc),
                std::cmp::Ordering::Equal => (h_max.clone(), *h_inc || *l_inc),
            };
            TypeExpr::Bounded {
                inner: h_inner.clone(),
                min,
                max,
                inclusive,
                span: span.clone(),
            }
        }
        (TypeExpr::Bounded { inner, .. }, _) | (_, TypeExpr::Bounded { inner, .. }) => {
            (**inner).clone()
        }
        _ => higher.clone(),
    }
}

fn expr_scaled_bound(expr: &Expr) -> Option<i128> {
    match &expr.kind {
        ExprKind::IntLit(i) => Some(*i),
        ExprKind::DateLit(d) => Some(i128::from(days_from_civil(*d))),
        ExprKind::DecimalLit(s)
        | ExprKind::MoneyLit { amount: s, .. }
        | ExprKind::PhysicalLit { amount: s, .. } => {
            ExactDecimal::parse(s).ok().map(ExactDecimal::raw)
        }
        ExprKind::PercentLit(s) => ExactDecimal::parse_percent(s).ok().map(ExactDecimal::raw),
        ExprKind::Unary {
            op: UnaryOp::Neg,
            expr: inner,
        } => expr_scaled_bound(inner).map(|v| -v),
        _ => None,
    }
}

fn emit_grind_pattern_arg<'a>(
    arg: &'a Expr,
    qvars: &BTreeSet<&str>,
    seen: &mut BTreeSet<&'a str>,
) -> Option<String> {
    match &arg.kind {
        ExprKind::Ident(v) if qvars.contains(v.as_str()) => {
            seen.insert(v.as_str());
            Some(sanitize_lean_id(v))
        }
        ExprKind::BoolLit(b) => Some(if *b { "true" } else { "false" }.to_string()),
        ExprKind::StructLit { name, fields } if !fields.is_empty() => {
            let mut parts = Vec::with_capacity(fields.len());
            for (k, v) in fields {
                let val_str = emit_grind_pattern_arg(v, qvars, seen)?;
                parts.push(format!("{} := {val_str}", sanitize_lean_id(k)));
            }
            Some(format!(
                "({{ {} }} : {})",
                parts.join(", "),
                sanitize_lean_id(name)
            ))
        }
        _ => None,
    }
}

fn find_grind_pattern_call(
    expr: &Expr,
    qvars: &BTreeSet<&str>,
    rule_map: &BTreeMap<&str, &CheckedRule>,
) -> Option<String> {
    if qvars.is_empty() {
        return None;
    }
    match &expr.kind {
        ExprKind::Call { callee, args } => {
            if let ExprKind::Ident(fname) = &callee.kind
                && rule_map.contains_key(fname.as_str())
                && !args.is_empty()
            {
                let mut seen = BTreeSet::new();
                let mut arg_ids = Vec::with_capacity(args.len());
                let mut all_ok = true;
                for a in args {
                    if let Some(s) = emit_grind_pattern_arg(a, qvars, &mut seen) {
                        arg_ids.push(s);
                    } else {
                        all_ok = false;
                        break;
                    }
                }
                if all_ok && seen.len() == qvars.len() {
                    return Some(format!("{} {}", sanitize_lean_id(fname), arg_ids.join(" ")));
                }
            }
            args.iter()
                .find_map(|a| find_grind_pattern_call(a, qvars, rule_map))
        }
        ExprKind::Binary { left, right, .. } => find_grind_pattern_call(left, qvars, rule_map)
            .or_else(|| find_grind_pattern_call(right, qvars, rule_map)),
        ExprKind::Unary { expr: inner, .. } => find_grind_pattern_call(inner, qvars, rule_map),
        _ => None,
    }
}

#[allow(clippy::too_many_arguments)]
fn collect_type_bound_hyps(
    ty: &TypeExpr,
    expr_path: &str,
    program: &CheckedProgram,
    disc_map: &[DiscAxiomInfo],
    disc_cursor: &mut usize,
    int_vars: &BTreeSet<String>,
    lean_ctx: &LeanEmitCtx,
    out: &mut Vec<String>,
) {
    match ty {
        TypeExpr::Bounded {
            min,
            max,
            inclusive,
            ..
        } => {
            let lo = emit_expr_lean(min, disc_map, disc_cursor, false, int_vars, lean_ctx);
            let hi = emit_expr_lean(max, disc_map, disc_cursor, false, int_vars, lean_ctx);
            let op = if *inclusive { "≤" } else { "<" };
            out.push(format!("({lo} ≤ {expr_path} ∧ {expr_path} {op} {hi})"));
        }
        TypeExpr::Named(sname, _) => {
            if let Some(sinfo) = program.structs.get(sname) {
                for field in &sinfo.decl.fields {
                    let fpath = format!("{expr_path}.{}", sanitize_lean_id(&field.name));
                    collect_type_bound_hyps(
                        &field.ty,
                        &fpath,
                        program,
                        disc_map,
                        disc_cursor,
                        int_vars,
                        lean_ctx,
                        out,
                    );
                }
            }
        }
        TypeExpr::Proven { inner, .. } => {
            collect_type_bound_hyps(
                inner,
                &format!("{expr_path}.val"),
                program,
                disc_map,
                disc_cursor,
                int_vars,
                lean_ctx,
                out,
            );
        }
        _ => {}
    }
}

fn is_constant_lookup_table(block: &Block) -> bool {
    block.stmts.is_empty()
        && block
            .tail
            .as_deref()
            .is_some_and(|e| count_expr_ifs(e) >= 3 && expr_returns_only_literals(e))
}

fn expr_returns_only_literals(expr: &Expr) -> bool {
    match &expr.kind {
        ExprKind::IntLit(_)
        | ExprKind::DecimalLit(_)
        | ExprKind::MoneyLit { .. }
        | ExprKind::PercentLit(_)
        | ExprKind::DateLit(_)
        | ExprKind::DurationLit { .. }
        | ExprKind::PhysicalLit { .. }
        | ExprKind::BoolLit(_)
        | ExprKind::StringLit(_)
        | ExprKind::Path(_) => true,
        ExprKind::If {
            then_branch,
            else_branch,
            ..
        } => {
            then_branch.stmts.is_empty()
                && then_branch
                    .tail
                    .as_deref()
                    .is_some_and(expr_returns_only_literals)
                && else_branch
                    .as_deref()
                    .is_some_and(expr_returns_only_literals)
        }
        ExprKind::Block(b) => {
            b.stmts.is_empty() && b.tail.as_deref().is_some_and(expr_returns_only_literals)
        }
        ExprKind::Match { arms, .. } => arms.iter().all(|a| expr_returns_only_literals(&a.body)),
        _ => false,
    }
}

fn count_block_ifs(block: &Block) -> usize {
    let mut n = 0usize;
    for stmt in &block.stmts {
        match stmt {
            Stmt::Let { value, .. } | Stmt::Return { value, .. } => {
                n += count_expr_ifs(value);
            }
            Stmt::Require {
                cond, else_expr, ..
            } => {
                n += 1 + count_expr_ifs(cond) + count_expr_ifs(else_expr);
            }
            Stmt::Expr { expr, .. } => n += count_expr_ifs(expr),
        }
    }
    if let Some(tail) = &block.tail {
        n += count_expr_ifs(tail);
    }
    n
}

fn count_expr_ifs(expr: &Expr) -> usize {
    match &expr.kind {
        ExprKind::If {
            cond,
            then_branch,
            else_branch,
        } => {
            1 + count_expr_ifs(cond)
                + count_block_ifs(then_branch)
                + else_branch.as_deref().map_or(0, count_expr_ifs)
        }
        ExprKind::Block(b) => count_block_ifs(b),
        ExprKind::Binary { left, right, .. } => count_expr_ifs(left) + count_expr_ifs(right),
        ExprKind::Unary { expr: inner, .. } => count_expr_ifs(inner),
        ExprKind::Call { args, .. } => args.iter().map(count_expr_ifs).sum(),
        ExprKind::Match { scrutinee, arms } => {
            count_expr_ifs(scrutinee)
                + arms
                    .iter()
                    .map(|a| 1 + count_expr_ifs(&a.body))
                    .sum::<usize>()
        }
        _ => 0,
    }
}

fn flatten_and_conjuncts(expr: &Expr) -> Vec<&Expr> {
    fn go<'a>(e: &'a Expr, out: &mut Vec<&'a Expr>) {
        if let ExprKind::Binary {
            op: BinaryOp::And,
            left,
            right,
        } = &e.kind
        {
            go(left, out);
            go(right, out);
        } else {
            out.push(e);
        }
    }
    let mut out = Vec::new();
    go(expr, &mut out);
    out
}

fn block_has_nonlinear_scaled_op(block: &Block) -> bool {
    for stmt in &block.stmts {
        let hit = match stmt {
            Stmt::Let { value, .. } | Stmt::Return { value, .. } => {
                expr_has_nonlinear_scaled_op(value)
            }
            Stmt::Require {
                cond, else_expr, ..
            } => expr_has_nonlinear_scaled_op(cond) || expr_has_nonlinear_scaled_op(else_expr),
            Stmt::Expr { expr, .. } => expr_has_nonlinear_scaled_op(expr),
        };
        if hit {
            return true;
        }
    }
    block
        .tail
        .as_deref()
        .is_some_and(expr_has_nonlinear_scaled_op)
}

fn expr_has_nonlinear_scaled_op(expr: &Expr) -> bool {
    match &expr.kind {
        ExprKind::Binary {
            op: BinaryOp::Div,
            left,
            right,
        } => {
            !is_const_scaled_lit(right)
                || expr_has_nonlinear_scaled_op(left)
                || expr_has_nonlinear_scaled_op(right)
        }
        ExprKind::Binary {
            op: BinaryOp::Mul,
            left,
            right,
        } => {
            (!is_const_scaled_lit(left) && !is_const_scaled_lit(right))
                || expr_has_nonlinear_scaled_op(left)
                || expr_has_nonlinear_scaled_op(right)
        }
        ExprKind::Binary { left, right, .. } => {
            expr_has_nonlinear_scaled_op(left) || expr_has_nonlinear_scaled_op(right)
        }
        ExprKind::If {
            cond,
            then_branch,
            else_branch,
        } => {
            expr_has_nonlinear_scaled_op(cond)
                || block_has_nonlinear_scaled_op(then_branch)
                || else_branch
                    .as_deref()
                    .is_some_and(expr_has_nonlinear_scaled_op)
        }
        ExprKind::Match { scrutinee, arms } => {
            expr_has_nonlinear_scaled_op(scrutinee)
                || arms.iter().any(|a| expr_has_nonlinear_scaled_op(&a.body))
        }
        ExprKind::Block(b) => block_has_nonlinear_scaled_op(b),
        ExprKind::MapLit(entries) => entries
            .iter()
            .any(|(k, v)| expr_has_nonlinear_scaled_op(k) || expr_has_nonlinear_scaled_op(v)),
        ExprKind::Call { args, .. } => args.iter().any(expr_has_nonlinear_scaled_op),
        ExprKind::Unary { expr: inner, .. } => expr_has_nonlinear_scaled_op(inner),
        _ => false,
    }
}

fn collect_transitive_rules(
    direct_calls: &BTreeSet<String>,
    rule_map: &BTreeMap<&str, &CheckedRule>,
) -> BTreeSet<String> {
    let mut visited = BTreeSet::new();
    let mut worklist: Vec<String> = direct_calls.iter().cloned().collect();
    while let Some(name) = worklist.pop() {
        if let Some(rule) = rule_map.get(name.as_str()) {
            if !visited.insert(name.clone()) {
                continue;
            }
            if rule.decl.is_fixpoint {
                visited.insert(format!("{name}_fuel"));
            }
            let mut inner_calls = BTreeSet::new();
            collect_block_calls(&rule.decl.body, &mut inner_calls);
            for c in inner_calls {
                if !visited.contains(&c) {
                    worklist.push(c);
                }
            }
        }
    }
    visited
}

fn collect_block_calls(block: &Block, out: &mut BTreeSet<String>) {
    for stmt in &block.stmts {
        match stmt {
            Stmt::Let { value, .. } | Stmt::Return { value, .. } => collect_expr_calls(value, out),
            Stmt::Require {
                cond, else_expr, ..
            } => {
                collect_expr_calls(cond, out);
                collect_expr_calls(else_expr, out);
            }
            Stmt::Expr { expr, .. } => collect_expr_calls(expr, out),
        }
    }
    if let Some(tail) = &block.tail {
        collect_expr_calls(tail, out);
    }
}

fn collect_expr_calls(expr: &Expr, out: &mut BTreeSet<String>) {
    match &expr.kind {
        ExprKind::Call { callee, args } => {
            if let ExprKind::Ident(n) = &callee.kind {
                out.insert(n.clone());
            } else {
                collect_expr_calls(callee, out);
            }
            for a in args {
                collect_expr_calls(a, out);
            }
        }
        ExprKind::ListLit(elems) => {
            for e in elems {
                collect_expr_calls(e, out);
            }
        }
        ExprKind::MapLit(entries) => {
            for (k, v) in entries {
                collect_expr_calls(k, out);
                collect_expr_calls(v, out);
            }
        }
        ExprKind::StructLit { fields, .. } => {
            for (_, v) in fields {
                collect_expr_calls(v, out);
            }
        }
        ExprKind::FieldAccess { target, .. } => collect_expr_calls(target, out),
        ExprKind::Index { target, index } => {
            collect_expr_calls(target, out);
            collect_expr_calls(index, out);
        }
        ExprKind::Unary { expr: inner, .. } => collect_expr_calls(inner, out),
        ExprKind::Binary { left, right, .. } => {
            collect_expr_calls(left, out);
            collect_expr_calls(right, out);
        }
        ExprKind::InList { item, list } => {
            collect_expr_calls(item, out);
            collect_expr_calls(list, out);
        }
        ExprKind::If {
            cond,
            then_branch,
            else_branch,
        } => {
            collect_expr_calls(cond, out);
            collect_block_calls(then_branch, out);
            if let Some(eb) = else_branch {
                collect_expr_calls(eb, out);
            }
        }
        ExprKind::Match { scrutinee, arms } => {
            collect_expr_calls(scrutinee, out);
            for arm in arms {
                collect_expr_calls(&arm.body, out);
            }
        }
        ExprKind::Block(b) => collect_block_calls(b, out),
        ExprKind::Lambda { body, .. } => collect_expr_calls(body, out),
        ExprKind::Discretionary(d) => {
            for sh in &d.safe_harbors {
                collect_expr_calls(&sh.condition, out);
                collect_expr_calls(&sh.result, out);
            }
        }
        ExprKind::Presumed {
            default_expr,
            rebuttal,
            ..
        } => {
            collect_expr_calls(default_expr, out);
            collect_expr_calls(rebuttal, out);
        }
        ExprKind::IntLit(_)
        | ExprKind::DecimalLit(_)
        | ExprKind::MoneyLit { .. }
        | ExprKind::PercentLit(_)
        | ExprKind::DateLit(_)
        | ExprKind::DurationLit { .. }
        | ExprKind::PhysicalLit { .. }
        | ExprKind::BoolLit(_)
        | ExprKind::UnknownLit
        | ExprKind::StringLit(_)
        | ExprKind::Ident(_)
        | ExprKind::Path(_) => {}
    }
}

fn block_uses_unknown_or_index(block: &Block) -> bool {
    for stmt in &block.stmts {
        let hit = match stmt {
            Stmt::Let { value, .. } | Stmt::Return { value, .. } => {
                expr_uses_unknown_or_index(value)
            }
            Stmt::Require {
                cond, else_expr, ..
            } => expr_uses_unknown_or_index(cond) || expr_uses_unknown_or_index(else_expr),
            Stmt::Expr { expr, .. } => expr_uses_unknown_or_index(expr),
        };
        if hit {
            return true;
        }
    }
    block
        .tail
        .as_deref()
        .is_some_and(expr_uses_unknown_or_index)
}

fn expr_uses_unknown_or_index(expr: &Expr) -> bool {
    match &expr.kind {
        ExprKind::UnknownLit | ExprKind::Index { .. } => true,
        ExprKind::Call { callee, args } => {
            expr_uses_unknown_or_index(callee) || args.iter().any(expr_uses_unknown_or_index)
        }
        ExprKind::ListLit(elems) => elems.iter().any(expr_uses_unknown_or_index),
        ExprKind::MapLit(entries) => entries
            .iter()
            .any(|(k, v)| expr_uses_unknown_or_index(k) || expr_uses_unknown_or_index(v)),
        ExprKind::StructLit { fields, .. } => {
            fields.iter().any(|(_, v)| expr_uses_unknown_or_index(v))
        }
        ExprKind::FieldAccess { target, .. } | ExprKind::Unary { expr: target, .. } => {
            expr_uses_unknown_or_index(target)
        }
        ExprKind::Binary { left, right, .. }
        | ExprKind::InList {
            item: left,
            list: right,
        } => expr_uses_unknown_or_index(left) || expr_uses_unknown_or_index(right),
        ExprKind::If {
            cond,
            then_branch,
            else_branch,
        } => {
            expr_uses_unknown_or_index(cond)
                || block_uses_unknown_or_index(then_branch)
                || else_branch
                    .as_deref()
                    .is_some_and(expr_uses_unknown_or_index)
        }
        ExprKind::Match { scrutinee, arms } => {
            expr_uses_unknown_or_index(scrutinee)
                || arms.iter().any(|a| expr_uses_unknown_or_index(&a.body))
        }
        ExprKind::Block(b) => block_uses_unknown_or_index(b),
        ExprKind::Lambda { body, .. } => expr_uses_unknown_or_index(body),
        ExprKind::Discretionary(d) => d.safe_harbors.iter().any(|sh| {
            expr_uses_unknown_or_index(&sh.condition) || expr_uses_unknown_or_index(&sh.result)
        }),
        ExprKind::Presumed {
            default_expr,
            rebuttal,
            ..
        } => expr_uses_unknown_or_index(default_expr) || expr_uses_unknown_or_index(rebuttal),
        ExprKind::IntLit(_)
        | ExprKind::DecimalLit(_)
        | ExprKind::MoneyLit { .. }
        | ExprKind::PercentLit(_)
        | ExprKind::DateLit(_)
        | ExprKind::DurationLit { .. }
        | ExprKind::PhysicalLit { .. }
        | ExprKind::BoolLit(_)
        | ExprKind::StringLit(_)
        | ExprKind::Ident(_)
        | ExprKind::Path(_) => false,
    }
}

fn emit_rule(
    out: &mut String,
    rule: &CheckedRule,
    is_noncomputable: bool,
    disc_map: &[DiscAxiomInfo],
    disc_cursor: &mut usize,
    ctx: &LeanEmitCtx,
) {
    let mut doc = format!("Authority: {} | Domain: {}", rule.authority, rule.domain);
    if let Some(cite) = &rule.decl.cite {
        let _ = write!(doc, " | Citation: {cite}");
    }
    if rule.is_retroactive {
        doc.push_str(" | [RETROACTIVE]");
    }
    let _ = writeln!(out, "/-- {doc} -/");
    let mut int_vars = BTreeSet::new();
    let mut rule_ctx = ctx.clone();
    for (pname, pty) in &rule.param_types {
        match pty.base_type() {
            Ty::Int => {
                int_vars.insert(pname.clone());
            }
            Ty::Date => {
                int_vars.insert(pname.clone());
                rule_ctx.date_vars.insert(pname.clone());
            }
            Ty::Duration => {
                int_vars.insert(pname.clone());
                rule_ctx.dur_vars.insert(pname.clone());
            }
            Ty::Map(_, _) => {
                rule_ctx.map_vars.insert(pname.clone());
            }
            _ => {}
        }
    }
    let fn_id = sanitize_lean_id(&rule.name);
    let ret_lean = ty_to_lean(&rule.return_type);

    if rule.decl.is_fixpoint {
        let fuel = rule
            .decl
            .fixpoint
            .as_ref()
            .map_or(4usize, |fp| fp.max_iters.clamp(1, 6));
        let kw = if is_noncomputable {
            "noncomputable def"
        } else {
            "def"
        };
        let _ = write!(out, "{kw} {fn_id}_fuel (fuel : Nat)");
        for (pname, pty) in &rule.param_types {
            let _ = write!(out, " ({} : {})", sanitize_lean_id(pname), ty_to_lean(pty));
        }
        let _ = writeln!(out, " : {ret_lean} :=");
        let _ = writeln!(out, "  match fuel with");
        let _ = writeln!(out, "  | 0 => {}", lean_zero_for_ty(&rule.return_type));
        let _ = writeln!(out, "  | _fuel' + 1 =>");
        rule_ctx.active_fixpoint = Some(rule.name.clone());
        let body_str = emit_block_lean(
            &rule.decl.body,
            disc_map,
            disc_cursor,
            false,
            &int_vars,
            &rule_ctx,
        );
        for line in body_str.lines() {
            let _ = writeln!(out, "    {line}");
        }
        let _ = write!(out, "{kw} {fn_id}");
        let mut pnames = Vec::with_capacity(rule.param_types.len());
        for (pname, pty) in &rule.param_types {
            let pid = sanitize_lean_id(pname);
            let _ = write!(out, " ({pid} : {})", ty_to_lean(pty));
            pnames.push(pid);
        }
        let _ = writeln!(
            out,
            " : {ret_lean} :=\n  {fn_id}_fuel {fuel} {}\n",
            pnames.join(" ")
        );
        return;
    }

    let kw = if is_noncomputable {
        "noncomputable def"
    } else {
        "def"
    };
    let _ = write!(out, "{kw} {fn_id}");
    for (pname, pty) in &rule.param_types {
        let _ = write!(out, " ({} : {})", sanitize_lean_id(pname), ty_to_lean(pty));
    }
    let _ = writeln!(out, " : {ret_lean} :=");
    let body_str = emit_block_lean(
        &rule.decl.body,
        disc_map,
        disc_cursor,
        false,
        &int_vars,
        &rule_ctx,
    );
    for line in body_str.lines() {
        let _ = writeln!(out, "  {line}");
    }
    out.push('\n');
}

fn lean_zero_for_ty(ty: &Ty) -> &'static str {
    match ty.base_type() {
        Ty::Bool => "false",
        Ty::String | Ty::Party => "\"\"",
        Ty::List(_) | Ty::Map(_, _) => "[]",
        Ty::Unit => "()",
        _ => "0",
    }
}

fn emit_block_lean(
    block: &Block,
    disc_map: &[DiscAxiomInfo],
    disc_cursor: &mut usize,
    as_prop: bool,
    int_vars: &BTreeSet<String>,
    ctx: &LeanEmitCtx,
) -> String {
    emit_stmts_lean(
        &block.stmts,
        block.tail.as_deref(),
        disc_map,
        disc_cursor,
        as_prop,
        int_vars,
        ctx,
    )
}

fn emit_stmts_lean(
    stmts: &[Stmt],
    tail: Option<&Expr>,
    disc_map: &[DiscAxiomInfo],
    disc_cursor: &mut usize,
    as_prop: bool,
    int_vars: &BTreeSet<String>,
    ctx: &LeanEmitCtx,
) -> String {
    if stmts.is_empty() {
        return tail.map_or_else(
            || if as_prop { "True" } else { "()" }.to_string(),
            |t| emit_expr_lean(t, disc_map, disc_cursor, as_prop, int_vars, ctx),
        );
    }
    let (first, rest) = (&stmts[0], &stmts[1..]);
    match first {
        Stmt::Let {
            name, ty, value, ..
        } => {
            let v = emit_expr_lean(value, disc_map, disc_cursor, false, int_vars, ctx);
            let mut next_ints = int_vars.clone();
            let mut next_ctx = ctx.clone();
            let unwrapped = ty.as_ref().map(unwrap_type_expr);
            if is_unscaled_int_expr(value, int_vars, ctx)
                || unwrapped.is_some_and(
                    |t| matches!(t, TypeExpr::Named(n, _) if n == "Int" || n == "Date" || n == "Duration"),
                )
            {
                next_ints.insert(name.clone());
            }
            if expr_looks_date_lean(value, ctx)
                || unwrapped.is_some_and(|t| matches!(t, TypeExpr::Named(n, _) if n == "Date"))
            {
                next_ctx.date_vars.insert(name.clone());
            }
            if expr_looks_dur_lean(value, ctx)
                || unwrapped.is_some_and(|t| matches!(t, TypeExpr::Named(n, _) if n == "Duration"))
            {
                next_ctx.dur_vars.insert(name.clone());
            }
            if expr_looks_map_lean(value, ctx)
                || unwrapped.is_some_and(|t| matches!(t, TypeExpr::Map(..)))
            {
                next_ctx.map_vars.insert(name.clone());
            }
            let cont = emit_stmts_lean(
                rest,
                tail,
                disc_map,
                disc_cursor,
                as_prop,
                &next_ints,
                &next_ctx,
            );
            format!("let {} := {v}\n{cont}", sanitize_lean_id(name))
        }
        Stmt::Require {
            cond, else_expr, ..
        } => {
            let c = emit_expr_lean(cond, disc_map, disc_cursor, false, int_vars, ctx);
            let e = emit_expr_lean(else_expr, disc_map, disc_cursor, as_prop, int_vars, ctx);
            let cont = emit_stmts_lean(rest, tail, disc_map, disc_cursor, as_prop, int_vars, ctx);
            format!("if !({c}) then {e} else\n{cont}")
        }
        Stmt::Return { value, .. } => {
            emit_expr_lean(value, disc_map, disc_cursor, as_prop, int_vars, ctx)
        }
        Stmt::Expr { expr, .. } => {
            if (!rest.is_empty() || tail.is_some())
                && let Some(early) = emit_early_return_if_lean(
                    expr,
                    rest,
                    tail,
                    disc_map,
                    disc_cursor,
                    as_prop,
                    int_vars,
                    ctx,
                )
            {
                return early;
            }
            let v = emit_expr_lean(
                expr,
                disc_map,
                disc_cursor,
                as_prop && rest.is_empty() && tail.is_none(),
                int_vars,
                ctx,
            );
            if rest.is_empty() && tail.is_none() {
                v
            } else {
                let cont =
                    emit_stmts_lean(rest, tail, disc_map, disc_cursor, as_prop, int_vars, ctx);
                format!("let _ := {v}\n{cont}")
            }
        }
    }
}

fn block_returns_early_lean(block: &Block) -> bool {
    block.stmts.iter().any(|s| match s {
        Stmt::Return { .. } => true,
        Stmt::Expr { expr, .. } => expr_returns_early_lean(expr),
        _ => false,
    })
}

fn expr_returns_early_lean(expr: &Expr) -> bool {
    match &expr.kind {
        ExprKind::Block(b) => block_returns_early_lean(b),
        ExprKind::If {
            then_branch,
            else_branch,
            ..
        } => {
            block_returns_early_lean(then_branch)
                || else_branch.as_deref().is_some_and(expr_returns_early_lean)
        }
        _ => false,
    }
}

#[allow(clippy::too_many_arguments)]
fn emit_early_return_if_lean(
    expr: &Expr,
    rest: &[Stmt],
    tail: Option<&Expr>,
    disc_map: &[DiscAxiomInfo],
    disc_cursor: &mut usize,
    as_prop: bool,
    int_vars: &BTreeSet<String>,
    ctx: &LeanEmitCtx,
) -> Option<String> {
    let ExprKind::If {
        cond,
        then_branch,
        else_branch,
    } = &expr.kind
    else {
        return None;
    };
    if !block_returns_early_lean(then_branch) {
        return None;
    }
    let c = emit_expr_lean(cond, disc_map, disc_cursor, false, int_vars, ctx);
    let then_v = emit_block_lean(then_branch, disc_map, disc_cursor, as_prop, int_vars, ctx);
    let else_v = match else_branch {
        None => emit_stmts_lean(rest, tail, disc_map, disc_cursor, as_prop, int_vars, ctx),
        Some(eb) => emit_early_return_if_lean(
            eb,
            rest,
            tail,
            disc_map,
            disc_cursor,
            as_prop,
            int_vars,
            ctx,
        )
        .unwrap_or_else(|| {
            if expr_returns_early_lean(eb) {
                emit_expr_lean(eb, disc_map, disc_cursor, as_prop, int_vars, ctx)
            } else {
                let v = emit_expr_lean(eb, disc_map, disc_cursor, false, int_vars, ctx);
                let cont =
                    emit_stmts_lean(rest, tail, disc_map, disc_cursor, as_prop, int_vars, ctx);
                format!("let _ := {v}\n{cont}")
            }
        }),
    };
    Some(format!("if ({c}) then ({then_v}) else\n{else_v}"))
}

fn is_unscaled_int_expr(expr: &Expr, int_vars: &BTreeSet<String>, ctx: &LeanEmitCtx) -> bool {
    match &expr.kind {
        ExprKind::IntLit(_) | ExprKind::DateLit(_) | ExprKind::DurationLit { .. } => true,
        ExprKind::Ident(n) => int_vars.contains(n),
        ExprKind::FieldAccess { field, .. } => ctx.int_fields.contains(field),
        ExprKind::Unary {
            op: UnaryOp::Neg,
            expr: inner,
        } => is_unscaled_int_expr(inner, int_vars, ctx),
        ExprKind::Binary {
            op: BinaryOp::Add | BinaryOp::Sub | BinaryOp::Mul,
            left,
            right,
        } => {
            is_unscaled_int_expr(left, int_vars, ctx) && is_unscaled_int_expr(right, int_vars, ctx)
        }
        ExprKind::If {
            then_branch,
            else_branch,
            ..
        } => {
            let then_int = then_branch
                .tail
                .as_deref()
                .is_some_and(|t| is_unscaled_int_expr(t, int_vars, ctx));
            let else_int = else_branch
                .as_deref()
                .is_some_and(|e| is_unscaled_int_expr(e, int_vars, ctx));
            then_int && else_int
        }
        ExprKind::Call { callee, args } => match &callee.kind {
            ExprKind::Ident(n)
                if matches!(
                    n.as_str(),
                    "days_between"
                        | "len"
                        | "day_of_week"
                        | "business_days_between"
                        | "next_business_day"
                        | "prev_business_day"
                        | "add_business_days"
                ) =>
            {
                true
            }
            ExprKind::Ident(n) if matches!(n.as_str(), "min" | "max" | "clamp" | "abs") => {
                !args.is_empty() && args.iter().all(|a| is_unscaled_int_expr(a, int_vars, ctx))
            }
            ExprKind::Ident(n) => ctx.int_rules.contains(n),
            _ => false,
        },
        _ => false,
    }
}

fn is_const_scaled_lit(expr: &Expr) -> bool {
    match &expr.kind {
        ExprKind::DecimalLit(_)
        | ExprKind::MoneyLit { .. }
        | ExprKind::PercentLit(_)
        | ExprKind::PhysicalLit { .. } => true,
        ExprKind::Unary {
            op: UnaryOp::Neg,
            expr: inner,
        } => is_const_scaled_lit(inner),
        ExprKind::Binary {
            op: BinaryOp::Add | BinaryOp::Sub,
            left,
            right,
        } => is_const_scaled_lit(left) && is_const_scaled_lit(right),
        _ => false,
    }
}

/// Emit a Lean 4 expression. When `as_prop == true`, boolean/comparison formulas emit Lean `Prop`
/// (`≤`, `<`, `∧`, `∨`, `¬`, `= true`); when `as_prop == false`, they emit computable `Bool`
/// (`decide (a ≤ b)`, `&&`, `||`, `!`, `==`).
fn emit_expr_lean(
    expr: &Expr,
    disc_map: &[DiscAxiomInfo],
    disc_cursor: &mut usize,
    as_prop: bool,
    int_vars: &BTreeSet<String>,
    ctx: &LeanEmitCtx,
) -> String {
    match &expr.kind {
        ExprKind::BoolLit(b) => {
            if as_prop {
                if *b { "True" } else { "False" }.to_string()
            } else {
                if *b { "true" } else { "false" }.to_string()
            }
        }
        ExprKind::IntLit(i) => i.to_string(),
        ExprKind::DecimalLit(s)
        | ExprKind::MoneyLit { amount: s, .. }
        | ExprKind::PhysicalLit { amount: s, .. } => {
            ExactDecimal::parse(s).map_or_else(|_| "0".to_string(), |d| d.raw().to_string())
        }
        ExprKind::PercentLit(s) => {
            ExactDecimal::parse_percent(s).map_or_else(|_| "0".to_string(), |d| d.raw().to_string())
        }
        ExprKind::DateLit(d) => juris_core::date::days_from_civil(*d).to_string(),
        ExprKind::StringLit(s) => format!("\"{s}\""),
        ExprKind::Ident(n) => {
            let id = sanitize_lean_id(n);
            if as_prop {
                format!("({id} = true)")
            } else {
                id
            }
        }
        ExprKind::Path(segs) => segs
            .iter()
            .map(|s| sanitize_lean_id(s))
            .collect::<Vec<_>>()
            .join("."),
        ExprKind::ListLit(elems) => {
            let parts: Vec<String> = elems
                .iter()
                .map(|e| emit_expr_lean(e, disc_map, disc_cursor, false, int_vars, ctx))
                .collect();
            format!("[{}]", parts.join(", "))
        }
        ExprKind::MapLit(entries) => {
            let parts: Vec<String> = entries
                .iter()
                .map(|(k, v)| {
                    format!(
                        "(({}), ({}))",
                        emit_expr_lean(k, disc_map, disc_cursor, false, int_vars, ctx),
                        emit_expr_lean(v, disc_map, disc_cursor, false, int_vars, ctx)
                    )
                })
                .collect();
            format!("[{}]", parts.join(", "))
        }
        ExprKind::StructLit { name, fields } => {
            let parts: Vec<String> = fields
                .iter()
                .map(|(k, v)| {
                    format!(
                        "{} := {}",
                        sanitize_lean_id(k),
                        emit_expr_lean(v, disc_map, disc_cursor, false, int_vars, ctx)
                    )
                })
                .collect();
            format!("({{ {} }} : {})", parts.join(", "), sanitize_lean_id(name))
        }
        ExprKind::FieldAccess { target, field } => {
            let access = format!(
                "{}.{}",
                emit_expr_lean(target, disc_map, disc_cursor, false, int_vars, ctx),
                sanitize_lean_id(field)
            );
            if as_prop {
                format!("({access} = true)")
            } else {
                access
            }
        }
        ExprKind::Index { target, index } => {
            let t = emit_expr_lean(target, disc_map, disc_cursor, false, int_vars, ctx);
            let i = emit_expr_lean(index, disc_map, disc_cursor, false, int_vars, ctx);
            let idx_expr = if expr_looks_map_lean(target, ctx) {
                format!("(jurisMapGetOr ({t}) ({i}) jurisUnknown)")
            } else {
                format!("(jurisIndex ({t}) ({i}))")
            };
            if as_prop {
                format!("({idx_expr} = true)")
            } else {
                idx_expr
            }
        }
        ExprKind::Unary { op, expr: inner } => match op {
            UnaryOp::Not => {
                if as_prop {
                    let v = emit_expr_lean(inner, disc_map, disc_cursor, true, int_vars, ctx);
                    format!("(¬ {v})")
                } else {
                    let v = emit_expr_lean(inner, disc_map, disc_cursor, false, int_vars, ctx);
                    format!("(!({v}))")
                }
            }
            UnaryOp::Neg => {
                let v = emit_expr_lean(inner, disc_map, disc_cursor, false, int_vars, ctx);
                format!("(-({v}))")
            }
        },
        ExprKind::Binary { op, left, right } => emit_binary_lean(
            *op,
            left,
            right,
            disc_map,
            disc_cursor,
            as_prop,
            int_vars,
            ctx,
        ),
        ExprKind::InList { item, list } => {
            let i = emit_expr_lean(item, disc_map, disc_cursor, false, int_vars, ctx);
            let l = emit_expr_lean(list, disc_map, disc_cursor, false, int_vars, ctx);
            let b = if expr_looks_map_lean(list, ctx) {
                format!("(jurisMapContains ({l}) ({i}))")
            } else {
                format!("({l}.contains {i})")
            };
            if as_prop { format!("({b} = true)") } else { b }
        }
        ExprKind::If {
            cond,
            then_branch,
            else_branch,
        } => {
            let c = emit_expr_lean(cond, disc_map, disc_cursor, false, int_vars, ctx);
            let t = emit_block_lean(then_branch, disc_map, disc_cursor, as_prop, int_vars, ctx);
            let e = else_branch.as_ref().map_or_else(
                || if as_prop { "True" } else { "()" }.to_string(),
                |eb| emit_expr_lean(eb, disc_map, disc_cursor, as_prop, int_vars, ctx),
            );
            format!("(if {c} then {t} else {e})")
        }
        ExprKind::Match { scrutinee, arms } => {
            emit_match_lean(scrutinee, arms, disc_map, disc_cursor, int_vars, ctx)
        }
        ExprKind::Block(b) => format!(
            "({})",
            emit_block_lean(b, disc_map, disc_cursor, as_prop, int_vars, ctx)
        ),
        ExprKind::Lambda { params, body } => {
            let ps: Vec<String> = params.iter().map(|p| sanitize_lean_id(p)).collect();
            let b = emit_expr_lean(body, disc_map, disc_cursor, false, int_vars, ctx);
            format!("(fun {} => {b})", ps.join(" "))
        }
        ExprKind::Presumed {
            default_expr,
            rebuttal,
            ..
        } => {
            let d = emit_expr_lean(default_expr, disc_map, disc_cursor, false, int_vars, ctx);
            let r = emit_expr_lean(rebuttal, disc_map, disc_cursor, false, int_vars, ctx);
            let b = format!("(jurisPresumed {d} {r})");
            if as_prop { format!("({b} = true)") } else { b }
        }
        ExprKind::Discretionary(d) => {
            let ax = disc_map.get(*disc_cursor).map_or_else(
                || format!("discretionary_{}", sanitize_lean_id(&d.adjudicator)),
                |info| {
                    if info.param_names.is_empty() {
                        info.ax_name.clone()
                    } else {
                        format!("({} {})", info.ax_name, info.param_names.join(" "))
                    }
                },
            );
            *disc_cursor += 1;

            let mut acc = ax;
            for sh in d.safe_harbors.iter().rev() {
                let c = emit_expr_lean(&sh.condition, disc_map, disc_cursor, false, int_vars, ctx);
                let r = emit_expr_lean(&sh.result, disc_map, disc_cursor, false, int_vars, ctx);
                acc = format!("(if {c} then {r} else {acc})");
            }
            if as_prop {
                format!("({acc} = true)")
            } else {
                acc
            }
        }
        ExprKind::Call { callee, args } => {
            let raw_name = match &callee.kind {
                ExprKind::Ident(n) => n.as_str(),
                _ => "",
            };
            if raw_name == "evidence"
                && let Some(first) = args.first()
            {
                return emit_expr_lean(first, disc_map, disc_cursor, as_prop, int_vars, ctx);
            }
            if matches!(
                raw_name,
                "is_business_day"
                    | "next_business_day"
                    | "prev_business_day"
                    | "add_business_days"
                    | "business_days_between"
            ) {
                return emit_calendar_call_lean(
                    raw_name,
                    args,
                    disc_map,
                    disc_cursor,
                    as_prop,
                    int_vars,
                    ctx,
                );
            }
            let mapped_name =
                if ctx.active_fixpoint.as_deref() == Some(raw_name) && !raw_name.is_empty() {
                    format!("{}_fuel _fuel'", sanitize_lean_id(raw_name))
                } else {
                    match raw_name {
                        "min" => "jurisMin".to_string(),
                        "max" => "jurisMax".to_string(),
                        "clamp" => "jurisClamp".to_string(),
                        "abs" => "jurisAbs".to_string(),
                        "floor_dollars" => "jurisFloorDollars".to_string(),
                        "ceil_dollars" => "jurisCeilDollars".to_string(),
                        "round_half_up" => "jurisRoundHalfUp".to_string(),
                        "days_between" => "jurisDaysBetween".to_string(),
                        "day_of_week" => "jurisDayOfWeek".to_string(),
                        "is_weekend" => "jurisIsWeekend".to_string(),
                        "len" => "jurisLen".to_string(),
                        "sum" => "jurisSum".to_string(),
                        "filter" => "jurisFilter".to_string(),
                        "any" => "jurisAny".to_string(),
                        "all" => "jurisAll".to_string(),
                        "fold" => "jurisFold".to_string(),
                        "get_or" => "jurisMapGetOr".to_string(),
                        "contains_key" => "jurisMapContains".to_string(),
                        "insert" => "jurisMapInsert".to_string(),
                        _ => emit_expr_lean(callee, disc_map, disc_cursor, false, int_vars, ctx),
                    }
                };
            let a: Vec<String> = args
                .iter()
                .map(|x| {
                    format!(
                        "({})",
                        emit_expr_lean(x, disc_map, disc_cursor, false, int_vars, ctx)
                    )
                })
                .collect();
            let call_str = if a.is_empty() {
                mapped_name
            } else {
                format!("({mapped_name} {})", a.join(" "))
            };
            if as_prop {
                format!("({call_str} = true)")
            } else {
                call_str
            }
        }
        ExprKind::DurationLit { amount, unit } => {
            juris_core::date::duration_to_hours(*amount, *unit).to_string()
        }
        ExprKind::UnknownLit => {
            if as_prop {
                "(jurisUnknown = true)".to_string()
            } else {
                "jurisUnknown".to_string()
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn emit_binary_lean(
    op: BinaryOp,
    left: &Expr,
    right: &Expr,
    disc_map: &[DiscAxiomInfo],
    disc_cursor: &mut usize,
    as_prop: bool,
    int_vars: &BTreeSet<String>,
    ctx: &LeanEmitCtx,
) -> String {
    match op {
        BinaryOp::And => {
            let l = emit_expr_lean(left, disc_map, disc_cursor, as_prop, int_vars, ctx);
            let r = emit_expr_lean(right, disc_map, disc_cursor, as_prop, int_vars, ctx);
            if as_prop {
                format!("({l} ∧ {r})")
            } else {
                format!("({l} && {r})")
            }
        }
        BinaryOp::Or => {
            let l = emit_expr_lean(left, disc_map, disc_cursor, as_prop, int_vars, ctx);
            let r = emit_expr_lean(right, disc_map, disc_cursor, as_prop, int_vars, ctx);
            if as_prop {
                format!("({l} ∨ {r})")
            } else {
                format!("({l} || {r})")
            }
        }
        BinaryOp::Eq | BinaryOp::Ne | BinaryOp::Lt | BinaryOp::Le | BinaryOp::Gt | BinaryOp::Ge => {
            let l = emit_expr_lean(left, disc_map, disc_cursor, false, int_vars, ctx);
            let r = emit_expr_lean(right, disc_map, disc_cursor, false, int_vars, ctx);
            if as_prop {
                let sym = match op {
                    BinaryOp::Ne => "≠",
                    BinaryOp::Lt => "<",
                    BinaryOp::Le => "≤",
                    BinaryOp::Gt => ">",
                    BinaryOp::Ge => "≥",
                    _ => "=",
                };
                format!("({l} {sym} {r})")
            } else {
                match op {
                    BinaryOp::Ne => format!("({l} != {r})"),
                    BinaryOp::Lt => format!("(decide ({l} < {r}))"),
                    BinaryOp::Le => format!("(decide ({l} ≤ {r}))"),
                    BinaryOp::Gt => format!("(decide ({l} > {r}))"),
                    BinaryOp::Ge => format!("(decide ({l} ≥ {r}))"),
                    _ => format!("({l} == {r})"),
                }
            }
        }
        BinaryOp::Mul => {
            let l = emit_expr_lean(left, disc_map, disc_cursor, false, int_vars, ctx);
            let r = emit_expr_lean(right, disc_map, disc_cursor, false, int_vars, ctx);
            if is_unscaled_int_expr(left, int_vars, ctx)
                || is_unscaled_int_expr(right, int_vars, ctx)
            {
                format!("({l} * {r})")
            } else if is_const_scaled_lit(left) || is_const_scaled_lit(right) {
                format!("((({l}) * ({r})) / 1000000)")
            } else {
                format!("(jurisMulScaled ({l}) ({r}))")
            }
        }
        BinaryOp::Div => {
            let l = emit_expr_lean(left, disc_map, disc_cursor, false, int_vars, ctx);
            let r = emit_expr_lean(right, disc_map, disc_cursor, false, int_vars, ctx);
            if is_unscaled_int_expr(right, int_vars, ctx) {
                format!("({l} / {r})")
            } else {
                format!("(jurisDivScaled ({l}) ({r}))")
            }
        }
        BinaryOp::Add | BinaryOp::Sub => {
            let l = emit_expr_lean(left, disc_map, disc_cursor, false, int_vars, ctx);
            let r = emit_expr_lean(right, disc_map, disc_cursor, false, int_vars, ctx);
            let sym = match op {
                BinaryOp::Sub => "-",
                _ => "+",
            };
            if expr_looks_date_lean(left, ctx) && expr_looks_dur_lean(right, ctx) {
                format!("({l} {sym} (({r}) / 24))")
            } else if op == BinaryOp::Sub
                && expr_looks_date_lean(left, ctx)
                && expr_looks_date_lean(right, ctx)
            {
                format!("(({l} - {r}) * 24)")
            } else {
                format!("({l} {sym} {r})")
            }
        }
    }
}

fn emit_match_lean(
    scrutinee: &Expr,
    arms: &[MatchArm],
    disc_map: &[DiscAxiomInfo],
    disc_cursor: &mut usize,
    int_vars: &BTreeSet<String>,
    ctx: &LeanEmitCtx,
) -> String {
    let s = emit_expr_lean(scrutinee, disc_map, disc_cursor, false, int_vars, ctx);
    let mut out = format!("(match {s} with");
    for arm in arms {
        let mut arm_int_vars = int_vars.clone();
        let mut arm_ctx = ctx.clone();
        let pat = match &arm.pattern {
            Pattern::Wildcard => "_".to_string(),
            Pattern::Ident(n) => sanitize_lean_id(n),
            Pattern::Variant { path, binding } => {
                let ctor = path
                    .iter()
                    .map(|x| sanitize_lean_id(x))
                    .collect::<Vec<_>>()
                    .join(".");
                if let Some(b) = binding {
                    if b == "_" {
                        format!("{ctor} _")
                    } else {
                        if path.len() == 2
                            && let Some(pty) =
                                ctx.enum_payloads.get(&(path[0].clone(), path[1].clone()))
                        {
                            match pty {
                                Ty::Int => {
                                    arm_int_vars.insert(b.clone());
                                }
                                Ty::Date => {
                                    arm_int_vars.insert(b.clone());
                                    arm_ctx.date_vars.insert(b.clone());
                                }
                                Ty::Duration => {
                                    arm_int_vars.insert(b.clone());
                                    arm_ctx.dur_vars.insert(b.clone());
                                }
                                Ty::Map(_, _) => {
                                    arm_ctx.map_vars.insert(b.clone());
                                }
                                _ => {}
                            }
                        }
                        format!("{ctor} {}", sanitize_lean_id(b))
                    }
                } else {
                    ctor
                }
            }
            Pattern::BoolLit(b) => if *b { "true" } else { "false" }.to_string(),
            Pattern::IntLit(i) => i.to_string(),
            Pattern::StringLit(st) => format!("\"{st}\""),
        };
        let body = emit_expr_lean(
            &arm.body,
            disc_map,
            disc_cursor,
            false,
            &arm_int_vars,
            &arm_ctx,
        );
        let _ = write!(out, " | {pat} => {body}");
    }
    out.push(')');
    out
}

fn unwrap_type_expr(te: &TypeExpr) -> &TypeExpr {
    match te {
        TypeExpr::Bounded { inner, .. }
        | TypeExpr::Proven { inner, .. }
        | TypeExpr::Presumed { inner, .. } => unwrap_type_expr(inner),
        other => other,
    }
}

fn expr_looks_date_lean(expr: &Expr, ctx: &LeanEmitCtx) -> bool {
    match &expr.kind {
        ExprKind::DateLit(_) => true,
        ExprKind::Ident(n) => ctx.date_vars.contains(n),
        ExprKind::FieldAccess { field, .. } => ctx.date_fields.contains(field),
        ExprKind::Call { callee, .. } => matches!(
            &callee.kind,
            ExprKind::Ident(n)
                if ctx.date_rules.contains(n)
                    || matches!(
                        n.as_str(),
                        "next_business_day" | "prev_business_day" | "add_business_days"
                    )
        ),
        ExprKind::Binary {
            op: BinaryOp::Add | BinaryOp::Sub,
            left,
            right,
        } => expr_looks_date_lean(left, ctx) && expr_looks_dur_lean(right, ctx),
        _ => false,
    }
}

fn expr_looks_dur_lean(expr: &Expr, ctx: &LeanEmitCtx) -> bool {
    match &expr.kind {
        ExprKind::DurationLit { .. } => true,
        ExprKind::Ident(n) => ctx.dur_vars.contains(n),
        ExprKind::FieldAccess { field, .. } => ctx.dur_fields.contains(field),
        ExprKind::Call { callee, .. } => matches!(
            &callee.kind,
            ExprKind::Ident(n) if ctx.dur_rules.contains(n)
        ),
        ExprKind::Unary {
            op: UnaryOp::Neg,
            expr: inner,
        } => expr_looks_dur_lean(inner, ctx),
        ExprKind::Binary {
            op: BinaryOp::Add | BinaryOp::Sub,
            left,
            right,
        } => {
            (expr_looks_dur_lean(left, ctx) && expr_looks_dur_lean(right, ctx))
                || (expr_looks_date_lean(left, ctx) && expr_looks_date_lean(right, ctx))
        }
        _ => false,
    }
}

fn expr_looks_map_lean(expr: &Expr, ctx: &LeanEmitCtx) -> bool {
    match &expr.kind {
        ExprKind::MapLit(_) => true,
        ExprKind::Ident(n) => ctx.map_vars.contains(n),
        ExprKind::FieldAccess { field, .. } => ctx.map_fields.contains(field),
        ExprKind::Call { callee, .. } => matches!(
            &callee.kind,
            ExprKind::Ident(n) if n == "insert" || ctx.map_rules.contains(n)
        ),
        _ => false,
    }
}

fn ty_to_lean(ty: &Ty) -> String {
    match ty {
        Ty::Bool => "Bool".to_string(),
        Ty::Int | Ty::Date | Ty::Duration => "Int".to_string(),
        Ty::String | Ty::Party => "String".to_string(),
        Ty::Unit => "Unit".to_string(),
        Ty::Struct(s) | Ty::Enum(s) => sanitize_lean_id(s),
        Ty::List(inner) => format!("List ({})", ty_to_lean(inner)),
        Ty::Map(k, v) => format!("List (({}) × ({}))", ty_to_lean(k), ty_to_lean(v)),
        // Evidentiary wrappers erase to their carrier type in pure Lean computational defs
        Ty::Proven(inner, _) | Ty::Presumed { inner, .. } | Ty::Bounded { inner, .. } => {
            ty_to_lean(inner)
        }
        _ => "ExactNum".to_string(),
    }
}

fn type_expr_to_lean(te: &TypeExpr) -> String {
    match te {
        TypeExpr::Named(n, _) => match n.as_str() {
            "Bool" => "Bool".to_string(),
            "Int" | "Date" | "Duration" => "Int".to_string(),
            "Decimal" | "Percent" | "Feet" | "SqFt" | "Mph" | "Acres" => "ExactNum".to_string(),
            "String" | "Party" => "String".to_string(),
            other => sanitize_lean_id(other),
        },
        TypeExpr::Bounded { inner, .. }
        | TypeExpr::Proven { inner, .. }
        | TypeExpr::Presumed { inner, .. } => type_expr_to_lean(inner),
        TypeExpr::List(inner, _) => format!("List ({})", type_expr_to_lean(inner)),
        TypeExpr::Map(k, v, _) => format!(
            "List (({}) × ({}))",
            type_expr_to_lean(k),
            type_expr_to_lean(v)
        ),
        TypeExpr::Money { .. } => "ExactNum".to_string(),
    }
}

fn lean_type_from_str(s: &str, program: &CheckedProgram) -> String {
    let base = s.split(" in ").next().unwrap_or(s).trim();
    match base {
        "Bool" => "Bool".to_string(),
        "Int" | "Date" | "Duration" => "Int".to_string(),
        "String" | "Party" => "String".to_string(),
        "Unit" => "Unit".to_string(),
        other if program.enums.contains_key(other) || program.structs.contains_key(other) => {
            sanitize_lean_id(other)
        }
        _ => "ExactNum".to_string(),
    }
}

fn parse_bounded_display(s: &str) -> Option<(i128, i128)> {
    let (_, range) = s.split_once(" in ")?;
    let (lo_s, hi_s) = range.split_once("..=").or_else(|| range.split_once(".."))?;
    let parse_one = |raw: &str| -> Option<i128> {
        let clean = raw
            .trim()
            .trim_start_matches('$')
            .trim_end_matches(".ft")
            .trim_end_matches(".sqft");
        clean.strip_suffix('%').map_or_else(
            || ExactDecimal::parse(clean).ok().map(ExactDecimal::raw),
            |p| ExactDecimal::parse_percent(p).ok().map(ExactDecimal::raw),
        )
    };
    Some((parse_one(lo_s)?, parse_one(hi_s)?))
}

fn topo_order_structs(program: &CheckedProgram) -> Vec<String> {
    fn visit(
        name: &str,
        program: &CheckedProgram,
        visiting: &mut BTreeSet<String>,
        visited: &mut BTreeSet<String>,
        order: &mut Vec<String>,
    ) {
        if visited.contains(name) || !visiting.insert(name.to_string()) {
            return;
        }
        if let Some(info) = program.structs.get(name) {
            let mut deps = BTreeSet::new();
            for (_, fty) in &info.fields {
                collect_struct_refs(fty, &mut deps);
            }
            for dep in deps {
                if program.structs.contains_key(&dep) {
                    visit(&dep, program, visiting, visited, order);
                }
            }
        }
        visiting.remove(name);
        visited.insert(name.to_string());
        order.push(name.to_string());
    }

    let mut visiting = BTreeSet::new();
    let mut visited = BTreeSet::new();
    let mut order = Vec::with_capacity(program.structs.len());
    for name in program.structs.keys() {
        visit(name, program, &mut visiting, &mut visited, &mut order);
    }
    order
}

fn collect_struct_refs(ty: &Ty, out: &mut BTreeSet<String>) {
    match ty {
        Ty::Struct(name) => {
            out.insert(name.clone());
        }
        Ty::Proven(inner, _)
        | Ty::Presumed { inner, .. }
        | Ty::List(inner)
        | Ty::Bounded { inner, .. } => collect_struct_refs(inner, out),
        Ty::Map(k, v) => {
            collect_struct_refs(k, out);
            collect_struct_refs(v, out);
        }
        _ => {}
    }
}

fn sanitize_lean_id(s: &str) -> String {
    const RESERVED: &[&str] = &[
        "from",
        "to",
        "by",
        "where",
        "in",
        "match",
        "with",
        "do",
        "def",
        "theorem",
        "axiom",
        "let",
        "have",
        "fun",
        "if",
        "then",
        "else",
        "end",
        "structure",
        "inductive",
        "class",
        "instance",
        "namespace",
        "open",
        "return",
        "variable",
        "import",
        "partial",
        "noncomputable",
    ];
    let mut out: String = s
        .chars()
        .map(|c| {
            if c.is_ascii_alphanumeric() || c == '_' {
                c
            } else {
                '_'
            }
        })
        .collect();
    if out.chars().next().is_some_and(|c| c.is_ascii_digit()) {
        out.insert(0, '_');
    }
    if out.is_empty() {
        return "Module".to_string();
    }
    if RESERVED.contains(&out.as_str()) {
        format!("«{out}»")
    } else {
        out
    }
}

#[inline(never)]
fn emit_calendar_call_lean(
    raw_name: &str,
    args: &[Expr],
    disc_map: &[DiscAxiomInfo],
    disc_cursor: &mut usize,
    as_prop: bool,
    int_vars: &BTreeSet<String>,
    ctx: &LeanEmitCtx,
) -> String {
    let (val_args, cal_arg) = match raw_name {
        "add_business_days" | "business_days_between" => (&args[..args.len().min(2)], args.get(2)),
        _ => (&args[..args.len().min(1)], args.get(1)),
    };
    let cal_name = lean_extract_calendar_name(cal_arg);
    let cal_id = sanitize_lean_id(cal_name);
    let fn_name = match raw_name {
        "is_business_day" => format!("jurisCal_{cal_id}_isBusinessDay"),
        "next_business_day" => format!("jurisCal_{cal_id}_nextBusinessDay"),
        "prev_business_day" => format!("jurisCal_{cal_id}_prevBusinessDay"),
        "add_business_days" => format!("jurisCal_{cal_id}_addBusinessDays"),
        _ => format!("jurisCal_{cal_id}_businessDaysBetween"),
    };
    let rendered: Vec<String> = val_args
        .iter()
        .map(|x| {
            format!(
                "({})",
                emit_expr_lean(x, disc_map, disc_cursor, false, int_vars, ctx)
            )
        })
        .collect();
    let call_str = format!("({fn_name} {})", rendered.join(" "));
    if as_prop {
        format!("({call_str} = true)")
    } else {
        call_str
    }
}

fn is_calendar_builtin_name(name: &str) -> bool {
    matches!(
        name,
        "day_of_week"
            | "is_weekend"
            | "is_business_day"
            | "next_business_day"
            | "prev_business_day"
            | "add_business_days"
            | "business_days_between"
    )
}

fn lean_extract_calendar_name(arg: Option<&Expr>) -> &str {
    match arg.map(|e| &e.kind) {
        Some(ExprKind::Ident(s) | ExprKind::StringLit(s)) => s.as_str(),
        _ => "USFederal",
    }
}

fn extract_single_bounded_date_var(qv: &juris_syntax::ast::QuantVar) -> Option<(i64, i64, String)> {
    let TypeExpr::Bounded {
        inner,
        min,
        max,
        inclusive,
        ..
    } = &qv.ty
    else {
        return None;
    };
    if !matches!(inner.as_ref(), TypeExpr::Named(n, _) if n == "Date") {
        return None;
    }
    let (ExprKind::DateLit(lo), ExprKind::DateLit(hi)) = (&min.kind, &max.kind) else {
        return None;
    };
    let lo_day = days_from_civil(*lo);
    let hi_day = days_from_civil(*hi);
    let hi_incl = if *inclusive { hi_day } else { hi_day - 1 };
    Some((lo_day, hi_incl, sanitize_lean_id(&qv.name)))
}

fn program_uses_calendars_lean(program: &CheckedProgram) -> bool {
    if !program.calendars.is_empty() {
        return true;
    }
    let mut calls = BTreeSet::new();
    for r in &program.rules {
        collect_block_calls(&r.decl.body, &mut calls);
    }
    for h in &program.holdings {
        if let Some(b) = &h.decl.body {
            collect_block_calls(b, &mut calls);
        }
    }
    for v in &program.verifies {
        if let VerifyKind::Forall { guard, body, .. } = &v.kind {
            if let Some(g) = guard {
                collect_expr_calls(g, &mut calls);
            }
            collect_expr_calls(body, &mut calls);
        }
    }
    calls.iter().any(|c| is_calendar_builtin_name(c))
}

fn infer_program_calendar_year_window(program: &CheckedProgram) -> (i32, i32) {
    let mut min_y = i32::MAX;
    let mut max_y = i32::MIN;
    let mut record_date = |d: DateValue| {
        min_y = min_y.min(d.year);
        max_y = max_y.max(d.year);
    };
    for v in &program.verifies {
        if let VerifyKind::Forall { vars, .. } = &v.kind {
            for qv in vars {
                if let TypeExpr::Bounded { min, max, .. } = &qv.ty {
                    if let ExprKind::DateLit(d) = &min.kind {
                        record_date(*d);
                    }
                    if let ExprKind::DateLit(d) = &max.kind {
                        record_date(*d);
                    }
                }
            }
        }
    }
    if min_y <= max_y {
        (min_y.saturating_sub(1), max_y.saturating_add(1))
    } else {
        (2020, 2035)
    }
}

fn emit_lean_int_tree(sorted: &[i64]) -> String {
    if sorted.is_empty() {
        return "JurisIntTree.leaf".to_string();
    }
    let mid = sorted.len() / 2;
    let left = emit_lean_int_tree(&sorted[..mid]);
    let right = emit_lean_int_tree(&sorted[mid + 1..]);
    let val = if sorted[mid] < 0 {
        format!("({})", sorted[mid])
    } else {
        sorted[mid].to_string()
    };
    format!("(JurisIntTree.node {val} {left} {right})")
}

fn emit_lean_holiday_rule(rule: &HolidayRule) -> String {
    match rule {
        HolidayRule::Fixed { month, day, since } => {
            let s = since.map_or_else(|| "none".to_string(), |y| format!("(some {y})"));
            format!("JurisHolidayRule.Fixed {month} {day} {s}")
        }
        HolidayRule::NthWeekday {
            month,
            weekday,
            nth,
            day_offset,
            since,
        } => {
            let s = since.map_or_else(|| "none".to_string(), |y| format!("(some {y})"));
            let off = if *day_offset < 0 {
                format!("({day_offset})")
            } else {
                day_offset.to_string()
            };
            format!(
                "JurisHolidayRule.NthWeekday {month} {} {nth} {off} {s}",
                weekday.iso_number()
            )
        }
        HolidayRule::LastWeekday {
            month,
            weekday,
            day_offset,
            since,
        } => {
            let s = since.map_or_else(|| "none".to_string(), |y| format!("(some {y})"));
            let off = if *day_offset < 0 {
                format!("({day_offset})")
            } else {
                day_offset.to_string()
            };
            format!(
                "JurisHolidayRule.LastWeekday {month} {} {off} {s}",
                weekday.iso_number()
            )
        }
        HolidayRule::SpecificDate(d) => {
            format!(
                "JurisHolidayRule.SpecificDate {} {} {}",
                d.year, d.month, d.day
            )
        }
    }
}

fn emit_calendar_section_lean(out: &mut String, program: &CheckedProgram) {
    out.push_str(
        r"/- Business-day & legal-holiday calendar runtime (total across all Gregorian years;
   O(log H) balanced BST fast path inside program horizon + exact Hinnant fallback outside). -/
def jurisDayOfWeek (d : Int) : Int := ((d + 3) % 7) + 1
def jurisIsWeekend (d : Int) : Bool := decide (jurisDayOfWeek d ≥ 6)

def jurisDaysFromCivil (year month day : Int) : Int :=
  let y := year - (if month ≤ 2 then 1 else 0)
  let era := (if y ≥ 0 then y else y - 399) / 400
  let yoe := y - era * 400
  let doy := (153 * (month + (if month > 2 then -3 else 9)) + 2) / 5 + day - 1
  let doe := yoe * 365 + yoe / 4 - yoe / 100 + doy
  era * 146097 + doe - 719468

def jurisCivilFromDays (z : Int) : Int × Int × Int :=
  let shifted := z + 719468
  let era := (if shifted ≥ 0 then shifted else shifted - 146096) / 146097
  let doe := shifted - era * 146097
  let yoe := (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365
  let y := yoe + era * 400
  let doy := doe - (365 * yoe + yoe / 4 - yoe / 100)
  let mp := (5 * doy + 2) / 153
  let d := doy - (153 * mp + 2) / 5 + 1
  let m := mp + (if mp < 10 then 3 else -9)
  (y + (if m ≤ 2 then 1 else 0), m, d)

def jurisDaysInMonth (year month : Int) : Int :=
  if month == 1 || month == 3 || month == 5 || month == 7 || month == 8 || month == 10 || month == 12 then 31
  else if month == 2 then
    if (year % 4 == 0 && year % 100 != 0) || year % 400 == 0 then 29 else 28
  else 30

inductive JurisObservedPolicy where
  | NearestWeekday
  | MondayIfSunday
  | None
  deriving DecidableEq

inductive JurisHolidayRule where
  | Fixed (month day : Int) (since : Option Int)
  | NthWeekday (month weekday nth dayOffset : Int) (since : Option Int)
  | LastWeekday (month weekday dayOffset : Int) (since : Option Int)
  | SpecificDate (year month day : Int)
  deriving DecidableEq

inductive JurisIntTree where
  | leaf
  | node (v : Int) (l r : JurisIntTree)

def JurisIntTree.mem (x : Int) : JurisIntTree → Bool
  | .leaf => false
  | .node v l r =>
    if x == v then true
    else if x < v then l.mem x
    else r.mem x

def jurisApplyObserved (z : Int) (obs : JurisObservedPolicy) : Int :=
  let wd := jurisDayOfWeek z
  match obs with
  | .NearestWeekday => if wd == 6 then z - 1 else if wd == 7 then z + 1 else z
  | .MondayIfSunday => if wd == 7 then z + 1 else z
  | .None => z

def jurisEvalHoliday (rule : JurisHolidayRule) (year : Int) (obs : JurisObservedPolicy) : Option Int :=
  match rule with
  | .Fixed m d since =>
    if since.any (fun s => year < s) || d < 1 || d > jurisDaysInMonth year m then none
    else some (jurisApplyObserved (jurisDaysFromCivil year m d) obs)
  | .NthWeekday m wd nth off since =>
    if since.any (fun s => year < s) || nth < 1 then none
    else
      let firstWd := jurisDayOfWeek (jurisDaysFromCivil year m 1)
      let delta := (wd - firstWd) % 7
      let dayNum := 1 + delta + (nth - 1) * 7
      if dayNum > jurisDaysInMonth year m then none
      else some (jurisDaysFromCivil year m dayNum + off)
  | .LastWeekday m wd off since =>
    if since.any (fun s => year < s) then none
    else
      let dim := jurisDaysInMonth year m
      let lastWd := jurisDayOfWeek (jurisDaysFromCivil year m dim)
      let back := (lastWd - wd) % 7
      some (jurisDaysFromCivil year m (dim - back) + off)
  | .SpecificDate y m d =>
    if y == year then some (jurisDaysFromCivil y m d) else none

def jurisIsHolidayDynamic (obs : JurisObservedPolicy) (rules : List JurisHolidayRule) (z : Int) : Bool :=
  let (y, _, _) := jurisCivilFromDays z
  [y - 1, y, y + 1].any (fun py => rules.any (fun r => jurisEvalHoliday r py obs == some z))

def jurisNextBusinessDayAux (isBday : Int → Bool) (d : Int) : Nat → Int
  | 0 => d
  | fuel + 1 => if isBday d then d else jurisNextBusinessDayAux isBday (d + 1) fuel

def jurisPrevBusinessDayAux (isBday : Int → Bool) (d : Int) : Nat → Int
  | 0 => d
  | fuel + 1 => if isBday d then d else jurisPrevBusinessDayAux isBday (d - 1) fuel

theorem jurisNextBusinessDayAux_ge (isBday : Int → Bool) (d : Int) (fuel : Nat) :
    d ≤ jurisNextBusinessDayAux isBday d fuel := by
  induction fuel generalizing d with
  | zero => exact Int.le_refl d
  | succ n ih =>
    unfold jurisNextBusinessDayAux
    split
    · exact Int.le_refl d
    · exact Int.le_trans (by omega) (ih (d + 1))

theorem jurisPrevBusinessDayAux_le (isBday : Int → Bool) (d : Int) (fuel : Nat) :
    jurisPrevBusinessDayAux isBday d fuel ≤ d := by
  induction fuel generalizing d with
  | zero => exact Int.le_refl d
  | succ n ih =>
    unfold jurisPrevBusinessDayAux
    split
    · exact Int.le_refl d
    · exact Int.le_trans (ih (d - 1)) (by omega)

def jurisStepBusinessDays (isBday : Int → Bool) (step : Int) (z : Int) (rem : Nat) : Nat → Int
  | 0 => z
  | fuel + 1 =>
    if rem == 0 then z
    else
      let nz := z + step
      if isBday nz then jurisStepBusinessDays isBday step nz (rem - 1) fuel
      else jurisStepBusinessDays isBday step nz rem fuel

def jurisAddBusinessDaysAux (isBday : Int → Bool) (d n : Int) : Int :=
  if n == 0 then d
  else if n > 0 then
    let k := n.toNat
    jurisStepBusinessDays isBday 1 d k (k * 8 + 32)
  else
    let k := (-n).toNat
    jurisStepBusinessDays isBday (-1) d k (k * 8 + 32)

def jurisCountBusinessDaysRange (isBday : Int → Bool) (cur : Int) : Nat → Int → Int
  | 0, acc => acc
  | n + 1, acc =>
    let nextAcc := if isBday cur then acc + 1 else acc
    jurisCountBusinessDaysRange isBday (cur + 1) n nextAcc

def jurisBusinessDaysBetweenAux (isBday : Int → Bool) (a b : Int) : Int :=
  if a == b then 0
  else if b > a then
    jurisCountBusinessDaysRange isBday (a + 1) (b - a).toNat 0
  else
    -(jurisCountBusinessDaysRange isBday (b + 1) (a - b).toNat 0)

def jurisCheckIntRangeBisect (p : Int → Bool) (lo : Int) (count : Nat) : Nat → Bool
  | 0 => if count = 0 then true else p lo
  | fuel + 1 =>
    if count = 0 then true
    else if count = 1 then p lo
    else
      let half := count / 2
      jurisCheckIntRangeBisect p lo half fuel &&
      jurisCheckIntRangeBisect p (lo + (half : Int)) (count - half) fuel

theorem jurisCheckIntRangeBisect_sound (p : Int → Bool) (fuel : Nat) :
    ∀ (lo : Int) (count : Nat), count ≤ 2 ^ fuel →
    jurisCheckIntRangeBisect p lo count fuel = true →
    ∀ k : Nat, k < count → p (lo + (k : Int)) = true := by
  induction fuel with
  | zero =>
    intro lo count hbound h k hk
    unfold jurisCheckIntRangeBisect at h
    have hcount : count = 1 := by
      have : count ≤ 1 := by simpa using hbound
      omega
    have hk0 : k = 0 := by omega
    subst hcount; subst hk0
    simpa using h
  | succ f ih =>
    intro lo count hbound h k hk
    have h2 : count ≤ 2 * 2 ^ f := by
      rw [Nat.pow_succ'] at hbound
      exact hbound
    unfold jurisCheckIntRangeBisect at h
    split at h
    · omega
    · split at h
      · have hk0 : k = 0 := by omega
        subst hk0
        simpa using h
      · rw [Bool.and_eq_true] at h
        by_cases hlt : k < count / 2
        · exact ih lo (count / 2) (by omega) h.1 k hlt
        · have hsub := ih (lo + ((count / 2 : Nat) : Int)) (count - count / 2) (by omega) h.2 (k - count / 2) (by omega)
          have heq : lo + ((count / 2 : Nat) : Int) + (((k - count / 2 : Nat) : Int)) = lo + (k : Int) := by
            omega
          rw [heq] at hsub
          exact hsub

theorem jurisForallIntRange_bisect (lo hi : Int) (p : Int → Bool) (fuel : Nat)
    (hbound : Int.toNat (hi - lo + 1) ≤ 2 ^ fuel)
    (h : jurisCheckIntRangeBisect p lo (Int.toNat (hi - lo + 1)) fuel = true) :
    ∀ d : Int, lo ≤ d → d ≤ hi → p d = true := by
  intro d hlo hhi
  have hk : Int.toNat (d - lo) < Int.toNat (hi - lo + 1) := by omega
  have hp := jurisCheckIntRangeBisect_sound p fuel lo (Int.toNat (hi - lo + 1)) hbound h (Int.toNat (d - lo)) hk
  have hcast : ((Int.toNat (d - lo) : Nat) : Int) = d - lo := Int.toNat_of_nonneg (by omega)
  have heq : lo + ((Int.toNat (d - lo) : Nat) : Int) = d := by omega
  rw [heq] at hp
  exact hp

",
    );

    let (win_lo_y, win_hi_y) = infer_program_calendar_year_window(program);
    let win_lo_day = days_from_civil(DateValue {
        year: win_lo_y,
        month: 1,
        day: 1,
    });
    let win_hi_day = days_from_civil(DateValue {
        year: win_hi_y,
        month: 12,
        day: 31,
    });

    let mut cals: Vec<ResolvedCalendar> = Vec::new();
    for bname in BUILTIN_CALENDAR_NAMES {
        if let Some(c) = builtin_calendar(bname) {
            cals.push(c);
        }
    }
    for c in program.calendars.values() {
        cals.push(c.clone());
    }

    for cal in &cals {
        let cid = sanitize_lean_id(&cal.name);
        let wk_check = if cal.weekends.len() == 2
            && cal.weekends.contains(&juris_syntax::ast::Weekday::Saturday)
            && cal.weekends.contains(&juris_syntax::ast::Weekday::Sunday)
        {
            "decide (jurisDayOfWeek d < 6)".to_string()
        } else if cal.weekends.is_empty() {
            "true".to_string()
        } else {
            let wks: Vec<String> = cal
                .weekends
                .iter()
                .map(|w| w.iso_number().to_string())
                .collect();
            format!("!([{}].contains (jurisDayOfWeek d))", wks.join(", "))
        };
        let streak = max_non_business_streak(cal, win_lo_y, win_hi_y);
        let fuel = streak.saturating_add(4).clamp(10, 32);

        if cal.holidays.is_empty() {
            let _ = writeln!(
                out,
                "def jurisCal_{cid}_isBusinessDay (d : Int) : Bool := {wk_check}"
            );
        } else {
            let holidays = holiday_epoch_days_in_range(cal, win_lo_y, win_hi_y);
            let bst = emit_lean_int_tree(&holidays);
            let obs = match cal.observed {
                ObservedPolicy::NearestWeekday => "JurisObservedPolicy.NearestWeekday",
                ObservedPolicy::MondayIfSunday => "JurisObservedPolicy.MondayIfSunday",
                ObservedPolicy::None => "JurisObservedPolicy.None",
            };
            let rules_lean: Vec<String> = cal.holidays.iter().map(emit_lean_holiday_rule).collect();
            let _ = writeln!(
                out,
                "def jurisCal_{cid}_holidayTree : JurisIntTree := {bst}"
            );
            let _ = writeln!(
                out,
                "def jurisCal_{cid}_holidayRules : List JurisHolidayRule := [{}]",
                rules_lean.join(", ")
            );
            let _ = writeln!(
                out,
                "def jurisCal_{cid}_isBusinessDay (d : Int) : Bool :=\n  {wk_check} && !(if {win_lo_day} ≤ d && d ≤ {win_hi_day} then jurisCal_{cid}_holidayTree.mem d else jurisIsHolidayDynamic {obs} jurisCal_{cid}_holidayRules d)"
            );
        }
        let _ = writeln!(
            out,
            "def jurisCal_{cid}_nextBusinessDay (d : Int) : Int := jurisNextBusinessDayAux jurisCal_{cid}_isBusinessDay d {fuel}"
        );
        let _ = writeln!(
            out,
            "def jurisCal_{cid}_prevBusinessDay (d : Int) : Int := jurisPrevBusinessDayAux jurisCal_{cid}_isBusinessDay d {fuel}"
        );
        let _ = writeln!(
            out,
            "def jurisCal_{cid}_addBusinessDays (d n : Int) : Int := jurisAddBusinessDaysAux jurisCal_{cid}_isBusinessDay d n"
        );
        let _ = writeln!(
            out,
            "def jurisCal_{cid}_businessDaysBetween (a b : Int) : Int := jurisBusinessDaysBetweenAux jurisCal_{cid}_isBusinessDay a b"
        );
        let _ = writeln!(
            out,
            "theorem jurisCal_{cid}_nextBusinessDay_ge (d : Int) : d ≤ jurisCal_{cid}_nextBusinessDay d := jurisNextBusinessDayAux_ge jurisCal_{cid}_isBusinessDay d {fuel}"
        );
        let _ = writeln!(
            out,
            "grind_pattern jurisCal_{cid}_nextBusinessDay_ge => jurisCal_{cid}_nextBusinessDay d"
        );
        let _ = writeln!(
            out,
            "theorem jurisCal_{cid}_prevBusinessDay_le (d : Int) : jurisCal_{cid}_prevBusinessDay d ≤ d := jurisPrevBusinessDayAux_le jurisCal_{cid}_isBusinessDay d {fuel}"
        );
        let _ = writeln!(
            out,
            "grind_pattern jurisCal_{cid}_prevBusinessDay_le => jurisCal_{cid}_prevBusinessDay d\n"
        );
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]
mod tests {
    use super::*;
    use juris_core::check_program;
    use juris_syntax::parse_source;

    #[test]
    fn exports_zero_sorry_lean4_proofs_and_kernel_checks_when_lean_present() {
        let src = r#"
rule penalty(base: Money<USD>) -> Money<USD> ! Discretionary<Judge> {
    let fine = discretionary("IRC §6662")
        adjudicator Judge
        returns Money<USD> in $0.00..=$10_000.00
    {
        safe_harbor "Zero" when base <= $0.00 => $0.00;
        ask("Set penalty")
    };
    base + fine
}

verify "Bounded penalty" {
    forall b: Money<USD> in $0.00..=$100_000.00 {
        penalty(b) <= b + $10_000.00
    }
}
"#;
        let prog = parse_source(src, "penalty.law").unwrap();
        let checked = check_program(&prog).unwrap();
        let lean = export_lean4(&checked);
        assert!(lean.contains("axiom discretionary_Judge_1 : ExactNum"));
        assert!(lean.contains("axiom discretionary_Judge_1_bounds"));
        assert!(lean.contains("noncomputable def penalty"));
        assert!(lean.contains("theorem verify_1_Bounded_penalty"));
        assert!(lean.contains("have h_disc_bound_1 := discretionary_Judge_1_bounds"));
        assert!(
            !lean.contains("sorry"),
            "exported Lean 4 must not contain sorry:\n{lean}"
        );

        let report = verify_lean4(&lean);
        if report.lean_available {
            assert!(
                report.verified,
                "Lean 4 kernel verification failed: errors={:?}, sorry_count={}",
                report.errors, report.sorry_count
            );
            assert_eq!(report.sorry_count, 0);
        }
    }

    #[test]
    fn lean4_preserves_unscaled_int_arithmetic_and_verifies_enum_and_bilinear_nonneg() {
        let src = r#"
enum Tier { Basic, Plus }

pure rule fpl_base(size: Int) -> Money<USD> {
    let members = max(1, size);
    $15_000.00 + $5_000.00 * (members - 1)
}

pure rule subsidy(t: Tier, income: Money<USD>, size: Int, premium: Money<USD>) -> Money<USD> {
    let fpl = fpl_base(size);
    let ratio = (income - fpl) / fpl;
    let contrib = match t {
        Tier::Basic => income * (0.02 + 0.05 * max(0.0, ratio)),
        Tier::Plus => income * 5%,
    };
    if income < fpl { $0.00 } else { max($0.00, premium - contrib) }
}

verify "Subsidy is always between $0 and premium across all tiers" {
    forall t: Tier,
           income: Money<USD> in $0.00..=$200_000.00,
           premium: Money<USD> in $0.00..=$30_000.00
    {
        subsidy(t, income, 4, premium) >= $0.00
        && subsidy(t, income, 4, premium) <= premium
    }
}
"#;
        let prog = parse_source(src, "fpl_enum.law").unwrap();
        let checked = check_program(&prog).unwrap();
        let lean = export_lean4(&checked);
        // Unscaled Int multiplication `(members - 1)` must NOT go through `jurisMulScaled`!
        assert!(
            lean.contains("(5000000000 * (members - 1))"),
            "expected unscaled Int multiplication for `(members - 1)`, got:\n{lean}"
        );
        assert!(lean.contains("cases t <;>"));
        assert!(lean.contains("grind_pattern jurisMulScaled_nonneg"));

        let report = verify_lean4(&lean);
        if report.lean_available {
            assert!(
                report.verified,
                "Lean 4 verification failed: errors={:?}",
                report.errors
            );
            assert_eq!(report.sorry_count, 0);
        }
    }

    #[test]
    fn lean4_verifies_unfactored_bilinear_monotonicity_and_unbounded_list_theorems() {
        let src = r#"
struct Tranche {
    amount: Money<USD>,
    senior: Bool,
}

pure rule rate_hi(r: Money<USD>) -> Money<USD> { max(r, $16.50) }
pure rule rate_lo(r: Money<USD>) -> Money<USD> { max(r, $7.25) }
pure rule hrs_hi(h: Decimal) -> Decimal { if h > 8.0 { h + (h - 8.0) * 50% } else { h } }
pure rule pay_hi(r: Money<USD>, h: Decimal) -> Money<USD> { rate_hi(r) * hrs_hi(h) }
pure rule pay_lo(r: Money<USD>, h: Decimal) -> Money<USD> { rate_lo(r) * h }

pure rule senior_sum(xs: List<Tranche>) -> Money<USD> {
    sum(filter(xs, |t| t.senior), |t| t.amount)
}
pure rule total_sum(xs: List<Tranche>) -> Money<USD> {
    sum(xs, |t| t.amount)
}
pure rule fold_sum(xs: List<Tranche>) -> Money<USD> {
    fold(xs, $0.00, |acc, t| acc + t.amount)
}

verify "Unfactored bilinear pay dominance" {
    forall r: Money<USD> in $0.00..=$500.00, h: Decimal in 0.0..=24.0 {
        pay_hi(r, h) >= pay_lo(r, h)
    }
}

verify "Unbounded senior sum never exceeds total sum" {
    forall xs: List<Tranche> where all(xs, |t| t.amount >= $0.00) {
        senior_sum(xs) <= total_sum(xs)
    }
}

verify "Unbounded fold equals sum" {
    forall xs: List<Tranche> {
        fold_sum(xs) == total_sum(xs)
    }
}
"#;
        let prog = parse_source(src, "phase5_lean.law").unwrap();
        let checked = check_program(&prog).unwrap();
        let lean = export_lean4(&checked);
        assert!(lean.contains("theorem jurisScaledProd_mono"));
        assert!(lean.contains("theorem jurisSum_filter_le"));
        assert!(!lean.contains("sorry"));

        let report = verify_lean4(&lean);
        if report.lean_available {
            assert!(
                report.verified,
                "Lean 4 Phase 5 verification failed: errors={:?}",
                report.errors
            );
            assert_eq!(report.sorry_count, 0);
        }
    }

    #[test]
    fn lean4_verifies_tagged_enums_maps_hours_and_total_fuel_fixpoints() {
        let src = r#"
enum Fine {
    None,
    Cap(Money<USD>),
}

struct Hop {
    src: String,
    dst: String,
}

pure rule compute_fine(x: Money<USD>, breached: Bool) -> Fine {
    if breached { Fine::Cap(max($10_000.00, x * 2%)) } else { Fine::None }
}

pure rule extract_fine(f: Fine) -> Money<USD> {
    match f {
        Fine::None => $0.00,
        Fine::Cap(amt) => amt,
    }
}

fixpoint reaches(start: String, target: String, hops: List<Hop>) -> Bool
  max_iters 4
{
    any(hops, |h| h.src == start && (h.dst == target || reaches(h.dst, target, hops)))
}

verify "Tagged enum payload cap is always >= $10k when breached" {
    forall x: Money<USD> in $0.00..=$1_000_000.00 {
        extract_fine(compute_fine(x, true)) >= $10_000.00
    }
}

verify "Unbounded Map insert satisfies get_or and contains_key" {
    forall m: Map<String, Bool>, k: String {
        get_or(insert(m, k, true), k, false) && k in insert(m, k, true)
    }
}

verify "72 hours equals 3 days in Date arithmetic" {
    forall d: Date {
        d + 72.hours == d + 3.days && 72.hours == 3.days
    }
}

verify "Total fuel-bounded fixpoint proves 2-hop reachability" {
    forall mid: String {
        reaches("A", "C", [Hop { src: "A", dst: mid }, Hop { src: mid, dst: "C" }])
    }
}
"#;
        let prog = parse_source(src, "phase6_lean.law").unwrap();
        let checked = check_program(&prog).unwrap();
        let lean = export_lean4(&checked);
        assert!(lean.contains("def reaches_fuel (fuel : Nat)"));
        assert!(!lean.contains("partial def"));
        assert!(!lean.contains("sorry"));

        let report = verify_lean4(&lean);
        if report.lean_available {
            assert!(
                report.verified,
                "Lean 4 Phase 6 verification failed: errors={:?}",
                report.errors
            );
            assert_eq!(report.sorry_count, 0);
        }
    }

    #[test]
    fn lean4_verifies_precedent_holdings_no_zombies_and_harmonized_circuits() {
        let src = r#"
holding chevron court SupremeCourt decided 1984-06-25;
holding loper court SupremeCourt decided 2024-06-28 overrules chevron;

holding ca2_ok
  court Appellate(CA2)
  decided 2025-01-01
  interprets "IRC §162(a)"
  follows loper
  (x: Money<USD>, dedicated: Bool) -> Bool
{
    dedicated && x <= $10_000.00
}

holding ca9_ok
  court Appellate(CA9)
  decided 2025-02-01
  interprets "IRC §162(a)"
  follows loper
  (x: Money<USD>, dedicated: Bool) -> Bool
{
    if x > $10_000.00 { false } else { dedicated }
}

verify "Zero zombie precedent" { no_zombie_precedent }
verify "CA2 and CA9 harmonized" { no_circuit_split on "IRC §162(a)" }
"#;
        let prog = parse_source(src, "phase8_precedent.law").unwrap();
        let checked = check_program(&prog).unwrap();
        let lean = export_lean4(&checked);
        assert!(lean.contains("inductive CourtTier"));
        assert!(lean.contains("def zombiePrecedents : List String :="));
        assert!(lean.contains("def reachesDeadHolding"));
        assert!(!lean.contains("sorry"));

        let report = verify_lean4(&lean);
        if report.lean_available {
            assert!(
                report.verified,
                "Lean 4 Phase 8 precedent verification failed: errors={:?}",
                report.errors
            );
            assert_eq!(report.sorry_count, 0);
        }
    }

    #[test]
    fn lean4_verifies_enum_returning_discretionary_axiom() {
        let src = r#"
adjudicator Specialist;
enum Outcome { Approved, Rejected }

rule review(ok: Bool, flagged: Bool) -> Outcome ! Discretionary<Specialist> {
    require ok else return Outcome::Rejected;
    discretionary("Specialist Risk Screen")
        adjudicator Specialist
        returns Outcome
        factors ["prior agency rulings"]
    {
        safe_harbor "Unflagged" when !flagged => Outcome::Approved;
        ask("Does the submission pass discretionary review?")
    }
}
"#;
        let prog = parse_source(src, "enum_disc.law").unwrap();
        let checked = check_program(&prog).unwrap();
        let lean = export_lean4(&checked);
        assert!(
            lean.contains("axiom discretionary_Specialist_1 : Bool → Bool → Outcome"),
            "expected parameterized enum-typed discretionary axiom:\n{lean}"
        );
        assert!(!lean.contains("sorry"));

        let report = verify_lean4(&lean);
        if report.lean_available {
            assert!(
                report.verified,
                "Lean 4 enum discretionary verification failed: errors={:?}",
                report.errors
            );
            assert_eq!(report.sorry_count, 0);
        }
    }

    #[test]
    fn lean4_keeps_constant_lookup_table_opaque_for_three_branch_helper() {
        let src = r#"
pure rule tier_deduction(size: Int in 1..=6) -> Money<USD> {
    if size <= 3 { $209.00 }
    else if size == 4 { $223.00 }
    else if size == 5 { $261.00 }
    else { $299.00 }
}

pure rule shelter_helper(
    elderly: Bool,
    homeless: Bool,
    adj: Money<USD> in $0.00..=$40_000.00,
    shelter: Money<USD> in $0.00..=$6_000.00,
) -> Money<USD> {
    let half = adj * 50%;
    let itemized = if shelter <= half {
        $0.00
    } else {
        let excess = shelter - half;
        if elderly || excess <= $744.00 { excess } else { $744.00 }
    };
    if homeless && $198.99 > itemized { $198.99 } else { itemized }
}

pure rule net_inc(
    size: Int in 1..=6,
    elderly: Bool,
    homeless: Bool,
    gross: Money<USD> in $0.00..=$40_000.00,
    shelter: Money<USD> in $0.00..=$6_000.00,
) -> Money<USD> {
    let d = tier_deduction(size);
    let adj = if gross > d { gross - d } else { $0.00 };
    let sh = shelter_helper(elderly, homeless, adj, shelter);
    if adj > sh { adj - sh } else { $0.00 }
}

verify "Elderly status never increases net income" {
    forall size: Int in 1..=6, homeless: Bool, gross: Money<USD> in $0.00..=$40_000.00, shelter: Money<USD> in $0.00..=$6_000.00 {
        net_inc(size, true, homeless, gross, shelter) <= net_inc(size, false, homeless, gross, shelter)
    }
}
"#;
        let prog = parse_source(src, "compact_lookup.law").unwrap();
        let checked = check_program(&prog).unwrap();
        let lean = export_lean4(&checked);
        assert!(
            lean.contains("dsimp only [net_inc, shelter_helper,"),
            "expected compact_rules to include 3-branch shelter_helper while omitting 4-tier constant lookup table:\n{lean}"
        );
        assert!(!lean.contains("sorry"));

        let report = verify_lean4(&lean);
        if report.lean_available {
            assert!(
                report.verified,
                "Lean 4 compact lookup verification failed: errors={:?}",
                report.errors
            );
            assert_eq!(report.sorry_count, 0);
        }
    }

    #[test]
    fn lean4_rejects_false_relational_discretionary_equality() {
        let src = r#"
adjudicator Court;

rule agency_permit(income: Money<USD> in $0.00..=$1_000_000.00) -> Bool ! Discretionary<Court> {
    discretionary("Permit Discretion")
        adjudicator Court
        returns Bool
        factors ["public interest"]
    {
        ask("Grant permit?")
    }
}

verify "Court must issue identical ruling for EVERY two different applicants" {
    forall a: Money<USD> in $0.00..=$1_000_000.00, b: Money<USD> in $0.00..=$1_000_000.00 {
        agency_permit(a) == agency_permit(b)
    }
}
"#;
        let prog = parse_source(src, "disc_soundness.law").unwrap();
        let checked = check_program(&prog).unwrap();
        let lean = export_lean4(&checked);
        assert!(
            lean.contains("axiom discretionary_Court_1 : ExactNum → Bool"),
            "expected parameterized discretionary axiom:\n{lean}"
        );
        let report = verify_lean4(&lean);
        if report.lean_available {
            assert!(
                !report.verified,
                "Lean 4 MUST reject false relational equality on parameterized discretionary rule!"
            );
        }
    }

    #[test]
    fn lean4_rejects_violated_floor_preemption_override() {
        let src = r#"
authority Statute(Federal) floor;
pure rule fed_floor(hours: Int in 1..=40) -> Money<USD> {
    $7.25 * hours
}

authority Statute(State:TX);
pure rule bad_state_floor(hours: Int in 1..=40) -> Money<USD> overrides fed_floor {
    $1.00 * hours
}

verify "Federal floor respected" { preemption_sound }
"#;
        let prog = parse_source(src, "bad_preemption.law").unwrap();
        let checked = check_program(&prog).unwrap();
        let lean = export_lean4(&checked);
        assert!(
            lean.contains("(bad_state_floor hours) ≥ (fed_floor hours)"),
            "expected real floor inequality theorem in Lean:\n{lean}"
        );
        let report = verify_lean4(&lean);
        if report.lean_available {
            assert!(
                !report.verified,
                "Lean 4 MUST reject a $1.00 state override violating a $7.25 federal floor!"
            );
        }
    }

    #[test]
    fn lean4_rejects_zombie_precedent_inside_kernel() {
        let src = r#"
holding old_case court SupremeCourt decided 1984-06-25;
holding new_case court SupremeCourt decided 2024-06-28 overrules old_case;
pure rule zombie_rule(x: Int) -> Int follows old_case { x }

verify "No zombies" { no_zombie_precedent }
"#;
        let prog = parse_source(src, "zombie_kernel.law").unwrap();
        let checked = check_program(&prog).unwrap();
        let lean = export_lean4(&checked);
        assert!(lean.contains("allPrecedentDependents"));
        let report = verify_lean4(&lean);
        if report.lean_available {
            assert!(
                !report.verified,
                "Lean 4 kernel MUST fail `decide` when zombie_rule follows overruled old_case!"
            );
        }
    }

    #[test]
    fn lean4_verifies_business_day_calendars_rollover_and_counting() {
        let src = r#"
calendar OregonAgency extends USFederal {
    observed: NearestWeekday;
    holidays: [nth_weekday(11, Thursday, 4) + 1];
    exclude: [nth_weekday(10, Monday, 2)];
}

pure rule federal_filing_due(d: Date) -> Date {
    next_business_day(d + 30.days, USFederal)
}

verify "USFederal rollover always lands on a business day >= d across all of 2026" {
    forall d: Date in 2026-01-01..=2026-12-31 {
        next_business_day(d, USFederal) >= d
        && is_business_day(next_business_day(d, USFederal), USFederal)
        && prev_business_day(d, USFederal) <= d
        && is_business_day(prev_business_day(d, USFederal), USFederal)
    }
}

verify "OregonAgency +5 business days round-trips cleanly across all of 2026" {
    forall d: Date in 2026-01-01..=2026-12-31 where is_business_day(d, OregonAgency) {
        business_days_between(d, add_business_days(d, 5, OregonAgency), OregonAgency) == 5
    }
}

verify "Unbounded rollover is always >= input date for every integer date" {
    forall d: Date {
        next_business_day(d, USFederal) >= d && prev_business_day(d, USFederal) <= d
    }
}
"#;
        let prog = parse_source(src, "lean_bdays.law").unwrap();
        let checked = check_program(&prog).unwrap();
        let lean = export_lean4(&checked);
        assert!(lean.contains("jurisCal_OregonAgency_isBusinessDay"));
        let report = verify_lean4(&lean);
        if report.lean_available {
            assert!(
                report.verified,
                "Lean 4.36 MUST kernel-verify all 3 business-day theorems with 0 sorrys!\nerrors: {:?}\nwarnings: {:?}",
                report.errors, report.warnings
            );
            assert_eq!(report.sorry_count, 0);
        }
    }
}
