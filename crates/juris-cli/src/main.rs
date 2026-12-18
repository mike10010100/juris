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

mod serve;

use clap::{Parser, Subcommand};
use juris_core::date::{default_today, parse_iso_date};
use juris_core::decimal::ExactDecimal;
use juris_core::{
    ActCrosswalk, BaselineKey, BatchLintReport, CheckedProgram, CodegenTarget, CodegenTestCase,
    GlobalStatusIndex, IngestOptions, LintReport, ReportFormat, StatuteGraph, StatutoryCorpus,
    WatchReport, XmlSchemaKind, analyze_delegation_cascade, annotate_docx_file, audit_program,
    baseline_finding_keys, bound_usc_title_keys, build_lawyer_report, build_usc_and_ecfr_index,
    compile_package, compile_program, corpus_to_law_md, discover_usc_title_files,
    lint_bill_against_corpus_full, lint_bill_against_corpus_with_crosswalk, lint_checked_program,
    lint_corpus, lint_corpus_structural_only, lint_corpus_with_global_index,
    lint_ecfr_against_usc_index, load_and_check_path, load_backrefs_from_index,
    load_corpus_from_index, load_ecfr_backrefs_from_index, parse_docx_file, parse_xml_file,
    parse_xml_str, referenced_usc_titles_with_crosswalk, render_lawyer_report,
    sync_program_with_bill, sync_program_with_corpus,
};
use juris_eval::{
    EvalOptions, OracleMap, TimelineEvent, Value, eval_rule_from_json, run_tests, simulate_deontic,
};
use juris_lean::{export_lean4, verify_lean4};
use juris_smt::{
    AttestFormat, AttestOptions, DiffOptions, ExposureOptions, HuntOptions, OptimizeDirection,
    OptimizeOutcome, RuleOptimizeOptions, abduce_rule, analyze_exposure, attest_program,
    diff_programs, explain_rule, hunt_program, optimize_program, optimize_rule, verify_program,
};
use std::collections::{BTreeMap, BTreeSet, VecDeque};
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
        /// Optional forum court (`SupremeCourt`, `CA2`, `CA9`, `SDNY`, etc.) for binding precedent resolution
        #[arg(long)]
        court: Option<String>,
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
    /// Ingest official legislative XML (OLRC USLM, Congress.gov Bill DTD, eCFR) into Literate Markdown (.law.md)
    Ingest {
        /// One or more official XML files
        #[arg(required = true)]
        files: Vec<PathBuf>,
        /// Filter to specific section URI or number (repeatable, e.g. `--section 423`)
        #[arg(long = "section")]
        sections: Vec<String>,
        /// Legal domain header for generated `.law.md`
        #[arg(long, default_value = "Statutory")]
        domain: String,
        /// Mark generated statute header as `non_derogable`
        #[arg(long)]
        non_derogable: bool,
        /// Output `.law.md` path (writes to stdout if omitted)
        #[arg(short, long)]
        output: Option<PathBuf>,
        /// Output structured corpus JSON instead of Literate Markdown
        #[arg(long)]
        json: bool,
    },
    /// Build a compact structural U.S. Code index (optionally with eCFR regulatory links) for sub-second bill linting
    Index {
        /// Directory of OLRC U.S. Code XML files (`usc01.xml`..`usc54.xml`)
        #[arg(long)]
        usc_dir: PathBuf,
        /// Optional directory of `GovInfo` eCFR XML files (`ECFR-title*.xml`) to index `<AUTH>` authority & CFR→U.S.C. links
        #[arg(long)]
        ecfr_dir: Option<PathBuf>,
        /// Output file path (default single JSON) or directory path (when `--sharded` is set)
        #[arg(short, long)]
        output: PathBuf,
        /// Emit per-title shard files (`t22.jidx.json`, ...), `backrefs.jidx.json`, optional `ecfr_backrefs.jidx.json`, and `manifest.json`
        #[arg(long)]
        sharded: bool,
        /// Print manifest JSON to stdout
        #[arg(long)]
        json: bool,
    },
    /// Automated Legislative & Regulatory CI: lint a batch of local or live `GovInfo` bills and emit static HTML/JSON/RSS feeds
    Watch {
        /// Pre-built sharded U.S. Code (and optional eCFR) structural index directory (`juris index --sharded`)
        #[arg(long)]
        index: PathBuf,
        /// Local directory of bill XML/DOCX files (offline/reproducible mode)
        #[arg(long)]
        bills_dir: Option<PathBuf>,
        /// Congress number to fetch live bills from `GovInfo` Bulk Data HTTPS JSON (e.g., `119`)
        #[arg(long)]
        congress: Option<u16>,
        /// Congressional session number (`1` or `2`) when using `--congress`
        #[arg(long, default_value_t = 2)]
        session: u8,
        /// Comma-separated bill types to fetch when using `--congress` (e.g., `hr,s`)
        #[arg(long, default_value = "hr,s")]
        bill_types: String,
        /// Maximum number of bills to analyze when using `--congress`
        #[arg(long, default_value_t = 40)]
        limit: usize,
        /// Optional custom JSON Act-name -> U.S. Code crosswalk merged with the built-in federal crosswalk
        #[arg(long)]
        crosswalk: Option<PathBuf>,
        /// Optional output directory for static `index.html`, `feed.json`, and `feed.xml` (RSS 2.0)
        #[arg(short, long)]
        output_dir: Option<PathBuf>,
        /// Public base URL embedded in `feed.xml` RSS links
        #[arg(long, default_value = "https://mike10010100.github.io/juris/")]
        site_url: String,
        /// Print structured `WatchReport` JSON to stdout
        #[arg(long)]
        json: bool,
    },
    /// Structurally lint official XML/DOCX corpora, pending bills against US Code XML/index, or `.law` programs
    Lint {
        /// Base XML/DOCX file(s) or a `.law`/`.law.md`/`juris.toml` target (omit when using `--usc-dir` or `--index`)
        files: Vec<PathBuf>,
        /// Optional directory of OLRC U.S. Code XML files (`usc01.xml`..`usc54.xml`) for full-code sweeps or lazy title loading
        #[arg(long)]
        usc_dir: Option<PathBuf>,
        /// Optional directory of `GovInfo` eCFR XML files (`ECFR-title*.xml`) to audit CFR `<AUTH>` & citations against `--usc-dir`
        #[arg(long)]
        ecfr_dir: Option<PathBuf>,
        /// Optional pre-built compact U.S. Code structural index file or sharded directory (`juris index`)
        #[arg(long)]
        index: Option<PathBuf>,
        /// Optional pending Congress.gov Bill XML or `.docx` draft to apply structurally against base corpus / `--usc-dir` / `--index`
        #[arg(long)]
        bill: Option<PathBuf>,
        /// Optional GovInfo/Congress.gov bill shorthand (e.g., `119-hr-9086-eh`) fetched over HTTPS
        #[arg(long)]
        congress: Option<String>,
        /// Optional HTTPS URL to a legislative XML bill fetched directly
        #[arg(long)]
        bill_url: Option<String>,
        /// Optional directory of pending Congress.gov Bill XML files to batch-lint against `--usc-dir`, `--index`, or base files
        #[arg(long)]
        bills_dir: Option<PathBuf>,
        /// Optional custom JSON Act-name -> U.S. Code crosswalk merged with the built-in federal crosswalk
        #[arg(long)]
        crosswalk: Option<PathBuf>,
        /// Enable two-pass cross-title citation checking across all U.S. Code titles in `--usc-dir`
        #[arg(long)]
        cross_title: bool,
        /// Optional section filter for streaming large USLM titles (repeatable)
        #[arg(long = "section")]
        sections: Vec<String>,
        /// Optional path to write a Markdown structural lint audit summary
        #[arg(long)]
        report_md: Option<PathBuf>,
        /// Optional output path to write a copy of an input `.docx` with native Word margin comments for every finding
        #[arg(long)]
        annotate_docx: Option<PathBuf>,
        /// Optional path to export a zero-`sorry` Lean 4.36 structural lint certificate
        #[arg(long)]
        export_lean: Option<PathBuf>,
        /// Kernel-verify the generated Lean 4.36 structural certificate via local `lean`
        #[arg(long)]
        verify_lean: bool,
        #[arg(long)]
        json: bool,
    },
    /// Generate a plain-language determination and Z3 counterfactual challenge report ("how to flip")
    Explain {
        file: PathBuf,
        #[arg(long)]
        rule: String,
        /// JSON object of inputs or @path/to/inputs.json
        #[arg(long, default_value = "{}")]
        inputs: String,
        /// Optional target outcome to synthesize challenge paths toward (auto-flips Bool outcomes)
        #[arg(long)]
        flip_to: Option<String>,
        /// Event date YYYY-MM-DD (valid time)
        #[arg(long)]
        event_date: Option<String>,
        /// Governing law snapshot date YYYY-MM-DD (enactment time)
        #[arg(long)]
        as_of: Option<String>,
        /// Supply a judicial/agency oracle ruling as "citation=value" (repeatable)
        #[arg(long = "oracle")]
        oracles: Vec<String>,
        /// Optional forum court (`SupremeCourt`, `CA2`, `CA9`, etc.) for binding precedent resolution
        #[arg(long)]
        court: Option<String>,
        #[arg(long)]
        json: bool,
    },
    /// Automatically hunt for dead clauses, vacuous guards, benefit cliffs, EMTR spikes, and splitting loopholes via Z3
    Hunt {
        /// `.law`/`.law.md` file, `juris.toml` manifest, or package directory
        file: PathBuf,
        /// Optional single rule name to focus hunting on
        #[arg(long)]
        rule: Option<String>,
        /// Upper numeric domain bound for unbounded parameters (e.g. `1000000` or `$500_000.00`)
        #[arg(long, default_value = "1000000")]
        max_domain: String,
        /// Minimum marginal drop/jump percentage threshold for cliff & EMTR spike alerts
        #[arg(long, default_value_t = 100.0)]
        emtr_threshold: f64,
        /// Minimum dollar/unit splitting arbitrage discrepancy to report
        #[arg(long, default_value = "1.00")]
        min_arbitrage: String,
        /// Skip dead-branch / vacuous-condition / shadowed-discretion checks (`H001`-`H004`)
        #[arg(long)]
        no_dead_code: bool,
        /// Skip benefit-cliff and EMTR-spike checks (`H005`-`H006`)
        #[arg(long)]
        no_cliffs: bool,
        /// Skip entity/income-splitting arbitrage checks (`H007`)
        #[arg(long)]
        no_arbitrage: bool,
        /// Event date YYYY-MM-DD (valid time) for bitemporal rule resolution
        #[arg(long)]
        event_date: Option<String>,
        /// Governing law snapshot date YYYY-MM-DD (enactment time) for bitemporal rule resolution
        #[arg(long)]
        as_of: Option<String>,
        /// Exit with non-zero status (2) if any findings are discovered
        #[arg(long)]
        fail_on_findings: bool,
        /// Print generated SMT-LIB2 scripts for each finding
        #[arg(long)]
        dump_smt: bool,
        #[arg(long)]
        json: bool,
    },
    /// Quantify statutory ambiguity across competing `interpretation` blocks via Z3 SAT & `MaxSMT`
    Exposure {
        /// `.law`/`.law.md` file, `juris.toml` manifest, or package directory
        file: PathBuf,
        /// Optional target rule name or statutory citation filter
        #[arg(long)]
        rule: Option<String>,
        /// Optional explicit parameter domain bound `var=lo..=hi` (repeatable)
        #[arg(long = "bound")]
        bounds: Vec<String>,
        /// Output structured JSON exposure report
        #[arg(long)]
        json: bool,
    },
    /// Trace transitive invalidation blast radius when statutory delegations, Hohfeldian powers, or holdings are vacated
    Cascade {
        /// `.law`/`.law.md` file, `juris.toml` manifest, or package directory
        file: PathBuf,
        /// Vacated statutory rule, deontic block, `Deontic::power`, or holding name (repeatable)
        #[arg(long = "vacate", required = true)]
        vacate: Vec<String>,
        /// Output structured JSON cascade report
        #[arg(long)]
        json: bool,
    },
    /// Check clause-bound `.law`/`.law.md` rules (`#[usc(...)]`/`#[cfr(...)]`) for statutory drift or pending-bill impact
    Sync {
        /// `.law`/`.law.md` file, `juris.toml` manifest, or package directory
        file: PathBuf,
        /// Official XML corpus file (USLM U.S. Code, eCFR, or Akoma Ntoso) to sync against
        #[arg(long)]
        corpus: Option<PathBuf>,
        /// Directory of OLRC U.S. Code XML files (`usc*.xml`) for lazy title loading
        #[arg(long)]
        usc_dir: Option<PathBuf>,
        /// Compact pre-built structural index file or sharded directory (`juris index`)
        #[arg(long)]
        index: Option<PathBuf>,
        /// Optional pending Congress.gov Bill XML to check for direct amendment impacts on bound clauses
        #[arg(long)]
        bill: Option<PathBuf>,
        /// Output structured JSON sync report
        #[arg(long)]
        json: bool,
    },
    /// Synthesize minimal Z3 boundary attestation scenarios (Markdown/HTML attorney checklist or `.law` tests)
    Attest {
        /// `.law`/`.law.md` file, `juris.toml` manifest, or package directory
        file: PathBuf,
        /// Optional single rule name to attest
        #[arg(long)]
        rule: Option<String>,
        /// Output format: `markdown` (default), `html`, or `tests` (exportable `.law` `test` blocks)
        #[arg(long, default_value = "markdown")]
        format: String,
        /// Upper numeric domain bound for unbounded parameters (e.g. `1000000`)
        #[arg(long, default_value = "1000000")]
        max_domain: String,
        /// Maximum deduplicated boundary scenarios per rule
        #[arg(long, default_value_t = 24)]
        max_scenarios: usize,
        /// Optional output file path (writes to stdout if omitted)
        #[arg(short, long)]
        output: Option<PathBuf>,
        /// Output structured JSON attestation report
        #[arg(long)]
        json: bool,
    },
    /// Compile verified `.law` / `.law.md` rules into production exact-decimal Python, TypeScript, or Rust
    Compile {
        /// `.law`/`.law.md` file, `juris.toml` manifest, or package directory
        file: PathBuf,
        /// Target language: `python`, `typescript`, or `rust`
        #[arg(long)]
        target: String,
        /// Output file path for single-file output (writes to stdout if omitted)
        #[arg(short, long)]
        output: Option<PathBuf>,
        /// Emit a complete importable SDK package directory (`pyproject.toml`, `package.json`, or `Cargo.toml`)
        #[arg(long)]
        package: Option<PathBuf>,
        /// Custom package name for `--package` (defaults to the output directory name)
        #[arg(long)]
        package_name: Option<String>,
        /// Skip bundling Z3-synthesized boundary regression tests in `--package` mode
        #[arg(long)]
        no_tests: bool,
        /// Output structured JSON metadata + source
        #[arg(long)]
        json: bool,
    },
    /// Serve a checked statute as a pure-Rust HTTP/1.1 Contestable Decision Engine (`/intake`, `/decide`, `/recourse`, `/schema`)
    Serve {
        /// `.law`/`.law.md` file, `juris.toml` manifest, or package directory
        file: PathBuf,
        /// Bind host and port (default `127.0.0.1:8080`)
        #[arg(long, default_value = "127.0.0.1:8080")]
        bind: String,
    },
    /// Generate a plain-English legal review packet and branch-by-branch decision tables for counsel
    Report {
        /// `.law`/`.law.md` file, `juris.toml` manifest, or package directory
        file: PathBuf,
        /// Output format: `markdown` (default) or `html`
        #[arg(long, default_value = "markdown")]
        format: String,
        /// Run Z3 formal `verify` checks and embed live verification outcomes into the brief
        #[arg(long)]
        with_z3: bool,
        /// Output file path (writes to stdout if omitted)
        #[arg(short, long)]
        output: Option<PathBuf>,
        /// Output structured JSON brief
        #[arg(long)]
        json: bool,
    },
    /// Format `.law` and `.law.md` files into canonical layout (preserving comments and Markdown prose)
    Fmt {
        /// `.law` / `.law.md` files or directories to format recursively
        #[arg(required = true)]
        files: Vec<PathBuf>,
        /// Check whether files are already canonically formatted (exit code 2 if any differ)
        #[arg(long)]
        check: bool,
        /// Print formatted output for a single file to stdout instead of writing in-place
        #[arg(long)]
        stdout: bool,
    },
    /// Start the Language Server Protocol (LSP) server over stdio for editor integration
    Lsp,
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
                    "holdings": checked.holdings.len(),
                    "deontics": checked.deontics.len(),
                    "verifies": checked.verifies.len(),
                    "optimizes": checked.optimizes.len(),
                    "tests": checked.tests.len()
                }))?;
                println!("{text}");
            } else {
                println!(
                    "OK: `{}` checked cleanly ({} module(s), {} rules, {} holdings, {} deontics, {} verify properties, {} optimize objectives, {} tests)",
                    checked.source_name,
                    checked.modules.len(),
                    checked.rules.len(),
                    checked.holdings.len(),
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
            court,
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
            opts.court = court;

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
                    if report.non_lean_properties.is_empty() {
                        println!(
                            "OK [LEAN 4 KERNEL VERIFIED]: 0 errors, 0 `sorry`s ({})",
                            report.lean_version.as_deref().unwrap_or("lean")
                        );
                    } else {
                        println!(
                            "OK [LEAN 4 KERNEL VERIFIED]: 0 errors, 0 `sorry`s ({}; {} non-Lean property/properties delegated to Z3/core: {})",
                            report.lean_version.as_deref().unwrap_or("lean"),
                            report.non_lean_properties.len(),
                            report.non_lean_properties.join("; ")
                        );
                    }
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

        Commands::Ingest {
            files,
            sections,
            domain,
            non_derogable,
            output,
            json,
        } => {
            let corpus = load_xml_corpus(&files, &sections)?;
            if json {
                println!("{}", to_pretty_json(&corpus)?);
            } else {
                let md = corpus_to_law_md(
                    &corpus,
                    &IngestOptions {
                        domain,
                        section_filter: sections,
                        max_heading_depth: 3,
                        non_derogable,
                    },
                );
                if let Some(out_path) = output {
                    std::fs::write(&out_path, &md)
                        .map_err(|e| format!("failed to write `{}`: {e}", out_path.display()))?;
                    println!(
                        "Ingested {} ({} section(s), {} provision(s)) -> {}",
                        corpus.title,
                        corpus.section_count(),
                        corpus.provisions.len(),
                        out_path.display()
                    );
                } else {
                    print!("{md}");
                }
            }
            Ok(ExitCode::SUCCESS)
        }

        Commands::Index {
            usc_dir,
            ecfr_dir,
            output,
            sharded,
            json,
        } => {
            let manifest =
                build_usc_and_ecfr_index(&usc_dir, ecfr_dir.as_deref(), &output, sharded)?;
            if json {
                println!("{}", to_pretty_json(&manifest)?);
            } else {
                println!(
                    "Indexed {} U.S. Code title(s) ({} provisions, {} explicit refs, {} eCFR regulatory links) into `{}` ({}).",
                    manifest.title_count,
                    manifest.total_provisions,
                    manifest.total_refs,
                    manifest.ecfr_edges_count,
                    output.display(),
                    if sharded {
                        "sharded directory"
                    } else {
                        "single JSON"
                    }
                );
            }
            Ok(ExitCode::SUCCESS)
        }

        Commands::Watch {
            index,
            bills_dir,
            congress,
            session,
            bill_types,
            limit,
            crosswalk,
            output_dir,
            site_url,
            json,
        } => {
            let cw = match &crosswalk {
                Some(cw_path) => ActCrosswalk::load_with_builtin(cw_path)?,
                None => ActCrosswalk::builtin_federal(),
            };
            let report = run_watch_sweep(
                &index,
                bills_dir.as_deref(),
                congress,
                session,
                &bill_types,
                limit,
                &cw,
            )?;
            if let Some(odir) = &output_dir {
                std::fs::create_dir_all(odir)
                    .map_err(|e| format!("failed to create `{}`: {e}", odir.display()))?;
                std::fs::write(odir.join("index.html"), report.render_html())
                    .map_err(|e| format!("failed to write `index.html`: {e}"))?;
                std::fs::write(odir.join("feed.json"), to_pretty_json(&report)?)
                    .map_err(|e| format!("failed to write `feed.json`: {e}"))?;
                std::fs::write(odir.join("feed.xml"), report.render_rss(&site_url))
                    .map_err(|e| format!("failed to write `feed.xml`: {e}"))?;
            }
            if json {
                println!("{}", to_pretty_json(&report)?);
            } else {
                println!(
                    "Juris Watch ({}) — {} bill(s) checked, {} with defects ({} error(s), {} warning(s)), {} amendment(s), {} downstream CFR impact(s).",
                    report.source,
                    report.bills_checked,
                    report.bills_with_findings,
                    report.total_errors,
                    report.total_warnings,
                    report.total_amendments,
                    report.total_cfr_impacts
                );
                for entry in report.entries.iter().filter(|e| !e.findings.is_empty()) {
                    println!(
                        "  - {} ({} error(s), {} CFR impact(s)): {}",
                        entry.bill_id,
                        entry.error_count,
                        entry.downstream_cfr_impacts.len(),
                        entry.title
                    );
                }
                if let Some(odir) = &output_dir {
                    println!(
                        "Wrote static dashboard and feeds to `{}` (`index.html`, `feed.json`, `feed.xml`).",
                        odir.display()
                    );
                }
            }
            Ok(ExitCode::SUCCESS)
        }

        Commands::Lint {
            files,
            usc_dir,
            ecfr_dir,
            index,
            bill,
            congress,
            bill_url,
            bills_dir,
            crosswalk,
            cross_title,
            sections,
            report_md,
            annotate_docx,
            export_lean,
            verify_lean,
            json,
        } => {
            let single_bill_sources = usize::from(bill.is_some())
                + usize::from(congress.is_some())
                + usize::from(bill_url.is_some());
            if single_bill_sources > 1 {
                return Err("specify at most one of --bill, --congress, or --bill-url".to_string());
            }
            if single_bill_sources > 0 && bills_dir.is_some() {
                return Err(
                    "cannot combine --bill/--congress/--bill-url with --bills-dir".to_string(),
                );
            }
            if files.is_empty() && usc_dir.is_none() && index.is_none() && ecfr_dir.is_none() {
                return Err(
                    "provide at least one input file, --usc-dir <DIR>, --ecfr-dir <DIR>, or --index <PATH>"
                        .to_string(),
                );
            }

            let cw = match &crosswalk {
                Some(cw_path) => ActCrosswalk::load_with_builtin(cw_path)?,
                None => ActCrosswalk::builtin_federal(),
            };

            // Batch modes: `--ecfr-dir` cross-layer audit, `--bills-dir` sweep, or full `--usc-dir` corpus sweep
            if ecfr_dir.is_some()
                || bills_dir.is_some()
                || (usc_dir.is_some() && single_bill_sources == 0 && files.is_empty())
            {
                if export_lean.is_some() || verify_lean {
                    return Err(
                        "--export-lean / --verify-lean apply to single-target `juris lint` runs, not directory batch sweeps"
                            .to_string(),
                    );
                }
                let batch = if let Some(edir) = &ecfr_dir {
                    run_ecfr_dir_sweep(edir, usc_dir.as_deref(), &sections)?
                } else if let Some(bdir) = &bills_dir {
                    run_bills_dir_sweep(
                        usc_dir.as_deref(),
                        index.as_deref(),
                        &files,
                        bdir,
                        &sections,
                        &cw,
                    )?
                } else if let Some(udir) = &usc_dir {
                    run_usc_dir_sweep(udir, &sections, cross_title)?
                } else {
                    return Err("invalid batch lint configuration".to_string());
                };
                if let Some(md_path) = &report_md {
                    std::fs::write(md_path, batch.render_markdown()).map_err(|e| {
                        format!(
                            "failed to write Markdown report `{}`: {e}",
                            md_path.display()
                        )
                    })?;
                }
                if json {
                    println!("{}", to_pretty_json(&batch)?);
                } else {
                    print!("{}", batch.render_text());
                }
                return Ok(if batch.is_clean() {
                    ExitCode::SUCCESS
                } else {
                    ExitCode::from(2)
                });
            }

            let fetched_bill: Option<StatutoryCorpus> = if let Some(bill_path) = &bill {
                Some(parse_legislative_file(bill_path, &[])?)
            } else if let Some(spec) = &congress {
                Some(fetch_congress_bill_xml(spec)?)
            } else if let Some(url) = &bill_url {
                Some(fetch_https_bill_xml(url)?)
            } else {
                None
            };

            // Single-report modes: `--index`, `--usc-dir` + bill, or explicit files
            let report = if let Some(idx_path) = &index {
                if let Some(bill_corpus) = &fetched_bill {
                    let wanted = referenced_usc_titles_with_crosswalk(bill_corpus, &cw);
                    let (_loaded, base) = load_corpus_from_index(idx_path, Some(&wanted))?;
                    let backrefs = load_backrefs_from_index(idx_path)?;
                    let ecfr_backrefs = load_ecfr_backrefs_from_index(idx_path)?;
                    let baseline = baseline_finding_keys(&lint_corpus_structural_only(&base));
                    lint_bill_against_corpus_full(
                        &base,
                        bill_corpus,
                        &baseline,
                        &cw,
                        if backrefs.is_empty() {
                            None
                        } else {
                            Some(&backrefs)
                        },
                        if ecfr_backrefs.is_empty() {
                            None
                        } else {
                            Some(&ecfr_backrefs)
                        },
                    )
                } else {
                    let (_loaded, base) = load_corpus_from_index(idx_path, None)?;
                    lint_corpus(&base)
                }
            } else if let (Some(udir), Some(bill_corpus)) = (&usc_dir, &fetched_bill) {
                let mut cache = UscTitleCache::from_dir(udir)?;
                let (_loaded, rep) =
                    lint_bill_with_usc_cache(&mut cache, bill_corpus, &sections, &cw)?;
                rep
            } else {
                let is_doc_or_xml = files.iter().all(|p| {
                    p.extension().is_some_and(|e| {
                        e.eq_ignore_ascii_case("xml") || e.eq_ignore_ascii_case("docx")
                    })
                });
                if is_doc_or_xml {
                    let base = load_xml_corpus(&files, &sections)?;
                    fetched_bill.as_ref().map_or_else(
                        || lint_corpus(&base),
                        |bill_corpus| {
                            let baseline =
                                baseline_finding_keys(&lint_corpus_structural_only(&base));
                            lint_bill_against_corpus_with_crosswalk(
                                &base,
                                bill_corpus,
                                &baseline,
                                &cw,
                            )
                        },
                    )
                } else {
                    if fetched_bill.is_some() {
                        return Err("--bill/--congress/--bill-url requires base XML/DOCX file(s), --usc-dir, or --index".to_string());
                    }
                    let checked = load_program(&files[0])?;
                    lint_checked_program(&checked)
                }
            };

            if let Some(md_path) = &report_md {
                std::fs::write(md_path, report.render_markdown()).map_err(|e| {
                    format!(
                        "failed to write Markdown report `{}`: {e}",
                        md_path.display()
                    )
                })?;
            }

            if let Some(docx_out) = &annotate_docx {
                let docx_src = bill
                    .as_deref()
                    .filter(|p| {
                        p.extension()
                            .is_some_and(|e| e.eq_ignore_ascii_case("docx"))
                    })
                    .or_else(|| {
                        files
                            .iter()
                            .find(|p| {
                                p.extension()
                                    .is_some_and(|e| e.eq_ignore_ascii_case("docx"))
                            })
                            .map(PathBuf::as_path)
                    })
                    .ok_or_else(|| {
                        "--annotate-docx requires an input `.docx` file (positional or via --bill)"
                            .to_string()
                    })?;
                annotate_docx_file(docx_src, docx_out, &report.findings)
                    .map_err(|e| format!("failed to annotate `{}`: {e}", docx_src.display()))?;
                if !json {
                    println!(
                        "Wrote Word margin-comment annotated draft ({} comment(s)) to {}",
                        report.findings.len(),
                        docx_out.display()
                    );
                }
            }

            let mut lean_verified_ok = true;
            let mut lean_report_val: Option<serde_json::Value> = None;
            if export_lean.is_some() || verify_lean {
                let lean_src = report.to_lean4_certificate(&report.title);
                if let Some(out_path) = &export_lean {
                    std::fs::write(out_path, &lean_src)
                        .map_err(|e| format!("failed to write `{}`: {e}", out_path.display()))?;
                    if !json {
                        println!(
                            "Exported Lean 4 structural lint certificate to {}",
                            out_path.display()
                        );
                    }
                }
                if verify_lean {
                    let lrep = verify_lean4(&lean_src);
                    lean_verified_ok = lrep.verified;
                    if json {
                        lean_report_val = Some(
                            serde_json::to_value(&lrep)
                                .map_err(|e| format!("JSON serialization error: {e}"))?,
                        );
                    } else if lrep.verified {
                        println!(
                            "OK [LEAN 4 STRUCTURAL CERTIFICATE VERIFIED]: 0 errors, 0 `sorry`s ({})",
                            lrep.lean_version.as_deref().unwrap_or("lean")
                        );
                    } else {
                        eprintln!(
                            "FAILED [LEAN 4 CERTIFICATE]: lean_available={}, sorry_count={}, errors={:?}",
                            lrep.lean_available, lrep.sorry_count, lrep.errors
                        );
                    }
                }
            }

            if json {
                let mut payload = serde_json::to_value(&report)
                    .map_err(|e| format!("JSON serialization error: {e}"))?;
                if let (Some(obj), Some(lr)) = (payload.as_object_mut(), lean_report_val) {
                    obj.insert("lean_verification".to_string(), lr);
                }
                println!("{}", to_pretty_json(&payload)?);
            } else {
                print!("{}", report.render_text());
            }

            Ok(if report.is_clean() && lean_verified_ok {
                ExitCode::SUCCESS
            } else {
                ExitCode::from(2)
            })
        }

        Commands::Explain {
            file,
            rule,
            inputs,
            flip_to,
            event_date,
            as_of,
            oracles,
            court,
            json,
        } => {
            let checked = load_program(&file)?;
            let input_val = load_json_arg(&inputs)?;
            let input_map = input_val
                .as_object()
                .ok_or("--inputs must be a JSON object")?
                .clone();

            let mut oracle_map = OracleMap::new();
            for raw in oracles {
                let (k, v) = parse_oracle_kv(&raw)?;
                oracle_map.insert(k, v, None);
            }
            let ev_date = event_date
                .as_deref()
                .map_or_else(|| Ok(default_today()), parse_iso_date)?;
            let as_of_date = as_of
                .as_deref()
                .map_or_else(|| Ok(default_today()), parse_iso_date)?;
            let opts = EvalOptions {
                event_date: ev_date,
                as_of: as_of_date,
                oracles: oracle_map,
                court,
            };

            let report = explain_rule(&checked, &rule, &input_map, opts, flip_to.as_deref())?;
            if json {
                println!("{}", to_pretty_json(&report)?);
            } else {
                print!("{}", report.render_plain_language());
            }
            Ok(ExitCode::SUCCESS)
        }

        Commands::Hunt {
            file,
            rule,
            max_domain,
            emtr_threshold,
            min_arbitrage,
            no_dead_code,
            no_cliffs,
            no_arbitrage,
            event_date,
            as_of,
            fail_on_findings,
            dump_smt,
            json,
        } => {
            let checked = load_program(&file)?;
            let max_dom = ExactDecimal::parse(
                &max_domain
                    .trim()
                    .trim_start_matches('$')
                    .replace([',', '_'], ""),
            )?;
            let min_arb = ExactDecimal::parse(
                &min_arbitrage
                    .trim()
                    .trim_start_matches('$')
                    .replace([',', '_'], ""),
            )?;
            let temporal_snapshot = match (event_date.as_deref(), as_of.as_deref()) {
                (Some(ed), Some(ao)) => Some((parse_iso_date(ed)?, parse_iso_date(ao)?)),
                (Some(ed), None) => {
                    let d = parse_iso_date(ed)?;
                    Some((d, d))
                }
                (None, Some(ao)) => {
                    let d = parse_iso_date(ao)?;
                    Some((d, d))
                }
                (None, None) => None,
            };
            let opts = HuntOptions {
                rule_filter: rule,
                max_domain: max_dom,
                emtr_threshold_pct: emtr_threshold,
                min_arbitrage_gain: min_arb,
                enable_dead_code: !no_dead_code,
                enable_cliffs: !no_cliffs,
                enable_arbitrage: !no_arbitrage,
                temporal_snapshot,
                include_smt: dump_smt,
            };
            let report = hunt_program(&checked, &opts);
            if json {
                println!("{}", to_pretty_json(&report)?);
            } else {
                print!("{}", report.render_pretty());
                if dump_smt {
                    for f in &report.findings {
                        if let Some(smt) = &f.smt2_script {
                            println!(
                                "\n--- SMT-LIB2: {} `{}` ({}) ---\n{}",
                                f.code, f.rule_name, f.target, smt
                            );
                        }
                    }
                }
            }
            Ok(if fail_on_findings && !report.is_clean() {
                ExitCode::from(2)
            } else {
                ExitCode::SUCCESS
            })
        }

        Commands::Compile {
            file,
            target,
            output,
            package,
            package_name,
            no_tests,
            json,
        } => {
            let cg_target = CodegenTarget::parse(&target).ok_or_else(|| {
                format!(
                    "unsupported compile target `{target}` (supported: python, typescript, rust)"
                )
            })?;
            let prog = load_program(&file)?;

            if let Some(pkg_dir) = package {
                let pkg_name = package_name.unwrap_or_else(|| {
                    pkg_dir
                        .file_name()
                        .and_then(|s| s.to_str())
                        .map_or_else(|| "juris_rules".to_string(), ToString::to_string)
                });
                let test_cases: Vec<CodegenTestCase> = if no_tests {
                    Vec::new()
                } else {
                    let att = attest_program(&prog, &AttestOptions::default());
                    att.rules
                        .into_iter()
                        .flat_map(|r| r.scenarios.into_iter())
                        .filter(|s| {
                            s.outcome_kind == "Resolved" || s.outcome_kind == "NeedsAdjudication"
                        })
                        .map(|s| CodegenTestCase {
                            name: s.covered_reasons.join("; "),
                            rule_name: s.rule_name,
                            inputs_json: s.inputs_json,
                            expected_value: if s.outcome_kind == "Resolved" {
                                Some(s.outcome_value)
                            } else {
                                None
                            },
                            expect_adjudication: s.outcome_kind == "NeedsAdjudication",
                        })
                        .collect()
                };
                let files = compile_package(&prog, cg_target, &pkg_name, &test_cases);
                let mut written = Vec::with_capacity(files.len());
                for f in &files {
                    let full_path = pkg_dir.join(&f.relative_path);
                    if let Some(parent) = full_path.parent() {
                        std::fs::create_dir_all(parent)
                            .map_err(|e| format!("failed to create `{}`: {e}", parent.display()))?;
                    }
                    std::fs::write(&full_path, &f.content)
                        .map_err(|e| format!("failed to write `{}`: {e}", full_path.display()))?;
                    written.push(f.relative_path.clone());
                }
                if json {
                    println!(
                        "{}",
                        to_pretty_json(&serde_json::json!({
                            "target": cg_target.as_str(),
                            "package_name": pkg_name,
                            "output_dir": pkg_dir.display().to_string(),
                            "test_cases_bundled": test_cases.len(),
                            "files": written,
                        }))?
                    );
                } else {
                    println!(
                        "Emitted {} SDK package `{pkg_name}` to `{}` ({} file(s), {} Z3 boundary test(s)).",
                        cg_target,
                        pkg_dir.display(),
                        written.len(),
                        test_cases.len()
                    );
                }
                return Ok(ExitCode::SUCCESS);
            }

            let artifact = compile_program(&prog, cg_target);
            if let Some(out_path) = output {
                std::fs::write(&out_path, &artifact.source)
                    .map_err(|e| format!("failed to write `{}`: {e}", out_path.display()))?;
                if json {
                    println!(
                        "{}",
                        serde_json::to_string_pretty(&artifact).map_err(|e| e.to_string())?
                    );
                } else {
                    println!(
                        "Compiled {} rule(s), {} struct(s), {} enum(s) to {} (`{}`).",
                        artifact.rule_count,
                        artifact.struct_count,
                        artifact.enum_count,
                        artifact.target,
                        out_path.display()
                    );
                    for note in &artifact.notes {
                        eprintln!("note: {note}");
                    }
                }
            } else if json {
                println!(
                    "{}",
                    serde_json::to_string_pretty(&artifact).map_err(|e| e.to_string())?
                );
            } else {
                print!("{}", artifact.source);
            }
            Ok(ExitCode::SUCCESS)
        }

        Commands::Serve { file, bind } => {
            let prog = load_program(&file)?;
            serve::serve_program(&prog, &bind)?;
            Ok(ExitCode::SUCCESS)
        }

        Commands::Report {
            file,
            format,
            with_z3,
            output,
            json,
        } => {
            let fmt = ReportFormat::parse(&format).ok_or_else(|| {
                format!("unsupported report format `{format}` (supported: markdown, html)")
            })?;
            let prog = load_program(&file)?;
            let mut z3_notes = Vec::new();
            if with_z3 {
                let vrep = verify_program(&prog);
                for item in &vrep.results {
                    z3_notes.push(format!(
                        "`{}`: {:?} ({})",
                        item.name, item.outcome, item.summary
                    ));
                }
            }
            if json {
                let brief = build_lawyer_report(&prog, &z3_notes);
                let text = serde_json::to_string_pretty(&brief).map_err(|e| e.to_string())?;
                if let Some(out_path) = output {
                    std::fs::write(&out_path, &text)
                        .map_err(|e| format!("failed to write `{}`: {e}", out_path.display()))?;
                    println!(
                        "Wrote JSON legal review packet to `{}`.",
                        out_path.display()
                    );
                } else {
                    println!("{text}");
                }
            } else {
                let rendered = render_lawyer_report(&prog, fmt, &z3_notes);
                if let Some(out_path) = output {
                    std::fs::write(&out_path, &rendered)
                        .map_err(|e| format!("failed to write `{}`: {e}", out_path.display()))?;
                    println!(
                        "Wrote legal review packet ({format}) to `{}`.",
                        out_path.display()
                    );
                } else {
                    print!("{rendered}");
                }
            }
            Ok(ExitCode::SUCCESS)
        }

        Commands::Exposure {
            file,
            rule,
            bounds,
            json,
        } => {
            let prog = load_program(&file)?;
            let mut bound_map = BTreeMap::new();
            for raw in bounds {
                let (k, v) = raw
                    .split_once('=')
                    .ok_or_else(|| format!("--bound expects `var=lo..=hi`, got `{raw}`"))?;
                bound_map.insert(k.trim().to_string(), v.trim().to_string());
            }
            let opts = ExposureOptions {
                target_filter: rule,
                bounds: bound_map,
            };
            let report = analyze_exposure(&prog, &opts);
            if json {
                println!("{}", to_pretty_json(&report)?);
            } else {
                print!("{}", report.render_pretty());
            }
            Ok(ExitCode::SUCCESS)
        }

        Commands::Cascade { file, vacate, json } => {
            let prog = load_program(&file)?;
            let report = analyze_delegation_cascade(&prog, &vacate);
            if json {
                println!("{}", to_pretty_json(&report)?);
            } else {
                print!("{}", report.render_pretty());
            }
            Ok(ExitCode::SUCCESS)
        }

        Commands::Sync {
            file,
            corpus,
            usc_dir,
            index,
            bill,
            json,
        } => {
            let prog = load_program(&file)?;
            let wanted_titles: BTreeSet<String> = bound_usc_title_keys(&prog).into_iter().collect();

            let base_corpus = if let Some(cpath) = &corpus {
                parse_legislative_file(cpath, &[])?
            } else if let Some(idx_path) = &index {
                let filter = if wanted_titles.is_empty() {
                    None
                } else {
                    Some(&wanted_titles)
                };
                let (_loaded, c) = load_corpus_from_index(idx_path, filter)?;
                c
            } else if let Some(udir) = &usc_dir {
                let title_files = discover_usc_title_files(udir).map_err(|e| e.to_string())?;
                let mut merged = StatutoryCorpus::new(
                    format!("U.S. Code ({})", udir.display()),
                    XmlSchemaKind::Uslm,
                );
                for (tkey, tpath) in title_files {
                    if wanted_titles.is_empty() || wanted_titles.contains(&tkey) {
                        let part = parse_xml_file(&tpath, &[]).map_err(|e| e.to_string())?;
                        merged.merge(part);
                    }
                }
                merged
            } else {
                return Err(
                    "provide one of --corpus <XML>, --usc-dir <DIR>, or --index <PATH>".to_string(),
                );
            };

            let report = if let Some(bill_path) = &bill {
                let bill_corpus = parse_legislative_file(bill_path, &[])?;
                sync_program_with_bill(
                    &prog,
                    &base_corpus,
                    &bill_corpus,
                    &ActCrosswalk::builtin_federal(),
                )
            } else {
                sync_program_with_corpus(&prog, &base_corpus)
            };

            if json {
                println!("{}", to_pretty_json(&report)?);
            } else {
                print!("{}", report.render_pretty());
            }
            Ok(if report.is_clean() {
                ExitCode::SUCCESS
            } else {
                ExitCode::from(2)
            })
        }

        Commands::Attest {
            file,
            rule,
            format,
            max_domain,
            max_scenarios,
            output,
            json,
        } => {
            let fmt = AttestFormat::parse(&format).ok_or_else(|| {
                format!("unsupported attest format `{format}` (expected markdown, html, or tests)")
            })?;
            let prog = load_program(&file)?;
            let parsed_max = ExactDecimal::parse(
                &max_domain
                    .trim()
                    .trim_start_matches('$')
                    .replace([',', '_'], ""),
            )?;
            let opts = AttestOptions {
                rule_filter: rule,
                max_domain: parsed_max,
                max_scenarios_per_rule: max_scenarios,
                ..Default::default()
            };
            let report = attest_program(&prog, &opts);
            let rendered = if json {
                to_pretty_json(&report)?
            } else {
                report.render(fmt)
            };
            if let Some(out_path) = output {
                std::fs::write(&out_path, &rendered)
                    .map_err(|e| format!("failed to write `{}`: {e}", out_path.display()))?;
                println!(
                    "Wrote boundary attestation ({}) to `{}` ({} scenario(s) across {} rule(s)).",
                    if json { "json" } else { &format },
                    out_path.display(),
                    report.total_scenarios,
                    report.rules_attested
                );
            } else {
                print!("{rendered}");
            }
            Ok(ExitCode::SUCCESS)
        }

        Commands::Fmt {
            files,
            check,
            stdout,
        } => run_fmt(&files, check, stdout),

        Commands::Lsp => {
            juris_lsp::run_stdio_lsp_server().map_err(|e| format!("LSP server I/O error: {e}"))?;
            Ok(ExitCode::SUCCESS)
        }

        Commands::Mcp => {
            juris_mcp::run_stdio_server().map_err(|e| format!("MCP server I/O error: {e}"))?;
            Ok(ExitCode::SUCCESS)
        }
    }
}

