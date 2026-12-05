use crate::emitter::{SmtEmitter, SmtVal, sanitize_ident};
use crate::solver::{SmtStatus, run_smt2};
use juris_core::decimal::ExactDecimal;
use juris_core::ir::CheckedProgram;
use juris_core::types::Ty;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::fmt::Write as _;

/// Result of an abductive what-if query produced by [`abduce_rule`].
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct AbductionResult {
    /// Target rule name solved.
    pub rule: String,
    /// Desired target output string.
    pub target_outcome: String,
    /// SMT solver backend name.
    pub engine: String,
    /// `true` if a satisfying assignment to the unknown facts exists.
    pub satisfiable: bool,
    /// Concrete satisfying assignments for unknown parameters/fields when `satisfiable == true`.
    pub solution: Option<BTreeMap<String, String>>,
    /// Human-readable summary of the solve outcome.
    pub summary: String,
    /// Generated SMT-LIB2 script.
    pub smt2_script: String,
}

impl AbductionResult {
    /// Render a human-readable CLI abduction report.
    pub fn render_pretty(&self) -> String {
        let mut out = String::new();
        let _ = writeln!(
            out,
            "=== JURIS ABDUCTION (WHAT-IF SOLVER): `{}` == {} ===",
            self.rule, self.target_outcome
        );
        let _ = writeln!(out, "Solver: {}", self.engine);
        let _ = writeln!(out, "Result: {}", self.summary);
        if let Some(sol) = &self.solution {
            out.push_str("\nSatisfying Assignments for Unknown Facts:\n");
            for (k, v) in sol {
                let _ = writeln!(out, "  * {k} = {v}");
            }
        }
        out
    }
}

/// Solve for concrete assignments to `Unknown` inputs that make `rule_name` produce `desired_outcome`.
///
/// Fixes all provided JSON inputs to their supplied values, leaves missing or `"unknown"` fields
/// symbolic, and invokes the SMT solver to synthesize satisfying assignments.
pub fn abduce_rule(
    program: &CheckedProgram,
    rule_name: &str,
    known_inputs: &serde_json::Map<String, serde_json::Value>,
    desired_outcome: &str,
) -> Result<AbductionResult, String> {
    let rule = program
        .rules
        .iter()
        .find(|r| r.name == rule_name)
        .ok_or_else(|| format!("unknown rule `{rule_name}`"))?;

    let mut emitter = SmtEmitter::new(program);
    let mut param_vals: Vec<(String, SmtVal)> = Vec::new();
    let mut unknown_var_names: Vec<String> = Vec::new();

    for (pname, pty) in &rule.param_types {
        let smt_val = emitter.declare_var(pname, pty)?;
        if let Some(jval) = known_inputs.get(pname) {
            constrain_from_json(
                program,
                &mut emitter,
                &smt_val,
                pty,
                jval,
                &mut unknown_var_names,
            )?;
        } else {
            collect_atoms(&smt_val, &mut unknown_var_names);
        }
        param_vals.push((pname.clone(), smt_val));
    }

    for (vname, vty) in &emitter.tracked_vars {
        if unknown_var_names.contains(vname) {
            match vty.base_type() {
                Ty::Money(_) | Ty::Physical(_) => {
                    emitter
                        .extra_assertions
                        .push(format!("(assert (>= {vname} 0.0))"));
                }
                Ty::Percent => {
                    emitter
                        .extra_assertions
                        .push(format!("(assert (and (>= {vname} 0.0) (<= {vname} 1.0)))"));
                }
                _ => {}
            }
        }
    }

    let rule_output = emitter.inline_rule_with_vals(rule, param_vals)?.as_atom()?;
    let target_smt = parse_target_smt(desired_outcome, &rule.return_type)?;
    let goal = format!("(= {rule_output} {target_smt})");
    let script = emitter.build_script(&goal);
    let run = run_smt2(&script, &unknown_var_names);

    match run.status {
        SmtStatus::Sat(model) => Ok(AbductionResult {
            rule: rule_name.to_string(),
            target_outcome: desired_outcome.to_string(),
            engine: run.engine.to_string(),
            satisfiable: true,
            solution: Some(model),
            summary: "FOUND satisfying assignment for unknown facts".to_string(),
            smt2_script: run.smt2_script,
        }),
        SmtStatus::Unsat => Ok(AbductionResult {
            rule: rule_name.to_string(),
            target_outcome: desired_outcome.to_string(),
            engine: run.engine.to_string(),
            satisfiable: false,
            solution: None,
            summary: "IMPOSSIBLE — no assignment to the unknown facts can achieve the target outcome given the known constraints".to_string(),
            smt2_script: run.smt2_script,
        }),
        SmtStatus::Unknown(reason) => Ok(AbductionResult {
            rule: rule_name.to_string(),
            target_outcome: desired_outcome.to_string(),
            engine: run.engine.to_string(),
            satisfiable: false,
            solution: None,
            summary: format!("inconclusive: {reason}"),
            smt2_script: run.smt2_script,
        }),
    }
}

