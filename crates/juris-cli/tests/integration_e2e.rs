#![forbid(unsafe_code)]
#![allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]

//! In-repo end-to-end integration & schema stability suite for the compiled `juris` binary.
//!
//! Verifies:
//! - CLI JSON output schema contracts across `check`, `audit`, `verify`, `eval`, `diff`,
//!   `hunt`, `lint`, `explain`, `optimize`, and `graph`.
//! - MCP 14-tool schema stability contract & live stdio JSON-RPC session.
//! - Live stdio `juris lsp` `Content-Length`-framed protocol session.
//! - `juris fmt` canonical formatting & `--check` idempotency.
//! - Multi-span cross-file diagnostics (`E0302`/`E0701`) and multi-error syntax recovery.
//! - Precedent-aware `juris diff` on Showcase #12.

use serde_json::{Value as JsonValue, json};
use std::collections::BTreeSet;
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};

fn workspace_root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .to_path_buf()
}

fn juris_bin() -> &'static str {
    env!("CARGO_BIN_EXE_juris")
}

fn run_cli(args: &[&str]) -> Output {
    Command::new(juris_bin())
        .args(args)
        .current_dir(workspace_root())
        .output()
        .expect("spawn juris binary")
}

fn assert_json_keys(val: &JsonValue, keys: &[&str], label: &str) {
    let obj = val
        .as_object()
        .unwrap_or_else(|| panic!("{label}: expected JSON object, got {val}"));
    for k in keys {
        assert!(
            obj.contains_key(*k),
            "{label}: missing required JSON key `{k}` in {obj:?}"
        );
    }
}

