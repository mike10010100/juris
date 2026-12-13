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

//! # `juris-mcp`: AI-Native MCP Server for Verified Law
//!
//! Exposes deterministic `juris` statutory parsing, auditing, evaluation, Z3 formal verification,
//! abductive solving, deontic contract simulation, and Lean 4 export over stdio JSON-RPC 2.0.
//!
//! ## Example
//!
//! ```rust
//! use juris_mcp::handle_request;
//! use serde_json::json;
//!
//! let resp = handle_request(&json!({"jsonrpc": "2.0", "id": 1, "method": "initialize"}))
//!     .expect("initialize responds");
//! assert_eq!(resp["result"]["serverInfo"]["name"], "juris-mcp");
//! ```

use juris_core::date::{default_today, parse_iso_date};
use juris_core::decimal::ExactDecimal;
use juris_core::{
    ActCrosswalk, CheckedProgram, CodegenTarget, IngestOptions, ReportFormat, StatuteGraph,
    StatutoryCorpus, XmlSchemaKind, analyze_delegation_cascade, audit_program, build_lawyer_report,
    check_program, compile_program, corpus_to_law_md, lint_bill_against_corpus,
    lint_checked_program, lint_corpus, load_and_check_path, parse_xml_file, parse_xml_str,
    render_lawyer_report, sync_program_with_bill, sync_program_with_corpus,
};
use juris_eval::{
    EvalOptions, EvalVal, OracleMap, TimelineEvent, Value, eval_rule_from_json, next_questions,
    simulate_deontic,
};
use juris_lean::{export_lean4, verify_lean4};
use juris_smt::{
    AttestFormat, AttestOptions, DiffOptions, ExposureOptions, HuntOptions, OptimizeDirection,
    RuleOptimizeOptions, abduce_rule, analyze_exposure, attest_program, diff_programs,
    explain_rule, hunt_program, optimize_program, optimize_rule, verify_program,
};
use juris_syntax::parse_source;
use serde_json::{Value as JsonValue, json};
use std::collections::BTreeMap;
use std::io::{BufRead, Write};
use std::path::Path;

/// Run the `juris` AI-native MCP server over stdio (JSON-RPC 2.0).
pub fn run_stdio_server() -> std::io::Result<()> {
    let stdin = std::io::stdin();
    let stdout = std::io::stdout();
    let mut out = stdout.lock();

    for line_res in stdin.lock().lines() {
        let line = line_res?;
        let trimmed = line.trim();
        if trimmed.is_empty() {
            continue;
        }
        let req: JsonValue = match serde_json::from_str(trimmed) {
            Ok(v) => v,
            Err(e) => {
                let err_resp = json!({
                    "jsonrpc": "2.0",
                    "id": null,
                    "error": { "code": -32700, "message": format!("Parse error: {e}") }
                });
                writeln!(out, "{err_resp}")?;
                out.flush()?;
                continue;
            }
        };

        if let Some(resp) = handle_request(&req) {
            writeln!(out, "{resp}")?;
            out.flush()?;
        }
    }
    Ok(())
}

/// Handle a single MCP JSON-RPC 2.0 request (public for direct unit & integration testing).
pub fn handle_request(req: &JsonValue) -> Option<JsonValue> {
    let id = req.get("id").cloned();
    let method = req.get("method").and_then(|m| m.as_str()).unwrap_or("");
    let params = req.get("params").cloned().unwrap_or_else(|| json!({}));

    // Notifications without `id` expect no response
    if id.is_none() && method.starts_with("notifications/") {
        return None;
    }

    let result = match method {
        "initialize" => Ok(json!({
            "protocolVersion": "2024-11-05",
            "capabilities": { "tools": {} },
            "serverInfo": {
                "name": "juris-mcp",
                "version": env!("CARGO_PKG_VERSION")
            }
        })),
        "ping" => Ok(json!({})),
        "tools/list" => Ok(json!({ "tools": tool_schemas() })),
        "tools/call" => handle_tool_call(&params),
        other => Err((-32601, format!("Method not found: {other}"))),
    };

    Some(match result {
        Ok(res) => json!({
            "jsonrpc": "2.0",
            "id": id.unwrap_or(JsonValue::Null),
            "result": res
        }),
        Err((code, message)) => json!({
            "jsonrpc": "2.0",
            "id": id.unwrap_or(JsonValue::Null),
            "error": { "code": code, "message": message }
        }),
    })
}