pub(crate) fn constrain_from_json(
    program: &CheckedProgram,
    emitter: &mut SmtEmitter<'_>,
    val: &SmtVal,
    ty: &Ty,
    json: &serde_json::Value,
    unknown_vars: &mut Vec<String>,
) -> Result<(), String> {
    if json.is_null()
        || json
            .as_str()
            .is_some_and(|s| s.eq_ignore_ascii_case("unknown"))
    {
        collect_atoms(val, unknown_vars);
        return Ok(());
    }
    match (val, ty.base_type()) {
        (SmtVal::Struct { fields, .. }, Ty::Struct(sname)) => {
            let obj = json
                .as_object()
                .ok_or_else(|| format!("expected JSON object for struct `{sname}`"))?;
            let sinfo = program
                .structs
                .get(sname)
                .ok_or_else(|| format!("unknown struct `{sname}`"))?;
            for (fname, fty) in &sinfo.fields {
                if let Some(fval) = fields.get(fname) {
                    if let Some(jfield) = obj.get(fname) {
                        constrain_from_json(program, emitter, fval, fty, jfield, unknown_vars)?;
                    } else {
                        collect_atoms(fval, unknown_vars);
                    }
                }
            }
            Ok(())
        }
        (SmtVal::List { elem_ty, slots }, Ty::List(_)) => {
            let arr = json
                .as_array()
                .ok_or_else(|| "expected JSON array for List".to_string())?;
            if arr.len() > slots.len() {
                return Err(format!(
                    "JSON list length {} exceeds bounded SMT list capacity {}",
                    arr.len(),
                    slots.len()
                ));
            }
            if let Some((first_guard, _)) = slots.first()
                && let Some(len_sym) = first_guard
                    .strip_prefix("(< 0 ")
                    .and_then(|s| s.strip_suffix(')'))
            {
                emitter
                    .extra_assertions
                    .push(format!("(assert (= {len_sym} {}))", arr.len()));
            }
            for ((_, elem_val), jitem) in slots.iter().zip(arr.iter()) {
                constrain_from_json(program, emitter, elem_val, elem_ty, jitem, unknown_vars)?;
            }
            Ok(())
        }
        (
            SmtVal::TaggedEnum {
                enum_name,
                tag,
                payloads,
            },
            Ty::Enum(_),
        ) => {
            let einfo = program
                .enums
                .get(enum_name)
                .ok_or_else(|| format!("unknown enum `{enum_name}`"))?;
            if let Some(raw) = json.as_str() {
                let variant = raw.rsplit_once("::").map_or(raw, |(_, v)| v);
                let idx = einfo
                    .variants
                    .iter()
                    .position(|(v, _)| v == variant)
                    .ok_or_else(|| format!("unknown variant `{variant}` for `{enum_name}`"))?;
                emitter
                    .extra_assertions
                    .push(format!("(assert (= {tag} {idx}))"));
                return Ok(());
            }
            if let Some(obj) = json.as_object()
                && obj.len() == 1
                && let Some((raw_var, payload_json)) = obj.iter().next()
            {
                let variant = raw_var
                    .rsplit_once("::")
                    .map_or(raw_var.as_str(), |(_, v)| v);
                let idx = einfo
                    .variants
                    .iter()
                    .position(|(v, _)| v == variant)
                    .ok_or_else(|| format!("unknown variant `{variant}` for `{enum_name}`"))?;
                emitter
                    .extra_assertions
                    .push(format!("(assert (= {tag} {idx}))"));
                if let Some(pv) = payloads.get(variant)
                    && let Some((_, Some(pty))) = einfo.variants.get(idx)
                {
                    constrain_from_json(program, emitter, pv, pty, payload_json, unknown_vars)?;
                }
                return Ok(());
            }
            Err(format!(
                "expected enum variant string or single-key object for `{enum_name}`"
            ))
        }
        (
            SmtVal::Map {
                key_ty,
                val_ty,
                entries,
            },
            Ty::Map(_, _),
        ) => {
            let obj = json
                .as_object()
                .ok_or_else(|| "expected JSON object for Map".to_string())?;
            if obj.len() > entries.len() {
                return Err(format!(
                    "JSON map size {} exceeds bounded SMT map capacity {}",
                    obj.len(),
                    entries.len()
                ));
            }
            if let Some((first_guard, _, _)) = entries.first()
                && let Some(len_sym) = first_guard
                    .strip_prefix("(< 0 ")
                    .and_then(|s| s.strip_suffix(')'))
            {
                emitter
                    .extra_assertions
                    .push(format!("(assert (= {len_sym} {}))", obj.len()));
            }
            for ((_, k_smt, v_smt), (k_str, v_json)) in entries.iter().zip(obj.iter()) {
                let k_json = if *key_ty.base_type() == Ty::Int {
                    serde_json::Value::Number(
                        k_str
                            .parse::<i64>()
                            .map_err(|_| format!("expected Int map key, got `{k_str}`"))?
                            .into(),
                    )
                } else {
                    serde_json::Value::String(k_str.clone())
                };
                constrain_from_json(program, emitter, k_smt, key_ty, &k_json, unknown_vars)?;
                constrain_from_json(program, emitter, v_smt, val_ty, v_json, unknown_vars)?;
            }
            Ok(())
        }
        (SmtVal::Atom(sym), base) => {
            let smt_lit = json_to_smt_lit(program, json, base)?;
            emitter
                .extra_assertions
                .push(format!("(assert (= {sym} {smt_lit}))"));
            Ok(())
        }
        _ => Err(format!("incompatible JSON value for type `{ty}`")),
    }
}

