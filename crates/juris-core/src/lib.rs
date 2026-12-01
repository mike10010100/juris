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

//! # `juris-core`: Unified Core IR, Type/Effect/Evidence Checker & Statutory Auditor
//!
//! Performs static verification of `juris` programs:
//! - Lattice-indexed evidentiary subtyping (`Preponderance < ClearAndConvincing < BeyondReasonableDoubt < Stipulated`)
//! - Rust-`unsafe`-inspired `discretionary` effect propagation and `pure` enforcement
//! - Authority supremacy (`Constitution > Statute > Regulation > Local > Contract`) & `non_derogable` floors
//! - Bitemporal rule resolution, retroactivity auditing, and temporal-gap detection
//!
//! ## Example
//!
//! ```rust
//! use juris_core::{audit_program, check_program};
//! use juris_syntax::parse_source;
//!
//! let src = "pure rule bracket(x: Money<USD>) -> Money<USD> { x * 20% }";
//! let parsed = parse_source(src, "tax.law").expect("parse");
//! let checked = check_program(&parsed).expect("check");
//! let report = audit_program(&checked);
//! assert_eq!(report.pure_rules, 1);
//! ```

/// `cargo-geiger`-style static transparency and discretionary-surface auditor.
pub mod audit;
/// Bitemporal rule resolution, amendment chains, and temporal-gap detection.
pub mod bitemporal;
/// Static type, evidentiary-lattice, effect, and authority supremacy checker.
pub mod checker;
/// Exact Gregorian calendar arithmetic without floating-point or timezone drift.
pub mod date;
/// Exact 6-decimal fixed-point arithmetic for money, percentages, and units.
pub mod decimal;
/// Unified checked intermediate representation (`CheckedProgram`).
pub mod ir;
/// Canonical resolved type representation and evidentiary lattice subtyping.
pub mod types;

pub use audit::{AuditReport, audit_program};
pub use checker::{CheckDiagnostic, check_program};
pub use decimal::ExactDecimal;
pub use ir::CheckedProgram;
pub use types::Ty;

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]
mod tests {
    use super::*;
    use juris_syntax::parse_source;

    #[test]
    fn rejects_undeclared_discretionary_in_pure_rule() {
        let src = r#"
rule sneaky_tax(x: Money<USD>) -> Money<USD> {
    let ok = discretionary("IRC §162(a)") adjudicator TaxCourt returns Bool {
        ask("Is this reasonable?")
    };
    if ok { x } else { $0.00 }
}
"#;
        let prog = parse_source(src, "sneaky.law").unwrap();
        let errs = check_program(&prog).expect_err("should reject undeclared discretionary effect");
        assert!(errs.iter().any(|e| e.code == "E0202"));
    }

    #[test]
    fn enforces_evidentiary_lattice_subtyping() {
        let bad_src = "
rule criminal_conviction(guilt: Proven<Bool, Preponderance>) -> Proven<Bool, BeyondReasonableDoubt> {
    guilt
}
";
        let bad_prog = parse_source(bad_src, "bad_evid.law").unwrap();
        let errs = check_program(&bad_prog)
            .expect_err("Preponderance must NOT satisfy BeyondReasonableDoubt");
        assert!(
            errs.iter()
                .any(|e| e.message.contains("insufficient evidentiary standard"))
        );

        let good_src = "
rule civil_from_criminal(guilt: Proven<Bool, BeyondReasonableDoubt>) -> Proven<Bool, Preponderance> {
    guilt
}
";
        let good_prog = parse_source(good_src, "good_evid.law").unwrap();
        check_program(&good_prog).expect("BeyondReasonableDoubt must satisfy Preponderance");
    }

    #[test]
    fn enforces_non_derogable_statutory_authority() {
        let src = "
authority Statute(State) non_derogable;
rule minimum_habitability(x: Bool) -> Bool { true }

authority Contract;
rule landlord_override(x: Bool) -> Bool overrides minimum_habitability { false }
";
        let prog = parse_source(src, "override_fail.law").unwrap();
        let errs = check_program(&prog)
            .expect_err("Contract must not override non_derogable State Statute");
        assert!(errs.iter().any(|e| e.code == "E0302"));
    }

    #[test]
    fn rejects_contract_violating_non_derogable_deontic_prohibition() {
        let src = "
authority Statute(State) non_derogable;
party Landlord, Tenant;

deontic state_housing_act() {
    prohibition no_waiver:
        bearer Landlord
        must_not WaiveHabitability
        on_breach => remedy VoidClause
}

authority Contract;
deontic sketchy_lease() {
    permission landlord_waives:
        bearer Landlord
        may WaiveHabitability
}
";
        let prog = parse_source(src, "lease_floor.law").unwrap();
        let errs = check_program(&prog).expect_err(
            "Contract deontic permission must not violate non_derogable statutory prohibition",
        );
        assert!(errs.iter().any(|e| e.code == "E0303"));
    }

    #[test]
    fn audits_discretionary_surfaces_and_retroactivity() {
        let src = r#"
authority Statute(Federal);
domain Tax;

rule pure_bracket(income: Money<USD>) -> Money<USD>
  effective 2024-01-01..
  enacted 2023-12-01
{
    income * 22%
}

rule retro_credit(income: Money<USD>) -> Money<USD> ! Discretionary<TaxCourt>
  effective 2023-01-01..
  enacted 2024-06-15
{
    let ok = discretionary("IRC §999") adjudicator TaxCourt returns Bool {
        safe_harbor "Standard" when income <= $50_000.00 => true;
        ask("Qualifies under hardship?")
    };
    if ok { $1_000.00 } else { $0.00 }
}
"#;
        let prog = parse_source(src, "audit.law").unwrap();
        let checked = check_program(&prog).expect("should check cleanly");
        let report = audit_program(&checked);
        assert_eq!(report.total_rules, 2);
        assert_eq!(report.pure_rules, 1);
        assert_eq!(report.discretionary_rules, 1);
        assert_eq!(report.discretionary_sites.len(), 1);
        assert_eq!(report.discretionary_sites[0].safe_harbor_count, 1);
        assert_eq!(report.retroactive_rules.len(), 1);
        assert_eq!(report.retroactive_rules[0].name, "retro_credit");
    }
}