fn tool_schemas() -> JsonValue {
    json!([
        {
            "name": "juris_check",
            "description": "Parse and statically check a .law or .law.md legal file (types, evidentiary lattice, discretionary effect boundaries, non-derogable authority supremacy).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "path": { "type": "string", "description": "Path to .law or .law.md file" },
                    "source": { "type": "string", "description": "Inline source code (alternative to path)" },
                    "filename": { "type": "string", "description": "Filename hint when passing inline source (e.g. statute.law.md)" }
                }
            }
        },
        {
            "name": "juris_audit",
            "description": "Run a cargo-geiger-style legal transparency audit: reports % pure rules, every discretionary block and adjudicator, safe harbors, retroactive rules, temporal gaps, and static conflicts.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "path": { "type": "string" },
                    "source": { "type": "string" },
                    "filename": { "type": "string" }
                }
            }
        },
        {
            "name": "juris_eval",
            "description": "Deterministically evaluate a legal rule under Kleene 3-valued logic (accepts 'unknown' facts), bitemporal dates (event_date, as_of), and optional judicial oracles. Returns exact value, NeedsAdjudication escalation, or minimal missing facts, plus a complete citation proof trace.",
            "inputSchema": {
                "type": "object",
                "required": ["rule"],
                "properties": {
                    "path": { "type": "string" },
                    "source": { "type": "string" },
                    "filename": { "type": "string" },
                    "rule": { "type": "string", "description": "Rule name to evaluate" },
                    "inputs": { "type": "object", "description": "Parameter name -> JSON value (use null or \"unknown\" for unknown facts)" },
                    "event_date": { "type": "string", "description": "ISO date YYYY-MM-DD of real-world event" },
                    "as_of": { "type": "string", "description": "ISO date YYYY-MM-DD of governing law snapshot" },
                    "oracles": { "type": "object", "description": "Optional map of discretionary citation -> ruling value" },
                    "court": { "type": "string", "description": "Optional forum court (e.g. SupremeCourt, CA2, CA9) for binding GoodLaw precedent resolution" }
                }
            }
        },
        {
            "name": "juris_verify",
            "description": "Formally verify all verify blocks in a legal file via SMT-LIB2 (Z3/CVC5), bitemporal ex post facto checks, authority conflict checks, and deontic consistency checks.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "path": { "type": "string" },
                    "source": { "type": "string" },
                    "filename": { "type": "string" }
                }
            }
        },
        {
            "name": "juris_abduce",
            "description": "What-if / abductive SMT solver: given partial known facts and a desired legal outcome, solves for concrete assignments to the unknown facts that satisfy the law.",
            "inputSchema": {
                "type": "object",
                "required": ["rule", "target"],
                "properties": {
                    "path": { "type": "string" },
                    "source": { "type": "string" },
                    "filename": { "type": "string" },
                    "rule": { "type": "string" },
                    "inputs": { "type": "object" },
                    "target": { "type": "string", "description": "Desired outcome, e.g. 'true' or '$1000.00'" }
                }
            }
        },
        {
            "name": "juris_simulate_deontic",
            "description": "Simulate an event-driven deontic contract over a dated event timeline, tracking obligations, deadlines, breaches, contrary-to-duty cascades, and non-derogable statutory prohibitions.",
            "inputSchema": {
                "type": "object",
                "required": ["contract", "events", "horizon"],
                "properties": {
                    "path": { "type": "string" },
                    "source": { "type": "string" },
                    "filename": { "type": "string" },
                    "contract": { "type": "string" },
                    "params": { "type": "object" },
                    "events": {
                        "type": "array",
                        "items": {
                            "type": "object",
                            "required": ["date", "action"],
                            "properties": {
                                "date": { "type": "string" },
                                "actor": { "type": "string" },
                                "action": { "type": "string" },
                                "amount": { "type": "string" }
                            }
                        }
                    },
                    "horizon": { "type": "string", "description": "ISO date YYYY-MM-DD through which to check deadlines" }
                }
            }
        },
        {
            "name": "juris_export_lean",
            "description": "Export a checked .law, .law.md, or juris.toml legal package to Lean 4.36+ code with explicit discretionary axioms and synthesized zero-sorry theorem proofs; optionally kernel-verify via local `lean`.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "path": { "type": "string" },
                    "source": { "type": "string" },
                    "filename": { "type": "string" },
                    "verify": { "type": "boolean", "description": "If true, run the local Lean 4 kernel to certify 0 errors and 0 sorry warnings" }
                }
            }
        },
        {
            "name": "juris_graph",
            "description": "Extract the multi-file statutory dependency graph, package metadata, authority tiers, and cross-file overrides/amends/repeals/non-derogable floor relationships (supports text, mermaid, dot, or structured JSON).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "path": { "type": "string", "description": "Path to .law, .law.md, juris.toml, or package directory" },
                    "source": { "type": "string" },
                    "filename": { "type": "string" },
                    "format": { "type": "string", "description": "Optional rendered format: json (default), text, mermaid, or dot" }
                }
            }
        },
        {
            "name": "juris_diff",
            "description": "Run Z3-backed legislative bill impact analysis comparing a baseline statute/package against a proposed bill (or across two bitemporal snapshots on one codebase): reports audit/discretion deltas, formal verify regressions, equivalence proofs, winner/loser witnesses, and newly exposed discretionary surfaces.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "before_path": { "type": "string", "description": "Baseline .law, .law.md, juris.toml, or package directory" },
                    "before_source": { "type": "string", "description": "Inline baseline source (alternative to before_path)" },
                    "before_filename": { "type": "string" },
                    "after_path": { "type": "string", "description": "Proposed bill path/package (omit to diff before across bitemporal dates)" },
                    "after_source": { "type": "string", "description": "Inline proposed bill source (alternative to after_path)" },
                    "after_filename": { "type": "string" },
                    "rule": { "type": "string", "description": "Optional single rule name filter" },
                    "before_event_date": { "type": "string", "description": "ISO date YYYY-MM-DD for baseline event time" },
                    "before_as_of": { "type": "string", "description": "ISO date YYYY-MM-DD for baseline enactment time" },
                    "after_event_date": { "type": "string", "description": "ISO date YYYY-MM-DD for proposed event time" },
                    "after_as_of": { "type": "string", "description": "ISO date YYYY-MM-DD for proposed enactment time" },
                    "include_smt": { "type": "boolean" }
                }
            }
        },
        {
            "name": "juris_optimize",
            "description": "Find exact worst-case statutory cliffs, peak marginal tax rates, max marriage penalties, or optimal legal outcomes via Z3 MaxSMT (`optimize` blocks or ad-hoc single-rule optimization).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "path": { "type": "string", "description": "Path to .law, .law.md, juris.toml, or package directory" },
                    "source": { "type": "string" },
                    "filename": { "type": "string" },
                    "rule": { "type": "string", "description": "Optional single rule name to optimize ad-hoc (omit to run all in-file `optimize` blocks)" },
                    "objective": { "type": "string", "description": "Direction for ad-hoc rule mode: `maximize` (default) or `minimize`" },
                    "inputs": { "type": "object", "description": "Optional partial concrete inputs for ad-hoc rule mode" },
                    "bounds": { "type": "object", "description": "Optional map of variable/field name -> range string (e.g. \"$0.00..=$500_000.00\")" },
                    "event_date": { "type": "string", "description": "ISO date YYYY-MM-DD for bitemporal rule resolution" },
                    "as_of": { "type": "string", "description": "ISO date YYYY-MM-DD for bitemporal enactment snapshot" },
                    "include_smt": { "type": "boolean" }
                }
            }
        },
        {
            "name": "juris_ingest",
            "description": "Ingest official legislative XML (OLRC USLM US Code, Congress.gov Bill DTD, or eCFR) from file path(s) or inline XML into Literate Markdown (.law.md) or structured StatutoryCorpus JSON.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "paths": { "type": "array", "items": { "type": "string" }, "description": "Paths to official XML file(s)" },
                    "xml": { "type": "string", "description": "Inline XML document (alternative to paths)" },
                    "sections": { "type": "array", "items": { "type": "string" }, "description": "Optional section URI or number filter" },
                    "domain": { "type": "string", "description": "Legal domain header for generated .law.md (default: Statutory)" },
                    "format": { "type": "string", "description": "Output format: markdown (default) or json" }
                }
            }
        },
        {
            "name": "juris_lint",
            "description": "Structurally lint official USLM/eCFR XML corpora, simulate pending Congress.gov bill amendments against US Code XML (catching dangling refs, silent cross-ref redirects, duplicate designations, gaps, wrong level words, orphaned matter, and temporal overlaps), or lint .law/.law.md programs; optionally kernel-verify a Lean 4.36 structural certificate.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "paths": { "type": "array", "items": { "type": "string" }, "description": "Base XML file(s) or a .law/.law.md/juris.toml path" },
                    "xml": { "type": "string", "description": "Inline base XML (alternative to paths)" },
                    "source": { "type": "string", "description": "Inline .law/.law.md source (alternative to paths/xml)" },
                    "bill_path": { "type": "string", "description": "Optional pending Congress Bill XML path to apply against base XML" },
                    "bill_xml": { "type": "string", "description": "Optional inline Congress Bill XML to apply against base XML" },
                    "sections": { "type": "array", "items": { "type": "string" } },
                    "verify_lean": { "type": "boolean", "description": "If true, export and kernel-verify a zero-sorry Lean 4.36 structural certificate" }
                }
            }
        },
        {
            "name": "juris_explain",
            "description": "Produce a plain-language legal determination with controlling citations, safe harbors, discretionary escalation details, and Z3 counterfactual challenge paths showing the minimal factual/evidentiary changes that flip the outcome.",
            "inputSchema": {
                "type": "object",
                "required": ["rule"],
                "properties": {
                    "path": { "type": "string" },
                    "source": { "type": "string" },
                    "filename": { "type": "string" },
                    "rule": { "type": "string" },
                    "inputs": { "type": "object" },
                    "flip_to": { "type": "string", "description": "Optional desired flipped outcome (auto-flips Bool outcomes)" },
                    "event_date": { "type": "string" },
                    "as_of": { "type": "string" },
                    "oracles": { "type": "object" },
                    "court": { "type": "string", "description": "Optional forum court for binding GoodLaw precedent resolution" }
                }
            }
        },
        {
            "name": "juris_hunt",
            "description": "Zero-config automated Z3 loophole & dead-law hunter: detects unreachable branches (H001), vacuous guards (H002), shadowed safe harbors (H003), unreachable discretionary blocks (H004), benefit cliffs (H005), extreme marginal tax spikes (H006), and entity/income-splitting arbitrage (H007).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "path": { "type": "string" },
                    "source": { "type": "string" },
                    "filename": { "type": "string" },
                    "rule": { "type": "string", "description": "Optional single rule name filter" },
                    "max_domain": { "type": "string", "description": "Upper numeric bound for unbounded parameters (default 1000000)" },
                    "emtr_threshold": { "type": "number", "description": "Marginal drop/jump % threshold (default 100.0)" },
                    "min_arbitrage": { "type": "string", "description": "Minimum splitting arbitrage magnitude (default 1.00)" },
                    "enable_dead_code": { "type": "boolean" },
                    "enable_cliffs": { "type": "boolean" },
                    "enable_arbitrage": { "type": "boolean" }
                }
            }
        },
        {
            "name": "juris_compile",
            "description": "Compile verified Juris rules into zero-dependency, exact-decimal production Python, TypeScript, or Rust source code.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "path": { "type": "string" },
                    "source": { "type": "string" },
                    "filename": { "type": "string" },
                    "target": { "type": "string", "enum": ["python", "typescript", "rust"], "description": "Target language" }
                },
                "required": ["target"]
            }
        },
        {
            "name": "juris_report",
            "description": "Generate a plain-English attorney review packet and branch-by-branch decision tables (Markdown or standalone HTML) from a checked Juris statute.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "path": { "type": "string" },
                    "source": { "type": "string" },
                    "filename": { "type": "string" },
                    "format": { "type": "string", "enum": ["markdown", "html"], "description": "Output format (default markdown)" }
                }
            }
        },
        {
            "name": "juris_exposure",
            "description": "Quantify statutory ambiguity across competing `interpretation` blocks via Z3 SAT (exact flip witnesses) and Z3 MaxSMT (worst-case directional dollar/liability exposure).",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "path": { "type": "string" },
                    "source": { "type": "string" },
                    "filename": { "type": "string" },
                    "rule": { "type": "string", "description": "Optional target rule name or citation filter" },
                    "bounds": { "type": "object", "description": "Optional map of parameter bounds, e.g. {\"calls\": \"0..=10000\"}" }
                }
            }
        },
        {
            "name": "juris_cascade",
            "description": "Trace the transitive invalidation blast radius when upstream statutory delegations, Hohfeldian `power` clauses (`Deontic::power`), rules, or judicial holdings are vacated.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "path": { "type": "string" },
                    "source": { "type": "string" },
                    "filename": { "type": "string" },
                    "vacate": {
                        "type": "array",
                        "items": { "type": "string" },
                        "description": "One or more vacated rules, deontic blocks, `Deontic::power` clauses, or holdings"
                    }
                },
                "required": ["vacate"]
            }
        },
        {
            "name": "juris_sync",
            "description": "Audit clause-bound `.law`/`.law.md` rules (`#[usc(...)]`/`#[cfr(...)]` + `#[provision_hash(...)]`) against official legislative XML and optional pending bills to detect statutory text drift, repeals, or bill impacts.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "path": { "type": "string" },
                    "source": { "type": "string" },
                    "filename": { "type": "string" },
                    "corpus_path": { "type": "string", "description": "Path to official USLM/eCFR/Akoma Ntoso XML file" },
                    "corpus_xml": { "type": "string", "description": "Inline official XML corpus text" },
                    "bill_path": { "type": "string", "description": "Optional pending bill XML file path" },
                    "bill_xml": { "type": "string", "description": "Optional inline pending bill XML text" }
                }
            }
        },
        {
            "name": "juris_attest",
            "description": "Synthesize a minimal Z3 covering set of concrete boundary scenarios (branches, safe harbors, discretionary triggers, and both sides of every numeric threshold cliff) evaluated with `juris-eval`, returning structured JSON plus an attorney Markdown/HTML worksheet or `.law` tests.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "path": { "type": "string" },
                    "source": { "type": "string" },
                    "filename": { "type": "string" },
                    "rule": { "type": "string", "description": "Optional single rule name filter" },
                    "format": { "type": "string", "enum": ["markdown", "html", "tests"], "description": "Rendered worksheet format (default markdown)" },
                    "max_domain": { "type": "string", "description": "Upper numeric bound for unbounded parameters (default 1000000)" },
                    "max_scenarios": { "type": "integer", "description": "Maximum minimal scenarios per rule (default 24)" }
                }
            }
        },
        {
            "name": "juris_intake",
            "description": "Run one Kleene 3-valued minimal-fact adaptive intake step (`next_questions`), returning either a short-circuited legal determination (`Resolved` / `NeedsAdjudication`) or ONLY the exact minimal next decisive question(s) still affecting the outcome.",
            "inputSchema": {
                "type": "object",
                "properties": {
                    "path": { "type": "string" },
                    "source": { "type": "string" },
                    "filename": { "type": "string" },
                    "rule": { "type": "string", "description": "Target rule name" },
                    "inputs": { "type": "object", "description": "Partial JSON facts already collected" },
                    "event_date": { "type": "string" },
                    "as_of": { "type": "string" },
                    "court": { "type": "string" }
                },
                "required": ["rule"]
            }
        }
    ])
}

