//! Ready-to-ship Python, TypeScript, and Rust SDK package emitter (`juris compile --package`).
//!
//! Emits complete importable packages (`pyproject.toml`, `package.json` + `tsconfig.json`, or
//! `Cargo.toml`) bundled with zero-dependency exact-decimal generated code and optional
//! Z3-synthesized boundary regression test suites.

use crate::codegen::{CodegenTarget, compile_program, escape_str, select_active_rules};
use crate::decimal::ExactDecimal;
use crate::ir::{CheckedProgram, CheckedRule};
use crate::types::Ty;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fmt::Write as _;

/// One concrete verified boundary test case bundled into an emitted SDK package.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct CodegenTestCase {
    /// Human-readable test case description (e.g., `"Threshold cliff: inv == $11600.01"`).
    pub name: String,
    /// Target rule name invoked by this test.
    pub rule_name: String,
    /// Concrete parameter inputs keyed by parameter name (JSON representation).
    pub inputs_json: serde_json::Map<String, serde_json::Value>,
    /// Expected formatted output value when deterministic (`None` when `expect_adjudication == true`).
    pub expected_value: Option<String>,
    /// `true` when this boundary scenario expects `NeedsAdjudication` to be raised/returned.
    pub expect_adjudication: bool,
}

/// Single file emitted as part of a generated SDK package.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PackageFile {
    /// Relative path inside the target package directory (forward slashes).
    pub relative_path: String,
    /// Full UTF-8 file contents.
    pub content: String,
}

/// Emit a complete, ready-to-import Python, TypeScript, or Rust SDK package for `program`,
/// optionally bundled with Z3-synthesized boundary regression tests (`test_cases`).
pub fn compile_package(
    program: &CheckedProgram,
    target: CodegenTarget,
    package_name: &str,
    test_cases: &[CodegenTestCase],
) -> Vec<PackageFile> {
    let artifact = compile_program(program, target);
    let (active_rules, _) = select_active_rules(program);
    let rule_map: BTreeMap<&str, &CheckedRule> = active_rules
        .iter()
        .copied()
        .map(|r| (r.name.as_str(), r))
        .collect();

    let clean_pkg = sanitize_pkg_name(package_name);
    let py_mod = clean_pkg.replace('-', "_");

    match target {
        CodegenTarget::Python => emit_python_package(
            program,
            &clean_pkg,
            &py_mod,
            &artifact.source,
            &rule_map,
            test_cases,
        ),
        CodegenTarget::TypeScript => {
            emit_typescript_package(program, &clean_pkg, &artifact.source, &rule_map, test_cases)
        }
        CodegenTarget::Rust => {
            emit_rust_package(program, &clean_pkg, &artifact.source, &rule_map, test_cases)
        }
    }
}

fn sanitize_pkg_name(raw: &str) -> String {
    let mut out = String::new();
    for ch in raw.chars() {
        if ch.is_ascii_alphanumeric() || ch == '_' || ch == '-' {
            out.push(ch.to_ascii_lowercase());
        } else if !out.is_empty() && !out.ends_with('_') {
            out.push('_');
        }
    }
    let trimmed = out.trim_matches(|c| c == '_' || c == '-').to_string();
    if trimmed.is_empty() || trimmed.chars().next().is_some_and(|c| c.is_ascii_digit()) {
        format!("juris_{trimmed}")
    } else {
        trimmed
    }
}

fn emit_python_package(
    program: &CheckedProgram,
    pkg_name: &str,
    mod_name: &str,
    rules_src: &str,
    rule_map: &BTreeMap<&str, &CheckedRule>,
    test_cases: &[CodegenTestCase],
) -> Vec<PackageFile> {
    let pyproject = format!(
        r#"[build-system]
requires = ["setuptools>=68"]
build-backend = "setuptools.build_meta"

[project]
name = "{pkg_name}"
version = "0.1.0"
description = "Formally verified exact-decimal legal rules compiled from {}"
requires-python = ">=3.10"
dependencies = []

[tool.setuptools.packages.find]
where = ["src"]
"#,
        escape_str(&program.source_name)
    );

    let init_py = "\"\"\"Verified exact-decimal legal SDK compiled by `juris compile --package`.\"\"\"\n\nfrom .rules import *  # noqa: F401, F403\n".to_string();

    let test_py = build_python_tests(program, mod_name, rule_map, test_cases);

    let readme = format!(
        "# `{pkg_name}` (Python Legal SDK)\n\nAuto-generated from `{}` by `juris compile --target python --package`.\n\n- **Zero runtime dependencies** (stdlib `decimal.Decimal` exact arithmetic — zero float drift)\n- **Bundled Z3 boundary tests:** run `PYTHONPATH=src python3 -m unittest discover -s tests`\n",
        program.source_name
    );

    vec![
        PackageFile {
            relative_path: "pyproject.toml".to_string(),
            content: pyproject,
        },
        PackageFile {
            relative_path: format!("src/{mod_name}/__init__.py"),
            content: init_py,
        },
        PackageFile {
            relative_path: format!("src/{mod_name}/rules.py"),
            content: rules_src.to_string(),
        },
        PackageFile {
            relative_path: "tests/test_rules.py".to_string(),
            content: test_py,
        },
        PackageFile {
            relative_path: "README.md".to_string(),
            content: readme,
        },
    ]
}