fn collect_juris_files(paths: &[PathBuf]) -> Result<Vec<PathBuf>, String> {
    let mut out = Vec::new();
    for path in paths {
        if path.is_dir() {
            collect_juris_files_recursive(path, &mut out)?;
        } else {
            out.push(path.clone());
        }
    }
    out.sort();
    out.dedup();
    Ok(out)
}

fn collect_juris_files_recursive(dir: &Path, out: &mut Vec<PathBuf>) -> Result<(), String> {
    let entries = std::fs::read_dir(dir)
        .map_err(|e| format!("failed to read directory `{}`: {e}", dir.display()))?;
    for entry_res in entries {
        let entry =
            entry_res.map_err(|e| format!("failed to read entry in `{}`: {e}", dir.display()))?;
        let path = entry.path();
        if path.is_dir() {
            let name = path
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or_default();
            if name != "target" && !name.starts_with('.') {
                collect_juris_files_recursive(&path, out)?;
            }
        } else if path
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("law"))
            || path
                .file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|s| s.to_ascii_lowercase().ends_with(".law.md"))
        {
            out.push(path);
        }
    }
    Ok(())
}

fn run_fmt(paths: &[PathBuf], check: bool, stdout: bool) -> Result<ExitCode, String> {
    let targets = collect_juris_files(paths)?;
    if targets.is_empty() {
        return Err("no `.law` or `.law.md` files found".to_string());
    }
    if stdout {
        if targets.len() != 1 {
            return Err("--stdout requires exactly one file".to_string());
        }
        let path = &targets[0];
        let src = std::fs::read_to_string(path)
            .map_err(|e| format!("failed to read `{}`: {e}", path.display()))?;
        let formatted = juris_syntax::format_source(&src, &path.display().to_string())
            .map_err(|e| e.render(&src))?;
        print!("{formatted}");
        return Ok(ExitCode::SUCCESS);
    }

    let mut unformatted = Vec::new();
    let mut changed = 0usize;
    for path in &targets {
        let src = std::fs::read_to_string(path)
            .map_err(|e| format!("failed to read `{}`: {e}", path.display()))?;
        let formatted = juris_syntax::format_source(&src, &path.display().to_string())
            .map_err(|e| e.render(&src))?;
        if formatted != src {
            if check {
                unformatted.push(path.display().to_string());
            } else {
                std::fs::write(path, formatted)
                    .map_err(|e| format!("failed to write `{}`: {e}", path.display()))?;
                changed += 1;
            }
        }
    }

    if check {
        if unformatted.is_empty() {
            println!("OK: {} file(s) canonically formatted.", targets.len());
            Ok(ExitCode::SUCCESS)
        } else {
            for f in &unformatted {
                eprintln!("Needs formatting: {f}");
            }
            eprintln!(
                "{} of {} file(s) need formatting (run `juris fmt` to fix).",
                unformatted.len(),
                targets.len()
            );
            Ok(ExitCode::from(2))
        }
    } else {
        println!("Formatted {changed} of {} file(s).", targets.len());
        Ok(ExitCode::SUCCESS)
    }
}

