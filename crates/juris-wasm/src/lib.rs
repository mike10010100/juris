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

//! # `juris-wasm`: Zero-Install WebAssembly Bindings for `juris`
//!
//! Exposes a deterministic, JSON-in / JSON-out browser API for the pure-Rust `juris` toolchain:
//! - Recovering syntax, type, evidentiary, authority, and precedent checking (`check_source`)
//! - Canonical comment- and Markdown-preserving formatting (`format_source`)
//! - `cargo-geiger`-style Legal Soundness Auditing (`audit_source`)
//! - Kleene 3-valued partial-fact, bitemporal, and forum-aware evaluation (`eval_source`)
//! - In-file `test "..."` execution (`run_tests_source`)
//! - Event-driven deontic contract timeline simulation (`simulate_deontic_source`)
//! - Statute and case-law precedent graph rendering (`graph_source`)
//! - Zero-`sorry` Lean 4.36 formalization export (`export_lean4_source`)
//! - Exact-decimal Python / TypeScript / Rust production code generation (`compile_source`)
//! - Plain-English attorney review packets & decision tables (`report_source`)
//! - Streaming federal/international XML (USLM, Congress Bill DTD, eCFR, Akoma Ntoso) linting (`lint_xml_source`)
//! - Pending Bill vs. base U.S. Code XML / `CorpusIndex` Ramseyer simulation (`lint_bill_against_xml_source`)
//! - Pure-Rust browser `.docx` (Word OOXML) structural linting (`lint_docx_bytes`)
//!
//! ## Example
//!
//! ```rust
//! let json = juris_wasm::check_source(
//!     "pure rule eligible(age: Int) -> Bool { age >= 18 }",
//!     "example.law",
//! );
//! let val: serde_json::Value = serde_json::from_str(&json).expect("valid json");
//! assert_eq!(val["ok"], true);
//! ```

use juris_core::date::{default_today, parse_iso_date};
use juris_core::decimal::ExactDecimal;
use juris_core::{
    ActCrosswalk, AuditReport, CheckedProgram, CodegenArtifact, CodegenTarget, CorpusIndex,
    CrossTitleBackref, DelegationCascadeReport, LawyerReport, LintFinding, LintReport,
    StatuteGraph, StatutoryCorpus, SyncReport, XmlSchemaKind, analyze_delegation_cascade,
    annotate_docx_bytes, audit_program, baseline_finding_keys, build_lawyer_report, check_program,
    compile_program, lint_bill_against_corpus, lint_bill_against_corpus_full, lint_checked_program,
    lint_corpus, lint_corpus_structural_only, parse_docx_bytes, parse_xml_str,
    referenced_usc_titles_with_crosswalk, sync_program_with_corpus,
};
use juris_eval::{
    DeonticSimulationResult, EvalOptions, EvalOutput, IntakeResult, TestReport, TimelineEvent,
    Value, eval_rule_from_json, next_questions, run_tests, simulate_deontic,
};
use juris_lean::export_lean4;
use juris_syntax::parse_source_recovering;
use serde::Serialize;
use std::collections::BTreeMap;
use wasm_bindgen::prelude::wasm_bindgen;

/// Diagnostic item returned in JSON check responses.
#[derive(Debug, Clone, Serialize)]
pub struct WasmDiagnostic {
    /// Machine-readable diagnostic code (`E0001`, `E0109`, `E0302`, `E0701`, etc.).
    pub code: String,
    /// Severity level (`"error"` or `"warning"`).
    pub severity: String,
    /// Human-readable diagnostic message.
    pub message: String,
    /// Source filename.
    pub file: String,
    /// 1-based line number.
    pub line: usize,
    /// 1-based column number.
    pub col: usize,
    /// Related source locations for cross-declaration or cross-file diagnostics.
    pub related: Vec<WasmRelatedSpan>,
}

/// Secondary source location attached to a [`WasmDiagnostic`].
#[derive(Debug, Clone, Serialize)]
pub struct WasmRelatedSpan {
    /// Human-readable label for the related location.
    pub label: String,
    /// Source filename.
    pub file: String,
    /// 1-based line number.
    pub line: usize,
    /// 1-based column number.
    pub col: usize,
}

/// High-level declaration counts for a successfully checked program.
#[derive(Debug, Clone, Serialize)]
pub struct WasmProgramSummary {
    /// Names of checked rules.
    pub rules: Vec<String>,
    /// Names of checked judicial holdings.
    pub holdings: Vec<String>,
    /// Names of checked deontic contracts/statutes.
    pub deontics: Vec<String>,
    /// Number of `verify` universal invariant blocks.
    pub verify_count: usize,
    /// Number of `optimize` blocks.
    pub optimize_count: usize,
    /// Number of in-file `test` blocks.
    pub test_count: usize,
    /// Number of `struct` declarations.
    pub struct_count: usize,
    /// Number of `enum` declarations.
    pub enum_count: usize,
}

#[derive(Debug, Serialize)]
struct CheckResponse {
    ok: bool,
    diagnostics: Vec<WasmDiagnostic>,
    lint: Option<LintReport>,
    summary: Option<WasmProgramSummary>,
}

#[derive(Debug, Serialize)]
struct FormatResponse {
    ok: bool,
    formatted: Option<String>,
    error: Option<String>,
}

#[derive(Debug, Serialize)]
struct AuditResponse {
    ok: bool,
    report: Option<AuditReport>,
    text: Option<String>,
    error: Option<String>,
}

#[derive(Debug, Serialize)]
struct EvalResponse {
    ok: bool,
    output: Option<EvalOutput>,
    rendered_value: Option<String>,
    rendered_trace: Option<String>,
    error: Option<String>,
}

#[derive(Debug, Serialize)]
struct TestsResponse {
    ok: bool,
    passed: usize,
    failed: usize,
    results: Vec<TestReport>,
    error: Option<String>,
}

#[derive(Debug, Serialize)]
struct SimulateResponse {
    ok: bool,
    result: Option<DeonticSimulationResult>,
    text: Option<String>,
    error: Option<String>,
}

#[derive(Debug, Serialize)]
struct GraphResponse {
    ok: bool,
    format: String,
    content: Option<String>,
    graph: Option<StatuteGraph>,
    error: Option<String>,
}

#[derive(Debug, Serialize)]
struct LeanResponse {
    ok: bool,
    lean4: Option<String>,
    error: Option<String>,
}

#[derive(Debug, Serialize)]
struct XmlLintResponse {
    ok: bool,
    schema: Option<String>,
    report: Option<LintReport>,
    text: Option<String>,
    lean4_certificate: Option<String>,
    error: Option<String>,
}

#[derive(Debug, Serialize)]
struct CompileResponse {
    ok: bool,
    artifact: Option<CodegenArtifact>,
    error: Option<String>,
}

#[derive(Debug, Serialize)]
struct ReportResponse {
    ok: bool,
    report: Option<LawyerReport>,
    error: Option<String>,
}

/// Return the compiled `juris-wasm` crate version string.
#[wasm_bindgen]
pub fn juris_version() -> String {
    env!("CARGO_PKG_VERSION").to_string()
}