fn load_checked(args: &JsonValue) -> Result<CheckedProgram, String> {
    if let Some(path) = args.get("path").and_then(|v| v.as_str()) {
        return load_and_check_path(Path::new(path))
            .map(|ws| ws.program)
            .map_err(|e| e.render());
    }
    if let Some(source) = args.get("source").and_then(|v| v.as_str()) {
        let filename = args
            .get("filename")
            .and_then(|v| v.as_str())
            .unwrap_or("inline.law")
            .to_string();
        let parsed = parse_source(source, &filename).map_err(|e| e.render(source))?;
        return check_program(&parsed).map_err(|errs| {
            errs.iter()
                .map(|e| e.render(source))
                .collect::<Vec<_>>()
                .join("\n")
        });
    }
    Err("either `path` or `source` must be provided".to_string())
}

fn load_checked_prefixed(args: &JsonValue, prefix: &str) -> Result<Option<CheckedProgram>, String> {
    let path_key = format!("{prefix}_path");
    let src_key = format!("{prefix}_source");
    let fname_key = format!("{prefix}_filename");
    if let Some(path) = args.get(&path_key).and_then(|v| v.as_str()) {
        let prog = load_and_check_path(Path::new(path))
            .map(|ws| ws.program)
            .map_err(|e| e.render())?;
        return Ok(Some(prog));
    }
    if let Some(source) = args.get(&src_key).and_then(|v| v.as_str()) {
        let filename = args
            .get(&fname_key)
            .and_then(|v| v.as_str())
            .unwrap_or("inline.law")
            .to_string();
        let parsed = parse_source(source, &filename).map_err(|e| e.render(source))?;
        let prog = check_program(&parsed).map_err(|errs| {
            errs.iter()
                .map(|e| e.render(source))
                .collect::<Vec<_>>()
                .join("\n")
        })?;
        return Ok(Some(prog));
    }
    Ok(None)
}