pub(crate) fn collect_atoms(val: &SmtVal, out: &mut Vec<String>) {
    match val {
        SmtVal::Atom(s) => out.push(s.clone()),
        SmtVal::Struct { fields, .. } => {
            for v in fields.values() {
                collect_atoms(v, out);
            }
        }
        SmtVal::List { slots, .. } => {
            if let Some((first_guard, _)) = slots.first()
                && let Some(len_sym) = first_guard
                    .strip_prefix("(< 0 ")
                    .and_then(|s| s.strip_suffix(')'))
            {
                out.push(len_sym.to_string());
            }
            for (_, v) in slots {
                collect_atoms(v, out);
            }
        }
        SmtVal::Map { entries, .. } => {
            if let Some((first_guard, _, _)) = entries.first()
                && let Some(len_sym) = first_guard
                    .strip_prefix("(< 0 ")
                    .and_then(|s| s.strip_suffix(')'))
            {
                out.push(len_sym.to_string());
            }
            for (_, k, v) in entries {
                collect_atoms(k, out);
                collect_atoms(v, out);
            }
        }
        SmtVal::TaggedEnum { tag, payloads, .. } => {
            out.push(tag.clone());
            for v in payloads.values() {
                collect_atoms(v, out);
            }
        }
    }
}

fn json_to_smt_lit(
    program: &CheckedProgram,
    json: &serde_json::Value,
    ty: &Ty,
) -> Result<String, String> {
    match ty {
        Ty::Bool => Ok(if json.as_bool().ok_or("expected bool")? {
            "true"
        } else {
            "false"
        }
        .to_string()),
        Ty::Int => {
            let i = i128::from(json.as_i64().ok_or("expected int")?);
            Ok(if i < 0 {
                format!("(- {})", -i)
            } else {
                i.to_string()
            })
        }
        Ty::String | Ty::Party => {
            let s = json.as_str().ok_or("expected string")?;
            Ok(format!("\"{}\"", s.replace('"', "\"\"")))
        }
        Ty::Date => {
            let s = json.as_str().ok_or("expected ISO date string")?;
            let d = juris_core::date::parse_iso_date(s)?;
            let days = juris_core::date::days_from_civil(d);
            Ok(if days < 0 {
                format!("(- {})", -days)
            } else {
                days.to_string()
            })
        }
        Ty::Enum(ename) => {
            let raw = json.as_str().ok_or("expected enum string")?;
            let variant = raw.rsplit_once("::").map_or(raw, |(_, v)| v);
            let einfo = program
                .enums
                .get(ename)
                .ok_or_else(|| format!("unknown enum `{ename}`"))?;
            let idx = einfo
                .variants
                .iter()
                .position(|(v, _)| v == variant)
                .ok_or_else(|| format!("unknown variant `{variant}` for `{ename}`"))?;
            Ok(idx.to_string())
        }
        Ty::Decimal | Ty::Money(_) | Ty::Physical(_) => {
            let d = if let Some(s) = json.as_str() {
                let clean = s
                    .trim()
                    .replace(['$', ','], "")
                    .trim_end_matches(".ft")
                    .trim_end_matches(".sqft")
                    .trim_end_matches(".mph")
                    .trim_end_matches(".acres")
                    .trim_end_matches("ft")
                    .trim_end_matches("sqft")
                    .to_string();
                ExactDecimal::parse(&clean)?
            } else if let Some(i) = json.as_i64() {
                ExactDecimal::from_int(i128::from(i))
            } else if let Some(f) = json.as_f64() {
                ExactDecimal::parse(&format!("{f:.6}"))?
            } else {
                return Err("expected numeric JSON value".to_string());
            };
            Ok(d.to_smt_real())
        }
        Ty::Percent => {
            let d = if let Some(s) = json.as_str() {
                if let Some(p) = s.trim().strip_suffix('%') {
                    ExactDecimal::parse_percent(p)?
                } else {
                    ExactDecimal::parse(s)?
                }
            } else if let Some(f) = json.as_f64() {
                ExactDecimal::parse(&format!("{f:.6}"))?
            } else {
                return Err("expected percent JSON value".to_string());
            };
            Ok(d.to_smt_real())
        }
        other => Err(format!("unsupported SMT JSON type `{other}`")),
    }
}

fn parse_target_smt(raw: &str, ty: &Ty) -> Result<String, String> {
    let s = raw.trim();
    match ty.base_type() {
        Ty::Bool => match s {
            "true" | "false" => Ok(s.to_string()),
            _ => Err(format!("expected `true` or `false`, got `{raw}`")),
        },
        Ty::Int => {
            let i: i128 = s
                .parse()
                .map_err(|_| format!("expected Int target, got `{raw}`"))?;
            Ok(if i < 0 {
                format!("(- {})", -i)
            } else {
                i.to_string()
            })
        }
        Ty::Decimal | Ty::Money(_) | Ty::Physical(_) => {
            let no_commas = s.replace(['$', ','], "");
            let clean = no_commas.trim_end_matches(".ft").trim_end_matches(".sqft");
            Ok(ExactDecimal::parse(clean)?.to_smt_real())
        }
        Ty::Percent => {
            let d = if let Some(p) = s.strip_suffix('%') {
                ExactDecimal::parse_percent(p)?
            } else {
                ExactDecimal::parse(s)?
            };
            Ok(d.to_smt_real())
        }
        _ => Ok(sanitize_ident(s)),
    }
}
