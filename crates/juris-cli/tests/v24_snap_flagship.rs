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

fn snap_law_path() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../examples/14_federal_snap_eligibility/snap_2026_eligibility.law.md")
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
fn snap_flagship_check_test_verify_lean_hunt_attest_and_report() {
    let snap = snap_law_path();
    assert!(snap.is_file(), "missing Showcase 14 at {}", snap.display());
    let snap_str = snap.to_str().unwrap();

    // 1. juris check + test
    let test_out = Command::new(juris_bin())
        .args(["test", snap_str])
        .output()
        .expect("run juris test");
    assert!(
        test_out.status.success(),
        "juris test failed:\n{}\n{}",
        String::from_utf8_lossy(&test_out.stdout),
        String::from_utf8_lossy(&test_out.stderr)
    );
    let test_stdout = String::from_utf8_lossy(&test_out.stdout);
    assert!(
        test_stdout.contains("6/6 passed"),
        "expected 6/6 SNAP tests passed: {test_stdout}"
    );

    // 2. juris verify (Z3 SMT: 8/8 proved)
    let verify_out = Command::new(juris_bin())
        .args(["verify", snap_str])
        .output()
        .expect("run juris verify");
    assert!(
        verify_out.status.success(),
        "juris verify failed:\n{}\n{}",
        String::from_utf8_lossy(&verify_out.stdout),
        String::from_utf8_lossy(&verify_out.stderr)
    );
    let verify_stdout = String::from_utf8_lossy(&verify_out.stdout);
    assert!(
        verify_stdout.contains("8/8 proved"),
        "expected 8/8 Z3 SNAP proofs: {verify_stdout}"
    );

    // 3. juris export --target lean4 --verify (when lean available or JURIS_REQUIRE_LEAN=1)
    let lean_out = Command::new(juris_bin())
        .args(["export", snap_str, "--target", "lean4", "--verify"])
        .output()
        .expect("run juris export --target lean4 --verify");
    let lean_stderr = String::from_utf8_lossy(&lean_out.stderr);
    let lean_stdout = String::from_utf8_lossy(&lean_out.stdout);
    let require_lean = std::env::var("JURIS_REQUIRE_LEAN").is_ok_and(|v| v == "1");
    if require_lean || !lean_stderr.contains("lean_available=false") {
        assert!(
            lean_out.status.success(),
            "Lean 4.36 SNAP verification failed:\nstdout: {lean_stdout}\nstderr: {lean_stderr}"
        );
        assert!(
            lean_stdout.contains("0 errors, 0 `sorry`s")
                || lean_stderr.contains("0 errors, 0 `sorry`s"),
            "expected zero-sorry Lean 4 verification confirmation"
        );
    }

    // 4. juris hunt (automated cliff discovery)
    let hunt_out = Command::new(juris_bin())
        .args([
            "hunt",
            snap_str,
            "--rule",
            "snap_monthly_allotment",
            "--max-domain",
            "10000",
        ])
        .output()
        .expect("run juris hunt");
    assert!(
        hunt_out.status.success(),
        "juris hunt failed: {}",
        String::from_utf8_lossy(&hunt_out.stderr)
    );
    let hunt_stdout = String::from_utf8_lossy(&hunt_out.stdout);
    assert!(
        hunt_stdout.contains("BenefitCliff") && hunt_stdout.contains("Findings:"),
        "expected SNAP cliff findings from juris hunt: {hunt_stdout}"
    );

    // 5. juris attest (HTML worksheet + .law test synthesis) & juris report (HTML brief)
    let tmp = temp_dir("snap_artifacts");
    let attest_html = tmp.join("snap_attest.html");
    let attest_out = Command::new(juris_bin())
        .args([
            "attest",
            snap_str,
            "--rule",
            "snap_monthly_allotment",
            "--format",
            "html",
            "--output",
            attest_html.to_str().unwrap(),
        ])
        .output()
        .expect("run juris attest --format html");
    assert!(
        attest_out.status.success(),
        "juris attest html failed: {}",
        String::from_utf8_lossy(&attest_out.stderr)
    );
    let html_body = std::fs::read_to_string(&attest_html).unwrap();
    assert!(html_body.contains("snap_monthly_allotment"));
    assert!(html_body.contains("$24.00") || html_body.contains("24.00"));

    let attest_tests_out = Command::new(juris_bin())
        .args([
            "attest",
            snap_str,
            "--rule",
            "snap_monthly_allotment",
            "--format",
            "tests",
        ])
        .output()
        .expect("run juris attest --format tests");
    assert!(attest_tests_out.status.success());
    assert!(String::from_utf8_lossy(&attest_tests_out.stdout).contains("test \""));

    let report_html = tmp.join("snap_brief.html");
    let report_out = Command::new(juris_bin())
        .args([
            "report",
            snap_str,
            "--format",
            "html",
            "--output",
            report_html.to_str().unwrap(),
        ])
        .output()
        .expect("run juris report --format html");
    assert!(
        report_out.status.success(),
        "juris report html failed: {}",
        String::from_utf8_lossy(&report_out.stderr)
    );
    let brief = std::fs::read_to_string(&report_html).unwrap();
    assert!(brief.contains("StateSnapAgency"));
    assert!(brief.contains("7 U.S.C."));

    let _ = std::fs::remove_dir_all(&tmp);
}