fn parse_legislative_file(path: &Path, sections: &[String]) -> Result<StatutoryCorpus, String> {
    if path
        .extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("docx"))
    {
        parse_docx_file(path).map_err(|e| e.to_string())
    } else {
        parse_xml_file(path, sections).map_err(|e| e.to_string())
    }
}

fn fetch_https_text(url: &str) -> Result<String, String> {
    fetch_https_with_accept(url, None)
}

fn fetch_https_json(url: &str) -> Result<String, String> {
    fetch_https_with_accept(url, Some("application/json"))
}

fn fetch_https_with_accept(url: &str, accept: Option<&str>) -> Result<String, String> {
    let trimmed = url.trim();
    if !trimmed.starts_with("https://") {
        return Err(format!(
            "refusing non-HTTPS URL `{trimmed}` (only `https://` URLs are allowed)"
        ));
    }
    let mut cmd = std::process::Command::new("curl");
    cmd.args([
        "--fail",
        "--silent",
        "--show-error",
        "--location",
        "--proto",
        "=https",
        "--proto-redir",
        "=https",
        "--max-filesize",
        "67108864",
        "--max-time",
        "30",
    ]);
    if let Some(hdr) = accept {
        cmd.args(["--header", &format!("Accept: {hdr}")]);
    }
    let out = cmd
        .arg(trimmed)
        .output()
        .map_err(|e| format!("failed to invoke `curl` to fetch `{trimmed}`: {e}"))?;
    if !out.status.success() {
        return Err(format!(
            "failed to download `{trimmed}`: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        ));
    }
    String::from_utf8(out.stdout).map_err(|e| format!("non-UTF-8 response from `{trimmed}`: {e}"))
}

fn fetch_https_bill_xml(url: &str) -> Result<StatutoryCorpus, String> {
    let xml = fetch_https_text(url)?;
    let name = url.trim().rsplit('/').next().unwrap_or("remote_bill.xml");
    parse_xml_str(&xml, name, &[]).map_err(|e| e.to_string())
}

fn fetch_congress_bill_xml(spec: &str) -> Result<StatutoryCorpus, String> {
    let cleaned = spec.trim().to_ascii_lowercase().replace([' ', '.'], "");
    let parts: Vec<&str> = cleaned.split('-').filter(|s| !s.is_empty()).collect();
    if parts.len() < 3 || parts.len() > 4 {
        return Err(format!(
            "invalid --congress bill spec `{spec}` (expected e.g. `119-hr-9086-eh` or `119-hr-9086`)"
        ));
    }
    let cong = parts[0];
    let chamber = parts[1];
    let num = parts[2];
    let versions: Vec<&str> = if parts.len() == 4 {
        vec![parts[3]]
    } else {
        vec!["enr", "eh", "es", "rh", "rs", "ih", "is"]
    };
    let mut last_err = String::new();
    for ver in versions {
        let pkg = format!("BILLS-{cong}{chamber}{num}{ver}");
        let url = format!("https://www.govinfo.gov/content/pkg/{pkg}/xml/{pkg}.xml");
        match fetch_https_bill_xml(&url) {
            Ok(corpus) => return Ok(corpus),
            Err(e) => last_err = e,
        }
    }
    Err(format!(
        "could not fetch Congress bill `{spec}` from GovInfo Bulk Data ({last_err})"
    ))
}

fn load_xml_corpus(files: &[PathBuf], sections: &[String]) -> Result<StatutoryCorpus, String> {
    let mut combined = StatutoryCorpus::new("", XmlSchemaKind::Uslm);
    for (idx, path) in files.iter().enumerate() {
        let parsed = parse_legislative_file(path, sections)?;
        if idx == 0 {
            combined = parsed;
        } else {
            combined.merge(parsed);
        }
    }
    Ok(combined)
}

fn natural_title_sort_key(key: &str) -> (u32, bool) {
    let digits: String = key.chars().take_while(char::is_ascii_digit).collect();
    let num = digits.parse::<u32>().unwrap_or(u32::MAX);
    let is_app = key.ends_with('a');
    (num, is_app)
}

struct UscTitleCache {
    title_files: BTreeMap<String, PathBuf>,
    entries: BTreeMap<String, (StatutoryCorpus, BTreeSet<BaselineKey>)>,
    order: VecDeque<String>,
    max_entries: usize,
}

impl UscTitleCache {
    fn from_dir(dir: &Path) -> Result<Self, String> {
        let title_files = discover_usc_title_files(dir).map_err(|e| {
            format!(
                "failed to discover U.S. Code XML files in `{}`: {e}",
                dir.display()
            )
        })?;
        if title_files.is_empty() {
            return Err(format!(
                "no OLRC U.S. Code XML files found in `{}`",
                dir.display()
            ));
        }
        Ok(Self {
            title_files,
            entries: BTreeMap::new(),
            order: VecDeque::new(),
            max_entries: 6,
        })
    }

    fn get_or_load(
        &mut self,
        title_key: &str,
        sections: &[String],
    ) -> Result<Option<&(StatutoryCorpus, BTreeSet<BaselineKey>)>, String> {
        if !self.entries.contains_key(title_key) {
            let Some(path) = self.title_files.get(title_key).cloned() else {
                return Ok(None);
            };
            let corpus = parse_xml_file(&path, sections).map_err(|e| e.to_string())?;
            let baseline = baseline_finding_keys(&lint_corpus_structural_only(&corpus));
            if self.entries.len() >= self.max_entries
                && let Some(oldest) = self.order.pop_front()
            {
                self.entries.remove(&oldest);
            }
            self.entries
                .insert(title_key.to_string(), (corpus, baseline));
            self.order.push_back(title_key.to_string());
        }
        Ok(self.entries.get(title_key))
    }
}

fn lint_bill_with_usc_cache(
    cache: &mut UscTitleCache,
    bill: &StatutoryCorpus,
    sections: &[String],
    crosswalk: &ActCrosswalk,
) -> Result<(Vec<String>, LintReport), String> {
    let mut matched_titles: Vec<String> = referenced_usc_titles_with_crosswalk(bill, crosswalk)
        .into_iter()
        .filter(|t| cache.title_files.contains_key(t))
        .collect();
    matched_titles.sort_by_key(|k| natural_title_sort_key(k));

    if matched_titles.is_empty() {
        let empty = StatutoryCorpus::new("No matching U.S. Code titles", XmlSchemaKind::Uslm);
        let empty_base = BTreeSet::new();
        return Ok((
            Vec::new(),
            lint_bill_against_corpus_with_crosswalk(&empty, bill, &empty_base, crosswalk),
        ));
    }
    if matched_titles.len() == 1 {
        let key = &matched_titles[0];
        if let Some((base, baseline)) = cache.get_or_load(key, sections)? {
            let rep = lint_bill_against_corpus_with_crosswalk(base, bill, baseline, crosswalk);
            return Ok((matched_titles, rep));
        }
    }

    let mut merged = StatutoryCorpus::new("", XmlSchemaKind::Uslm);
    for (idx, key) in matched_titles.iter().enumerate() {
        if let Some((part, _)) = cache.get_or_load(key, sections)? {
            if idx == 0 {
                merged = part.clone();
            } else {
                merged.merge(part.clone());
            }
        }
    }
    let baseline = baseline_finding_keys(&lint_corpus_structural_only(&merged));
    let rep = lint_bill_against_corpus_with_crosswalk(&merged, bill, &baseline, crosswalk);
    Ok((matched_titles, rep))
}

fn run_usc_dir_sweep(
    usc_dir: &Path,
    sections: &[String],
    cross_title: bool,
) -> Result<BatchLintReport, String> {
    let title_files = discover_usc_title_files(usc_dir).map_err(|e| {
        format!(
            "failed to discover U.S. Code XML files in `{}`: {e}",
            usc_dir.display()
        )
    })?;
    if title_files.is_empty() {
        return Err(format!(
            "no OLRC U.S. Code XML files found in `{}`",
            usc_dir.display()
        ));
    }
    let mut keys: Vec<String> = title_files.keys().cloned().collect();
    keys.sort_by_key(|k| natural_title_sort_key(k));

    let global_idx = if cross_title {
        let mut gidx = GlobalStatusIndex::default();
        for key in &keys {
            if let Some(path) = title_files.get(key) {
                let corpus = parse_xml_file(path, sections).map_err(|e| e.to_string())?;
                gidx.add_corpus(&corpus);
            }
        }
        Some(gidx)
    } else {
        None
    };

    let mut batch = BatchLintReport::new(if cross_title {
        "usc-dir-cross-title"
    } else {
        "usc-dir"
    });
    for key in keys {
        let Some(path) = title_files.get(&key) else {
            continue;
        };
        let corpus = parse_xml_file(path, sections).map_err(|e| e.to_string())?;
        let report = lint_corpus_with_global_index(&corpus, global_idx.as_ref());
        let name = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or(&key)
            .to_string();
        batch.push_report(name, vec![key], report);
    }
    Ok(batch)
}

fn run_bills_dir_sweep(
    usc_dir: Option<&Path>,
    index_path: Option<&Path>,
    base_files: &[PathBuf],
    bills_dir: &Path,
    sections: &[String],
    crosswalk: &ActCrosswalk,
) -> Result<BatchLintReport, String> {
    let mut bill_paths = Vec::new();
    let entries = std::fs::read_dir(bills_dir).map_err(|e| {
        format!(
            "failed to read bills directory `{}`: {e}",
            bills_dir.display()
        )
    })?;
    for entry_res in entries {
        let entry = entry_res
            .map_err(|e| format!("failed to read entry in `{}`: {e}", bills_dir.display()))?;
        let path = entry.path();
        if path.is_file()
            && path.extension().is_some_and(|ext| {
                ext.eq_ignore_ascii_case("xml") || ext.eq_ignore_ascii_case("docx")
            })
        {
            bill_paths.push(path);
        }
    }
    bill_paths.sort();
    if bill_paths.is_empty() {
        return Err(format!(
            "no bill XML/DOCX files found in `{}`",
            bills_dir.display()
        ));
    }

    let mut batch = BatchLintReport::new("bills-against-usc-dir");
    if let Some(idx_path) = index_path {
        let backrefs = load_backrefs_from_index(idx_path)?;
        let ecfr_backrefs = load_ecfr_backrefs_from_index(idx_path)?;
        let backrefs_opt = if backrefs.is_empty() {
            None
        } else {
            Some(&backrefs)
        };
        let ecfr_opt = if ecfr_backrefs.is_empty() {
            None
        } else {
            Some(&ecfr_backrefs)
        };
        for path in &bill_paths {
            let bill = parse_legislative_file(path, &[])?;
            let wanted = referenced_usc_titles_with_crosswalk(&bill, crosswalk);
            let (loaded, base) = load_corpus_from_index(idx_path, Some(&wanted))?;
            let baseline = baseline_finding_keys(&lint_corpus_structural_only(&base));
            let rep = lint_bill_against_corpus_full(
                &base,
                &bill,
                &baseline,
                crosswalk,
                backrefs_opt,
                ecfr_opt,
            );
            let name = path
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("bill.xml")
                .to_string();
            batch.push_report(name, loaded, rep);
        }
    } else if let Some(udir) = usc_dir {
        let mut cache = UscTitleCache::from_dir(udir)?;
        // Parse bills upfront (fast, kilobytes each) and sort by primary referenced U.S. Code title
        // so large U.S. Code titles hit the bounded LRU cache maximally.
        let mut parsed_bills: Vec<(String, Vec<String>, StatutoryCorpus)> = Vec::new();
        for path in &bill_paths {
            let bill = parse_legislative_file(path, &[])?;
            let mut titles: Vec<String> = referenced_usc_titles_with_crosswalk(&bill, crosswalk)
                .into_iter()
                .filter(|t| cache.title_files.contains_key(t))
                .collect();
            titles.sort_by_key(|k| natural_title_sort_key(k));
            let name = path
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("bill.xml")
                .to_string();
            parsed_bills.push((name, titles, bill));
        }
        parsed_bills.sort_by(|a, b| {
            let ka =
                a.1.first()
                    .map_or((u32::MAX, false), |k| natural_title_sort_key(k));
            let kb =
                b.1.first()
                    .map_or((u32::MAX, false), |k| natural_title_sort_key(k));
            ka.cmp(&kb).then_with(|| a.0.cmp(&b.0))
        });

        let mut results: Vec<(String, Vec<String>, LintReport)> = Vec::new();
        for (name, _hint_titles, bill) in parsed_bills {
            let (loaded, rep) = lint_bill_with_usc_cache(&mut cache, &bill, sections, crosswalk)?;
            results.push((name, loaded, rep));
        }
        // Restore deterministic filename ordering in output report
        results.sort_by(|a, b| a.0.cmp(&b.0));
        for (name, loaded, rep) in results {
            batch.push_report(name, loaded, rep);
        }
    } else {
        let base = load_xml_corpus(base_files, sections)?;
        let baseline = baseline_finding_keys(&lint_corpus_structural_only(&base));
        for path in &bill_paths {
            let bill = parse_legislative_file(path, &[])?;
            let rep = lint_bill_against_corpus_with_crosswalk(&base, &bill, &baseline, crosswalk);
            let name = path
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("bill.xml")
                .to_string();
            batch.push_report(name, Vec::new(), rep);
        }
    }
    Ok(batch)
}

fn run_ecfr_dir_sweep(
    ecfr_dir: &Path,
    usc_dir: Option<&Path>,
    sections: &[String],
) -> Result<BatchLintReport, String> {
    let mut ecfr_paths = Vec::new();
    let entries = std::fs::read_dir(ecfr_dir).map_err(|e| {
        format!(
            "failed to read eCFR directory `{}`: {e}",
            ecfr_dir.display()
        )
    })?;
    for entry_res in entries {
        let entry = entry_res
            .map_err(|e| format!("failed to read entry in `{}`: {e}", ecfr_dir.display()))?;
        let path = entry.path();
        if path.is_file()
            && path
                .extension()
                .is_some_and(|ext| ext.eq_ignore_ascii_case("xml"))
        {
            ecfr_paths.push(path);
        }
    }
    ecfr_paths.sort();
    if ecfr_paths.is_empty() {
        return Err(format!(
            "no eCFR XML files found in `{}`",
            ecfr_dir.display()
        ));
    }

    let global_idx = if let Some(udir) = usc_dir {
        let title_files = discover_usc_title_files(udir).map_err(|e| {
            format!(
                "failed to discover U.S. Code XML files in `{}`: {e}",
                udir.display()
            )
        })?;
        let mut gidx = GlobalStatusIndex::default();
        for path in title_files.values() {
            let corpus = parse_xml_file(path, &[]).map_err(|e| e.to_string())?;
            gidx.add_corpus(&corpus);
        }
        Some(gidx)
    } else {
        None
    };

    let mut batch = BatchLintReport::new(if global_idx.is_some() {
        "ecfr-against-usc"
    } else {
        "ecfr-dir"
    });
    for path in &ecfr_paths {
        let corpus = parse_xml_file(path, sections).map_err(|e| e.to_string())?;
        let rep = global_idx.as_ref().map_or_else(
            || lint_corpus(&corpus),
            |gidx| lint_ecfr_against_usc_index(&corpus, gidx),
        );
        let name = path
            .file_name()
            .and_then(|n| n.to_str())
            .unwrap_or("ecfr.xml")
            .to_string();
        batch.push_report(name, Vec::new(), rep);
    }
    Ok(batch)
}

fn run_watch_sweep(
    index_path: &Path,
    bills_dir: Option<&Path>,
    congress: Option<u16>,
    session: u8,
    bill_types: &str,
    limit: usize,
    crosswalk: &ActCrosswalk,
) -> Result<WatchReport, String> {
    if bills_dir.is_none() && congress.is_none() {
        return Err("provide either --bills-dir <DIR> or --congress <N>".to_string());
    }
    if bills_dir.is_some() && congress.is_some() {
        return Err("specify either --bills-dir or --congress, not both".to_string());
    }

    let backrefs = load_backrefs_from_index(index_path)?;
    let ecfr_backrefs = load_ecfr_backrefs_from_index(index_path)?;
    let backrefs_opt = if backrefs.is_empty() {
        None
    } else {
        Some(&backrefs)
    };
    let ecfr_opt = if ecfr_backrefs.is_empty() {
        None
    } else {
        Some(&ecfr_backrefs)
    };

    let source_label = bills_dir.map_or_else(
        || {
            format!(
                "{}th Congress Session {session} (GovInfo Bulk Data)",
                congress.unwrap_or(119)
            )
        },
        |bdir| format!("local bills ({})", bdir.display()),
    );
    let generated_at = default_today().to_string();
    let mut watch = WatchReport::new(generated_at, source_label);

    // Collect bills as `(bill_id, optional_url, parsed_corpus)`
    let mut bills: Vec<(String, Option<String>, StatutoryCorpus)> = Vec::new();
    if let Some(bdir) = bills_dir {
        let mut paths = Vec::new();
        let entries = std::fs::read_dir(bdir)
            .map_err(|e| format!("failed to read `{}`: {e}", bdir.display()))?;
        for entry_res in entries {
            let entry = entry_res
                .map_err(|e| format!("failed to read entry in `{}`: {e}", bdir.display()))?;
            let p = entry.path();
            if p.is_file()
                && p.extension().is_some_and(|e| {
                    e.eq_ignore_ascii_case("xml") || e.eq_ignore_ascii_case("docx")
                })
            {
                paths.push(p);
            }
        }
        paths.sort();
        for p in paths {
            let id = p
                .file_name()
                .and_then(|n| n.to_str())
                .unwrap_or("bill.xml")
                .to_string();
            let corpus = parse_legislative_file(&p, &[])?;
            bills.push((id, None, corpus));
        }
    } else if let Some(cong) = congress {
        let types: Vec<&str> = bill_types
            .split(',')
            .map(str::trim)
            .filter(|s| !s.is_empty())
            .collect();
        let mut raw_entries: Vec<(String, String)> = Vec::new();
        for btype in types {
            let feed_url =
                format!("https://www.govinfo.gov/bulkdata/json/BILLS/{cong}/{session}/{btype}");
            let raw_json = fetch_https_json(&feed_url)?;
            let parsed: serde_json::Value = serde_json::from_str(&raw_json)
                .map_err(|e| format!("invalid GovInfo JSON from `{feed_url}`: {e}"))?;
            if let Some(files) = parsed.get("files").and_then(serde_json::Value::as_array) {
                for f in files {
                    let Some(name) = f.get("name").and_then(serde_json::Value::as_str) else {
                        continue;
                    };
                    let Some(link) = f.get("link").and_then(serde_json::Value::as_str) else {
                        continue;
                    };
                    raw_entries.push((name.to_string(), link.to_string()));
                }
            }
        }
        for (name, link) in select_active_govinfo_bills(&raw_entries, limit) {
            if let Ok(corpus) = fetch_https_bill_xml(&link) {
                bills.push((name, Some(link), corpus));
            }
        }
    }

    // Cache loaded single-title shards in memory to keep 200-bill watch runs fast
    let mut shard_cache: BTreeMap<String, (StatutoryCorpus, BTreeSet<BaselineKey>)> =
        BTreeMap::new();
    for (bill_id, source_url, bill_corpus) in bills {
        let wanted = referenced_usc_titles_with_crosswalk(&bill_corpus, crosswalk);
        let mut sorted_titles: Vec<String> = wanted.iter().cloned().collect();
        sorted_titles.sort_by_key(|k| natural_title_sort_key(k));

        if sorted_titles.is_empty() {
            let empty = StatutoryCorpus::new("No matching U.S. Code titles", XmlSchemaKind::Uslm);
            let empty_base = BTreeSet::new();
            let rep = lint_bill_against_corpus_full(
                &empty,
                &bill_corpus,
                &empty_base,
                crosswalk,
                backrefs_opt,
                ecfr_opt,
            );
            watch.push_bill(bill_id, source_url, Vec::new(), rep);
            continue;
        }

        for tkey in &sorted_titles {
            if !shard_cache.contains_key(tkey) {
                let single: BTreeSet<String> = std::iter::once(tkey.clone()).collect();
                let (loaded, part) = load_corpus_from_index(index_path, Some(&single))?;
                if !loaded.is_empty() {
                    let base_keys = baseline_finding_keys(&lint_corpus_structural_only(&part));
                    shard_cache.insert(tkey.clone(), (part, base_keys));
                }
            }
        }

        let present_titles: Vec<String> = sorted_titles
            .into_iter()
            .filter(|k| shard_cache.contains_key(k))
            .collect();
        if present_titles.is_empty() {
            let empty = StatutoryCorpus::new("No matching U.S. Code titles", XmlSchemaKind::Uslm);
            let empty_base = BTreeSet::new();
            let rep = lint_bill_against_corpus_full(
                &empty,
                &bill_corpus,
                &empty_base,
                crosswalk,
                backrefs_opt,
                ecfr_opt,
            );
            watch.push_bill(bill_id, source_url, Vec::new(), rep);
        } else if present_titles.len() == 1 {
            let key = &present_titles[0];
            if let Some((base, base_keys)) = shard_cache.get(key) {
                let rep = lint_bill_against_corpus_full(
                    base,
                    &bill_corpus,
                    base_keys,
                    crosswalk,
                    backrefs_opt,
                    ecfr_opt,
                );
                watch.push_bill(bill_id, source_url, present_titles, rep);
            }
        } else {
            let mut merged = StatutoryCorpus::new("", XmlSchemaKind::Uslm);
            for (idx, key) in present_titles.iter().enumerate() {
                if let Some((part, _)) = shard_cache.get(key) {
                    if idx == 0 {
                        merged = part.clone();
                    } else {
                        merged.merge(part.clone());
                    }
                }
            }
            let base_keys = baseline_finding_keys(&lint_corpus_structural_only(&merged));
            let rep = lint_bill_against_corpus_full(
                &merged,
                &bill_corpus,
                &base_keys,
                crosswalk,
                backrefs_opt,
                ecfr_opt,
            );
            watch.push_bill(bill_id, source_url, present_titles, rep);
        }
    }

    watch.sort_by_severity();
    Ok(watch)
}

/// Parsed components of a `GovInfo` bulkdata bill XML filename (e.g., `BILLS-119hr9086eh.xml`).
#[derive(Debug, Clone, PartialEq, Eq)]
struct ParsedGovInfoBill {
    stem: String,
    bill_type: String,
    bill_num: u32,
    stage: String,
}

/// Parses a `GovInfo` bill XML filename (e.g., `BILLS-119s629es.xml` or `BILLS-119hr9086eh.xml`)
/// into its lowercase stem, bill type (`hr`/`s`), numeric bill number, and stage suffix.
fn parse_govinfo_bill_stem_and_stage(filename: &str) -> Option<ParsedGovInfoBill> {
    let lower = filename.trim().to_ascii_lowercase();
    let body = lower.strip_suffix(".xml")?;
    let rest = body.strip_prefix("bills-")?;
    let bytes = rest.as_bytes();
    let mut i = 0;
    while i < bytes.len() && bytes[i].is_ascii_digit() {
        i += 1;
    }
    if i == 0 {
        return None;
    }
    let type_start = i;
    while i < bytes.len() && bytes[i].is_ascii_alphabetic() {
        i += 1;
    }
    if i == type_start {
        return None;
    }
    let num_start = i;
    while i < bytes.len() && bytes[i].is_ascii_digit() {
        i += 1;
    }
    if i == num_start || i >= bytes.len() {
        return None;
    }
    let bill_num = rest[num_start..i].parse::<u32>().ok()?;
    Some(ParsedGovInfoBill {
        stem: rest[..i].to_string(),
        bill_type: rest[type_start..num_start].to_string(),
        bill_num,
        stage: rest[i..].to_string(),
    })
}

/// Maps a `GovInfo` bill stage suffix to an active priority rank (lower = further along in the
/// legislative lifecycle). Returns `None` for enrolled (`enr`) bills that already passed both
/// chambers and are excluded from pending-bill linting.
fn govinfo_stage_rank(stage: &str) -> Option<u8> {
    if stage == "enr" || stage.starts_with("enr") {
        return None;
    }
    let rank = match stage {
        "eas" | "eas2" | "eah" | "eah2" | "cps" | "cph" | "pp" | "ash" | "ath" | "ats" => 0,
        "eh" | "es" => 1,
        "rfs" | "rfh" | "rds" | "rdh" | "pcs" | "pch" => 2,
        "rh" | "rs" | "rhuc" | "cdh" | "cds" => 3,
        _ => 4,
    };
    Some(rank)
}

/// Filters raw `GovInfo` bulkdata JSON `(name, link)` entries to unique pending bills:
/// 1. Drops any bill stem that already has an Enrolled (`enr`) XML file in the feed (preventing
///    false collisions from stale earlier stages of already-enacted Public Laws).
/// 2. Deduplicates multi-stage pending bills to their single most-advanced active stage.
/// 3. Within each stage priority tier, sorts numerically newest-first (`bill_num DESC`) and
///    interleaves round-robin across bill types (`hr`, `s`, ...) so both chambers are represented
///    equally, then truncates to `limit`.
fn select_active_govinfo_bills(
    raw_entries: &[(String, String)],
    limit: usize,
) -> Vec<(String, String)> {
    type ChamberBillList = Vec<(u32, String, String)>;
    let mut enrolled_stems: BTreeSet<String> = BTreeSet::new();
    let mut parsed_entries: Vec<(ParsedGovInfoBill, String, String)> = Vec::new();
    for (name, link) in raw_entries {
        if let Some(info) = parse_govinfo_bill_stem_and_stage(name) {
            if govinfo_stage_rank(&info.stage).is_none() {
                enrolled_stems.insert(info.stem);
            } else {
                parsed_entries.push((info, name.clone(), link.clone()));
            }
        }
    }

    let mut latest_by_stem: BTreeMap<String, (u8, ParsedGovInfoBill, String, String)> =
        BTreeMap::new();
    for (info, name, link) in parsed_entries {
        if enrolled_stems.contains(&info.stem) {
            continue;
        }
        let Some(rank) = govinfo_stage_rank(&info.stage) else {
            continue;
        };
        let stem = info.stem.clone();
        match latest_by_stem.get(&stem) {
            Some((existing_rank, _, existing_name, _))
                if *existing_rank < rank || (*existing_rank == rank && *existing_name >= name) => {}
            _ => {
                latest_by_stem.insert(stem, (rank, info, name, link));
            }
        }
    }

    // Group by (stage_rank -> bill_type -> Vec<(bill_num, name, link)>) and interleave round-robin
    let mut by_rank: BTreeMap<u8, BTreeMap<String, ChamberBillList>> = BTreeMap::new();
    for (rank, info, name, link) in latest_by_stem.into_values() {
        by_rank
            .entry(rank)
            .or_default()
            .entry(info.bill_type)
            .or_default()
            .push((info.bill_num, name, link));
    }

    let mut out: Vec<(String, String)> = Vec::with_capacity(limit);
    for mut chambers in by_rank.into_values() {
        let mut queues: Vec<std::collections::VecDeque<(String, String)>> = chambers
            .values_mut()
            .map(|list| {
                list.sort_by(|a, b| b.0.cmp(&a.0).then_with(|| b.1.cmp(&a.1)));
                list.drain(..).map(|(_, n, l)| (n, l)).collect()
            })
            .collect();
        while out.len() < limit {
            let mut progressed = false;
            for q in &mut queues {
                if out.len() >= limit {
                    break;
                }
                if let Some(item) = q.pop_front() {
                    out.push(item);
                    progressed = true;
                }
            }
            if !progressed {
                break;
            }
        }
        if out.len() >= limit {
            break;
        }
    }
    out
}

#[cfg(test)]
mod govinfo_watch_tests {
    use super::{
        ParsedGovInfoBill, parse_govinfo_bill_stem_and_stage, select_active_govinfo_bills,
    };

    #[test]
    fn excludes_all_stages_of_enrolled_bills_and_deduplicates_to_latest_stage() {
        assert_eq!(
            parse_govinfo_bill_stem_and_stage("BILLS-119s629es.xml"),
            Some(ParsedGovInfoBill {
                stem: "119s629".to_string(),
                bill_type: "s".to_string(),
                bill_num: 629,
                stage: "es".to_string(),
            })
        );
        assert_eq!(
            parse_govinfo_bill_stem_and_stage("BILLS-119hr9086eas2.xml"),
            Some(ParsedGovInfoBill {
                stem: "119hr9086".to_string(),
                bill_type: "hr".to_string(),
                bill_num: 9086,
                stage: "eas2".to_string(),
            })
        );
        assert_eq!(parse_govinfo_bill_stem_and_stage("BILLS-119-2-s.zip"), None);

        let entries = vec![
            // S. 629 has both `es` and `enr` -> BOTH must be excluded!
            (
                "BILLS-119s629es.xml".to_string(),
                "https://example.org/s629es.xml".to_string(),
            ),
            (
                "BILLS-119s629enr.xml".to_string(),
                "https://example.org/s629enr.xml".to_string(),
            ),
            // H.R. 9086 has `ih`, `rh`, `eh`, `rfs`, `eas` -> keep ONLY `eas`!
            (
                "BILLS-119hr9086ih.xml".to_string(),
                "https://example.org/hr9086ih.xml".to_string(),
            ),
            (
                "BILLS-119hr9086rh.xml".to_string(),
                "https://example.org/hr9086rh.xml".to_string(),
            ),
            (
                "BILLS-119hr9086eh.xml".to_string(),
                "https://example.org/hr9086eh.xml".to_string(),
            ),
            (
                "BILLS-119hr9086rfs.xml".to_string(),
                "https://example.org/hr9086rfs.xml".to_string(),
            ),
            (
                "BILLS-119hr9086eas.xml".to_string(),
                "https://example.org/hr9086eas.xml".to_string(),
            ),
            // H.R. 4465 vs S. 900 vs S. 1200 in tier 1 -> interleaved hr/s with numeric DESC (1200 > 900)!
            (
                "BILLS-119hr4465ih.xml".to_string(),
                "https://example.org/hr4465ih.xml".to_string(),
            ),
            (
                "BILLS-119hr4465eh.xml".to_string(),
                "https://example.org/hr4465eh.xml".to_string(),
            ),
            (
                "BILLS-119s900es.xml".to_string(),
                "https://example.org/s900es.xml".to_string(),
            ),
            (
                "BILLS-119s1200es.xml".to_string(),
                "https://example.org/s1200es.xml".to_string(),
            ),
            // Non-XML archive ignored
            (
                "BILLS-119-2-hr.zip".to_string(),
                "https://example.org/hr.zip".to_string(),
            ),
        ];

        let active = select_active_govinfo_bills(&entries, 10);
        let names: Vec<&str> = active.iter().map(|(n, _)| n.as_str()).collect();
        assert_eq!(
            names,
            vec![
                "BILLS-119hr9086eas.xml",
                "BILLS-119hr4465eh.xml",
                "BILLS-119s1200es.xml",
                "BILLS-119s900es.xml",
            ]
        );
    }
}
