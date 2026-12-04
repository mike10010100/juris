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
use juris_core::{CheckedProgram, StatuteGraph, audit_program, load_and_check_path};
use juris_eval::{
    EvalOptions, OracleMap, TimelineEvent, Value, eval_rule_from_json, run_tests, simulate_deontic,
};
use juris_lean::{export_lean4, verify_lean4};
use juris_smt::{
    DiffOptions, OptimizeDirection, OptimizeOutcome, RuleOptimizeOptions, abduce_rule,
    diff_programs, optimize_program, optimize_rule, verify_program,
};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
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
    /// Export checked statute to Lean 4 (with synthesized zero-`sorry` tactic proofs)
    Export {
        file: PathBuf,
        #[arg(long, default_value = "lean4")]
        target: String,
        #[arg(short, long)]
        output: Option<PathBuf>,
        /// Kernel-check the exported Lean 4 module via `lean` (fails on any error or `sorry`)
        #[arg(long)]
        verify: bool,
    },
    /// Display the multi-file statutory dependency and authority-supremacy graph
    Graph {
        /// `.law`/`.law.md` file, `juris.toml` manifest, or package directory
        target: PathBuf,
        /// Output format: text, mermaid, or dot
        #[arg(long, default_value = "text")]
        format: String,
        #[arg(long)]
        json: bool,
    },
    /// Legislative bill impact analysis via Z3 across two statutes/packages or two bitemporal dates
    Diff {
        /// Baseline `.law`/`.law.md` file, `juris.toml` manifest, or package directory
        before: PathBuf,
        /// Optional proposed bill path/package (omit to diff `before` across bitemporal dates)
        after: Option<PathBuf>,
        /// Optional single rule name to focus semantic analysis on
        #[arg(long)]
        rule: Option<String>,
        /// Event date YYYY-MM-DD for the baseline snapshot
        #[arg(long)]
        before_event_date: Option<String>,
        /// Enactment snapshot date YYYY-MM-DD for the baseline
        #[arg(long)]
        before_as_of: Option<String>,
        /// Event date YYYY-MM-DD for the proposed snapshot
        #[arg(long)]
        after_event_date: Option<String>,
        /// Enactment snapshot date YYYY-MM-DD for the proposed bill
        #[arg(long)]
        after_as_of: Option<String>,
        /// Exit with non-zero status (2) if any formal `verify` invariant regresses
        #[arg(long)]
        fail_on_regression: bool,
        /// Print generated SMT-LIB2 equivalence scripts
        #[arg(long)]
        dump_smt: bool,
        #[arg(long)]
        json: bool,
    },
    /// Find exact worst-case statutory cliffs, penalties, or extrema via Z3 `MaxSMT`
    Optimize {
        file: PathBuf,
        /// Optional single rule name to optimize ad-hoc (omit to run all in-file `optimize` blocks)
        #[arg(long)]
        rule: Option<String>,
        /// Direction for ad-hoc `--rule` optimization: `maximize` or `minimize`
        #[arg(long, default_value = "maximize")]
        objective: String,
        /// Optional JSON object of partial fixed inputs (or @path/to/inputs.json) for `--rule`
        #[arg(long, default_value = "{}")]
        inputs: String,
        /// Domain bound `var=lo..=hi` or `var=lo..hi` for `--rule` (repeatable)
        #[arg(long = "bound")]
        bounds: Vec<String>,
        /// Event date YYYY-MM-DD (valid time) for bitemporal rule resolution
        #[arg(long)]
        event_date: Option<String>,
        /// Governing law snapshot date YYYY-MM-DD (enactment time) for bitemporal rule resolution
        #[arg(long)]
        as_of: Option<String>,
        /// Print generated SMT-LIB2 optimization scripts
        #[arg(long)]
        dump_smt: bool,
        #[arg(long)]
        json: bool,
    },
    /// Start the AI-native MCP server over stdio (JSON-RPC 2.0)
    Mcp,
}