/// Parse (with top-level error recovery), type/effect/authority/precedent-check, and lint
/// a single `.law` or `.law.md` source string, returning JSON.
#[wasm_bindgen]
pub fn check_source(source: &str, filename: &str) -> String {
    let fname = normalize_filename(filename, "playground.law");
    let recovered = parse_source_recovering(source, fname);
    let mut diagnostics: Vec<WasmDiagnostic> = recovered
        .errors
        .into_iter()
        .map(|err| {
            let sp = err.span().clone();
            WasmDiagnostic {
                code: "E0001".to_string(),
                severity: "error".to_string(),
                message: err.to_string(),
                file: sp.file,
                line: sp.line,
                col: sp.col,
                related: Vec::new(),
            }
        })
        .collect();

    if !diagnostics.is_empty() {
        return to_json(&CheckResponse {
            ok: false,
            diagnostics,
            lint: None,
            summary: None,
        });
    }

    match check_program(&recovered.program) {
        Ok(checked) => {
            let lint = lint_checked_program(&checked);
            let summary = summarize_program(&checked);
            to_json(&CheckResponse {
                ok: true,
                diagnostics,
                lint: Some(lint),
                summary: Some(summary),
            })
        }
        Err(errs) => {
            for e in errs {
                diagnostics.push(WasmDiagnostic {
                    code: e.code,
                    severity: "error".to_string(),
                    message: e.message,
                    file: e.span.file,
                    line: e.span.line,
                    col: e.span.col,
                    related: e
                        .related
                        .into_iter()
                        .map(|r| WasmRelatedSpan {
                            label: r.label,
                            file: r.span.file,
                            line: r.span.line,
                            col: r.span.col,
                        })
                        .collect(),
                });
            }
            to_json(&CheckResponse {
                ok: false,
                diagnostics,
                lint: None,
                summary: None,
            })
        }
    }
}

/// Canonically format a `.law` or `.law.md` source string while preserving comments and Markdown prose.
#[wasm_bindgen]
pub fn format_source(source: &str, filename: &str) -> String {
    let fname = normalize_filename(filename, "playground.law");
    match juris_syntax::format_source(source, fname) {
        Ok(formatted) => to_json(&FormatResponse {
            ok: true,
            formatted: Some(formatted),
            error: None,
        }),
        Err(err) => to_json(&FormatResponse {
            ok: false,
            formatted: None,
            error: Some(err.to_string()),
        }),
    }
}

#[derive(Debug, Serialize)]
struct CascadeResponse {
    ok: bool,
    report: Option<DelegationCascadeReport>,
    text: Option<String>,
    error: Option<String>,
}

/// Trace transitive Hohfeldian delegation invalidation cascades in the browser.
#[wasm_bindgen]
pub fn cascade_source(source: &str, filename: &str, vacated_json: &str) -> String {
    let vacated: Vec<String> = match serde_json::from_str(vacated_json) {
        Ok(v) => v,
        Err(err) => {
            return to_json(&CascadeResponse {
                ok: false,
                report: None,
                text: None,
                error: Some(format!("invalid vacated JSON array: {err}")),
            });
        }
    };
    match check_single_source(source, filename) {
        Ok(checked) => {
            let report = analyze_delegation_cascade(&checked, &vacated);
            let text = report.render_pretty();
            to_json(&CascadeResponse {
                ok: true,
                report: Some(report),
                text: Some(text),
                error: None,
            })
        }
        Err(err) => to_json(&CascadeResponse {
            ok: false,
            report: None,
            text: None,
            error: Some(err),
        }),
    }
}

#[derive(Debug, Serialize)]
struct SyncResponse {
    ok: bool,
    report: Option<SyncReport>,
    text: Option<String>,
    error: Option<String>,
}

/// Check clause-bound `.law`/`.law.md` rules (`#[usc(...)]`/`#[cfr(...)]`) against an XML corpus in the browser.
#[wasm_bindgen]
pub fn sync_source(
    source: &str,
    filename: &str,
    corpus_xml: &str,
    corpus_filename: &str,
) -> String {
    let checked = match check_single_source(source, filename) {
        Ok(c) => c,
        Err(err) => {
            return to_json(&SyncResponse {
                ok: false,
                report: None,
                text: None,
                error: Some(err),
            });
        }
    };
    let cname = normalize_filename(corpus_filename, "corpus.xml");
    let corpus = match parse_xml_str(corpus_xml, cname, &[]) {
        Ok(c) => c,
        Err(err) => {
            return to_json(&SyncResponse {
                ok: false,
                report: None,
                text: None,
                error: Some(err.to_string()),
            });
        }
    };
    let report = sync_program_with_corpus(&checked, &corpus);
    let text = report.render_pretty();
    to_json(&SyncResponse {
        ok: true,
        report: Some(report),
        text: Some(text),
        error: None,
    })
}

/// Run the `cargo-geiger`-style Legal Soundness Audit on a `.law` or `.law.md` source string.
#[wasm_bindgen]
pub fn audit_source(source: &str, filename: &str) -> String {
    match check_single_source(source, filename) {
        Ok(checked) => {
            let report = audit_program(&checked);
            let text = report.render_pretty();
            to_json(&AuditResponse {
                ok: true,
                report: Some(report),
                text: Some(text),
                error: None,
            })
        }
        Err(err) => to_json(&AuditResponse {
            ok: false,
            report: None,
            text: None,
            error: Some(err),
        }),
    }
}

#[derive(Debug, Serialize)]
struct IntakeResponse {
    ok: bool,
    intake: Option<IntakeResult>,
    error: Option<String>,
}

/// Run one Kleene 3-valued minimal-fact adaptive intake step (`next_questions`) in the browser.
#[wasm_bindgen]
pub fn intake_source(
    source: &str,
    filename: &str,
    rule_name: &str,
    partial_inputs_json: &str,
    as_of: &str,
    court: &str,
) -> String {
    let checked = match check_single_source(source, filename) {
        Ok(c) => c,
        Err(err) => {
            return to_json(&IntakeResponse {
                ok: false,
                intake: None,
                error: Some(err),
            });
        }
    };
    let parsed_inputs: serde_json::Map<String, serde_json::Value> =
        if partial_inputs_json.trim().is_empty() {
            serde_json::Map::new()
        } else {
            match serde_json::from_str::<serde_json::Value>(partial_inputs_json) {
                Ok(serde_json::Value::Object(m)) => m,
                Ok(_) => {
                    return to_json(&IntakeResponse {
                        ok: false,
                        intake: None,
                        error: Some("partial inputs must be a JSON object".to_string()),
                    });
                }
                Err(err) => {
                    return to_json(&IntakeResponse {
                        ok: false,
                        intake: None,
                        error: Some(format!("invalid inputs JSON: {err}")),
                    });
                }
            }
        };
    let date = if as_of.trim().is_empty() {
        default_today()
    } else {
        match parse_iso_date(as_of.trim()) {
            Ok(d) => d,
            Err(err) => {
                return to_json(&IntakeResponse {
                    ok: false,
                    intake: None,
                    error: Some(err),
                });
            }
        }
    };
    let opts = EvalOptions {
        event_date: date,
        as_of: date,
        court: if court.trim().is_empty() {
            None
        } else {
            Some(court.trim().to_string())
        },
        ..Default::default()
    };
    match next_questions(&checked, rule_name.trim(), &parsed_inputs, opts) {
        Ok(intake) => to_json(&IntakeResponse {
            ok: true,
            intake: Some(intake),
            error: None,
        }),
        Err(err) => to_json(&IntakeResponse {
            ok: false,
            intake: None,
            error: Some(err.to_string()),
        }),
    }
}

