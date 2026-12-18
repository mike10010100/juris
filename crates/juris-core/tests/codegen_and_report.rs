#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic)]

use juris_core::{
    CodegenTarget, ReportFormat, build_lawyer_report, check_program, compile_program,
    load_and_check_path, render_lawyer_report,
};
use juris_syntax::parse_source;
use std::path::PathBuf;
use std::process::Command;

fn repo_root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .to_path_buf()
}

fn make_temp_dir(label: &str) -> PathBuf {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    let dir = std::env::temp_dir().join(format!(
        "juris_codegen_test_{label}_{}_{}",
        std::process::id(),
        nanos
    ));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn compiles_tax_and_discretionary_rules_to_python_typescript_and_rust_and_matches_runtime() {
    let src = r#"
authority Statute(Federal);
domain Tax;
adjudicator TaxCourt;

enum Category { Payroll, Entertainment }

struct Expense {
    amount: Money<USD>,
    category: Category,
    from: String,
}

#[cite("26 U.S.C. § 162(a)")]
rule deductible_expense(exp: Expense) -> Money<USD> ! Discretionary<TaxCourt> {
    require exp.amount > $0.00 else return $0.00;
    let ok = discretionary("IRC §162(a)")
        adjudicator TaxCourt
        returns Bool
        factors ["ordinary", "necessary"]
    {
        safe_harbor "Payroll Safe Harbor"
            when exp.category == Category::Payroll && exp.amount <= $250_000.00
            => true;
        ask("Is this expense ordinary and necessary?")
    };
    if ok { round_half_up(exp.amount * 100%, 2) } else { $0.00 }
}

pure rule marginal_tax(income: Money<USD>) -> Money<USD> {
    if income <= $10_000.00 {
        income * 10%
    } else {
        $1_000.00 + (income - $10_000.00) * 22%
    }
}
"#;
    let parsed = parse_source(src, "tax_codegen.law").unwrap();
    let checked = check_program(&parsed).unwrap();

    let py = compile_program(&checked, CodegenTarget::Python);
    let ts = compile_program(&checked, CodegenTarget::TypeScript);
    let rs = compile_program(&checked, CodegenTarget::Rust);

    assert_eq!(py.rule_count, 2);
    assert_eq!(ts.rule_count, 2);
    assert_eq!(rs.rule_count, 2);
    assert!(py.source.contains("from_: str"));
    assert!(rs.source.contains("pub from: String"));
    assert!(ts.source.contains("export class NeedsAdjudication"));

    let tmp = make_temp_dir("parity");
    let py_path = tmp.join("tax_mod.py");
    let rs_path = tmp.join("tax_mod.rs");
    std::fs::write(&py_path, &py.source).unwrap();
    std::fs::write(&rs_path, &rs.source).unwrap();

    // Execute generated Python if python3 is installed
    if let Ok(status) = Command::new("python3")
        .arg("-c")
        .arg(format!(
            r#"
import sys
sys.path.insert(0, "{}")
from decimal import Decimal
import tax_mod as m
assert m.marginal_tax(Decimal("25000.00")) == Decimal("4300.00")
e1 = m.Expense(amount=Decimal("85000.00"), category=m.Category.Payroll, from_="HR")
assert m.deductible_expense(e1) == Decimal("85000.00")
e2 = m.Expense(amount=Decimal("12000.00"), category=m.Category.Entertainment, from_="Sales")
try:
    m.deductible_expense(e2)
    raise AssertionError("expected NeedsAdjudication")
except m.NeedsAdjudication as exc:
    assert exc.adjudicator == "TaxCourt"
"#,
            tmp.display()
        ))
        .status()
    {
        assert!(status.success(), "generated Python failed execution");
    }

    // Compile generated Rust library with rustc
    let rlib = tmp.join("libtax_mod.rlib");
    let rustc_out = Command::new("rustc")
        .args(["--edition=2024", "--crate-type=lib"])
        .arg(&rs_path)
        .arg("-o")
        .arg(&rlib)
        .output()
        .expect("rustc must run");
    assert!(
        rustc_out.status.success(),
        "rustc failed on generated Rust:\n{}",
        String::from_utf8_lossy(&rustc_out.stderr)
    );

    let _ = std::fs::remove_dir_all(&tmp);
}

#[test]
fn compiles_all_major_showcases_and_generates_lawyer_reports() {
    let root = repo_root();
    let showcases = [
        root.join("examples/01_us_tax_code/irc_tax_showcase.law.md"),
        root.join("examples/02_municipal_zoning/adu_permitting.law.md"),
        root.join("examples/08_us_tax_benefit_cliff_stack"),
        root.join("examples/10_gdpr_ccpa_cross_border_privacy"),
    ];
    for path in &showcases {
        let ws = load_and_check_path(path).expect("showcase must load");
        for target in [
            CodegenTarget::Python,
            CodegenTarget::TypeScript,
            CodegenTarget::Rust,
        ] {
            let art = compile_program(&ws.program, target);
            assert!(
                art.rule_count > 0 && !art.source.is_empty(),
                "empty codegen for {:?} -> {target}",
                path
            );
        }
        let report = build_lawyer_report(&ws.program, &[]);
        assert!(report.markdown.contains("Executive Summary"));
        assert!(report.markdown.contains("Scope & Epistemic Notice"));
        assert!(report.markdown.contains("Branch-by-Branch Decision Tables"));
        let html = render_lawyer_report(&ws.program, ReportFormat::Html, &[]);
        assert!(html.contains("<table>") && html.contains("<thead>"));
    }
}

#[test]
fn compiles_and_executes_business_day_calendars_across_python_typescript_and_rust() {
    let src = r#"
calendar OregonAgency extends USFederal {
    observed: NearestWeekday;
    holidays: [nth_weekday(11, Thursday, 4) + 1];
    exclude: [nth_weekday(10, Monday, 2)];
}

pure rule fed_rollover(d: Date) -> Date {
    next_business_day(d, USFederal)
}

pure rule bank_rollover(d: Date) -> Date {
    next_business_day(d, USBanking)
}

pure rule oregon_plus_two(d: Date) -> Date {
    add_business_days(d, 2, OregonAgency)
}

pure rule fed_bdays_between(a: Date, b: Date) -> Int {
    business_days_between(a, b, USFederal)
}
"#;
    let prog = parse_source(src, "bdays.law").expect("parse");
    let checked = check_program(&prog).expect("check");

    let py = compile_program(&checked, CodegenTarget::Python);
    let ts = compile_program(&checked, CodegenTarget::TypeScript);
    let rs = compile_program(&checked, CodegenTarget::Rust);

    let tmp = std::env::temp_dir().join(format!("juris_bday_codegen_{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::create_dir_all(&tmp).expect("mkdir");
    let py_path = tmp.join("bday_mod.py");
    let ts_path = tmp.join("bday_mod.ts");
    let rs_path = tmp.join("bday_mod.rs");
    std::fs::write(&py_path, &py.source).expect("write py");
    std::fs::write(&ts_path, &ts.source).expect("write ts");
    std::fs::write(&rs_path, &rs.source).expect("write rs");

    // 1. Execute generated Python
    let py_status = Command::new("python3")
        .arg("-c")
        .arg(format!(
            r#"
import sys
from datetime import date
sys.path.insert(0, r"{}")
import bday_mod as m
assert m.fed_rollover(date(2026, 7, 3)) == date(2026, 7, 6)
assert m.bank_rollover(date(2026, 7, 3)) == date(2026, 7, 3)
assert m.fed_rollover(date(2027, 12, 31)) == date(2028, 1, 3)
assert m.oregon_plus_two(date(2026, 11, 25)) == date(2026, 12, 1)
assert m.fed_bdays_between(date(2026, 7, 2), date(2026, 7, 6)) == 1
"#,
            tmp.display()
        ))
        .status()
        .expect("python3 must run");
    assert!(py_status.success(), "generated Python calendar SDK failed");

    // 2. Execute generated TypeScript when node is available
    let ts_driver = tmp.join("run_ts.mjs");
    std::fs::write(
        &ts_driver,
        r#"
import assert from "node:assert/strict";
import * as m from "./bday_mod.ts";
assert.equal(m.fed_rollover("2026-07-03"), "2026-07-06");
assert.equal(m.bank_rollover("2026-07-03"), "2026-07-03");
assert.equal(m.fed_rollover("2027-12-31"), "2028-01-03");
assert.equal(m.oregon_plus_two("2026-11-25"), "2026-12-01");
assert.equal(m.fed_bdays_between("2026-07-02", "2026-07-06"), 1n);
"#,
    )
    .expect("write ts driver");
    if let Ok(out) = Command::new("node")
        .args(["--experimental-strip-types"])
        .arg(&ts_driver)
        .output()
    {
        assert!(
            out.status.success(),
            "generated TypeScript calendar SDK failed:\n{}",
            String::from_utf8_lossy(&out.stderr)
        );
    }

    // 3. Compile & execute generated Rust binary
    let rs_main = tmp.join("main.rs");
    std::fs::write(
        &rs_main,
        format!(
            r#"
mod bday_mod {{
{}
}}
fn main() {{
    use bday_mod::*;
    assert_eq!(fed_rollover(JurisDate::new(2026, 7, 3)), JurisDate::new(2026, 7, 6));
    assert_eq!(bank_rollover(JurisDate::new(2026, 7, 3)), JurisDate::new(2026, 7, 3));
    assert_eq!(fed_rollover(JurisDate::new(2027, 12, 31)), JurisDate::new(2028, 1, 3));
    assert_eq!(oregon_plus_two(JurisDate::new(2026, 11, 25)), JurisDate::new(2026, 12, 1));
    assert_eq!(fed_bdays_between(JurisDate::new(2026, 7, 2), JurisDate::new(2026, 7, 6)), 1);
}}
"#,
            rs.source
                .lines()
                .filter(|l| !l.starts_with("#!["))
                .collect::<Vec<_>>()
                .join("\n")
        ),
    )
    .expect("write rs main");
    let rs_bin = tmp.join("bday_rs_bin");
    let rustc_out = Command::new("rustc")
        .args(["--edition=2024"])
        .arg(&rs_main)
        .arg("-o")
        .arg(&rs_bin)
        .output()
        .expect("rustc must run");
    assert!(
        rustc_out.status.success(),
        "rustc failed on generated Rust calendar SDK:\n{}",
        String::from_utf8_lossy(&rustc_out.stderr)
    );
    let run_out = Command::new(&rs_bin).status().expect("run rust sdk bin");
    assert!(
        run_out.success(),
        "generated Rust calendar SDK assertions failed"
    );

    let _ = std::fs::remove_dir_all(&tmp);
}