fn make_temp_dir(label: &str) -> PathBuf {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_nanos());
    let dir = std::env::temp_dir().join(format!(
        "juris_e2e_{label}_{}_{}",
        std::process::id(),
        nanos
    ));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn cli_json_output_schemas_are_stable_across_all_commands() {
    // 1. `check --json`
    let out = run_cli(&[
        "check",
        "examples/12_case_law_precedent_and_loophole_hunt",
        "--json",
    ]);
    assert!(out.status.success(), "check failed: {:?}", out.stderr);
    let j: JsonValue = serde_json::from_slice(&out.stdout).unwrap();
    assert_json_keys(
        &j,
        &[
            "ok",
            "source",
            "modules",
            "rules",
            "holdings",
            "deontics",
            "verifies",
            "optimizes",
            "tests",
        ],
        "check --json",
    );
    assert_eq!(j["ok"], json!(true));
    assert_eq!(j["holdings"], json!(5));

    // 2. `audit --json`
    let out = run_cli(&[
        "audit",
        "examples/12_case_law_precedent_and_loophole_hunt/cases/circuit_split_and_zombie.law.md",
        "--json",
    ]);
    assert!(out.status.success());
    let j: JsonValue = serde_json::from_slice(&out.stdout).unwrap();
    assert_json_keys(
        &j,
        &[
            "total_rules",
            "pure_rules",
            "discretionary_rules",
            "formally_verified_pct",
            "discretionary_sites",
            "retroactive_rules",
            "total_holdings",
            "overruled_holdings",
            "abrogated_holdings",
            "zombie_precedents",
        ],
        "audit --json",
    );
    assert_eq!(j["zombie_precedents"].as_array().unwrap().len(), 3);

    // 3. `verify --json`
    let out = run_cli(&[
        "verify",
        "examples/01_us_tax_code/irc_tax_showcase.law.md",
        "--json",
    ]);
    assert!(out.status.success());
    let j: JsonValue = serde_json::from_slice(&out.stdout).unwrap();
    assert_json_keys(
        &j,
        &[
            "source_name",
            "total_properties",
            "proved",
            "failed",
            "inconclusive",
            "results",
        ],
        "verify --json",
    );
    assert_eq!(j["proved"], json!(3));
    assert_eq!(j["failed"], json!(0));

    // 4. `eval --json` (including forum-aware `--court`)
    let out = run_cli(&[
        "eval",
        "examples/12_case_law_precedent_and_loophole_hunt/cases/circuit_split_and_zombie.law.md",
        "--rule",
        "apa_706_agency_review",
        "--inputs",
        r#"{"statute_ambiguous":true,"agency_reasonable":true,"best_reading_matches":false}"#,
        "--court",
        "SupremeCourt",
        "--as-of",
        "2025-01-01",
        "--json",
    ]);
    assert!(out.status.success());
    let j: JsonValue = serde_json::from_slice(&out.stdout).unwrap();
    assert_json_keys(&j, &["result", "trace"], "eval --json");
    assert_eq!(j["result"]["Known"]["value"]["Bool"], json!(false));

    // 5. `graph --json`
    let out = run_cli(&[
        "graph",
        "examples/12_case_law_precedent_and_loophole_hunt",
        "--json",
    ]);
    assert!(out.status.success());
    let j: JsonValue = serde_json::from_slice(&out.stdout).unwrap();
    assert_json_keys(
        &j,
        &["modules", "import_edges", "normative_edges"],
        "graph --json",
    );

    // 6. `diff --json` (including `precedent_delta`)
    let out = run_cli(&[
        "diff",
        "examples/12_case_law_precedent_and_loophole_hunt/cases/circuit_split_and_zombie.law.md",
        "examples/12_case_law_precedent_and_loophole_hunt/harmonized_post_loper_bright.law.md",
        "--json",
    ]);
    assert!(out.status.success());
    let j: JsonValue = serde_json::from_slice(&out.stdout).unwrap();
    assert_json_keys(
        &j,
        &[
            "before_label",
            "after_label",
            "engine",
            "structural",
            "audit_delta",
            "verify_delta",
            "rule_diffs",
            "precedent_delta",
        ],
        "diff --json",
    );
    assert_json_keys(
        &j["precedent_delta"],
        &[
            "added_holdings",
            "removed_holdings",
            "newly_overruled",
            "newly_abrogated",
            "newly_introduced_zombies",
            "resolved_zombies",
            "new_circuit_splits",
            "resolved_circuit_splits",
        ],
        "diff --json precedent_delta",
    );
    assert_eq!(
        j["precedent_delta"]["resolved_zombies"]
            .as_array()
            .unwrap()
            .len(),
        3
    );
    assert!(
        !j["precedent_delta"]["resolved_circuit_splits"]
            .as_array()
            .unwrap()
            .is_empty()
    );

    // 7. `lint --json`
    let out = run_cli(&[
        "lint",
        "examples/11_hr930_bill_lint_and_uslm/xml/usc_42_45_ssa_rra_extract.xml",
        "--bill",
        "examples/11_hr930_bill_lint_and_uslm/xml/hr930_revised.xml",
        "--json",
    ]);
    assert!(out.status.success());
    let j: JsonValue = serde_json::from_slice(&out.stdout).unwrap();
    assert_json_keys(
        &j,
        &[
            "title",
            "provisions_checked",
            "references_checked",
            "amendments_applied",
            "findings",
        ],
        "lint --json",
    );
    assert!(j["findings"].as_array().unwrap().is_empty());

    // 8. `explain --json`
    let out = run_cli(&[
        "explain",
        "examples/11_hr930_bill_lint_and_uslm/hr930_revised.law.md",
        "--rule",
        "ssdi_insured_status",
        "--inputs",
        r#"{"quarters_total":40,"quarters_in_last_40":15,"age":45,"is_statutorily_blind":false}"#,
        "--json",
    ]);
    assert!(out.status.success());
    let j: JsonValue = serde_json::from_slice(&out.stdout).unwrap();
    assert_json_keys(
        &j,
        &[
            "rule",
            "outcome",
            "outcome_kind",
            "deterministic",
            "challenge_paths",
        ],
        "explain --json",
    );

    // 9. `optimize --json`
    let out = run_cli(&[
        "optimize",
        "examples/09_optimization_and_collections/cap_table_and_dependent_credits.law.md",
        "--json",
    ]);
    assert!(out.status.success());
    let j: JsonValue = serde_json::from_slice(&out.stdout).unwrap();
    assert_json_keys(
        &j,
        &["source_name", "total_objectives", "solved", "results"],
        "optimize --json",
    );
    assert_eq!(j["solved"], json!(3));

    // 10. `hunt --json`
    let out = run_cli(&[
        "hunt",
        "examples/12_case_law_precedent_and_loophole_hunt/loophole_hunt_crucible.law.md",
        "--max-domain",
        "500000",
        "--json",
    ]);
    assert!(out.status.success());
    let j: JsonValue = serde_json::from_slice(&out.stdout).unwrap();
    assert_json_keys(
        &j,
        &[
            "source_name",
            "engine",
            "rules_analyzed",
            "total_findings",
            "findings",
        ],
        "hunt --json",
    );
    let codes: BTreeSet<&str> = j["findings"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|f| f["code"].as_str())
        .collect();
    for expected in ["H001", "H002", "H003", "H004", "H005", "H006", "H007"] {
        assert!(codes.contains(expected), "missing {expected} in {codes:?}");
    }
}