fn build_python_tests(
    program: &CheckedProgram,
    mod_name: &str,
    rule_map: &BTreeMap<&str, &CheckedRule>,
    test_cases: &[CodegenTestCase],
) -> String {
    let mut out = String::new();
    let _ = writeln!(out, "from datetime import date");
    let _ = writeln!(out, "from decimal import Decimal");
    let _ = writeln!(out, "import unittest");
    let _ = writeln!(out, "import {mod_name} as rules\n");
    let _ = writeln!(out, "class TestAttestedBoundaries(unittest.TestCase):");

    let mut emitted = 0usize;
    for (idx, tc) in test_cases.iter().enumerate() {
        let Some(&rule) = rule_map.get(tc.rule_name.as_str()) else {
            continue;
        };
        let Some(args) = format_py_args(program, rule, &tc.inputs_json) else {
            continue;
        };
        let call = format!("rules.{}({})", rule.name, args.join(", "));
        if tc.expect_adjudication {
            let _ = writeln!(out, "    def test_boundary_{}(self) -> None:", idx + 1);
            let _ = writeln!(out, "        \"\"\"{}\"\"\"", escape_str(&tc.name));
            let _ = writeln!(
                out,
                "        with self.assertRaises(rules.NeedsAdjudication):"
            );
            let _ = writeln!(out, "            {call}\n");
            emitted += 1;
        } else if let Some(exp_str) = &tc.expected_value
            && let Some(exp_expr) = format_py_expected(exp_str, &rule.return_type)
        {
            let _ = writeln!(out, "    def test_boundary_{}(self) -> None:", idx + 1);
            let _ = writeln!(out, "        \"\"\"{}\"\"\"", escape_str(&tc.name));
            let _ = writeln!(out, "        self.assertEqual({call}, {exp_expr})\n");
            emitted += 1;
        }
    }

    if emitted == 0 {
        let _ = writeln!(out, "    def test_module_imports(self) -> None:");
        let _ = writeln!(out, "        self.assertIsNotNone(rules)\n");
    }

    let _ = writeln!(out, "if __name__ == \"__main__\":");
    let _ = writeln!(out, "    unittest.main()");
    out
}

fn format_py_args(
    program: &CheckedProgram,
    rule: &CheckedRule,
    inputs: &serde_json::Map<String, serde_json::Value>,
) -> Option<Vec<String>> {
    let mut out = Vec::with_capacity(rule.param_types.len());
    for (pname, pty) in &rule.param_types {
        let jv = inputs.get(pname)?;
        out.push(json_to_py_val(program, jv, pty)?);
    }
    Some(out)
}

