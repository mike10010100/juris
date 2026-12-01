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
#![allow(clippy::missing_errors_doc, clippy::too_many_lines)]

//! Command-line interface for the `juris` formally verified legal programming language.

use clap::{Parser, Subcommand};
use juris_core::date::{default_today, parse_iso_date};
use juris_core::decimal::ExactDecimal;
use juris_core::{CheckedProgram, audit_program, check_program};
use juris_eval::{
    EvalOptions, OracleMap, TimelineEvent, Value, eval_rule_from_json, run_tests, simulate_deontic,
};
use juris_lean::export_lean4;
use juris_smt::{abduce_rule, verify_program};
use juris_syntax::parse_source;
use std::collections::BTreeMap;
use std::path::PathBuf;
use std::process::ExitCode;

#[derive(Parser)]
#[command(
    name = "juris",
    version,
    about = "Formally verified legal programming language (defeasible rules, discretionary boundaries, evidentiary types, deontic state machines, bitemporal versioning, SMT verification, Lean 4 export, MCP server)"
)]
struct Cli {
    #[command(subcommand)]
    command: Commands,
}

#[derive(Subcommand)]
enum Commands {
    /// Parse and check types, evidentiary standards, discretionary effects, and authority supremacy
    Check {
        file: PathBuf,
        #[arg(long)]
        json: bool,
    },
    /// Run a cargo-geiger-style legal transparency & discretionary-surface audit
    Audit {
        file: PathBuf,
        #[arg(long)]
        json: bool,
    },
    /// Evaluate a legal rule under Kleene 3-valued logic, bitemporal dates, and optional oracles
    Eval {
        file: PathBuf,
        #[arg(long)]
        rule: String,
        /// JSON object of inputs or @path/to/inputs.json
        #[arg(long, default_value = "{}")]
        inputs: String,
        /// Event date YYYY-MM-DD (valid time)
        #[arg(long)]
        event_date: Option<String>,
        /// Governing law snapshot date YYYY-MM-DD (enactment/knowledge time)
        #[arg(long)]
        as_of: Option<String>,
        /// Supply a judicial/agency oracle ruling as "citation=value" (repeatable)
        #[arg(long = "oracle")]
        oracles: Vec<String>,
        /// Print full citation & reasoning trace
        #[arg(long)]
        explain: bool,
        #[arg(long)]
        json: bool,
    },
    /// Formally verify invariants, contradictions, retroactivity, and deontic consistency via SMT
    Verify {
        file: PathBuf,
        /// Print generated SMT-LIB2 scripts for each forall property
        #[arg(long)]
        dump_smt: bool,
        #[arg(long)]
        json: bool,
    },
    /// Abductive what-if solver: find assignments to Unknown facts that achieve a target outcome
    Abduce {
        file: PathBuf,
        #[arg(long)]
        rule: String,
        #[arg(long)]
        target: String,
        #[arg(long, default_value = "{}")]
        inputs: String,
        #[arg(long)]
        json: bool,
    },
    /// Simulate an event-driven deontic contract over a dated event timeline
    Simulate {
        file: PathBuf,
        #[arg(long)]
        contract: String,
        /// JSON array of events or @path/to/events.json
        #[arg(long)]
        events: String,
        /// JSON object of contract parameters or @path/to/params.json
        #[arg(long, default_value = "{}")]
        params: String,
        /// Horizon date YYYY-MM-DD through which to expire deadlines
        #[arg(long)]
        horizon: String,
        #[arg(long)]
        json: bool,
    },
    /// Run all in-file `test "..." { ... }` blocks
    Test {
        file: PathBuf,
        #[arg(long)]
        json: bool,
    },
    /// Export checked statute to Lean 4
    Export {
        file: PathBuf,
        #[arg(long, default_value = "lean4")]
        target: String,
        #[arg(short, long)]
        output: Option<PathBuf>,
    },
    /// Start the AI-native MCP server over stdio (JSON-RPC 2.0)
    Mcp,
}

fn load_program(file: &PathBuf) -> Result<(String, CheckedProgram), String> {
    let fname = file.to_string_lossy().to_string();
    let source =
        std::fs::read_to_string(file).map_err(|e| format!("failed to read `{fname}`: {e}"))?;
    let parsed = parse_source(&source, &fname).map_err(|e| e.render(&source))?;
    let checked = check_program(&parsed).map_err(|errs| {
        errs.iter()
            .map(|e| e.render(&source))
            .collect::<Vec<_>>()
            .join("\n")
    })?;
    Ok((source, checked))
}