#[test]
fn mcp_server_contract_and_21_tool_schemas_are_stable() {
    let mut child = Command::new(juris_bin())
        .arg("mcp")
        .current_dir(workspace_root())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn juris mcp");

    {
        let stdin = child.stdin.as_mut().unwrap();
        writeln!(
            stdin,
            "{}",
            json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {}})
        )
        .unwrap();
        writeln!(
            stdin,
            "{}",
            json!({"jsonrpc": "2.0", "id": 2, "method": "tools/list", "params": {}})
        )
        .unwrap();
        writeln!(
            stdin,
            "{}",
            json!({
                "jsonrpc": "2.0",
                "id": 3,
                "method": "tools/call",
                "params": {
                    "name": "juris_check",
                    "arguments": { "path": "examples/12_case_law_precedent_and_loophole_hunt" }
                }
            })
        )
        .unwrap();
    }

    let output = child.wait_with_output().unwrap();
    assert!(output.status.success());
    let lines: Vec<JsonValue> = String::from_utf8(output.stdout)
        .unwrap()
        .lines()
        .filter(|l| !l.trim().is_empty())
        .map(|l| serde_json::from_str(l).unwrap())
        .collect();
    assert_eq!(lines.len(), 3);
    assert_eq!(lines[0]["result"]["serverInfo"]["name"], json!("juris-mcp"));

    let tools = lines[1]["result"]["tools"].as_array().unwrap();
    let expected_tools: BTreeSet<&str> = [
        "juris_abduce",
        "juris_attest",
        "juris_audit",
        "juris_cascade",
        "juris_check",
        "juris_compile",
        "juris_diff",
        "juris_eval",
        "juris_explain",
        "juris_export_lean",
        "juris_exposure",
        "juris_graph",
        "juris_hunt",
        "juris_ingest",
        "juris_intake",
        "juris_lint",
        "juris_optimize",
        "juris_report",
        "juris_simulate_deontic",
        "juris_sync",
        "juris_verify",
    ]
    .into_iter()
    .collect();
    let actual_tools: BTreeSet<&str> = tools.iter().map(|t| t["name"].as_str().unwrap()).collect();
    assert_eq!(
        actual_tools, expected_tools,
        "MCP 21-tool schema drift detected!"
    );
    for tool in tools {
        assert!(!tool["description"].as_str().unwrap_or("").is_empty());
        assert_eq!(tool["inputSchema"]["type"], json!("object"));
        assert!(tool["inputSchema"]["properties"].is_object());
    }
    assert_eq!(lines[2]["result"]["isError"], json!(false));
}