fn json_to_py_val(program: &CheckedProgram, jv: &serde_json::Value, ty: &Ty) -> Option<String> {
    match ty.base_type() {
        Ty::Bool => Some(if jv.as_bool()? {
            "True".to_string()
        } else {
            "False".to_string()
        }),
        Ty::Int => Some(jv.as_i64()?.to_string()),
        Ty::Money(_) | Ty::Decimal | Ty::Physical(_) => {
            let dec = parse_any_decimal_str(jv.as_str()?)?;
            Some(format!("Decimal(\"{dec}\")"))
        }
        Ty::Percent => {
            let s = jv.as_str()?.trim().trim_end_matches('%');
            let dec = ExactDecimal::parse_percent(s).ok()?;
            Some(format!("Decimal(\"{dec}\")"))
        }
        Ty::Duration => {
            let s = jv.as_str()?.trim().trim_end_matches(".hours");
            let hrs = s.parse::<i64>().ok()?;
            Some(hrs.to_string())
        }
        Ty::Date => {
            let s = jv.as_str()?;
            Some(format!("date.fromisoformat(\"{}\")", escape_str(s)))
        }
        Ty::String | Ty::Party => Some(format!("\"{}\"", escape_str(jv.as_str()?))),
        Ty::Enum(ename) => {
            let raw = jv.as_str()?;
            let variant = raw.rsplit_once("::").map_or(raw, |(_, v)| v);
            Some(format!("rules.{ename}.{variant}"))
        }
        Ty::Struct(sname) => {
            let obj = jv.as_object()?;
            let sinfo = program.structs.get(sname)?;
            let mut kvs = Vec::with_capacity(sinfo.fields.len());
            for (fname, fty) in &sinfo.fields {
                let fv = obj.get(fname)?;
                kvs.push(format!("{fname}={}", json_to_py_val(program, fv, fty)?));
            }
            Some(format!("rules.{sname}({})", kvs.join(", ")))
        }
        Ty::List(elem_ty) => {
            let arr = jv.as_array()?;
            let mut elems = Vec::with_capacity(arr.len());
            for el in arr {
                elems.push(json_to_py_val(program, el, elem_ty)?);
            }
            Some(format!("[{}]", elems.join(", ")))
        }
        _ => None,
    }
}

fn format_py_expected(raw: &str, ty: &Ty) -> Option<String> {
    match ty.base_type() {
        Ty::Bool => Some(if raw.trim().eq_ignore_ascii_case("true") {
            "True".to_string()
        } else {
            "False".to_string()
        }),
        Ty::Int => Some(raw.trim().parse::<i128>().ok()?.to_string()),
        Ty::Money(_) | Ty::Decimal | Ty::Physical(_) => {
            let dec = parse_any_decimal_str(raw)?;
            Some(format!("Decimal(\"{dec}\")"))
        }
        Ty::Percent => {
            let s = raw.trim().trim_end_matches('%');
            let dec = ExactDecimal::parse_percent(s).ok()?;
            Some(format!("Decimal(\"{dec}\")"))
        }
        Ty::Date => Some(format!(
            "date.fromisoformat(\"{}\")",
            escape_str(raw.trim())
        )),
        Ty::String | Ty::Party => Some(format!("\"{}\"", escape_str(raw.trim().trim_matches('"')))),
        Ty::Enum(ename) => {
            let trimmed = raw.trim();
            let variant = trimmed.rsplit_once("::").map_or(trimmed, |(_, v)| v);
            Some(format!("rules.{ename}.{variant}"))
        }
        _ => None,
    }
}

fn emit_typescript_package(
    program: &CheckedProgram,
    pkg_name: &str,
    rules_src: &str,
    rule_map: &BTreeMap<&str, &CheckedRule>,
    test_cases: &[CodegenTestCase],
) -> Vec<PackageFile> {
    let package_json = format!(
        r#"{{
  "name": "{pkg_name}",
  "version": "0.1.0",
  "description": "Formally verified exact-decimal legal rules compiled from {}",
  "type": "module",
  "exports": {{
    ".": "./src/index.ts"
  }},
  "scripts": {{
    "test": "node --test tests/rules.test.ts"
  }}
}}
"#,
        escape_str(&program.source_name)
    );

    let tsconfig = r#"{
  "compilerOptions": {
    "target": "ES2022",
    "module": "NodeNext",
    "moduleResolution": "NodeNext",
    "strict": true,
    "noEmit": true,
    "skipLibCheck": true
  },
  "include": ["src/**/*.ts", "tests/**/*.ts"]
}
"#
    .to_string();

    let test_ts = build_typescript_tests(program, rule_map, test_cases);
    let readme = format!(
        "# `{pkg_name}` (TypeScript Legal SDK)\n\nAuto-generated from `{}` by `juris compile --target typescript --package`.\n\n- **Zero runtime dependencies** (exact 6-decimal `bigint` fixed-point math — zero float drift)\n- **Bundled Z3 boundary tests:** run `node --test tests/rules.test.ts`\n",
        program.source_name
    );

    vec![
        PackageFile {
            relative_path: "package.json".to_string(),
            content: package_json,
        },
        PackageFile {
            relative_path: "tsconfig.json".to_string(),
            content: tsconfig,
        },
        PackageFile {
            relative_path: "src/index.ts".to_string(),
            content: rules_src.to_string(),
        },
        PackageFile {
            relative_path: "tests/rules.test.ts".to_string(),
            content: test_ts,
        },
        PackageFile {
            relative_path: "README.md".to_string(),
            content: readme,
        },
    ]
}