#[test]
fn snap_flagship_kleene_adaptive_intake_skips_seven_irrelevant_fields() {
    let src = std::fs::read_to_string(snap_law_path()).expect("read Showcase 14");
    let checked = check_program(&parse_source(&src, "snap_2026_eligibility.law.md").unwrap())
        .expect("check Showcase 14");

    // Step 1: With empty inputs `{}`, Kleene asks only the asset-gate variables first.
    let empty = serde_json::Map::new();
    let step1 = next_questions(
        &checked,
        "snap_determination_with_good_cause",
        &empty,
        EvalOptions::default(),
    )
    .expect("step 1");
    assert!(!step1.done);
    let q_paths: Vec<&str> = step1
        .next_questions
        .iter()
        .map(|q| q.field.as_str())
        .collect();
    assert!(
        q_paths.contains(&"h.categorically_eligible")
            || q_paths.contains(&"h.countable_assets")
            || q_paths.contains(&"h.has_elderly_or_disabled"),
        "expected initial asset-gate questions, got {q_paths:?}"
    );
    assert!(
        !q_paths.contains(&"h.shelter_costs")
            && !q_paths.contains(&"h.dependent_care")
            && !q_paths.contains(&"h.elderly_or_disabled_medical_expenses")
            && !q_paths.contains(&"h.recent_voluntary_quit"),
        "Kleene should not ask deduction/work-quit questions before asset gate: {q_paths:?}"
    );

    // Step 2: Asset-ineligible non-elderly household short-circuits to $0.00, skipping 7 fields!
    let mut over_assets = serde_json::Map::new();
    over_assets.insert(
        "h".to_string(),
        serde_json::json!({
            "categorically_eligible": false,
            "has_elderly_or_disabled": false,
            "countable_assets": "$5000.00"
        }),
    );
    let step2 = next_questions(
        &checked,
        "snap_determination_with_good_cause",
        &over_assets,
        EvalOptions::default(),
    )
    .expect("step 2");
    assert!(step2.done, "expected immediate $0 resolution: {step2:?}");
    assert_eq!(step2.status, IntakeStatus::Resolved);
    assert_eq!(step2.outcome.as_deref(), Some("$0.00"));
    assert!(
        step2.skipped_questions_count >= 7,
        "expected >= 7 skipped SNAP fields, got {}",
        step2.skipped_questions_count
    );

    // Step 3: Eligible non-elderly applicant with voluntary quit suspends for StateSnapAgency!
    let mut vol_quit = serde_json::Map::new();
    vol_quit.insert(
        "h".to_string(),
        serde_json::json!({
            "household_size": 2,
            "categorically_eligible": false,
            "has_elderly_or_disabled": false,
            "countable_assets": "$500.00",
            "earned_income": "$0.00",
            "unearned_income": "$500.00",
            "legally_obligated_child_support": "$0.00",
            "dependent_care": "$0.00",
            "elderly_or_disabled_medical_expenses": "$0.00",
            "is_homeless": false,
            "shelter_costs": "$800.00",
            "recent_voluntary_quit": true,
            "has_work_registration_exemption": false
        }),
    );
    let step3 = next_questions(
        &checked,
        "snap_determination_with_good_cause",
        &vol_quit,
        EvalOptions::default(),
    )
    .expect("step 3");
    assert!(step3.done);
    assert_eq!(step3.status, IntakeStatus::NeedsAdjudication);
    let adj = step3.adjudication.expect("StateSnapAgency adjudication");
    assert_eq!(adj.adjudicator, "StateSnapAgency");
    assert_eq!(adj.factors.len(), 3);
}

