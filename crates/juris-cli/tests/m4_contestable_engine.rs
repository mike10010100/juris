#![allow(clippy::unwrap_used, clippy::expect_used)]

use juris_core::check_program;
use juris_eval::{EvalOptions, IntakeStatus, next_questions};
use juris_syntax::parse_source;
use std::io::{Read, Write};
use std::net::{TcpListener, TcpStream};
use std::path::PathBuf;
use std::process::{Command, Stdio};
use std::thread;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

fn juris_bin() -> &'static str {
    env!("CARGO_BIN_EXE_juris")
}

fn temp_dir(prefix: &str) -> PathBuf {
    let nanos = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir = std::env::temp_dir().join(format!("juris_{prefix}_{}_{nanos}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn http_request(
    port: u16,
    method: &str,
    path: &str,
    body: Option<&str>,
) -> (u16, serde_json::Value) {
    let mut stream = TcpStream::connect(("127.0.0.1", port)).expect("connect to juris serve");
    stream
        .set_read_timeout(Some(Duration::from_secs(15)))
        .unwrap();
    let payload = body.unwrap_or("");
    let req = format!(
        "{method} {path} HTTP/1.1\r\nHost: 127.0.0.1:{port}\r\nContent-Type: application/json\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{payload}",
        payload.len()
    );
    stream.write_all(req.as_bytes()).unwrap();
    stream.flush().unwrap();

    let mut raw = String::new();
    stream.read_to_string(&mut raw).unwrap();
    let (head, body_part) = raw
        .split_once("\r\n\r\n")
        .expect("valid HTTP response headers");
    let status = head
        .lines()
        .next()
        .and_then(|l| l.split_whitespace().nth(1))
        .and_then(|s| s.parse::<u16>().ok())
        .expect("HTTP status code");
    let json: serde_json::Value =
        serde_json::from_str(body_part.trim()).expect("JSON response body");
    (status, json)
}

#[test]
fn kleene_minimal_fact_intake_short_circuits_irrelevant_questions() {
    let src = r#"
enum FilingStatus { Single, MarriedFilingSeparately }

struct Household {
    status: FilingStatus,
    investment_income: Money<USD>,
    earned_income: Money<USD>,
    num_children: Int,
}

#[cite("26 U.S.C. § 32 (model)")]
pure rule eitc_eligibility(h: Household) -> Money<USD> {
    require h.status != FilingStatus::MarriedFilingSeparately else return $0.00;
    require h.investment_income <= $11_600.00 else return $0.00;
    if h.earned_income > $0.00 && h.num_children >= 1 {
        $3_500.00
    } else {
        $600.00
    }
}
"#;
    let checked = check_program(&parse_source(src, "intake.law").unwrap()).unwrap();

    // Step 1: With empty inputs `{}`, Kleene stops at the FIRST `require` guard (`h.status`) — NOT asking earned_income or num_children!
    let empty = serde_json::Map::new();
    let step1 = next_questions(&checked, "eitc_eligibility", &empty, EvalOptions::default())
        .expect("step 1");
    assert!(!step1.done);
    assert_eq!(step1.status, IntakeStatus::NeedsInput);
    assert_eq!(step1.next_questions.len(), 1);
    assert_eq!(step1.next_questions[0].field, "h.status");
    assert_eq!(step1.next_questions[0].input_kind, "enum");
    assert_eq!(step1.next_questions[0].choices.len(), 2);

    // Step 2a: Answering `MarriedFilingSeparately` IMMEDIATELY short-circuits to `$0.00`, skipping 3 questions!
    let mut disqualified = serde_json::Map::new();
    disqualified.insert(
        "h".to_string(),
        serde_json::json!({"status": "FilingStatus::MarriedFilingSeparately"}),
    );
    let short_circuit = next_questions(
        &checked,
        "eitc_eligibility",
        &disqualified,
        EvalOptions::default(),
    )
    .expect("short circuit");
    assert!(short_circuit.done);
    assert_eq!(short_circuit.status, IntakeStatus::Resolved);
    assert_eq!(short_circuit.outcome.as_deref(), Some("$0.00"));
    assert_eq!(short_circuit.skipped_questions_count, 3);

    // Step 2b: Answering `Single` advances to ONLY `h.investment_income`!
    let mut single = serde_json::Map::new();
    single.insert(
        "h".to_string(),
        serde_json::json!({"status": "FilingStatus::Single"}),
    );
    let step2 = next_questions(
        &checked,
        "eitc_eligibility",
        &single,
        EvalOptions::default(),
    )
    .expect("step 2");
    assert!(!step2.done);
    assert_eq!(step2.next_questions.len(), 1);
    assert_eq!(step2.next_questions[0].field, "h.investment_income");

    // Verify unresolved `safe_harbor` inputs ask missing facts BEFORE escalating to `NeedsAdjudication`
    let sh_src = r#"
authority Statute(Federal);
adjudicator TaxCourt;
enum Cat { Payroll, Entertainment }
struct Exp { amount: Money<USD>, cat: Cat }

rule deduct(e: Exp) -> Money<USD> ! Discretionary<TaxCourt> {
    require e.amount > $0.00 else return $0.00;
    let ok = discretionary("IRC §162(a)")
        adjudicator TaxCourt
        returns Bool
        factors ["ordinary"]
    {
        safe_harbor "Payroll" when e.cat == Cat::Payroll && e.amount <= $250_000.00 => true;
        ask("Ordinary?")
    };
    if ok { e.amount } else { $0.00 }
}
"#;
    let sh_checked = check_program(&parse_source(sh_src, "sh_intake.law").unwrap()).unwrap();
    let mut only_amt = serde_json::Map::new();
    only_amt.insert("e".to_string(), serde_json::json!({"amount": "$12000.00"}));
    let sh_step = next_questions(&sh_checked, "deduct", &only_amt, EvalOptions::default())
        .expect("safe harbor intake step");
    assert!(
        !sh_step.done,
        "must ask unresolved safe_harbor dep `e.cat` before escalating"
    );
    assert_eq!(sh_step.status, IntakeStatus::NeedsInput);
    assert_eq!(sh_step.next_questions[0].field, "e.cat");

    // Answering Payroll resolves deterministically via safe harbor; Entertainment escalates to TaxCourt
    let mut payroll = serde_json::Map::new();
    payroll.insert(
        "e".to_string(),
        serde_json::json!({"amount": "$12000.00", "cat": "Cat::Payroll"}),
    );
    let sh_ok = next_questions(&sh_checked, "deduct", &payroll, EvalOptions::default())
        .expect("payroll safe harbor");
    assert!(sh_ok.done);
    assert_eq!(sh_ok.status, IntakeStatus::Resolved);
    assert_eq!(sh_ok.outcome.as_deref(), Some("$12000.00"));

    let mut ent = serde_json::Map::new();
    ent.insert(
        "e".to_string(),
        serde_json::json!({"amount": "$12000.00", "cat": "Cat::Entertainment"}),
    );
    let sh_adj = next_questions(&sh_checked, "deduct", &ent, EvalOptions::default())
        .expect("entertainment adjudication");
    assert!(sh_adj.done);
    assert_eq!(sh_adj.status, IntakeStatus::NeedsAdjudication);
}

#[test]
fn live_juris_serve_handles_health_schema_intake_decide_and_z3_recourse() {
    let tmp = temp_dir("serve");
    let law_path = tmp.join("benefits.law");
    std::fs::write(
        &law_path,
        r#"
#[cite("42 U.S.C. § 999 (model)")]
pure rule grant_eligible(age: Int in 0..=120, income: Money<USD> in $0.00..=$200_000.00, resident: Bool) -> Bool {
    require age >= 18 else return false;
    income <= $50_000.00 && resident
}
"#,
    )
    .unwrap();

    // Reserve an available ephemeral port, release it, and launch `juris serve`
    let probe = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = probe.local_addr().unwrap().port();
    drop(probe);

    let mut child = Command::new(juris_bin())
        .args([
            "serve",
            law_path.to_str().unwrap(),
            "--bind",
            &format!("127.0.0.1:{port}"),
        ])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .expect("spawn juris serve");

    // Wait briefly for server readiness
    let mut ready = false;
    for _ in 0..40 {
        if TcpStream::connect(("127.0.0.1", port)).is_ok() {
            ready = true;
            break;
        }
        thread::sleep(Duration::from_millis(50));
    }
    assert!(ready, "juris serve did not start listening on port {port}");

    // 1. GET /health
    let (st, health) = http_request(port, "GET", "/health", None);
    assert_eq!(st, 200);
    assert_eq!(health["ok"], true);
    assert_eq!(health["rules"], 1);

    // 2. GET /schema
    let (st, schema) = http_request(port, "GET", "/schema", None);
    assert_eq!(st, 200);
    assert_eq!(schema["rules"][0]["name"], "grant_eligible");
    assert_eq!(schema["rules"][0]["fields"].as_array().unwrap().len(), 3);

    // 3. POST /intake (empty -> asks ONLY `age`; age=16 -> short-circuits `false` skipping income & resident!)
    let (st, intake1) = http_request(
        port,
        "POST",
        "/intake",
        Some(r#"{"rule":"grant_eligible","inputs":{}}"#),
    );
    assert_eq!(st, 200);
    assert_eq!(intake1["intake"]["done"], false);
    assert_eq!(intake1["intake"]["next_questions"][0]["field"], "age");

    let (st, intake2) = http_request(
        port,
        "POST",
        "/intake",
        Some(r#"{"rule":"grant_eligible","inputs":{"age":16}}"#),
    );
    assert_eq!(st, 200);
    assert_eq!(intake2["intake"]["done"], true);
    assert_eq!(intake2["intake"]["outcome"], "false");
    assert_eq!(intake2["intake"]["skipped_questions_count"], 2);

    // 4. POST /decide (full facts -> exact determination + controlling citation)
    let (st, decide) = http_request(
        port,
        "POST",
        "/decide",
        Some(
            r#"{"rule":"grant_eligible","inputs":{"age":25,"income":"$65000.00","resident":true}}"#,
        ),
    );
    assert_eq!(st, 200);
    assert_eq!(decide["status"], "Resolved");
    assert_eq!(decide["value"], "false");
    assert!(
        decide["controlling_citations"]
            .as_array()
            .unwrap()
            .iter()
            .any(|c| c.as_str().unwrap_or("").contains("42 U.S.C."))
    );

    // 5. POST /recourse (Z3 counterfactual abduction: how can applicant flip `false` -> `true`?)
    let (st, recourse) = http_request(
        port,
        "POST",
        "/recourse",
        Some(
            r#"{"rule":"grant_eligible","inputs":{"age":25,"income":"$65000.00","resident":true}}"#,
        ),
    );
    assert_eq!(st, 200);
    assert_eq!(recourse["ok"], true);
    let paths = recourse["report"]["challenge_paths"].as_array().unwrap();
    assert!(
        !paths.is_empty(),
        "expected Z3 counterfactual recourse path to flip income <= $50,000: {recourse}"
    );

    let _ = child.kill();
    let _ = child.wait();
    let _ = std::fs::remove_dir_all(&tmp);
}

#[test]
fn compile_package_emits_executable_python_typescript_and_rust_sdks_with_z3_tests() {
    let tmp = temp_dir("sdk_pkgs");
    let law_path = tmp.join("tax_credit.law");
    std::fs::write(
        &law_path,
        r#"
enum FilingStatus { Single, Joint }

struct Taxpayer {
    status: FilingStatus,
    gross: Money<USD> in $0.00..=$100_000.00,
    inv: Money<USD> in $0.00..=$50_000.00,
}

#[cite("26 U.S.C. § 32(i) (model)")]
pure rule credit_amount(t: Taxpayer) -> Money<USD> {
    require t.inv <= $11_600.00 else return $0.00;
    let cap = match t.status {
        FilingStatus::Single => $50_000.00,
        FilingStatus::Joint => $75_000.00,
    };
    if t.gross <= cap { $2_500.00 } else { $0.00 }
}
"#,
    )
    .unwrap();

    // 1. Emit & EXECUTE Python SDK package with bundled Z3 boundary tests!
    let py_dir = tmp.join("py_tax_sdk");
    let py_gen = Command::new(juris_bin())
        .args([
            "compile",
            law_path.to_str().unwrap(),
            "--target",
            "python",
            "--package",
            py_dir.to_str().unwrap(),
        ])
        .output()
        .expect("run juris compile --target python --package");
    assert!(
        py_gen.status.success(),
        "python package gen failed: {}",
        String::from_utf8_lossy(&py_gen.stderr)
    );
    assert!(py_dir.join("pyproject.toml").is_file());
    assert!(py_dir.join("tests/test_rules.py").is_file());

    let py_test = Command::new("python3")
        .args(["-m", "unittest", "discover", "-s", "tests", "-v"])
        .current_dir(&py_dir)
        .env("PYTHONPATH", "src")
        .output()
        .expect("run python3 unittest on generated SDK");
    assert!(
        py_test.status.success(),
        "generated Python SDK tests failed:\nstdout: {}\nstderr: {}",
        String::from_utf8_lossy(&py_test.stdout),
        String::from_utf8_lossy(&py_test.stderr)
    );

    // 2. Emit & EXECUTE TypeScript SDK package with bundled Z3 boundary tests!
    let ts_dir = tmp.join("ts_tax_sdk");
    let ts_gen = Command::new(juris_bin())
        .args([
            "compile",
            law_path.to_str().unwrap(),
            "--target",
            "typescript",
            "--package",
            ts_dir.to_str().unwrap(),
        ])
        .output()
        .expect("run juris compile --target typescript --package");
    assert!(
        ts_gen.status.success(),
        "ts package gen failed: {}",
        String::from_utf8_lossy(&ts_gen.stderr)
    );
    assert!(ts_dir.join("package.json").is_file());
    assert!(ts_dir.join("tsconfig.json").is_file());
    assert!(ts_dir.join("tests/rules.test.ts").is_file());

    let node_test = Command::new("node")
        .args(["--test", "tests/rules.test.ts"])
        .current_dir(&ts_dir)
        .output();
    if let Ok(out) = node_test {
        // Node 22.6+ supports native TS stripping; assert pass when supported
        let stderr = String::from_utf8_lossy(&out.stderr);
        if !stderr.contains("ERR_UNKNOWN_FILE_EXTENSION") {
            assert!(
                out.status.success(),
                "generated TypeScript SDK tests failed:\nstdout: {}\nstderr: {stderr}",
                String::from_utf8_lossy(&out.stdout)
            );
        }
    }

    // 3. Emit & EXECUTE Rust SDK crate with bundled Z3 boundary tests!
    let rs_dir = tmp.join("rs_tax_sdk");
    let rs_gen = Command::new(juris_bin())
        .args([
            "compile",
            law_path.to_str().unwrap(),
            "--target",
            "rust",
            "--package",
            rs_dir.to_str().unwrap(),
        ])
        .output()
        .expect("run juris compile --target rust --package");
    assert!(
        rs_gen.status.success(),
        "rust package gen failed: {}",
        String::from_utf8_lossy(&rs_gen.stderr)
    );
    assert!(rs_dir.join("Cargo.toml").is_file());
    let rs_bin = tmp.join("rs_tax_sdk_tests");
    let rustc_out = Command::new("rustc")
        .args([
            "--edition",
            "2024",
            "--test",
            rs_dir.join("src/lib.rs").to_str().unwrap(),
            "-o",
            rs_bin.to_str().unwrap(),
        ])
        .output()
        .expect("compile generated Rust SDK tests");
    assert!(
        rustc_out.status.success(),
        "generated Rust SDK failed to compile:\n{}",
        String::from_utf8_lossy(&rustc_out.stderr)
    );
    let rs_run = Command::new(&rs_bin)
        .output()
        .expect("run generated Rust SDK tests");
    assert!(
        rs_run.status.success(),
        "generated Rust SDK tests failed:\n{}",
        String::from_utf8_lossy(&rs_run.stdout)
    );

    let _ = std::fs::remove_dir_all(&tmp);
}