fn build_typescript_tests(
    program: &CheckedProgram,
    rule_map: &BTreeMap<&str, &CheckedRule>,
    test_cases: &[CodegenTestCase],
) -> String {
    let mut out = String::new();
    let _ = writeln!(out, "import test from \"node:test\";");
    let _ = writeln!(out, "import assert from \"node:assert/strict\";");
    let _ = writeln!(out, "import * as rules from \"../src/index.ts\";\n");

    let mut emitted = 0usize;
    for (idx, tc) in test_cases.iter().enumerate() {
        let Some(&rule) = rule_map.get(tc.rule_name.as_str()) else {
            continue;
        };
        let Some(args) = format_ts_args(program, rule, &tc.inputs_json) else {
            continue;
        };
        let call = format!("rules.{}({})", rule.name, args.join(", "));
        let label = format!("boundary #{}: {}", idx + 1, escape_str(&tc.name));
        if tc.expect_adjudication {
            let _ = writeln!(out, "test(\"{label}\", () => {{");
            let _ = writeln!(
                out,
                "  assert.throws(() => {call}, rules.NeedsAdjudication);"
            );
            let _ = writeln!(out, "}});\n");
            emitted += 1;
        } else if let Some(exp_str) = &tc.expected_value
            && let Some(exp_expr) = format_ts_expected(exp_str, &rule.return_type)
        {
            let _ = writeln!(out, "test(\"{label}\", () => {{");
            let _ = writeln!(out, "  assert.deepEqual({call}, {exp_expr});");
            let _ = writeln!(out, "}});\n");
            emitted += 1;
        }
    }

    if emitted == 0 {
        let _ = writeln!(out, "test(\"module loads\", () => {{");
        let _ = writeln!(out, "  assert.ok(rules);");
        let _ = writeln!(out, "}});");
    }
    out
}

fn format_ts_args(
    program: &CheckedProgram,
    rule: &CheckedRule,
    inputs: &serde_json::Map<String, serde_json::Value>,
) -> Option<Vec<String>> {
    let mut out = Vec::with_capacity(rule.param_types.len());
    for (pname, pty) in &rule.param_types {
        let jv = inputs.get(pname)?;
        out.push(json_to_ts_val(program, jv, pty)?);
    }
    Some(out)
}

fn json_to_ts_val(program: &CheckedProgram, jv: &serde_json::Value, ty: &Ty) -> Option<String> {
    match ty.base_type() {
        Ty::Bool => Some(jv.as_bool()?.to_string()),
        Ty::Int => Some(format!("{}n", jv.as_i64()?)),
        Ty::Money(_) | Ty::Decimal | Ty::Physical(_) => {
            let dec = parse_any_decimal_str(jv.as_str()?)?;
            Some(format!("{}n", dec.raw()))
        }
        Ty::Percent => {
            let s = jv.as_str()?.trim().trim_end_matches('%');
            let dec = ExactDecimal::parse_percent(s).ok()?;
            Some(format!("{}n", dec.raw()))
        }
        Ty::Duration => {
            let s = jv.as_str()?.trim().trim_end_matches(".hours");
            let hrs = s.parse::<i64>().ok()?;
            Some(format!("{hrs}n"))
        }
        Ty::Date | Ty::String | Ty::Party => Some(format!("\"{}\"", escape_str(jv.as_str()?))),
        Ty::Enum(_) => {
            let raw = jv.as_str()?;
            let variant = raw.rsplit_once("::").map_or(raw, |(_, v)| v);
            Some(format!("{{ tag: \"{variant}\" }}"))
        }
        Ty::Struct(sname) => {
            let obj = jv.as_object()?;
            let sinfo = program.structs.get(sname)?;
            let mut kvs = Vec::with_capacity(sinfo.fields.len());
            for (fname, fty) in &sinfo.fields {
                let fv = obj.get(fname)?;
                kvs.push(format!("{fname}: {}", json_to_ts_val(program, fv, fty)?));
            }
            Some(format!("{{ {} }}", kvs.join(", ")))
        }
        Ty::List(elem_ty) => {
            let arr = jv.as_array()?;
            let mut elems = Vec::with_capacity(arr.len());
            for el in arr {
                elems.push(json_to_ts_val(program, el, elem_ty)?);
            }
            Some(format!("[{}]", elems.join(", ")))
        }
        _ => None,
    }
}