fn handle_tool_call(params: &JsonValue) -> Result<JsonValue, (i32, String)> {
    let name = params
        .get("name")
        .and_then(JsonValue::as_str)
        .ok_or_else(|| (-32602, "missing tool `name`".to_string()))?;
    let args = params
        .get("arguments")
        .cloned()
        .unwrap_or_else(|| json!({}));

    let outcome: Result<JsonValue, String> = match name {
        "juris_check" => load_checked(&args).map(|checked| {
            json!({
                "ok": true,
                "source_name": checked.source_name,
                "package": checked.package.as_ref().map(|p| &p.name),
                "modules": checked.modules.len(),
                "rules": checked.rules.len(),
                "holdings": checked.holdings.len(),
                "deontics": checked.deontics.len(),
                "verifies": checked.verifies.len(),
                "optimizes": checked.optimizes.len(),
                "tests": checked.tests.len()
            })
        }),
        "juris_audit" => load_checked(&args).and_then(|checked| {
            let report = audit_program(&checked);
            serde_json::to_value(report).map_err(|e| format!("serialization error: {e}"))
        }),
        "juris_eval" => (|| {
            let checked = load_checked(&args)?;
            let rule = args
                .get("rule")
                .and_then(|r| r.as_str())
                .ok_or("missing `rule`")?;
            let inputs = args
                .get("inputs")
                .and_then(|v| v.as_object())
                .cloned()
                .unwrap_or_default();
            let mut opts = EvalOptions::default();
            if let Some(ed) = args.get("event_date").and_then(|v| v.as_str()) {
                opts.event_date = parse_iso_date(ed)?;
            }
            if let Some(ao) = args.get("as_of").and_then(|v| v.as_str()) {
                opts.as_of = parse_iso_date(ao)?;
            }
            if let Some(oracles_obj) = args.get("oracles").and_then(|v| v.as_object()) {
                let mut omap = OracleMap::new();
                for (k, v) in oracles_obj {
                    let parsed_v = json_to_oracle_value(v)?;
                    omap.insert(k.clone(), parsed_v, Some("MCP oracle input".to_string()));
                }
                opts.oracles = omap;
            }
            opts.court = args
                .get("court")
                .and_then(JsonValue::as_str)
                .map(ToString::to_string);
            let out =
                eval_rule_from_json(&checked, rule, &inputs, opts).map_err(|e| e.to_string())?;
            serde_json::to_value(out).map_err(|e| format!("serialization error: {e}"))
        })(),
        "juris_verify" => load_checked(&args).and_then(|checked| {
            let report = verify_program(&checked);
            serde_json::to_value(report).map_err(|e| format!("serialization error: {e}"))
        }),
        "juris_abduce" => (|| {
            let checked = load_checked(&args)?;
            let rule = args
                .get("rule")
                .and_then(|r| r.as_str())
                .ok_or("missing `rule`")?;
            let target = args
                .get("target")
                .and_then(|t| t.as_str())
                .ok_or("missing `target`")?;
            let inputs = args
                .get("inputs")
                .and_then(|v| v.as_object())
                .cloned()
                .unwrap_or_default();
            let res = abduce_rule(&checked, rule, &inputs, target)?;
            serde_json::to_value(res).map_err(|e| format!("serialization error: {e}"))
        })(),
        "juris_simulate_deontic" => (|| {
            let checked = load_checked(&args)?;
            let contract = args
                .get("contract")
                .and_then(|c| c.as_str())
                .ok_or("missing `contract`")?;
            let horizon_s = args
                .get("horizon")
                .and_then(|h| h.as_str())
                .ok_or("missing `horizon`")?;
            let horizon = parse_iso_date(horizon_s)?;

            let mut param_map = BTreeMap::new();
            if let Some(p_obj) = args.get("params").and_then(JsonValue::as_object)
                && let Some(deontic) = checked.find_deontic(contract)
            {
                for (pname, pty) in &deontic.param_types {
                    if let Some(jv) = p_obj.get(pname) {
                        let val = Value::from_json_with_program(&checked, jv, pty, pname)?;
                        param_map.insert(pname.clone(), val);
                    }
                }
            }

            let raw_events = args
                .get("events")
                .and_then(|v| v.as_array())
                .ok_or("missing `events` array")?;
            let mut events = Vec::new();
            for ev in raw_events {
                let d_s = ev
                    .get("date")
                    .and_then(|v| v.as_str())
                    .ok_or("event missing `date`")?;
                let action = ev
                    .get("action")
                    .and_then(|v| v.as_str())
                    .ok_or("event missing `action`")?
                    .to_string();
                let actor = ev.get("actor").and_then(|v| v.as_str()).map(String::from);
                let amount = if let Some(a) = ev.get("amount") {
                    if let Some(s) = a.as_str() {
                        Some(ExactDecimal::parse(
                            s.trim().trim_start_matches('$').replace(',', "").as_str(),
                        )?)
                    } else if let Some(n) = a.as_f64() {
                        Some(ExactDecimal::parse(&format!("{n:.6}"))?)
                    } else {
                        None
                    }
                } else {
                    None
                };
                events.push(TimelineEvent {
                    date: parse_iso_date(d_s)?,
                    actor,
                    action,
                    amount,
                });
            }

            let sim = simulate_deontic(
                &checked,
                contract,
                param_map,
                events,
                horizon,
                &EvalOptions::default(),
            )
            .map_err(|e| e.to_string())?;
            serde_json::to_value(sim).map_err(|e| format!("serialization error: {e}"))
        })(),
        "juris_export_lean" => load_checked(&args).map(|checked| {
            let lean_code = export_lean4(&checked);
            let do_verify = args
                .get("verify")
                .and_then(JsonValue::as_bool)
                .unwrap_or(false);
            if do_verify {
                let kernel = verify_lean4(&lean_code);
                json!({ "lean4": lean_code, "verification": kernel })
            } else {
                json!({ "lean4": lean_code })
            }
        }),
        "juris_graph" => load_checked(&args).and_then(|checked| {
            let graph = StatuteGraph::from_program(&checked);
            let format = args
                .get("format")
                .and_then(JsonValue::as_str)
                .unwrap_or("json");
            match format {
                "json" => {
                    serde_json::to_value(graph).map_err(|e| format!("serialization error: {e}"))
                }
                "text" => Ok(json!({ "format": "text", "rendered": graph.render_pretty() })),
                "mermaid" => Ok(json!({ "format": "mermaid", "rendered": graph.render_mermaid() })),
                "dot" => Ok(json!({ "format": "dot", "rendered": graph.render_dot() })),
                other => Err(format!(
                    "unsupported graph format `{other}` (expected: json, text, mermaid, dot)"
                )),
            }
        }),
        "juris_diff" => (|| {
            let before = load_checked_prefixed(&args, "before")?
                .ok_or("either `before_path` or `before_source` must be provided")?;
            let after = load_checked_prefixed(&args, "after")?.unwrap_or_else(|| before.clone());
            let opts = DiffOptions {
                rule_filter: args
                    .get("rule")
                    .and_then(JsonValue::as_str)
                    .map(String::from),
                before_event_date: args
                    .get("before_event_date")
                    .and_then(JsonValue::as_str)
                    .map(parse_iso_date)
                    .transpose()?,
                before_as_of: args
                    .get("before_as_of")
                    .and_then(JsonValue::as_str)
                    .map(parse_iso_date)
                    .transpose()?,
                after_event_date: args
                    .get("after_event_date")
                    .and_then(JsonValue::as_str)
                    .map(parse_iso_date)
                    .transpose()?,
                after_as_of: args
                    .get("after_as_of")
                    .and_then(JsonValue::as_str)
                    .map(parse_iso_date)
                    .transpose()?,
                include_smt: args
                    .get("include_smt")
                    .and_then(JsonValue::as_bool)
                    .unwrap_or(false),
            };
            let report = diff_programs(&before, &after, &opts);
            serde_json::to_value(report).map_err(|e| format!("serialization error: {e}"))
        })(),
        "juris_optimize" => (|| {
            let checked = load_checked(&args)?;
            let include_smt = args
                .get("include_smt")
                .and_then(JsonValue::as_bool)
                .unwrap_or(false);
            if let Some(rule) = args.get("rule").and_then(JsonValue::as_str) {
                let direction = match args
                    .get("objective")
                    .and_then(JsonValue::as_str)
                    .unwrap_or("maximize")
                {
                    "maximize" | "max" => OptimizeDirection::Maximize,
                    "minimize" | "min" => OptimizeDirection::Minimize,
                    other => {
                        return Err(format!(
                            "unsupported objective `{other}` (expected `maximize` or `minimize`)"
                        ));
                    }
                };
                let known_inputs = args
                    .get("inputs")
                    .and_then(JsonValue::as_object)
                    .cloned()
                    .unwrap_or_default();
                let mut bounds = BTreeMap::new();
                if let Some(b_obj) = args.get("bounds").and_then(JsonValue::as_object) {
                    for (k, v) in b_obj {
                        let s = v.as_str().ok_or_else(|| {
                            format!("bound for `{k}` must be a range string like `0..=100`")
                        })?;
                        bounds.insert(k.clone(), s.to_string());
                    }
                }
                let opts = RuleOptimizeOptions {
                    direction: Some(direction),
                    known_inputs,
                    bounds,
                    event_date: args
                        .get("event_date")
                        .and_then(JsonValue::as_str)
                        .map(parse_iso_date)
                        .transpose()?,
                    as_of: args
                        .get("as_of")
                        .and_then(JsonValue::as_str)
                        .map(parse_iso_date)
                        .transpose()?,
                };
                let mut res = optimize_rule(&checked, rule, &opts)?;
                if !include_smt {
                    res.smt2_script = None;
                }
                serde_json::to_value(res).map_err(|e| format!("serialization error: {e}"))
            } else {
                let mut report = optimize_program(&checked);
                if !include_smt {
                    for r in &mut report.results {
                        r.smt2_script = None;
                    }
                }
                serde_json::to_value(report).map_err(|e| format!("serialization error: {e}"))
            }
        })(),
        "juris_ingest" => (|| {
            let sections: Vec<String> = args
                .get("sections")
                .and_then(JsonValue::as_array)
                .map_or_default(|arr| {
                    arr.iter()
                        .filter_map(JsonValue::as_str)
                        .map(ToString::to_string)
                        .collect()
                });
            let corpus = load_mcp_xml_corpus(&args, &sections)?;
            let format = args
                .get("format")
                .and_then(JsonValue::as_str)
                .unwrap_or("markdown");
            if format == "json" {
                serde_json::to_value(&corpus).map_err(|e| format!("serialization error: {e}"))
            } else {
                let domain = args
                    .get("domain")
                    .and_then(JsonValue::as_str)
                    .unwrap_or("Statutory")
                    .to_string();
                let md = corpus_to_law_md(
                    &corpus,
                    &IngestOptions {
                        domain,
                        section_filter: sections,
                        max_heading_depth: 3,
                        non_derogable: false,
                    },
                );
                Ok(json!({
                    "title": corpus.title,
                    "schema": corpus.schema,
                    "sections": corpus.section_count(),
                    "provisions": corpus.provisions.len(),
                    "cross_refs": corpus.cross_ref_count(),
                    "markdown": md,
                }))
            }
        })(),
        "juris_lint" => (|| {
            let sections: Vec<String> = args
                .get("sections")
                .and_then(JsonValue::as_array)
                .map_or_default(|arr| {
                    arr.iter()
                        .filter_map(JsonValue::as_str)
                        .map(ToString::to_string)
                        .collect()
                });
            let is_law_source = args.get("source").is_some()
                || args
                    .get("paths")
                    .and_then(JsonValue::as_array)
                    .is_some_and(|arr| {
                        arr.first()
                            .and_then(JsonValue::as_str)
                            .is_some_and(|p| !p.to_ascii_lowercase().ends_with(".xml"))
                    });
            let report = if is_law_source {
                let checked = if let Some(first_path) = args
                    .get("paths")
                    .and_then(JsonValue::as_array)
                    .and_then(|a| a.first())
                    .and_then(JsonValue::as_str)
                {
                    load_and_check_path(Path::new(first_path))
                        .map(|ws| ws.program)
                        .map_err(|e| e.render())?
                } else {
                    load_checked(&args)?
                };
                lint_checked_program(&checked)
            } else {
                let base = load_mcp_xml_corpus(&args, &sections)?;
                if let Some(bill_path) = args.get("bill_path").and_then(JsonValue::as_str) {
                    let bill =
                        parse_xml_file(Path::new(bill_path), &[]).map_err(|e| e.to_string())?;
                    lint_bill_against_corpus(&base, &bill)
                } else if let Some(bill_xml) = args.get("bill_xml").and_then(JsonValue::as_str) {
                    let bill = parse_xml_str(bill_xml, "inline_bill.xml", &[])
                        .map_err(|e| e.to_string())?;
                    lint_bill_against_corpus(&base, &bill)
                } else {
                    lint_corpus(&base)
                }
            };
            let mut payload =
                serde_json::to_value(&report).map_err(|e| format!("serialization error: {e}"))?;
            if args
                .get("verify_lean")
                .and_then(JsonValue::as_bool)
                .unwrap_or(false)
            {
                let lean_src = report.to_lean4_certificate(&report.title);
                let lrep = verify_lean4(&lean_src);
                if let Some(obj) = payload.as_object_mut() {
                    obj.insert(
                        "lean_verification".to_string(),
                        serde_json::to_value(&lrep)
                            .map_err(|e| format!("serialization error: {e}"))?,
                    );
                }
            }
            Ok(payload)
        })(),
        "juris_explain" => (|| {
            let checked = load_checked(&args)?;
            let rule = args
                .get("rule")
                .and_then(JsonValue::as_str)
                .ok_or("missing required `rule` argument")?;
            let input_map = args
                .get("inputs")
                .and_then(JsonValue::as_object)
                .cloned()
                .unwrap_or_default();
            let mut oracle_map = OracleMap::new();
            if let Some(oracles) = args.get("oracles").and_then(JsonValue::as_object) {
                for (k, v) in oracles {
                    oracle_map.insert(k.clone(), json_to_oracle_value(v)?, None);
                }
            }
            let opts = EvalOptions {
                event_date: args
                    .get("event_date")
                    .and_then(JsonValue::as_str)
                    .map_or_else(|| Ok(default_today()), parse_iso_date)?,
                as_of: args
                    .get("as_of")
                    .and_then(JsonValue::as_str)
                    .map_or_else(|| Ok(default_today()), parse_iso_date)?,
                oracles: oracle_map,
                court: args
                    .get("court")
                    .and_then(JsonValue::as_str)
                    .map(ToString::to_string),
            };
            let flip_to = args.get("flip_to").and_then(JsonValue::as_str);
            let report = explain_rule(&checked, rule, &input_map, opts, flip_to)?;
            let plain = report.render_plain_language();
            let mut payload =
                serde_json::to_value(&report).map_err(|e| format!("serialization error: {e}"))?;
            if let Some(obj) = payload.as_object_mut() {
                obj.insert("plain_language".to_string(), json!(plain));
            }
            Ok(payload)
        })(),
        "juris_hunt" => (|| {
            let checked = load_checked(&args)?;
            let mut opts = HuntOptions::default();
            if let Some(r) = args.get("rule").and_then(JsonValue::as_str) {
                opts.rule_filter = Some(r.to_string());
            }
            if let Some(md) = args.get("max_domain").and_then(JsonValue::as_str) {
                opts.max_domain = ExactDecimal::parse(
                    &md.trim().trim_start_matches('$').replace([',', '_'], ""),
                )?;
            }
            if let Some(et) = args.get("emtr_threshold").and_then(JsonValue::as_f64) {
                opts.emtr_threshold_pct = et;
            }
            if let Some(ma) = args.get("min_arbitrage").and_then(JsonValue::as_str) {
                opts.min_arbitrage_gain = ExactDecimal::parse(
                    &ma.trim().trim_start_matches('$').replace([',', '_'], ""),
                )?;
            }
            if let Some(b) = args.get("enable_dead_code").and_then(JsonValue::as_bool) {
                opts.enable_dead_code = b;
            }
            if let Some(b) = args.get("enable_cliffs").and_then(JsonValue::as_bool) {
                opts.enable_cliffs = b;
            }
            if let Some(b) = args.get("enable_arbitrage").and_then(JsonValue::as_bool) {
                opts.enable_arbitrage = b;
            }
            let report = hunt_program(&checked, &opts);
            serde_json::to_value(&report).map_err(|e| format!("serialization error: {e}"))
        })(),
        "juris_compile" => (|| {
            let checked = load_checked(&args)?;
            let target_str = args
                .get("target")
                .and_then(JsonValue::as_str)
                .ok_or_else(|| "missing `target` (python, typescript, or rust)".to_string())?;
            let target = CodegenTarget::parse(target_str).ok_or_else(|| {
                format!("unsupported compile target `{target_str}` (expected python, typescript, or rust)")
            })?;
            let artifact = compile_program(&checked, target);
            serde_json::to_value(&artifact).map_err(|e| format!("serialization error: {e}"))
        })(),
        "juris_report" => (|| {
            let checked = load_checked(&args)?;
            let fmt_str = args
                .get("format")
                .and_then(JsonValue::as_str)
                .unwrap_or("markdown");
            let fmt = ReportFormat::parse(fmt_str).ok_or_else(|| {
                format!("unsupported report format `{fmt_str}` (expected markdown or html)")
            })?;
            let brief = build_lawyer_report(&checked, &[]);
            let rendered = render_lawyer_report(&checked, fmt, &[]);
            Ok(json!({
                "format": fmt_str,
                "source_name": brief.source_name,
                "rule_count": brief.rule_count,
                "pure_rule_count": brief.pure_rule_count,
                "discretionary_rule_count": brief.discretionary_rule_count,
                "content": rendered,
            }))
        })(),
        "juris_exposure" => (|| {
            let checked = load_checked(&args)?;
            let mut bounds = BTreeMap::new();
            if let Some(obj) = args.get("bounds").and_then(JsonValue::as_object) {
                for (k, v) in obj {
                    if let Some(s) = v.as_str() {
                        bounds.insert(k.clone(), s.to_string());
                    }
                }
            }
            let opts = ExposureOptions {
                target_filter: args
                    .get("rule")
                    .and_then(JsonValue::as_str)
                    .map(ToString::to_string),
                bounds,
            };
            let report = analyze_exposure(&checked, &opts);
            serde_json::to_value(&report).map_err(|e| format!("serialization error: {e}"))
        })(),
        "juris_cascade" => (|| {
            let checked = load_checked(&args)?;
            let vacated: Vec<String> = args
                .get("vacate")
                .and_then(JsonValue::as_array)
                .ok_or_else(|| {
                    "missing `vacate` array of vacated authority/power names".to_string()
                })?
                .iter()
                .filter_map(|v| v.as_str().map(ToString::to_string))
                .collect();
            if vacated.is_empty() {
                return Err("`vacate` must include at least one target".to_string());
            }
            let report = analyze_delegation_cascade(&checked, &vacated);
            serde_json::to_value(&report).map_err(|e| format!("serialization error: {e}"))
        })(),
        "juris_sync" => (|| {
            let checked = load_checked(&args)?;
            let corpus = if let Some(cp) = args.get("corpus_path").and_then(JsonValue::as_str) {
                parse_xml_file(Path::new(cp), &[]).map_err(|e| e.to_string())?
            } else if let Some(xml) = args.get("corpus_xml").and_then(JsonValue::as_str) {
                parse_xml_str(xml, "corpus.xml", &[]).map_err(|e| e.to_string())?
            } else {
                return Err("either `corpus_path` or `corpus_xml` must be provided".to_string());
            };
            let bill_opt = if let Some(bp) = args.get("bill_path").and_then(JsonValue::as_str) {
                Some(parse_xml_file(Path::new(bp), &[]).map_err(|e| e.to_string())?)
            } else if let Some(bxml) = args.get("bill_xml").and_then(JsonValue::as_str) {
                Some(parse_xml_str(bxml, "bill.xml", &[]).map_err(|e| e.to_string())?)
            } else {
                None
            };
            let report = bill_opt.as_ref().map_or_else(
                || sync_program_with_corpus(&checked, &corpus),
                |bill| {
                    sync_program_with_bill(
                        &checked,
                        &corpus,
                        bill,
                        &ActCrosswalk::builtin_federal(),
                    )
                },
            );
            serde_json::to_value(&report).map_err(|e| format!("serialization error: {e}"))
        })(),
        "juris_attest" => (|| {
            let checked = load_checked(&args)?;
            let fmt_str = args
                .get("format")
                .and_then(JsonValue::as_str)
                .unwrap_or("markdown");
            let fmt = AttestFormat::parse(fmt_str).ok_or_else(|| {
                format!("unsupported attest format `{fmt_str}` (expected markdown, html, or tests)")
            })?;
            let mut opts = AttestOptions::default();
            if let Some(r) = args.get("rule").and_then(JsonValue::as_str) {
                opts.rule_filter = Some(r.to_string());
            }
            if let Some(md) = args.get("max_domain").and_then(JsonValue::as_str) {
                opts.max_domain = ExactDecimal::parse(
                    &md.trim().trim_start_matches('$').replace([',', '_'], ""),
                )?;
            }
            if let Some(ms) = args.get("max_scenarios").and_then(JsonValue::as_u64) {
                opts.max_scenarios_per_rule = usize::try_from(ms).unwrap_or(24);
            }
            let report = attest_program(&checked, &opts);
            let rendered = report.render(fmt);
            let mut payload =
                serde_json::to_value(&report).map_err(|e| format!("serialization error: {e}"))?;
            if let Some(obj) = payload.as_object_mut() {
                obj.insert("rendered".to_string(), json!(rendered));
            }
            Ok(payload)
        })(),
        "juris_intake" => (|| {
            let checked = load_checked(&args)?;
            let rule = args
                .get("rule")
                .and_then(JsonValue::as_str)
                .ok_or("missing `rule`")?;
            let inputs = args
                .get("inputs")
                .and_then(JsonValue::as_object)
                .cloned()
                .unwrap_or_default();
            let mut opts = EvalOptions::default();
            if let Some(ed) = args.get("event_date").and_then(JsonValue::as_str) {
                opts.event_date = parse_iso_date(ed)?;
            }
            if let Some(ao) = args.get("as_of").and_then(JsonValue::as_str) {
                opts.as_of = parse_iso_date(ao)?;
            }
            opts.court = args
                .get("court")
                .and_then(JsonValue::as_str)
                .map(ToString::to_string);
            let res = next_questions(&checked, rule, &inputs, opts).map_err(|e| e.to_string())?;
            serde_json::to_value(&res).map_err(|e| format!("serialization error: {e}"))
        })(),
        other => return Err((-32602, format!("Unknown tool: {other}"))),
    };

    match outcome {
        Ok(payload) => {
            let text = serde_json::to_string_pretty(&payload)
                .map_err(|e| (-32603, format!("JSON serialization error: {e}")))?;
            Ok(json!({
                "content": [{
                    "type": "text",
                    "text": text
                }],
                "isError": false
            }))
        }
        Err(msg) => Ok(json!({
            "content": [{
                "type": "text",
                "text": msg
            }],
            "isError": true
        })),
    }
}