/// Evaluate a rule with Kleene 3-valued partial-fact support, optional bitemporal `as_of` date
/// (`YYYY-MM-DD`, or empty for default `2026-01-01`), and optional forum `court` (e.g. `"CA2"`).
#[wasm_bindgen]
pub fn eval_source(
    source: &str,
    filename: &str,
    rule_name: &str,
    inputs_json: &str,
    as_of: &str,
    court: &str,
) -> String {
    let checked = match check_single_source(source, filename) {
        Ok(c) => c,
        Err(err) => {
            return to_json(&EvalResponse {
                ok: false,
                output: None,
                rendered_value: None,
                rendered_trace: None,
                error: Some(err),
            });
        }
    };

    let parsed_inputs: serde_json::Value = if inputs_json.trim().is_empty() {
        serde_json::Value::Object(serde_json::Map::new())
    } else {
        match serde_json::from_str(inputs_json) {
            Ok(v) => v,
            Err(err) => {
                return to_json(&EvalResponse {
                    ok: false,
                    output: None,
                    rendered_value: None,
                    rendered_trace: None,
                    error: Some(format!("invalid inputs JSON: {err}")),
                });
            }
        }
    };

    let Some(obj) = parsed_inputs.as_object() else {
        return to_json(&EvalResponse {
            ok: false,
            output: None,
            rendered_value: None,
            rendered_trace: None,
            error: Some("inputs must be a JSON object mapping parameter names to values".into()),
        });
    };

    let mut options = EvalOptions::default();
    if !as_of.trim().is_empty() {
        match parse_iso_date(as_of) {
            Ok(d) => {
                options.event_date = d;
                options.as_of = d;
            }
            Err(err) => {
                return to_json(&EvalResponse {
                    ok: false,
                    output: None,
                    rendered_value: None,
                    rendered_trace: None,
                    error: Some(err),
                });
            }
        }
    }
    if !court.trim().is_empty() {
        options.court = Some(court.trim().to_string());
    }

    let target_rule = if rule_name.trim().is_empty() {
        checked
            .rules
            .first()
            .map_or_else(String::new, |r| r.name.clone())
    } else {
        rule_name.trim().to_string()
    };

    match eval_rule_from_json(&checked, &target_rule, obj, options) {
        Ok(output) => {
            let rendered_value = output.result.to_string();
            let rendered_trace = output.trace.render_pretty();
            to_json(&EvalResponse {
                ok: true,
                output: Some(output),
                rendered_value: Some(rendered_value),
                rendered_trace: Some(rendered_trace),
                error: None,
            })
        }
        Err(err) => to_json(&EvalResponse {
            ok: false,
            output: None,
            rendered_value: None,
            rendered_trace: None,
            error: Some(err.to_string()),
        }),
    }
}

/// Execute all in-file `test "..." { ... }` blocks and return structured JSON results.
#[wasm_bindgen]
pub fn run_tests_source(source: &str, filename: &str) -> String {
    match check_single_source(source, filename) {
        Ok(checked) => {
            let results = run_tests(&checked);
            let passed = results.iter().filter(|r| r.passed).count();
            let failed = results.len().saturating_sub(passed);
            to_json(&TestsResponse {
                ok: failed == 0,
                passed,
                failed,
                results,
                error: None,
            })
        }
        Err(err) => to_json(&TestsResponse {
            ok: false,
            passed: 0,
            failed: 0,
            results: Vec::new(),
            error: Some(err),
        }),
    }
}

/// Simulate an event-driven `deontic` contract over JSON parameters, dated timeline events,
/// and an ISO horizon date (`YYYY-MM-DD`).
#[wasm_bindgen]
pub fn simulate_deontic_source(
    source: &str,
    filename: &str,
    contract_name: &str,
    params_json: &str,
    events_json: &str,
    horizon: &str,
) -> String {
    let checked = match check_single_source(source, filename) {
        Ok(c) => c,
        Err(err) => {
            return to_json(&SimulateResponse {
                ok: false,
                result: None,
                text: None,
                error: Some(err),
            });
        }
    };

    let horizon_date = if horizon.trim().is_empty() {
        default_today()
    } else {
        match parse_iso_date(horizon) {
            Ok(d) => d,
            Err(err) => {
                return to_json(&SimulateResponse {
                    ok: false,
                    result: None,
                    text: None,
                    error: Some(err),
                });
            }
        }
    };

    let target_contract = if contract_name.trim().is_empty() {
        checked
            .deontics
            .last()
            .map_or_else(String::new, |d| d.name.clone())
    } else {
        contract_name.trim().to_string()
    };

    let params_val: serde_json::Value = if params_json.trim().is_empty() {
        serde_json::Value::Object(serde_json::Map::new())
    } else {
        match serde_json::from_str(params_json) {
            Ok(v) => v,
            Err(err) => {
                return to_json(&SimulateResponse {
                    ok: false,
                    result: None,
                    text: None,
                    error: Some(format!("invalid params JSON: {err}")),
                });
            }
        }
    };

    let Some(params_obj) = params_val.as_object() else {
        return to_json(&SimulateResponse {
            ok: false,
            result: None,
            text: None,
            error: Some("params must be a JSON object".into()),
        });
    };

    let mut param_map = BTreeMap::new();
    if let Some(d) = checked.find_deontic(&target_contract) {
        for (pname, pty) in &d.param_types {
            if let Some(jv) = params_obj.get(pname) {
                match Value::from_json_with_program(&checked, jv, pty, pname) {
                    Ok(v) => {
                        param_map.insert(pname.clone(), v);
                    }
                    Err(err) => {
                        return to_json(&SimulateResponse {
                            ok: false,
                            result: None,
                            text: None,
                            error: Some(err),
                        });
                    }
                }
            }
        }
    }

    let events_val: serde_json::Value = if events_json.trim().is_empty() {
        serde_json::Value::Array(Vec::new())
    } else {
        match serde_json::from_str(events_json) {
            Ok(v) => v,
            Err(err) => {
                return to_json(&SimulateResponse {
                    ok: false,
                    result: None,
                    text: None,
                    error: Some(format!("invalid events JSON: {err}")),
                });
            }
        }
    };

    let Some(raw_events) = events_val.as_array() else {
        return to_json(&SimulateResponse {
            ok: false,
            result: None,
            text: None,
            error: Some("events must be a JSON array".into()),
        });
    };

    let mut timeline = Vec::with_capacity(raw_events.len());
    for ev in raw_events {
        let Some(d_s) = ev.get("date").and_then(serde_json::Value::as_str) else {
            return to_json(&SimulateResponse {
                ok: false,
                result: None,
                text: None,
                error: Some("timeline event missing `date` string".into()),
            });
        };
        let Some(action) = ev.get("action").and_then(serde_json::Value::as_str) else {
            return to_json(&SimulateResponse {
                ok: false,
                result: None,
                text: None,
                error: Some("timeline event missing `action` string".into()),
            });
        };
        let date = match parse_iso_date(d_s) {
            Ok(d) => d,
            Err(err) => {
                return to_json(&SimulateResponse {
                    ok: false,
                    result: None,
                    text: None,
                    error: Some(err),
                });
            }
        };
        let actor = ev
            .get("actor")
            .and_then(serde_json::Value::as_str)
            .map(ToString::to_string);
        let amount = if let Some(a) = ev.get("amount") {
            if let Some(s) = a.as_str() {
                match ExactDecimal::parse(&s.trim().replace(['$', ','], "")) {
                    Ok(dec) => Some(dec),
                    Err(err) => {
                        return to_json(&SimulateResponse {
                            ok: false,
                            result: None,
                            text: None,
                            error: Some(err),
                        });
                    }
                }
            } else if let Some(n) = a.as_f64() {
                match ExactDecimal::parse(&format!("{n:.6}")) {
                    Ok(dec) => Some(dec),
                    Err(err) => {
                        return to_json(&SimulateResponse {
                            ok: false,
                            result: None,
                            text: None,
                            error: Some(err),
                        });
                    }
                }
            } else {
                None
            }
        } else {
            None
        };
        timeline.push(TimelineEvent {
            date,
            actor,
            action: action.to_string(),
            amount,
        });
    }

    let opts = EvalOptions {
        event_date: horizon_date,
        as_of: default_today().max(horizon_date),
        ..Default::default()
    };

    match simulate_deontic(
        &checked,
        &target_contract,
        param_map,
        timeline,
        horizon_date,
        &opts,
    ) {
        Ok(res) => {
            let text = res.render_pretty();
            to_json(&SimulateResponse {
                ok: true,
                result: Some(res),
                text: Some(text),
                error: None,
            })
        }
        Err(err) => to_json(&SimulateResponse {
            ok: false,
            result: None,
            text: None,
            error: Some(err.to_string()),
        }),
    }
}