fn format_ts_expected(raw: &str, ty: &Ty) -> Option<String> {
    match ty.base_type() {
        Ty::Bool => Some(raw.trim().eq_ignore_ascii_case("true").to_string()),
        Ty::Int => Some(format!("{}n", raw.trim().parse::<i128>().ok()?)),
        Ty::Money(_) | Ty::Decimal | Ty::Physical(_) => {
            let dec = parse_any_decimal_str(raw)?;
            Some(format!("{}n", dec.raw()))
        }
        Ty::Percent => {
            let s = raw.trim().trim_end_matches('%');
            let dec = ExactDecimal::parse_percent(s).ok()?;
            Some(format!("{}n", dec.raw()))
        }
        Ty::Date | Ty::String | Ty::Party => {
            Some(format!("\"{}\"", escape_str(raw.trim().trim_matches('"'))))
        }
        Ty::Enum(_) => {
            let trimmed = raw.trim();
            let variant = trimmed.rsplit_once("::").map_or(trimmed, |(_, v)| v);
            Some(format!("{{ tag: \"{variant}\" }}"))
        }
        _ => None,
    }
}

fn emit_rust_package(
    program: &CheckedProgram,
    pkg_name: &str,
    rules_src: &str,
    rule_map: &BTreeMap<&str, &CheckedRule>,
    test_cases: &[CodegenTestCase],
) -> Vec<PackageFile> {
    let cargo_toml = format!(
        r#"[package]
name = "{pkg_name}"
version = "0.1.0"
edition = "2024"
description = "Formally verified exact-decimal legal rules compiled from {}"

[dependencies]
"#,
        escape_str(&program.source_name)
    );

    let mut lib_rs = rules_src.to_string();
    lib_rs.push_str("\n#[cfg(test)]\nmod attested_boundary_tests {\n    use super::*;\n\n");
    let mut emitted = 0usize;
    for (idx, tc) in test_cases.iter().enumerate() {
        let Some(&rule) = rule_map.get(tc.rule_name.as_str()) else {
            continue;
        };
        let Some(args) = format_rs_args(program, rule, &tc.inputs_json) else {
            continue;
        };
        let call = format!("{}({})", rule.name, args.join(", "));
        let is_fallible = !rule.inferred_effects.discretionary_adjudicators.is_empty();
        if tc.expect_adjudication && is_fallible {
            let _ = writeln!(lib_rs, "    #[test]");
            let _ = writeln!(lib_rs, "    fn boundary_{}() {{", idx + 1);
            let _ = writeln!(lib_rs, "        assert!({call}.is_err());");
            let _ = writeln!(lib_rs, "    }}\n");
            emitted += 1;
        } else if let Some(exp_str) = &tc.expected_value
            && let Some(exp_expr) = format_rs_expected(exp_str, &rule.return_type)
        {
            let lhs = if is_fallible {
                format!("{call}.expect(\"expected deterministic result\")")
            } else {
                call
            };
            let _ = writeln!(lib_rs, "    #[test]");
            let _ = writeln!(lib_rs, "    fn boundary_{}() {{", idx + 1);
            let _ = writeln!(lib_rs, "        assert_eq!({lhs}, {exp_expr});");
            let _ = writeln!(lib_rs, "    }}\n");
            emitted += 1;
        }
    }
    if emitted == 0 {
        lib_rs.push_str("    #[test]\n    fn crate_compiles() {}\n");
    }
    lib_rs.push_str("}\n");

    let readme = format!(
        "# `{pkg_name}` (Rust Legal Crate)\n\nAuto-generated from `{}` by `juris compile --target rust --package`.\n\n- `#![forbid(unsafe_code)]`, zero runtime dependencies, exact `JurisDec(i128)` arithmetic\n- Run `cargo test` to execute all bundled Z3-synthesized boundary tests.\n",
        program.source_name
    );

    vec![
        PackageFile {
            relative_path: "Cargo.toml".to_string(),
            content: cargo_toml,
        },
        PackageFile {
            relative_path: "src/lib.rs".to_string(),
            content: lib_rs,
        },
        PackageFile {
            relative_path: "README.md".to_string(),
            content: readme,
        },
    ]
}

fn format_rs_args(
    program: &CheckedProgram,
    rule: &CheckedRule,
    inputs: &serde_json::Map<String, serde_json::Value>,
) -> Option<Vec<String>> {
    let mut out = Vec::with_capacity(rule.param_types.len());
    for (pname, pty) in &rule.param_types {
        let jv = inputs.get(pname)?;
        let lit = json_to_rs_val(program, jv, pty)?;
        out.push(lit);
    }
    Some(out)
}