fn json_to_oracle_value(v: &JsonValue) -> Result<Value, String> {
    if let Some(b) = v.as_bool() {
        Ok(Value::Bool(b))
    } else if let Some(i) = v.as_i64() {
        Ok(Value::Int(i128::from(i)))
    } else if let Some(f) = v.as_f64() {
        Ok(Value::Decimal(ExactDecimal::parse(&format!("{f:.6}"))?))
    } else if let Some(s) = v.as_str() {
        let t = s.trim();
        if t.contains('$') {
            Ok(Value::Money {
                currency: "USD".to_string(),
                amount: ExactDecimal::parse(&t.replace(['$', ','], ""))?,
            })
        } else if let Some(p) = t.strip_suffix('%') {
            Ok(Value::Percent(ExactDecimal::parse_percent(p)?))
        } else if t == "true" {
            Ok(Value::Bool(true))
        } else if t == "false" {
            Ok(Value::Bool(false))
        } else {
            Ok(Value::String(t.to_string()))
        }
    } else {
        Err(format!("unsupported oracle JSON value: {v}"))
    }
}

fn load_mcp_xml_corpus(args: &JsonValue, sections: &[String]) -> Result<StatutoryCorpus, String> {
    if let Some(xml) = args.get("xml").and_then(JsonValue::as_str) {
        return parse_xml_str(xml, "inline.xml", sections).map_err(|e| e.to_string());
    }
    let paths = args
        .get("paths")
        .and_then(JsonValue::as_array)
        .ok_or("provide either `paths` (array of XML file paths) or `xml` (inline XML string)")?;
    if paths.is_empty() {
        return Err("`paths` array must not be empty".to_string());
    }
    let mut combined = StatutoryCorpus::new("", XmlSchemaKind::Uslm);
    for (idx, item) in paths.iter().enumerate() {
        let p = item
            .as_str()
            .ok_or("each entry in `paths` must be a string path")?;
        let parsed = parse_xml_file(Path::new(p), sections).map_err(|e| e.to_string())?;
        if idx == 0 {
            combined = parsed;
        } else {
            combined.merge(parsed);
        }
    }
    Ok(combined)
}