/// Render the statutory & precedent graph in `"text"`, `"mermaid"`, or `"dot"` format.
#[wasm_bindgen]
pub fn graph_source(source: &str, filename: &str, format: &str) -> String {
    let fmt = match format.trim().to_ascii_lowercase().as_str() {
        "mermaid" => "mermaid",
        "dot" => "dot",
        _ => "text",
    };
    match check_single_source(source, filename) {
        Ok(checked) => {
            let graph = StatuteGraph::from_program(&checked);
            let content = match fmt {
                "mermaid" => graph.render_mermaid(),
                "dot" => graph.render_dot(),
                _ => graph.render_pretty(),
            };
            to_json(&GraphResponse {
                ok: true,
                format: fmt.to_string(),
                content: Some(content),
                graph: Some(graph),
                error: None,
            })
        }
        Err(err) => to_json(&GraphResponse {
            ok: false,
            format: fmt.to_string(),
            content: None,
            graph: None,
            error: Some(err),
        }),
    }
}

/// Export a `.law` or `.law.md` source string to self-contained, zero-`sorry` Lean 4.36 code.
#[wasm_bindgen]
pub fn export_lean4_source(source: &str, filename: &str) -> String {
    match check_single_source(source, filename) {
        Ok(checked) => {
            let lean4 = export_lean4(&checked);
            to_json(&LeanResponse {
                ok: true,
                lean4: Some(lean4),
                error: None,
            })
        }
        Err(err) => to_json(&LeanResponse {
            ok: false,
            lean4: None,
            error: Some(err),
        }),
    }
}

/// Ingest and structurally lint official legislative XML (USLM, Congress Bill DTD, eCFR, or Akoma Ntoso)
/// directly in the browser, returning JSON findings, human-readable text, and a Lean 4 certificate.
#[wasm_bindgen]
pub fn lint_xml_source(xml: &str, filename: &str) -> String {
    let fname = normalize_filename(filename, "statute.xml");
    match parse_xml_str(xml, fname, &[]) {
        Ok(corpus) => {
            let schema = corpus.schema.to_string();
            let report = lint_corpus(&corpus);
            let text = report.render_text();
            let cert = report.to_lean4_certificate("PlaygroundXmlLint");
            to_json(&XmlLintResponse {
                ok: true,
                schema: Some(schema),
                report: Some(report),
                text: Some(text),
                lean4_certificate: Some(cert),
                error: None,
            })
        }
        Err(err) => to_json(&XmlLintResponse {
            ok: false,
            schema: None,
            report: None,
            text: None,
            lean4_certificate: None,
            error: Some(err.to_string()),
        }),
    }
}

/// Simulate a pending Congress.gov Bill XML against a base USLM/eCFR XML string or compact
/// [`CorpusIndex`] JSON shard directly in the browser, returning Ramseyer Before/After findings.
#[wasm_bindgen]
pub fn lint_bill_against_xml_source(
    base_xml_or_index: &str,
    bill_xml: &str,
    bill_filename: &str,
) -> String {
    let base = if base_xml_or_index.trim_start().starts_with('{') {
        match serde_json::from_str::<CorpusIndex>(base_xml_or_index) {
            Ok(idx) => idx.to_corpus(),
            Err(err) => {
                return to_json(&XmlLintResponse {
                    ok: false,
                    schema: None,
                    report: None,
                    text: None,
                    lean4_certificate: None,
                    error: Some(format!("invalid CorpusIndex JSON: {err}")),
                });
            }
        }
    } else {
        match parse_xml_str(base_xml_or_index, "base_code.xml", &[]) {
            Ok(c) => c,
            Err(err) => {
                return to_json(&XmlLintResponse {
                    ok: false,
                    schema: None,
                    report: None,
                    text: None,
                    lean4_certificate: None,
                    error: Some(err.to_string()),
                });
            }
        }
    };

    let bname = normalize_filename(bill_filename, "bill.xml");
    match parse_xml_str(bill_xml, bname, &[]) {
        Ok(bill) => {
            let schema = format!("{} vs {}", bill.schema, base.schema);
            let report = lint_bill_against_corpus(&base, &bill);
            let text = report.render_text();
            let cert = report.to_lean4_certificate("PlaygroundBillLint");
            to_json(&XmlLintResponse {
                ok: true,
                schema: Some(schema),
                report: Some(report),
                text: Some(text),
                lean4_certificate: Some(cert),
                error: None,
            })
        }
        Err(err) => to_json(&XmlLintResponse {
            ok: false,
            schema: None,
            report: None,
            text: None,
            lean4_certificate: None,
            error: Some(err.to_string()),
        }),
    }
}

/// Ingest and structurally lint a Microsoft Word `.docx` archive directly from raw bytes in the browser.
#[wasm_bindgen]
pub fn lint_docx_bytes(bytes: &[u8], filename: &str) -> String {
    let fname = normalize_filename(filename, "draft.docx");
    match parse_docx_bytes(bytes, fname) {
        Ok(corpus) => {
            let schema = corpus.schema.to_string();
            let report = lint_corpus(&corpus);
            let text = report.render_text();
            let cert = report.to_lean4_certificate("PlaygroundDocxLint");
            to_json(&XmlLintResponse {
                ok: true,
                schema: Some(schema),
                report: Some(report),
                text: Some(text),
                lean4_certificate: Some(cert),
                error: None,
            })
        }
        Err(err) => to_json(&XmlLintResponse {
            ok: false,
            schema: None,
            report: None,
            text: None,
            lean4_certificate: None,
            error: Some(err.to_string()),
        }),
    }
}

#[derive(Debug, Serialize)]
struct DetectTitlesResponse {
    ok: bool,
    titles: Vec<String>,
    error: Option<String>,
}

/// Detect canonical U.S. Code title keys (e.g. `["22", "50"]`) referenced or amended by a
/// Congress Bill XML string so the browser playground can fetch only the needed U.S.C. shards.
#[wasm_bindgen]
pub fn detect_bill_usc_titles_source(bill_xml: &str, filename: &str) -> String {
    let fname = normalize_filename(filename, "bill.xml");
    match parse_xml_str(bill_xml, fname, &[]) {
        Ok(bill) => {
            let cw = ActCrosswalk::builtin_federal();
            let titles: Vec<String> = referenced_usc_titles_with_crosswalk(&bill, &cw)
                .into_iter()
                .collect();
            to_json(&DetectTitlesResponse {
                ok: true,
                titles,
                error: None,
            })
        }
        Err(err) => to_json(&DetectTitlesResponse {
            ok: false,
            titles: Vec::new(),
            error: Some(err.to_string()),
        }),
    }
}