#[test]
fn snap_flagship_serve_http_and_executable_sdks() {
    let snap = snap_law_path();
    let snap_str = snap.to_str().unwrap();

    // 1. Live `juris serve` TCP test on Showcase 14
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let port = listener.local_addr().unwrap().port();
    drop(listener);

    let mut child = Command::new(juris_bin())
        .args(["serve", snap_str, "--bind", &format!("127.0.0.1:{port}")])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .expect("spawn juris serve for SNAP");

    let mut ready = false;
    for _ in 0..50 {
        if TcpStream::connect(("127.0.0.1", port)).is_ok() {
            ready = true;
            break;
        }
        thread::sleep(Duration::from_millis(50));
    }
    assert!(ready, "juris serve did not bind on 127.0.0.1:{port}");

    let (st, health) = http_request(port, "GET", "/health", None);
    assert_eq!(st, 200);
    assert_eq!(health["ok"], true);

    // Adaptive intake short-circuit over HTTP
    let (st, intake) = http_request(
        port,
        "POST",
        "/intake",
        Some(
            r#"{"rule":"snap_determination_with_good_cause","inputs":{"h":{"categorically_eligible":false,"has_elderly_or_disabled":false,"countable_assets":"$5000.00"}}}"#,
        ),
    );
    assert_eq!(st, 200);
    assert_eq!(intake["intake"]["done"], true);
    assert_eq!(intake["intake"]["outcome"], "$0.00");
    assert!(
        intake["intake"]["skipped_questions_count"]
            .as_u64()
            .unwrap()
            >= 7
    );

    // Full determination of working 4-person family -> $641.00 with 7 U.S.C. citations
    let (st, decide) = http_request(
        port,
        "POST",
        "/decide",
        Some(
            r#"{"rule":"snap_monthly_allotment","event_date":"2026-09-30","inputs":{"h":{"household_size":4,"categorically_eligible":false,"has_elderly_or_disabled":false,"countable_assets":"$1200.00","earned_income":"$2800.00","unearned_income":"$0.00","legally_obligated_child_support":"$100.00","dependent_care":"$200.00","elderly_or_disabled_medical_expenses":"$0.00","is_homeless":false,"shelter_costs":"$1400.00","recent_voluntary_quit":false,"has_work_registration_exemption":false}}}"#,
        ),
    );
    assert_eq!(st, 200);
    assert_eq!(decide["status"], "Resolved");
    assert_eq!(decide["value"], "$641.00");
    assert_eq!(decide["event_date"], "2026-09-30");
    assert!(
        decide["controlling_citations"]
            .as_array()
            .unwrap()
            .iter()
            .any(|c| c.as_str().unwrap_or("").contains("7 U.S.C."))
    );

    // Day 1 of FY 2027 (2026-10-01) must reject expired FY 2026 SNAP tables!
    let (st_exp, exp_body) = http_request(
        port,
        "POST",
        "/decide",
        Some(
            r#"{"rule":"snap_monthly_allotment","event_date":"2026-10-01","inputs":{"h":{"household_size":4,"categorically_eligible":false,"has_elderly_or_disabled":false,"countable_assets":"$1200.00","earned_income":"$2800.00","unearned_income":"$0.00","legally_obligated_child_support":"$100.00","dependent_care":"$200.00","elderly_or_disabled_medical_expenses":"$0.00","is_homeless":false,"shelter_costs":"$1400.00","recent_voluntary_quit":false,"has_work_registration_exemption":false}}}"#,
        ),
    );
    assert_eq!(
        st_exp, 422,
        "expected HTTP 422 on expired FY 2026 table at 2026-10-01, got {st_exp}: {exp_body}"
    );

    let _ = child.kill();
    let _ = child.wait();

    // 2. Compile & execute Python, TypeScript, and Rust SDK packages directly from Showcase 14!
    let tmp = temp_dir("snap_sdks");

    let py_dir = tmp.join("snap_py");
    let py_gen = Command::new(juris_bin())
        .args([
            "compile",
            snap_str,
            "--target",
            "python",
            "--package",
            py_dir.to_str().unwrap(),
        ])
        .output()
        .expect("compile SNAP Python SDK");
    assert!(
        py_gen.status.success(),
        "SNAP python SDK gen failed: {}",
        String::from_utf8_lossy(&py_gen.stderr)
    );
    let py_test = Command::new("python3")
        .args(["-m", "unittest", "discover", "-s", "tests", "-v"])
        .current_dir(&py_dir)
        .env("PYTHONPATH", "src")
        .output()
        .expect("run SNAP python SDK tests");
    assert!(
        py_test.status.success(),
        "SNAP Python SDK tests failed:\nstdout: {}\nstderr: {}",
        String::from_utf8_lossy(&py_test.stdout),
        String::from_utf8_lossy(&py_test.stderr)
    );

    let ts_dir = tmp.join("snap_ts");
    let ts_gen = Command::new(juris_bin())
        .args([
            "compile",
            snap_str,
            "--target",
            "typescript",
            "--package",
            ts_dir.to_str().unwrap(),
        ])
        .output()
        .expect("compile SNAP TS SDK");
    assert!(
        ts_gen.status.success(),
        "SNAP TS SDK gen failed: {}",
        String::from_utf8_lossy(&ts_gen.stderr)
    );
    let node_test = Command::new("node")
        .args(["--test", "tests/rules.test.ts"])
        .current_dir(&ts_dir)
        .output();
    if let Ok(out) = node_test {
        let stderr = String::from_utf8_lossy(&out.stderr);
        if !stderr.contains("ERR_UNKNOWN_FILE_EXTENSION") {
            assert!(
                out.status.success(),
                "SNAP TypeScript SDK tests failed:\nstdout: {}\nstderr: {stderr}",
                String::from_utf8_lossy(&out.stdout)
            );
        }
    }

    let rs_dir = tmp.join("snap_rs");
    let rs_gen = Command::new(juris_bin())
        .args([
            "compile",
            snap_str,
            "--target",
            "rust",
            "--package",
            rs_dir.to_str().unwrap(),
        ])
        .output()
        .expect("compile SNAP Rust SDK");
    assert!(
        rs_gen.status.success(),
        "SNAP Rust SDK gen failed: {}",
        String::from_utf8_lossy(&rs_gen.stderr)
    );
    let rs_bin = tmp.join("snap_rs_tests");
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
        .expect("compile SNAP Rust SDK tests");
    assert!(
        rustc_out.status.success(),
        "SNAP Rust SDK failed to compile:\n{}",
        String::from_utf8_lossy(&rustc_out.stderr)
    );
    let rs_run = Command::new(&rs_bin)
        .output()
        .expect("run SNAP Rust SDK tests");
    assert!(
        rs_run.status.success(),
        "SNAP Rust SDK tests failed:\n{}",
        String::from_utf8_lossy(&rs_run.stdout)
    );

    let _ = std::fs::remove_dir_all(&tmp);
}