#[test]
fn live_stdio_lsp_session_handles_framing_diagnostics_hover_def_and_format() {
    fn frame(msg: &JsonValue) -> Vec<u8> {
        let body = serde_json::to_vec(msg).unwrap();
        let mut out = format!("Content-Length: {}\r\n\r\n", body.len()).into_bytes();
        out.extend_from_slice(&body);
        out
    }

    fn read_msg<R: BufRead>(reader: &mut R) -> JsonValue {
        let mut content_len = 0usize;
        loop {
            let mut line = String::new();
            let n = reader.read_line(&mut line).unwrap();
            assert!(n > 0, "unexpected EOF reading LSP headers");
            let trimmed = line.trim();
            if trimmed.is_empty() {
                break;
            }
            if let Some((k, v)) = trimmed.split_once(':')
                && k.trim().eq_ignore_ascii_case("Content-Length")
            {
                content_len = v.trim().parse().unwrap();
            }
        }
        let mut buf = vec![0u8; content_len];
        reader.read_exact(&mut buf).unwrap();
        serde_json::from_slice(&buf).unwrap()
    }

    let mut child = Command::new(juris_bin())
        .arg("lsp")
        .current_dir(workspace_root())
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .expect("spawn juris lsp");

    let mut stdin = child.stdin.take().unwrap();
    let mut reader = BufReader::new(child.stdout.take().unwrap());

    stdin
        .write_all(&frame(&json!({
            "jsonrpc": "2.0",
            "id": 1,
            "method": "initialize",
            "params": { "capabilities": {} }
        })))
        .unwrap();
    stdin.flush().unwrap();
    let init = read_msg(&mut reader);
    assert_eq!(init["result"]["capabilities"]["hoverProvider"], json!(true));
    assert_eq!(
        init["result"]["capabilities"]["documentFormattingProvider"],
        json!(true)
    );

    let uri = "file:///tmp/juris_e2e_lsp.law";
    let src = "authority Statute(Federal);\npure rule   add_one(x:Int)->Int{x+1}\npure rule call_it(y:Int)->Int{add_one(y)}\n";
    stdin
        .write_all(&frame(&json!({
            "jsonrpc": "2.0",
            "method": "textDocument/didOpen",
            "params": { "textDocument": { "uri": uri, "languageId": "juris", "version": 1, "text": src } }
        })))
        .unwrap();
    stdin.flush().unwrap();
    let diags = read_msg(&mut reader);
    assert_eq!(diags["method"], json!("textDocument/publishDiagnostics"));
    assert_eq!(diags["params"]["diagnostics"], json!([]));

    stdin
        .write_all(&frame(&json!({
            "jsonrpc": "2.0",
            "id": 2,
            "method": "textDocument/hover",
            "params": { "textDocument": { "uri": uri }, "position": { "line": 2, "character": 31 } }
        })))
        .unwrap();
    stdin.flush().unwrap();
    let hover = read_msg(&mut reader);
    assert!(
        hover["result"]["contents"]["value"]
            .as_str()
            .unwrap()
            .contains("pure rule add_one")
    );

    stdin
        .write_all(&frame(&json!({
            "jsonrpc": "2.0",
            "id": 3,
            "method": "textDocument/formatting",
            "params": { "textDocument": { "uri": uri }, "options": { "tabSize": 4, "insertSpaces": true } }
        })))
        .unwrap();
    stdin.flush().unwrap();
    let fmt = read_msg(&mut reader);
    let formatted_text = fmt["result"][0]["newText"].as_str().unwrap();
    assert!(formatted_text.contains("pure rule add_one(x: Int) -> Int"));

    stdin
        .write_all(&frame(
            &json!({"jsonrpc": "2.0", "id": 4, "method": "shutdown"}),
        ))
        .unwrap();
    stdin
        .write_all(&frame(&json!({"jsonrpc": "2.0", "method": "exit"})))
        .unwrap();
    stdin.flush().unwrap();
    let shut = read_msg(&mut reader);
    assert_eq!(shut["id"], json!(4));
    drop(stdin);
    let status = child.wait().unwrap();
    assert!(status.success());
}