/// Detect canonical U.S. Code title keys referenced or amended by an uploaded `.docx` draft bill.
#[wasm_bindgen]
pub fn detect_docx_usc_titles_bytes(bytes: &[u8], filename: &str) -> String {
    let fname = normalize_filename(filename, "draft.docx");
    match parse_docx_bytes(bytes, fname) {
        Ok(doc) => {
            let cw = ActCrosswalk::builtin_federal();
            let titles: Vec<String> = referenced_usc_titles_with_crosswalk(&doc, &cw)
                .into_iter()
                .collect();
            to_json(&DetectTitlesResponse {
                ok: true,
                titles,
                error: None,
            })
        }
        Err(err) => to_json(&DetectTitlesResponse {
            ok: false,
            titles: Vec::new(),
            error: Some(err.to_string()),
        }),
    }
}

fn merge_corpus_shards(shards_json_array: &str) -> Result<StatutoryCorpus, String> {
    let shards: Vec<CorpusIndex> = serde_json::from_str(shards_json_array)
        .map_err(|e| format!("invalid CorpusIndex shard array JSON: {e}"))?;
    let mut merged = StatutoryCorpus::new("Live U.S. Code Shards", XmlSchemaKind::Uslm);
    for idx in shards {
        let part = idx.to_corpus();
        merged.loaded_scopes.extend(part.loaded_scopes);
        merged.source_files.extend(part.source_files);
        for sid in part.section_order {
            if !merged.provisions.contains_key(&sid) {
                merged.section_order.push(sid);
            }
        }
        for (id, node) in part.provisions {
            merged.provisions.entry(id).or_insert(node);
        }
        merged.duplicate_ids.extend(part.duplicate_ids);
    }
    Ok(merged)
}

fn parse_optional_backrefs(
    backrefs_json: &str,
) -> Result<Option<BTreeMap<String, Vec<CrossTitleBackref>>>, String> {
    if backrefs_json.trim().is_empty() {
        return Ok(None);
    }
    serde_json::from_str::<BTreeMap<String, Vec<CrossTitleBackref>>>(backrefs_json)
        .map(Some)
        .map_err(|e| format!("invalid backrefs JSON: {e}"))
}

/// Lint a Congress Bill XML against one or more on-demand [`CorpusIndex`] U.S. Code title shards
/// plus optional cross-title `backrefs.jidx.json`, returning Ramseyer Before/After diffs.
#[wasm_bindgen]
pub fn lint_bill_against_shards_source(
    shards_json_array: &str,
    bill_xml: &str,
    bill_filename: &str,
    backrefs_json: &str,
) -> String {
    let base = match merge_corpus_shards(shards_json_array) {
        Ok(c) => c,
        Err(err) => {
            return to_json(&XmlLintResponse {
                ok: false,
                schema: None,
                report: None,
                text: None,
                lean4_certificate: None,
                error: Some(err),
            });
        }
    };
    let backrefs = match parse_optional_backrefs(backrefs_json) {
        Ok(b) => b,
        Err(err) => {
            return to_json(&XmlLintResponse {
                ok: false,
                schema: None,
                report: None,
                text: None,
                lean4_certificate: None,
                error: Some(err),
            });
        }
    };
    let bname = normalize_filename(bill_filename, "bill.xml");
    match parse_xml_str(bill_xml, bname, &[]) {
        Ok(bill) => {
            let cw = ActCrosswalk::builtin_federal();
            let baseline = baseline_finding_keys(&lint_corpus_structural_only(&base));
            let schema = format!("{} vs Live U.S.C. Shards", bill.schema);
            let report = lint_bill_against_corpus_full(
                &base,
                &bill,
                &baseline,
                &cw,
                backrefs.as_ref(),
                None,
            );
            let text = report.render_text();
            let cert = report.to_lean4_certificate("PlaygroundShardBillLint");
            to_json(&XmlLintResponse {
                ok: true,
                schema: Some(schema),
                report: Some(report),
                text: Some(text),
                lean4_certificate: Some(cert),
                error: None,
            })
        }
        Err(err) => to_json(&XmlLintResponse {
            ok: false,
            schema: None,
            report: None,
            text: None,
            lean4_certificate: None,
            error: Some(err.to_string()),
        }),
    }
}

/// Lint an uploaded `.docx` draft bill against one or more on-demand [`CorpusIndex`] U.S. Code
/// title shards plus optional cross-title `backrefs.jidx.json`.
#[wasm_bindgen]
pub fn lint_docx_bill_against_shards_bytes(
    shards_json_array: &str,
    bytes: &[u8],
    filename: &str,
    backrefs_json: &str,
) -> String {
    let base = match merge_corpus_shards(shards_json_array) {
        Ok(c) => c,
        Err(err) => {
            return to_json(&XmlLintResponse {
                ok: false,
                schema: None,
                report: None,
                text: None,
                lean4_certificate: None,
                error: Some(err),
            });
        }
    };
    let backrefs = match parse_optional_backrefs(backrefs_json) {
        Ok(b) => b,
        Err(err) => {
            return to_json(&XmlLintResponse {
                ok: false,
                schema: None,
                report: None,
                text: None,
                lean4_certificate: None,
                error: Some(err),
            });
        }
    };
    let fname = normalize_filename(filename, "draft.docx");
    match parse_docx_bytes(bytes, fname) {
        Ok(doc) => {
            let cw = ActCrosswalk::builtin_federal();
            let baseline = baseline_finding_keys(&lint_corpus_structural_only(&base));
            let schema = "DOCX vs Live U.S.C. Shards".to_string();
            let report =
                lint_bill_against_corpus_full(&base, &doc, &baseline, &cw, backrefs.as_ref(), None);
            let text = report.render_text();
            let cert = report.to_lean4_certificate("PlaygroundDocxShardLint");
            to_json(&XmlLintResponse {
                ok: true,
                schema: Some(schema),
                report: Some(report),
                text: Some(text),
                lean4_certificate: Some(cert),
                error: None,
            })
        }
        Err(err) => to_json(&XmlLintResponse {
            ok: false,
            schema: None,
            report: None,
            text: None,
            lean4_certificate: None,
            error: Some(err.to_string()),
        }),
    }
}

/// Annotate a Microsoft Word `.docx` archive with native Word margin comments for caller-supplied
/// JSON findings (e.g., from `lint_docx_bill_against_shards_bytes` or `lint_docx_bytes`).
#[wasm_bindgen]
pub fn annotate_docx_with_findings_bytes_wasm(
    bytes: &[u8],
    filename: &str,
    findings_json: &str,
) -> Vec<u8> {
    let fname = normalize_filename(filename, "draft.docx");
    let Ok(findings) = serde_json::from_str::<Vec<LintFinding>>(findings_json) else {
        return Vec::new();
    };
    annotate_docx_bytes(bytes, fname, &findings).unwrap_or_default()
}