fn load_json_arg(raw: &str) -> Result<serde_json::Value, String> {
    let content = if let Some(path) = raw.strip_prefix('@') {
        std::fs::read_to_string(path).map_err(|e| format!("failed to read `{path}`: {e}"))?
    } else {
        raw.to_string()
    };
    serde_json::from_str(&content).map_err(|e| format!("invalid JSON argument: {e}"))
}

fn parse_oracle_kv(raw: &str) -> Result<(String, Value), String> {
    let (k, v) = raw
        .split_once('=')
        .ok_or_else(|| format!("--oracle expects `citation=value`, got `{raw}`"))?;
    let t = v.trim();
    let val = if t == "true" {
        Value::Bool(true)
    } else if t == "false" {
        Value::Bool(false)
    } else if t.contains('$') {
        Value::Money {
            currency: "USD".to_string(),
            amount: ExactDecimal::parse(&t.replace(['$', ','], ""))?,
        }
    } else if let Some(p) = t.strip_suffix('%') {
        Value::Percent(ExactDecimal::parse_percent(p)?)
    } else if let Ok(i) = t.parse::<i128>() {
        Value::Int(i)
    } else if let Ok(d) = ExactDecimal::parse(t) {
        Value::Decimal(d)
    } else {
        Value::String(t.to_string())
    };
    Ok((k.trim().to_string(), val))
}

fn main() -> ExitCode {
    let cli = Cli::parse();
    match run(cli) {
        Ok(code) => code,
        Err(msg) => {
            eprintln!("{msg}");
            ExitCode::from(1)
        }
    }
}

fn to_pretty_json<T: serde::Serialize>(val: &T) -> Result<String, String> {
    serde_json::to_string_pretty(val).map_err(|e| format!("JSON serialization error: {e}"))
}