#[test]
fn cli_fmt_multispan_diagnostics_and_syntax_recovery_work_end_to_end() {
    let td = make_temp_dir("fmt_diag_rec");

    // 1. `juris fmt` preserves Markdown prose & comments and is strictly idempotent
    let md = td.join("statute.law.md");
    std::fs::write(
        &md,
        "# Title\n\nKeep   exact   prose.\n\n```juris\n// keep me\npure rule   f(x:Int)->Int{\nx+1 // inline\n}\n```\n",
    )
    .unwrap();
    let chk_before = run_cli(&["fmt", "--check", md.to_str().unwrap()]);
    assert_eq!(chk_before.status.code(), Some(2));
    let fmt_run = run_cli(&["fmt", md.to_str().unwrap()]);
    assert!(fmt_run.status.success());
    let chk_after = run_cli(&["fmt", "--check", md.to_str().unwrap()]);
    assert!(chk_after.status.success());
    let valid_run = run_cli(&["check", md.to_str().unwrap()]);
    assert!(valid_run.status.success());
    let text = std::fs::read_to_string(&md).unwrap();
    assert!(text.contains("Keep   exact   prose."));
    assert!(text.contains("// keep me"));
    assert!(text.contains("// inline"));

    // 2. Cross-file multi-span diagnostic (`E0302`)
    std::fs::write(
        td.join("floor.law"),
        "authority Statute(State) non_derogable;\npure rule floor_rule(x: Bool) -> Bool { x }\n",
    )
    .unwrap();
    std::fs::write(
        td.join("override.law"),
        "import \"./floor.law\";\nauthority Contract;\npure rule bad(x: Bool) -> Bool overrides floor_rule { false }\n",
    )
    .unwrap();
    let ms = run_cli(&["check", td.join("override.law").to_str().unwrap()]);
    assert!(!ms.status.success());
    let ms_stderr = String::from_utf8_lossy(&ms.stderr);
    assert!(
        ms_stderr.contains("E0302")
            && ms_stderr.contains("note:")
            && ms_stderr.contains("floor.law")
    );

    // 3. Multi-error parser recovery reports all top-level syntax errors in one pass
    let broken = td.join("broken.law");
    std::fs::write(
        &broken,
        "pure rule err_one(x: Int -> Int { x }\npure rule ok_mid(x: Int) -> Int { x }\npure rule err_two(y: Bool) -> { y }\n",
    )
    .unwrap();
    let rec = run_cli(&["check", broken.to_str().unwrap()]);
    assert!(!rec.status.success());
    let rec_stderr = String::from_utf8_lossy(&rec.stderr);
    assert!(rec_stderr.contains("err_one") && rec_stderr.contains("err_two"));

    let _ = std::fs::remove_dir_all(&td);
}