fn load_program(file: &Path) -> Result<CheckedProgram, String> {
    load_and_check_path(file)
        .map(|ws| ws.program)
        .map_err(|e| e.render())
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

fn parse_optimize_direction(raw: &str) -> Result<OptimizeDirection, String> {
    match raw.trim().to_ascii_lowercase().as_str() {
        "maximize" | "max" => Ok(OptimizeDirection::Maximize),
        "minimize" | "min" => Ok(OptimizeDirection::Minimize),
        other => Err(format!(
            "--objective expects `maximize` or `minimize`, got `{other}`"
        )),
    }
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
            let checked = load_program(&file)?;
            if json {
                let text = to_pretty_json(&serde_json::json!({
                    "ok": true,
                    "source": checked.source_name,
                    "package": checked.package.as_ref().map(|p| &p.name),
                    "modules": checked.modules.len(),
                    "is_literate": checked.is_literate,
                    "rules": checked.rules.len(),
                    "deontics": checked.deontics.len(),
                    "verifies": checked.verifies.len(),
                    "optimizes": checked.optimizes.len(),
                    "tests": checked.tests.len()
                }))?;
                println!("{text}");
            } else {
                println!(
                    "OK: `{}` checked cleanly ({} module(s), {} rules, {} deontics, {} verify properties, {} optimize objectives, {} tests)",
                    checked.source_name,
                    checked.modules.len(),
                    checked.rules.len(),
                    checked.deontics.len(),
                    checked.verifies.len(),
                    checked.optimizes.len(),
                    checked.tests.len()
                );
            }
            Ok(ExitCode::SUCCESS)
        }

        Commands::Audit { file, json } => {
            let checked = load_program(&file)?;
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
            let checked = load_program(&file)?;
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
            let checked = load_program(&file)?;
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
            let checked = load_program(&file)?;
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
            let checked = load_program(&file)?;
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
            let checked = load_program(&file)?;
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
            verify,
        } => {
            let checked = load_program(&file)?;
            if target != "lean4" {
                return Err(format!(
                    "unsupported export target `{target}` (currently supported: lean4)"
                ));
            }
            let lean = export_lean4(&checked);
            if let Some(out_path) = &output {
                std::fs::write(out_path, &lean)
                    .map_err(|e| format!("failed to write `{}`: {e}", out_path.display()))?;
                println!("Exported Lean 4 formalization to {}", out_path.display());
            } else if !verify {
                print!("{lean}");
            }
            if verify {
                let report = verify_lean4(&lean);
                if report.verified {
                    println!(
                        "OK [LEAN 4 KERNEL VERIFIED]: 0 errors, 0 `sorry`s ({})",
                        report.lean_version.as_deref().unwrap_or("lean")
                    );
                    Ok(ExitCode::SUCCESS)
                } else {
                    eprintln!(
                        "FAILED [LEAN 4 VERIFICATION]: lean_available={}, sorry_count={}, errors={:?}",
                        report.lean_available, report.sorry_count, report.errors
                    );
                    Ok(ExitCode::from(2))
                }
            } else {
                Ok(ExitCode::SUCCESS)
            }
        }

        Commands::Graph {
            target,
            format,
            json,
        } => {
            let checked = load_program(&target)?;
            let graph = StatuteGraph::from_program(&checked);
            if json {
                println!("{}", to_pretty_json(&graph)?);
            } else {
                match format.as_str() {
                    "text" => print!("{}", graph.render_pretty()),
                    "mermaid" => print!("{}", graph.render_mermaid()),
                    "dot" => print!("{}", graph.render_dot()),
                    other => {
                        return Err(format!(
                            "unsupported graph format `{other}` (expected: text, mermaid, dot)"
                        ));
                    }
                }
            }
            Ok(ExitCode::SUCCESS)
        }

        Commands::Diff {
            before,
            after,
            rule,
            before_event_date,
            before_as_of,
            after_event_date,
            after_as_of,
            fail_on_regression,
            dump_smt,
            json,
        } => {
            let before_prog = load_program(&before)?;
            let after_prog = if let Some(after_path) = &after {
                load_program(after_path)?
            } else {
                if before_event_date.is_none()
                    && before_as_of.is_none()
                    && after_event_date.is_none()
                    && after_as_of.is_none()
                {
                    return Err(
                        "supply either a second `<after>` target or bitemporal date flags (--before-as-of / --after-as-of / --before-event-date / --after-event-date)".to_string(),
                    );
                }
                before_prog.clone()
            };

            let opts = DiffOptions {
                rule_filter: rule,
                before_event_date: before_event_date
                    .as_deref()
                    .map(parse_iso_date)
                    .transpose()?,
                before_as_of: before_as_of.as_deref().map(parse_iso_date).transpose()?,
                after_event_date: after_event_date
                    .as_deref()
                    .map(parse_iso_date)
                    .transpose()?,
                after_as_of: after_as_of.as_deref().map(parse_iso_date).transpose()?,
                include_smt: dump_smt,
            };

            let report = diff_programs(&before_prog, &after_prog, &opts);
            if json {
                println!("{}", to_pretty_json(&report)?);
            } else {
                print!("{}", report.render_pretty());
                if dump_smt {
                    for rd in &report.rule_diffs {
                        if let Some(smt) = &rd.smt2_script {
                            println!(
                                "\n--- SMT-LIB2 Equivalence Script for `{}` ---\n{smt}",
                                rd.rule_name
                            );
                        }
                    }
                }
            }
            Ok(
                if fail_on_regression && !report.has_no_verify_regressions() {
                    ExitCode::from(2)
                } else {
                    ExitCode::SUCCESS
                },
            )
        }

        Commands::Optimize {
            file,
            rule,
            objective,
            inputs,
            bounds,
            event_date,
            as_of,
            dump_smt,
            json,
        } => {
            let checked = load_program(&file)?;
            if let Some(rule_name) = rule {
                let direction = parse_optimize_direction(&objective)?;
                let input_val = load_json_arg(&inputs)?;
                let input_map = input_val
                    .as_object()
                    .ok_or("--inputs must be a JSON object")?
                    .clone();
                let mut bound_map = BTreeMap::new();
                for raw in bounds {
                    let (k, v) = raw.split_once('=').ok_or_else(|| {
                        format!("--bound expects `var=lo..=hi` or `var=lo..hi`, got `{raw}`")
                    })?;
                    bound_map.insert(k.trim().to_string(), v.trim().to_string());
                }
                let opts = RuleOptimizeOptions {
                    direction: Some(direction),
                    known_inputs: input_map,
                    bounds: bound_map,
                    event_date: event_date.as_deref().map(parse_iso_date).transpose()?,
                    as_of: as_of.as_deref().map(parse_iso_date).transpose()?,
                };
                let mut res = optimize_rule(&checked, &rule_name, &opts)?;
                if !dump_smt && json {
                    res.smt2_script = None;
                }
                if json {
                    println!("{}", to_pretty_json(&res)?);
                } else {
                    print!("{}", res.render_pretty());
                    if dump_smt && let Some(smt) = &res.smt2_script {
                        println!("\n--- SMT-LIB2 Optimization Script ---\n{smt}");
                    }
                }
                Ok(
                    if matches!(
                        res.outcome,
                        OptimizeOutcome::Optimal | OptimizeOutcome::SupremumOrInfimum
                    ) {
                        ExitCode::SUCCESS
                    } else {
                        ExitCode::from(2)
                    },
                )
            } else {
                let mut report = optimize_program(&checked);
                if !dump_smt && json {
                    for r in &mut report.results {
                        r.smt2_script = None;
                    }
                }
                if json {
                    println!("{}", to_pretty_json(&report)?);
                } else {
                    print!("{}", report.render_pretty());
                    if dump_smt {
                        for r in &report.results {
                            if let Some(smt) = &r.smt2_script {
                                println!(
                                    "\n--- SMT-LIB2 Optimization Script for \"{}\" ---\n{smt}",
                                    r.name
                                );
                            }
                        }
                    }
                }
                Ok(if report.all_solved() {
                    ExitCode::SUCCESS
                } else {
                    ExitCode::from(2)
                })
            }
        }

        Commands::Mcp => {
            juris_mcp::run_stdio_server().map_err(|e| format!("MCP server I/O error: {e}"))?;
            Ok(ExitCode::SUCCESS)
        }
    }
}