/// Annotate a Microsoft Word `.docx` archive with native Word margin comments for every `juris lint`
/// finding (`L001`–`L017`), returning the updated `.docx` bytes directly in the browser.
///
/// Returns an empty vector if `bytes` cannot be parsed as a `.docx` archive.
#[wasm_bindgen]
pub fn annotate_docx_bytes_wasm(bytes: &[u8], filename: &str) -> Vec<u8> {
    let fname = normalize_filename(filename, "draft.docx");
    let Ok(corpus) = parse_docx_bytes(bytes, fname) else {
        return Vec::new();
    };
    let report = lint_corpus(&corpus);
    annotate_docx_bytes(bytes, fname, &report.findings).unwrap_or_default()
}

/// Compile a checked `.law` or `.law.md` source string into production exact-decimal
/// `"python"`, `"typescript"`, or `"rust"` source code.
#[wasm_bindgen]
pub fn compile_source(source: &str, filename: &str, target: &str) -> String {
    let Some(cg_target) = CodegenTarget::parse(target) else {
        return to_json(&CompileResponse {
            ok: false,
            artifact: None,
            error: Some(format!(
                "unsupported compile target `{target}` (expected python, typescript, or rust)"
            )),
        });
    };
    match check_single_source(source, filename) {
        Ok(checked) => {
            let artifact = compile_program(&checked, cg_target);
            to_json(&CompileResponse {
                ok: true,
                artifact: Some(artifact),
                error: None,
            })
        }
        Err(err) => to_json(&CompileResponse {
            ok: false,
            artifact: None,
            error: Some(err),
        }),
    }
}

/// Generate a plain-English attorney review packet and branch-by-branch decision tables.
#[wasm_bindgen]
pub fn report_source(source: &str, filename: &str) -> String {
    match check_single_source(source, filename) {
        Ok(checked) => {
            let report = build_lawyer_report(&checked, &[]);
            to_json(&ReportResponse {
                ok: true,
                report: Some(report),
                error: None,
            })
        }
        Err(err) => to_json(&ReportResponse {
            ok: false,
            report: None,
            error: Some(err),
        }),
    }
}

fn normalize_filename<'a>(filename: &'a str, fallback: &'a str) -> &'a str {
    let trimmed = filename.trim();
    if trimmed.is_empty() {
        fallback
    } else {
        trimmed
    }
}

fn check_single_source(source: &str, filename: &str) -> Result<CheckedProgram, String> {
    let fname = normalize_filename(filename, "playground.law");
    let recovered = parse_source_recovering(source, fname);
    if !recovered.errors.is_empty() {
        let msgs: Vec<String> = recovered
            .errors
            .into_iter()
            .map(|e| format!("{}:{}: {}", e.span().line, e.span().col, e))
            .collect();
        return Err(msgs.join("\n"));
    }
    check_program(&recovered.program).map_err(|errs| {
        errs.into_iter()
            .map(|e| format!("[{}] {}:{}: {}", e.code, e.span.line, e.span.col, e.message))
            .collect::<Vec<_>>()
            .join("\n")
    })
}

fn summarize_program(checked: &CheckedProgram) -> WasmProgramSummary {
    WasmProgramSummary {
        rules: checked.rules.iter().map(|r| r.name.clone()).collect(),
        holdings: checked.holdings.iter().map(|h| h.name.clone()).collect(),
        deontics: checked.deontics.iter().map(|d| d.name.clone()).collect(),
        verify_count: checked.verifies.len(),
        optimize_count: checked.optimizes.len(),
        test_count: checked.tests.len(),
        struct_count: checked.structs.len(),
        enum_count: checked.enums.len(),
    }
}

fn to_json<T: Serialize>(value: &T) -> String {
    serde_json::to_string_pretty(value)
        .unwrap_or_else(|e| format!(r#"{{"ok":false,"error":"serialization error: {e}"}}"#))
}

#[cfg(test)]
#[allow(
    clippy::unwrap_used,
    clippy::expect_used,
    clippy::panic,
    clippy::needless_raw_string_hashes,
    missing_docs
)]
mod tests {
    use super::*;

    #[test]
    fn wasm_api_roundtrips_check_eval_audit_format_tests_graph_lean_and_xml() {
        let src = r#"
authority Statute(Federal);
domain Tax;

pure rule credit(income: Money<USD>, qualified: Bool) -> Money<USD> {
    if !qualified {
        $0.00
    } else if income <= $50_000.00 {
        $1_000.00
    } else {
        $0.00
    }
}

test "qualified low income receives credit" {
    assert_eq(credit($30_000.00, true), $1_000.00);
}
"#;
        let chk: serde_json::Value = serde_json::from_str(&check_source(src, "tax.law")).unwrap();
        assert_eq!(chk["ok"], true);
        assert_eq!(chk["summary"]["rules"][0], "credit");

        // Kleene 3-valued partial-fact evaluation (income unknown, qualified = false -> $0.00!)
        let ev: serde_json::Value = serde_json::from_str(&eval_source(
            src,
            "tax.law",
            "credit",
            r#"{"qualified": false}"#,
            "2026-01-01",
            "",
        ))
        .unwrap();
        assert_eq!(ev["ok"], true, "{ev}");
        assert_eq!(ev["rendered_value"], "$0.00");

        let tests: serde_json::Value =
            serde_json::from_str(&run_tests_source(src, "tax.law")).unwrap();
        assert_eq!(tests["ok"], true);
        assert_eq!(tests["passed"], 1);

        let audit: serde_json::Value = serde_json::from_str(&audit_source(src, "tax.law")).unwrap();
        assert_eq!(audit["ok"], true);
        assert_eq!(audit["report"]["pure_rules"], 1);

        let fmt: serde_json::Value = serde_json::from_str(&format_source(src, "tax.law")).unwrap();
        assert_eq!(fmt["ok"], true);
        assert!(
            fmt["formatted"]
                .as_str()
                .unwrap()
                .contains("pure rule credit")
        );

        let graph: serde_json::Value =
            serde_json::from_str(&graph_source(src, "tax.law", "mermaid")).unwrap();
        assert_eq!(graph["ok"], true);
        assert!(graph["content"].as_str().unwrap().contains("flowchart TD"));

        let lean: serde_json::Value =
            serde_json::from_str(&export_lean4_source(src, "tax.law")).unwrap();
        assert_eq!(lean["ok"], true);
        assert!(lean["lean4"].as_str().unwrap().contains("def credit"));

        // XML lint
        let xml = r#"<pLaw xmlns="http://schemas.gpo.gov/xml/uslm"><main>
          <section identifier="/us/pl/119/21/s100010"><num value="100010">SEC. 100010.</num>
            <subsection identifier="/us/pl/119/21/s100010/c"><num value="c">(c)</num>
              <paragraph identifier="/us/pl/119/21/s100010/c/2"><num value="2">(2)</num>
                <content>amounts not credited pursuant to subparagraph (A) shall be deposited.</content>
              </paragraph>
            </subsection>
          </section>
        </main></pLaw>"#;
        let xlint: serde_json::Value =
            serde_json::from_str(&lint_xml_source(xml, "PLAW-119publ21.xml")).unwrap();
        assert_eq!(xlint["ok"], true);
        assert_eq!(xlint["report"]["findings"].as_array().unwrap().len(), 1);
        assert_eq!(xlint["report"]["findings"][0]["code"], "L001");
    }