#[test]
fn cli_lint_usc_dir_lazy_loading_bills_dir_and_markdown_report() {
    let td = make_temp_dir("usc_dir_sweep");
    let usc_dir = td.join("usc");
    let bills_dir = td.join("bills");
    std::fs::create_dir_all(&usc_dir).unwrap();
    std::fs::create_dir_all(&bills_dir).unwrap();

    // Two synthetic OLRC U.S. Code titles (including mixed-case appendix naming `usc05A.xml`)
    std::fs::write(
        usc_dir.join("usc22.xml"),
        r#"<?xml version="1.0" encoding="UTF-8"?>
<uscDoc xmlns="http://xml.house.gov/schemas/uslm/1.0">
  <main>
    <title identifier="/us/usc/t22">
      <section identifier="/us/usc/t22/s3902"><num value="3902">§ 3902.</num><heading>Defs</heading>
        <paragraph identifier="/us/usc/t22/s3902/2"><num value="2">(2)</num><content>agency</content></paragraph>
        <paragraph identifier="/us/usc/t22/s3902/3"><num value="3">(3)</num><content>chief of mission</content></paragraph>
      </section>
      <section identifier="/us/usc/t22/s4341"><num value="4341">§ 4341.</num><heading>Missions</heading>
        <paragraph identifier="/us/usc/t22/s4341/4"><num value="4">(4)</num><content>See <ref href="/us/usc/t22/s3902/3">section 3902(3)</ref>.</content></paragraph>
      </section>
    </title>
  </main>
</uscDoc>"#,
    )
    .unwrap();
    std::fs::write(
        usc_dir.join("usc05A.xml"),
        r#"<?xml version="1.0" encoding="UTF-8"?>
<uscDoc xmlns="http://xml.house.gov/schemas/uslm/1.0">
  <main>
    <title identifier="/us/usc/t5a">
      <section identifier="/us/usc/t5a/s1"><num value="1">§ 1.</num><heading>Appendix</heading><content>Clean.</content></section>
    </title>
  </main>
</uscDoc>"#,
    )
    .unwrap();

    let bill_bad = bills_dir.join("hr_redirect.xml");
    std::fs::write(
        &bill_bad,
        r#"<?xml version="1.0" encoding="UTF-8"?>
<bill>
  <form><legis-num>H. R. 9086</legis-num></form>
  <legis-body>
    <section id="S1"><enum>1.</enum><header>Redirect</header>
      <text>Section 102 (<external-xref legal-doc="usc" parsable-cite="usc/22/3902">22 U.S.C. 3902</external-xref>) is amended—</text>
      <paragraph id="S1P1"><enum>(1)</enum><text>by redesignating paragraph (3) as paragraph (4); and</text></paragraph>
      <paragraph id="S1P2"><enum>(2)</enum><text>by inserting after paragraph (2) the following:</text>
        <quoted-block><paragraph><enum>(3)</enum><text>committees</text></paragraph></quoted-block>
      </paragraph>
    </section>
  </legis-body>
</bill>"#,
    )
    .unwrap();
    std::fs::write(
        bills_dir.join("hr_clean.xml"),
        r#"<?xml version="1.0" encoding="UTF-8"?>
<bill>
  <form><legis-num>H. R. 100</legis-num></form>
  <legis-body>
    <section id="S1"><enum>1.</enum><header>Clean</header><text>No amendments.</text></section>
  </legis-body>
</bill>"#,
    )
    .unwrap();

    // 1. `--usc-dir` standalone full-code sweep + `--report-md`
    let usc_md = td.join("usc_report.md");
    let out_usc = run_cli(&[
        "lint",
        "--usc-dir",
        usc_dir.to_str().unwrap(),
        "--report-md",
        usc_md.to_str().unwrap(),
        "--json",
    ]);
    assert!(out_usc.status.success());
    let j_usc: serde_json::Value = serde_json::from_slice(&out_usc.stdout).unwrap();
    assert_eq!(j_usc["mode"], "usc-dir");
    assert_eq!(j_usc["items_checked"], 2);
    assert_eq!(j_usc["total_findings"], 0);
    assert!(
        std::fs::read_to_string(&usc_md)
            .unwrap()
            .contains("usc05A.xml")
    );

    // 2. `--usc-dir` + `--bill` lazy title loading
    let out_one = run_cli(&[
        "lint",
        "--usc-dir",
        usc_dir.to_str().unwrap(),
        "--bill",
        bill_bad.to_str().unwrap(),
        "--json",
    ]);
    assert_eq!(out_one.status.code(), Some(2));
    let j_one: serde_json::Value = serde_json::from_slice(&out_one.stdout).unwrap();
    assert_eq!(j_one["findings"].as_array().unwrap().len(), 1);
    assert_eq!(j_one["findings"][0]["code"], "L010");

    // 3. `--usc-dir` + `--bills-dir` batch sweep + `--report-md`
    let bills_md = td.join("bills_report.md");
    let out_batch = run_cli(&[
        "lint",
        "--usc-dir",
        usc_dir.to_str().unwrap(),
        "--bills-dir",
        bills_dir.to_str().unwrap(),
        "--report-md",
        bills_md.to_str().unwrap(),
        "--json",
    ]);
    assert_eq!(out_batch.status.code(), Some(2));
    let j_batch: serde_json::Value = serde_json::from_slice(&out_batch.stdout).unwrap();
    assert_eq!(j_batch["mode"], "bills-against-usc-dir");
    assert_eq!(j_batch["items_checked"], 2);
    assert_eq!(j_batch["items_with_findings"], 1);
    assert_eq!(j_batch["counts_by_code"]["L010"], 1);
    let md_txt = std::fs::read_to_string(&bills_md).unwrap();
    assert!(md_txt.contains("hr_redirect.xml") && md_txt.contains("L010"));

    let _ = std::fs::remove_dir_all(&td);
}