fn json_to_rs_val(program: &CheckedProgram, jv: &serde_json::Value, ty: &Ty) -> Option<String> {
    match ty.base_type() {
        Ty::Bool => Some(jv.as_bool()?.to_string()),
        Ty::Int => Some(format!("{}_i128", jv.as_i64()?)),
        Ty::Money(_) | Ty::Decimal | Ty::Physical(_) => {
            let dec = parse_any_decimal_str(jv.as_str()?)?;
            Some(format!("JurisDec::from_micros({})", dec.raw()))
        }
        Ty::Percent => {
            let s = jv.as_str()?.trim().trim_end_matches('%');
            let dec = ExactDecimal::parse_percent(s).ok()?;
            Some(format!("JurisDec::from_micros({})", dec.raw()))
        }
        Ty::Duration => {
            let s = jv.as_str()?.trim().trim_end_matches(".hours");
            let hrs = s.parse::<i64>().ok()?;
            Some(format!("{hrs}_i128"))
        }
        Ty::Date => {
            let parts: Vec<i128> = jv
                .as_str()?
                .split('-')
                .map(|p| p.parse::<i128>().ok())
                .collect::<Option<Vec<_>>>()?;
            if parts.len() != 3 {
                return None;
            }
            Some(format!(
                "JurisDate::new({}, {}, {})",
                parts[0], parts[1], parts[2]
            ))
        }
        Ty::String | Ty::Party => Some(format!("String::from(\"{}\")", escape_str(jv.as_str()?))),
        Ty::Enum(ename) => {
            let raw = jv.as_str()?;
            let variant = raw.rsplit_once("::").map_or(raw, |(_, v)| v);
            Some(format!("{ename}::{variant}"))
        }
        Ty::Struct(sname) => {
            let obj = jv.as_object()?;
            let sinfo = program.structs.get(sname)?;
            let mut kvs = Vec::with_capacity(sinfo.fields.len());
            for (fname, fty) in &sinfo.fields {
                let fv = obj.get(fname)?;
                kvs.push(format!("{fname}: {}", json_to_rs_val(program, fv, fty)?));
            }
            Some(format!("{sname} {{ {} }}", kvs.join(", ")))
        }
        Ty::List(elem_ty) => {
            let arr = jv.as_array()?;
            let mut elems = Vec::with_capacity(arr.len());
            for el in arr {
                elems.push(json_to_rs_val(program, el, elem_ty)?);
            }
            Some(format!("vec![{}]", elems.join(", ")))
        }
        _ => None,
    }
}

fn format_rs_expected(raw: &str, ty: &Ty) -> Option<String> {
    match ty.base_type() {
        Ty::Bool => Some(raw.trim().eq_ignore_ascii_case("true").to_string()),
        Ty::Int => Some(format!("{}_i128", raw.trim().parse::<i128>().ok()?)),
        Ty::Money(_) | Ty::Decimal | Ty::Physical(_) => {
            let dec = parse_any_decimal_str(raw)?;
            Some(format!("JurisDec::from_micros({})", dec.raw()))
        }
        Ty::Percent => {
            let s = raw.trim().trim_end_matches('%');
            let dec = ExactDecimal::parse_percent(s).ok()?;
            Some(format!("JurisDec::from_micros({})", dec.raw()))
        }
        Ty::String | Ty::Party => Some(format!(
            "String::from(\"{}\")",
            escape_str(raw.trim().trim_matches('"'))
        )),
        Ty::Enum(ename) => {
            let trimmed = raw.trim();
            let variant = trimmed.rsplit_once("::").map_or(trimmed, |(_, v)| v);
            Some(format!("{ename}::{variant}"))
        }
        _ => None,
    }
}

fn parse_any_decimal_str(raw: &str) -> Option<ExactDecimal> {
    let cleaned = raw
        .trim()
        .replace(['$', ',', '_'], "")
        .trim_end_matches(".ft")
        .trim_end_matches(".sqft")
        .trim_end_matches(".mph")
        .trim_end_matches(".acres")
        .trim()
        .to_string();
    // Strip currency prefix like "EUR 100.00"
    let num_part = cleaned.split_whitespace().last().unwrap_or(&cleaned);
    ExactDecimal::parse(num_part).ok()
}