    #[test]
    fn wasm_api_simulates_deontic_timeline() {
        let src = r#"
authority Contract;
party Landlord, Tenant;

deontic lease(tenant: Party, landlord: Party, rent: Money<USD>)
  effective 2026-01-01..
  enacted 2025-12-01
{
    obligation pay_rent:
        bearer tenant
        beneficiary landlord
        must Pay(rent) within 5.days of MonthStart
        on_breach => remedy LateFee($75.00)
}
"#;
        let sim: serde_json::Value = serde_json::from_str(&simulate_deontic_source(
            src,
            "lease.law",
            "lease",
            r#"{"tenant": "Tenant", "landlord": "Landlord", "rent": "$2000.00"}"#,
            r#"[{"date": "2026-02-01", "action": "MonthStart"}]"#,
            "2026-02-10",
        ))
        .unwrap();
        assert_eq!(sim["ok"], true, "{sim}");
        assert!(
            sim["text"].as_str().unwrap().contains("LateFee"),
            "expected LateFee breach remedy, got: {}",
            sim["text"]
        );
    }

    #[test]
    fn wasm_api_compiles_reports_simulates_bills_and_lints_docx() {
        let src = r#"
authority Statute(Federal);
domain Tax;

pure rule credit(income: Money<USD>, qualified: Bool) -> Money<USD> {
    if !qualified {
        $0.00
    } else if income <= $50_000.00 {
        $1_000.00
    } else {
        $0.00
    }
}
"#;
        for (target, needle) in [
            ("python", "def credit("),
            ("typescript", "export function credit("),
            ("rust", "pub fn credit("),
        ] {
            let compiled: serde_json::Value =
                serde_json::from_str(&compile_source(src, "tax.law", target)).unwrap();
            assert_eq!(compiled["ok"], true, "target={target}: {compiled}");
            assert!(
                compiled["artifact"]["source"]
                    .as_str()
                    .unwrap()
                    .contains(needle),
                "missing {needle} for {target}"
            );
        }
        let bad_target: serde_json::Value =
            serde_json::from_str(&compile_source(src, "tax.law", "cobol")).unwrap();
        assert_eq!(bad_target["ok"], false);

        let report: serde_json::Value =
            serde_json::from_str(&report_source(src, "tax.law")).unwrap();
        assert_eq!(report["ok"], true, "{report}");
        assert!(
            report["report"]["markdown"]
                .as_str()
                .unwrap()
                .contains("credit")
        );
        assert_eq!(report["report"]["rule_count"], 1);
        assert_ne!(
            report["report"]["rules"][0]["rows"]
                .as_array()
                .unwrap()
                .len(),
            0
        );

        let base_xml = r#"<uscDoc xmlns="http://xml.house.gov/schemas/uslm/1.0"><main>
          <section identifier="/us/usc/t22/s3902"><num value="3902">§ 3902.</num><heading>Definitions</heading>
            <paragraph identifier="/us/usc/t22/s3902/3"><num value="3">(3)</num><content>“chief of mission” means the principal officer in charge of a diplomatic mission.</content></paragraph>
          </section>
          <section identifier="/us/usc/t22/s4341"><num value="4341">§ 4341.</num><heading>Definitions</heading>
            <paragraph identifier="/us/usc/t22/s4341/4"><num value="4">(4)</num><content>The term “chief of mission” has the meaning given by <ref href="/us/usc/t22/s3902/3">section 3902(3) of this title</ref>.</content></paragraph>
          </section>
        </main></uscDoc>"#;

        let bill_xml = r#"<bill><legis-body>
          <section id="S1"><enum>101.</enum>
            <text>Section 102 of the Foreign Service Act of 1980 (22 U.S.C. 3902) is amended—</text>
            <paragraph id="S1p1"><enum>(1)</enum><text>by redesignating paragraph (3) as paragraph (4); and</text></paragraph>
            <paragraph id="S1p2"><enum>(2)</enum><text>by inserting after paragraph (2) the following:
              <quoted-block><paragraph id="Q1"><enum>(3)</enum><text>“appropriate congressional committees” means Foreign Affairs.</text></paragraph></quoted-block>
            </text></paragraph>
          </section>
        </legis-body></bill>"#;

        // 1) Raw XML base
        let bill_res: serde_json::Value = serde_json::from_str(&lint_bill_against_xml_source(
            base_xml,
            bill_xml,
            "hr9086.xml",
        ))
        .unwrap();
        assert_eq!(bill_res["ok"], true, "{bill_res}");
        let findings = bill_res["report"]["findings"].as_array().unwrap();
        assert!(
            findings.iter().any(|f| f["code"] == "L010"
                && f["ramseyer"]["before"]
                    .as_str()
                    .unwrap_or("")
                    .contains("chief of mission")),
            "expected L010 with Ramseyer context, got: {bill_res}"
        );

        // 2) CorpusIndex JSON shard base
        let base_corpus = parse_xml_str(base_xml, "usc22.xml", &[]).unwrap();
        let idx_json = serde_json::to_string(&CorpusIndex::from_corpus(&base_corpus)).unwrap();
        let idx_res: serde_json::Value = serde_json::from_str(&lint_bill_against_xml_source(
            &idx_json,
            bill_xml,
            "hr9086.xml",
        ))
        .unwrap();
        assert_eq!(idx_res["ok"], true, "{idx_res}");
        assert!(
            idx_res["report"]["findings"]
                .as_array()
                .unwrap()
                .iter()
                .any(|f| f["code"] == "L010"),
            "expected L010 from CorpusIndex shard, got: {idx_res}"
        );

        // 3) Pure-Rust browser .docx bytes linting
        let doc_xml = br#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:body>
  <w:p><w:r><w:t>SEC. 201. Example.</w:t></w:r></w:p>
  <w:p><w:r><w:t>(a) Scope.</w:t></w:r></w:p>
  <w:p><w:r><w:t>(1) Subject to subparagraph (A), benefits apply.</w:t></w:r></w:p>
</w:body></w:document>"#;
        let docx_bytes = build_minimal_stored_zip("word/document.xml", doc_xml);
        let docx_res: serde_json::Value =
            serde_json::from_str(&lint_docx_bytes(&docx_bytes, "draft.docx")).unwrap();
        assert_eq!(docx_res["ok"], true, "{docx_res}");
        assert_eq!(docx_res["schema"], "DOCX");
        assert!(
            docx_res["report"]["findings"]
                .as_array()
                .unwrap()
                .iter()
                .any(|f| f["code"] == "L001"),
            "expected L001 from .docx bytes, got: {docx_res}"
        );

        // 4) Pure-Rust browser .docx margin-comment annotation roundtrip
        let annotated_docx = annotate_docx_bytes_wasm(&docx_bytes, "draft.docx");
        assert!(
            annotated_docx.len() > docx_bytes.len(),
            "expected annotated .docx with comments.xml"
        );
        // Re-linting the annotated .docx must still parse cleanly and preserve the exact same L001 finding!
        let re_lint: serde_json::Value =
            serde_json::from_str(&lint_docx_bytes(&annotated_docx, "draft_annotated.docx"))
                .unwrap();
        assert_eq!(re_lint["ok"], true, "{re_lint}");
        assert!(
            re_lint["report"]["findings"]
                .as_array()
                .unwrap()
                .iter()
                .any(|f| f["code"] == "L001"),
            "annotated .docx must preserve original paragraphs and findings: {re_lint}"
        );

        // 5) On-demand multi-shard title detection + cross-title backrefs bill linting
        let det: serde_json::Value =
            serde_json::from_str(&detect_bill_usc_titles_source(bill_xml, "hr9086.xml")).unwrap();
        assert_eq!(det["ok"], true, "{det}");
        assert!(
            det["titles"].as_array().unwrap().iter().any(|t| t == "22"),
            "expected title 22 detected, got: {det}"
        );
        let shards_arr = format!("[{idx_json}]");
        let shard_res: serde_json::Value = serde_json::from_str(&lint_bill_against_shards_source(
            &shards_arr,
            bill_xml,
            "hr9086.xml",
            "",
        ))
        .unwrap();
        assert_eq!(shard_res["ok"], true, "{shard_res}");
        assert!(
            shard_res["report"]["findings"]
                .as_array()
                .unwrap()
                .iter()
                .any(|f| f["code"] == "L010"),
            "expected L010 via multi-shard lint, got: {shard_res}"
        );
    }