/// Convenience helper checking whether an evaluation value suspended for human adjudication.
pub const fn is_needs_adjudication(v: &EvalVal) -> bool {
    v.is_needs_adjudication()
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]
mod tests {
    use super::*;

    #[test]
    fn mcp_initialize_list_and_eval_discretionary_boundary() {
        let init = handle_request(&json!({"jsonrpc":"2.0","id":1,"method":"initialize"})).unwrap();
        assert_eq!(init["result"]["serverInfo"]["name"], "juris-mcp");

        let list = handle_request(&json!({"jsonrpc":"2.0","id":2,"method":"tools/list"})).unwrap();
        assert_eq!(list["result"]["tools"].as_array().unwrap().len(), 21);

        let compile_resp = handle_request(&json!({
            "jsonrpc": "2.0",
            "id": 98,
            "method": "tools/call",
            "params": {
                "name": "juris_compile",
                "arguments": {
                    "source": "pure rule double(x: Int) -> Int { x * 2 }",
                    "target": "python"
                }
            }
        }))
        .unwrap();
        assert_eq!(compile_resp["result"]["isError"], false);

        let report_resp = handle_request(&json!({
            "jsonrpc": "2.0",
            "id": 99,
            "method": "tools/call",
            "params": {
                "name": "juris_report",
                "arguments": {
                    "source": "pure rule double(x: Int) -> Int { x * 2 }",
                    "format": "markdown"
                }
            }
        }))
        .unwrap();
        assert_eq!(report_resp["result"]["isError"], false);

        let src = r#"
rule check_expense(amount: Money<USD>) -> Money<USD> ! Discretionary<TaxCourt> {
    let ok = discretionary("IRC §162(a)") adjudicator TaxCourt returns Bool {
        safe_harbor "De Minimis" when amount <= $2_500.00 => true;
        ask("Is this ordinary and necessary?")
    };
    if ok { amount } else { $0.00 }
}
"#;
        // Under safe harbor -> pure!
        let call_pure = handle_request(&json!({
            "jsonrpc": "2.0",
            "id": 3,
            "method": "tools/call",
            "params": {
                "name": "juris_eval",
                "arguments": {
                    "source": src,
                    "rule": "check_expense",
                    "inputs": { "amount": "$500.00" }
                }
            }
        }))
        .unwrap();
        assert_eq!(call_pure["result"]["isError"], false);
        let text = call_pure["result"]["content"][0]["text"].as_str().unwrap();
        assert!(text.contains("De Minimis"));
        assert!(text.contains("\"used_discretion\": false"));

        // Above safe harbor without oracle -> NeedsAdjudication!
        let call_disc = handle_request(&json!({
            "jsonrpc": "2.0",
            "id": 4,
            "method": "tools/call",
            "params": {
                "name": "juris_eval",
                "arguments": {
                    "source": src,
                    "rule": "check_expense",
                    "inputs": { "amount": "$15000.00" }
                }
            }
        }))
        .unwrap();
        let text2 = call_disc["result"]["content"][0]["text"].as_str().unwrap();
        assert!(text2.contains("NeedsAdjudication"));
        assert!(text2.contains("TaxCourt"));

        // Test `juris_graph` and `juris_diff` MCP tools
        let graph_resp = handle_request(&json!({
            "jsonrpc": "2.0",
            "id": 5,
            "method": "tools/call",
            "params": {
                "name": "juris_graph",
                "arguments": { "source": src, "format": "mermaid" }
            }
        }))
        .unwrap();
        assert_eq!(graph_resp["result"]["isError"], false);
        assert!(
            graph_resp["result"]["content"][0]["text"]
                .as_str()
                .unwrap()
                .contains("flowchart TD")
        );

        let diff_resp = handle_request(&json!({
            "jsonrpc": "2.0",
            "id": 6,
            "method": "tools/call",
            "params": {
                "name": "juris_diff",
                "arguments": {
                    "before_source": "pure rule fee(x: Money<USD>) -> Money<USD> { x * 5% }",
                    "after_source": "pure rule fee(x: Money<USD>) -> Money<USD> { x * 10% }"
                }
            }
        }))
        .unwrap();
        assert_eq!(diff_resp["result"]["isError"], false);
        let diff_text = diff_resp["result"]["content"][0]["text"].as_str().unwrap();
        assert!(diff_text.contains("StrictlyNonDecreasing"));

        // Test `juris_optimize` MCP tool (both declarative and ad-hoc rule mode)
        let opt_src = r#"
pure rule fee(x: Money<USD>) -> Money<USD> {
    if x <= $1_000.00 { x * 10% } else { $100.00 + (x - $1_000.00) * 20% }
}
optimize "Max fee up to $2k" {
    maximize forall x: Money<USD> in $0.00..=$2_000.00 { fee(x) }
}
"#;
        let opt_decl = handle_request(&json!({
            "jsonrpc": "2.0",
            "id": 7,
            "method": "tools/call",
            "params": {
                "name": "juris_optimize",
                "arguments": { "source": opt_src }
            }
        }))
        .unwrap();
        assert_eq!(opt_decl["result"]["isError"], false);
        let opt_text = opt_decl["result"]["content"][0]["text"].as_str().unwrap();
        assert!(opt_text.contains("\"optimal_value\": \"300\""));

        let opt_rule = handle_request(&json!({
            "jsonrpc": "2.0",
            "id": 8,
            "method": "tools/call",
            "params": {
                "name": "juris_optimize",
                "arguments": {
                    "source": opt_src,
                    "rule": "fee",
                    "objective": "maximize",
                    "bounds": { "x": "$0.00..=$1_500.00" }
                }
            }
        }))
        .unwrap();
        assert_eq!(opt_rule["result"]["isError"], false);
        let opt_rule_text = opt_rule["result"]["content"][0]["text"].as_str().unwrap();
        assert!(opt_rule_text.contains("\"optimal_value\": \"200\""));

        // Test `juris_ingest`, `juris_lint`, and `juris_explain` MCP tools
        let sample_xml = r#"<?xml version="1.0"?><uscDoc xmlns="http://xml.house.gov/schemas/uslm/1.0"><main><title identifier="/us/usc/t98"><section identifier="/us/usc/t98/s1"><num value="1">§ 1.</num><heading>Demo</heading><content>Active text.</content></section></title></main></uscDoc>"#;
        let ing_resp = handle_request(&json!({
            "jsonrpc": "2.0",
            "id": 9,
            "method": "tools/call",
            "params": {
                "name": "juris_ingest",
                "arguments": { "xml": sample_xml, "domain": "Demo" }
            }
        }))
        .unwrap();
        assert_eq!(ing_resp["result"]["isError"], false);
        assert!(
            ing_resp["result"]["content"][0]["text"]
                .as_str()
                .unwrap()
                .contains("§ 1 — Demo")
        );

        let lint_resp = handle_request(&json!({
            "jsonrpc": "2.0",
            "id": 10,
            "method": "tools/call",
            "params": {
                "name": "juris_lint",
                "arguments": { "xml": sample_xml, "verify_lean": true }
            }
        }))
        .unwrap();
        assert_eq!(lint_resp["result"]["isError"], false);
        let lint_text = lint_resp["result"]["content"][0]["text"].as_str().unwrap();
        assert!(lint_text.contains("\"findings\": []"));

        let exp_resp = handle_request(&json!({
            "jsonrpc": "2.0",
            "id": 11,
            "method": "tools/call",
            "params": {
                "name": "juris_explain",
                "arguments": {
                    "source": "pure rule ok(x: Int) -> Bool { x >= 20 }",
                    "rule": "ok",
                    "inputs": { "x": 15 }
                }
            }
        }))
        .unwrap();
        assert_eq!(exp_resp["result"]["isError"], false);
        let exp_text = exp_resp["result"]["content"][0]["text"].as_str().unwrap();
        assert!(exp_text.contains("\"scope\": \"x\""));
        assert!(exp_text.contains("How to Challenge or Change This Outcome"));

        // Test `juris_hunt` MCP tool
        let hunt_resp = handle_request(&json!({
            "jsonrpc": "2.0",
            "id": 12,
            "method": "tools/call",
            "params": {
                "name": "juris_hunt",
                "arguments": {
                    "source": "pure rule cliff(x: Money<USD>) -> Money<USD> { if x <= $10_000.00 { $2_000.00 } else { $0.00 } }",
                    "max_domain": "50000"
                }
            }
        }))
        .unwrap();
        assert_eq!(hunt_resp["result"]["isError"], false);
        let hunt_text = hunt_resp["result"]["content"][0]["text"].as_str().unwrap();
        assert!(hunt_text.contains("H005"));
        assert!(hunt_text.contains("H007"));
    }
}