fn run(cli: Cli) -> Result<ExitCode, String> {
    match cli.command {
        Commands::Check { file, json } => {
            let (_, checked) = load_program(&file)?;
            if json {
                let text = to_pretty_json(&serde_json::json!({
                    "ok": true,
                    "source": checked.source_name,
                    "is_literate": checked.is_literate,
                    "rules": checked.rules.len(),
                    "deontics": checked.deontics.len(),
                    "verifies": checked.verifies.len(),
                    "tests": checked.tests.len()
                }))?;
                println!("{text}");
            } else {
                println!(
                    "OK: `{}` checked cleanly ({} rules, {} deontics, {} verify properties, {} tests)",
                    checked.source_name,
                    checked.rules.len(),
                    checked.deontics.len(),
                    checked.verifies.len(),
                    checked.tests.len()
                );
            }
            Ok(ExitCode::SUCCESS)
        }

        Commands::Audit { file, json } => {
            let (_, checked) = load_program(&file)?;
            let report = audit_program(&checked);
            if json {
                println!("{}", to_pretty_json(&report)?);
            } else {
                print!("{}", report.render_pretty());
            }
            Ok(ExitCode::SUCCESS)
        }

        Commands::Eval {
            file,
            rule,
            inputs,
            event_date,
            as_of,
            oracles,
            explain,
            json,
        } => {
            let (_, checked) = load_program(&file)?;
            let input_val = load_json_arg(&inputs)?;
            let input_map = input_val
                .as_object()
                .ok_or("--inputs must be a JSON object")?;

            let mut opts = EvalOptions::default();
            if let Some(ed) = event_date {
                opts.event_date = parse_iso_date(&ed)?;
            }
            if let Some(ao) = as_of {
                opts.as_of = parse_iso_date(&ao)?;
            }
            let mut omap = OracleMap::new();
            for kv in oracles {
                let (cite, val) = parse_oracle_kv(&kv)?;
                omap.insert(cite, val, Some("CLI --oracle flag".to_string()));
            }
            opts.oracles = omap;

            let output =
                eval_rule_from_json(&checked, &rule, input_map, opts).map_err(|e| e.to_string())?;

            if json {
                println!("{}", to_pretty_json(&output)?);
            } else {
                println!("Result: {}", output.result);
                if explain {
                    println!();
                    print!("{}", output.trace.render_pretty());
                }
            }
            Ok(ExitCode::SUCCESS)
        }

        Commands::Verify {
            file,
            dump_smt,
            json,
        } => {
            let (_, checked) = load_program(&file)?;
            let report = verify_program(&checked);
            if json {
                println!("{}", to_pretty_json(&report)?);
            } else {
                print!("{}", report.render_pretty());
                if dump_smt {
                    for r in &report.results {
                        if let Some(smt) = &r.smt2_script {
                            println!("\n--- SMT-LIB2 for \"{}\" ---\n{smt}", r.name);
                        }
                    }
                }
            }
            Ok(if report.all_passed() {
                ExitCode::SUCCESS
            } else {
                ExitCode::from(2)
            })
        }

        Commands::Abduce {
            file,
            rule,
            target,
            inputs,
            json,
        } => {
            let (_, checked) = load_program(&file)?;
            let input_val = load_json_arg(&inputs)?;
            let input_map = input_val
                .as_object()
                .ok_or("--inputs must be a JSON object")?;
            let res = abduce_rule(&checked, &rule, input_map, &target)?;
            if json {
                println!("{}", to_pretty_json(&res)?);
            } else {
                print!("{}", res.render_pretty());
            }
            Ok(if res.satisfiable {
                ExitCode::SUCCESS
            } else {
                ExitCode::from(2)
            })
        }

        Commands::Simulate {
            file,
            contract,
            events,
            params,
            horizon,
            json,
        } => {
            let (_, checked) = load_program(&file)?;
            let horizon_date = parse_iso_date(&horizon)?;
            let params_json = load_json_arg(&params)?;
            let params_obj = params_json
                .as_object()
                .ok_or("--params must be a JSON object")?;

            let mut param_map = BTreeMap::new();
            if let Some(d) = checked.find_deontic(&contract) {
                for (pname, pty) in &d.param_types {
                    if let Some(jv) = params_obj.get(pname) {
                        param_map.insert(
                            pname.clone(),
                            Value::from_json_with_program(&checked, jv, pty, pname)?,
                        );
                    }
                }
            }

            let events_json = load_json_arg(&events)?;
            let raw_events = events_json
                .as_array()
                .ok_or("--events must be a JSON array")?;
            let mut timeline = Vec::new();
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
                        Some(ExactDecimal::parse(&s.trim().replace(['$', ','], ""))?)
                    } else if let Some(n) = a.as_f64() {
                        Some(ExactDecimal::parse(&format!("{n:.6}"))?)
                    } else {
                        None
                    }
                } else {
                    None
                };
                timeline.push(TimelineEvent {
                    date: parse_iso_date(d_s)?,
                    actor,
                    action,
                    amount,
                });
            }

            let opts = EvalOptions {
                event_date: horizon_date,
                as_of: default_today().max(horizon_date),
                ..Default::default()
            };
            let sim = simulate_deontic(
                &checked,
                &contract,
                param_map,
                timeline,
                horizon_date,
                &opts,
            )
            .map_err(|e| e.to_string())?;
            if json {
                println!("{}", to_pretty_json(&sim)?);
            } else {
                print!("{}", sim.render_pretty());
            }
            Ok(ExitCode::SUCCESS)
        }

        Commands::Test { file, json } => {
            let (_, checked) = load_program(&file)?;
            let reports = run_tests(&checked);
            let passed = reports.iter().filter(|r| r.passed).count();
            let total = reports.len();
            if json {
                println!("{}", to_pretty_json(&reports)?);
            } else {
                println!(
                    "=== JURIS TESTS: {} ({passed}/{total} passed) ===",
                    checked.source_name
                );
                for r in &reports {
                    if r.passed {
                        println!("  [PASS] {}", r.name);
                    } else {
                        println!("  [FAIL] {}: {}", r.name, r.error.as_deref().unwrap_or(""));
                    }
                }
            }
            Ok(if passed == total {
                ExitCode::SUCCESS
            } else {
                ExitCode::from(1)
            })
        }

        Commands::Export {
            file,
            target,
            output,
        } => {
            let (_, checked) = load_program(&file)?;
            if target != "lean4" {
                return Err(format!(
                    "unsupported export target `{target}` (currently supported: lean4)"
                ));
            }
            let lean = export_lean4(&checked);
            if let Some(out_path) = output {
                std::fs::write(&out_path, &lean)
                    .map_err(|e| format!("failed to write `{}`: {e}", out_path.display()))?;
                println!("Exported Lean 4 formalization to {}", out_path.display());
            } else {
                print!("{lean}");
            }
            Ok(ExitCode::SUCCESS)
        }

        Commands::Mcp => {
            juris_mcp::run_stdio_server().map_err(|e| format!("MCP server I/O error: {e}"))?;
            Ok(ExitCode::SUCCESS)
        }
    }
}