    #[test]
    fn wasm_api_supports_intake_cascade_and_sync() {
        let intake_src = r#"
authority Statute(Federal);
domain Benefits;

struct Applicant {
    eligible: Bool,
    income: Money<USD>,
}

pure rule qualify(a: Applicant) -> Money<USD> {
    if !a.eligible {
        $0.00
    } else if a.income <= $40_000.00 {
        $1_200.00
    } else {
        $0.00
    }
}
"#;
        // Empty facts -> asks a.eligible first
        let s1: serde_json::Value = serde_json::from_str(&intake_source(
            intake_src,
            "benefits.law",
            "qualify",
            "{}",
            "2026-01-01",
            "",
        ))
        .unwrap();
        assert_eq!(s1["ok"], true, "{s1}");
        assert_eq!(s1["intake"]["status"], "NeedsInput");
        assert_eq!(s1["intake"]["next_questions"][0]["field"], "a.eligible");

        // Providing eligible = false short-circuits without ever asking a.income
        let s2: serde_json::Value = serde_json::from_str(&intake_source(
            intake_src,
            "benefits.law",
            "qualify",
            r#"{"a":{"eligible":false}}"#,
            "2026-01-01",
            "",
        ))
        .unwrap();
        assert_eq!(s2["ok"], true, "{s2}");
        assert_eq!(s2["intake"]["status"], "Resolved");
        assert_eq!(s2["intake"]["outcome"], "$0.00");
        assert_eq!(s2["intake"]["skipped_questions_count"], 1);

        // Delegation cascade
        let cascade_src = r#"
authority Statute(Federal);
party Agency, Regulated;

deontic statute_grant(agency: Party, regulated: Party) {
    power rulemaking:
        bearer agency
        beneficiary regulated
        delegates RegulateEmissions
}

authority Regulation(Federal: EPA);
pure rule agency_reg(tons: Int) -> Money<USD>
  delegated_by statute_grant::rulemaking
{
    if tons > 100 { $500.00 } else { $0.00 }
}
"#;
        let cas: serde_json::Value = serde_json::from_str(&cascade_source(
            cascade_src,
            "delegation.law",
            r#"["statute_grant::rulemaking"]"#,
        ))
        .unwrap();
        assert_eq!(cas["ok"], true, "{cas}");
        assert_eq!(cas["report"]["total_invalidated"], 1);
        assert!(
            cas["report"]["impacts"]
                .as_array()
                .unwrap()
                .iter()
                .any(|a| a["name"] == "agency_reg"),
            "expected agency_reg affected, got: {cas}"
        );

        // Clause-bound sync
        let sync_src = r#"
authority Statute(Federal);

#[usc("/us/usc/t26/s32/i")]
pure rule inv_limit(inv: Money<USD>) -> Bool {
    inv <= $11_600.00
}
"#;
        let xml = r#"<uscDoc xmlns="http://xml.house.gov/schemas/uslm/1.0"><main>
          <section identifier="/us/usc/t26/s32"><num value="32">§ 32.</num>
            <subsection identifier="/us/usc/t26/s32/i"><num value="i">(i)</num>
              <content>Denial of credit for individuals having excessive investment income.</content>
            </subsection>
          </section>
        </main></uscDoc>"#;
        let syn: serde_json::Value =
            serde_json::from_str(&sync_source(sync_src, "eitc.law", xml, "usc26.xml")).unwrap();
        assert_eq!(syn["ok"], true, "{syn}");
        assert_eq!(syn["report"]["bound_declarations"], 1);
        assert_eq!(syn["report"]["items"].as_array().unwrap().len(), 1);
    }

    fn build_minimal_stored_zip(entry_name: &str, payload: &[u8]) -> Vec<u8> {
        let name_bytes = entry_name.as_bytes();
        let name_len = u16::try_from(name_bytes.len()).unwrap();
        let data_len = u32::try_from(payload.len()).unwrap();
        let mut out = Vec::new();
        // Local file header
        out.extend_from_slice(&0x0403_4b50_u32.to_le_bytes());
        out.extend_from_slice(&20_u16.to_le_bytes()); // version needed
        out.extend_from_slice(&0_u16.to_le_bytes()); // flags
        out.extend_from_slice(&0_u16.to_le_bytes()); // compression = stored
        out.extend_from_slice(&0_u16.to_le_bytes()); // mod time
        out.extend_from_slice(&0_u16.to_le_bytes()); // mod date
        out.extend_from_slice(&0_u32.to_le_bytes()); // crc32 (unchecked by reader)
        out.extend_from_slice(&data_len.to_le_bytes());
        out.extend_from_slice(&data_len.to_le_bytes());
        out.extend_from_slice(&name_len.to_le_bytes());
        out.extend_from_slice(&0_u16.to_le_bytes()); // extra len
        out.extend_from_slice(name_bytes);
        out.extend_from_slice(payload);

        let cd_offset = u32::try_from(out.len()).unwrap();
        // Central directory header
        out.extend_from_slice(&0x0201_4b50_u32.to_le_bytes());
        out.extend_from_slice(&20_u16.to_le_bytes()); // version made by
        out.extend_from_slice(&20_u16.to_le_bytes()); // version needed
        out.extend_from_slice(&0_u16.to_le_bytes()); // flags
        out.extend_from_slice(&0_u16.to_le_bytes()); // compression = stored
        out.extend_from_slice(&0_u16.to_le_bytes()); // time
        out.extend_from_slice(&0_u16.to_le_bytes()); // date
        out.extend_from_slice(&0_u32.to_le_bytes()); // crc32
        out.extend_from_slice(&data_len.to_le_bytes());
        out.extend_from_slice(&data_len.to_le_bytes());
        out.extend_from_slice(&name_len.to_le_bytes());
        out.extend_from_slice(&0_u16.to_le_bytes()); // extra
        out.extend_from_slice(&0_u16.to_le_bytes()); // comment
        out.extend_from_slice(&0_u16.to_le_bytes()); // disk start
        out.extend_from_slice(&0_u16.to_le_bytes()); // internal attrs
        out.extend_from_slice(&0_u32.to_le_bytes()); // external attrs
        out.extend_from_slice(&0_u32.to_le_bytes()); // local header offset
        out.extend_from_slice(name_bytes);

        let cd_size = u32::try_from(out.len()).unwrap() - cd_offset;
        // End of central directory record
        out.extend_from_slice(&0x0605_4b50_u32.to_le_bytes());
        out.extend_from_slice(&0_u16.to_le_bytes());
        out.extend_from_slice(&0_u16.to_le_bytes());
        out.extend_from_slice(&1_u16.to_le_bytes());
        out.extend_from_slice(&1_u16.to_le_bytes());
        out.extend_from_slice(&cd_size.to_le_bytes());
        out.extend_from_slice(&cd_offset.to_le_bytes());
        out.extend_from_slice(&0_u16.to_le_bytes());
        out
    }
}
