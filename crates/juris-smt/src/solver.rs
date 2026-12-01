use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::io::Write;
use std::process::{Command, Stdio};

/// Available SMT-LIB2 solver execution backends.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum SolverEngine {
    /// Native `z3` binary on `PATH`.
    NativeZ3,
    /// Native `cvc5` binary on `PATH`.
    NativeCvc5,
    /// `z3-solver` Python package invoked via `uv`.
    UvPythonZ3,
    /// Offline fallback when no external SMT solver is installed.
    PureRustFallback,
}

impl std::fmt::Display for SolverEngine {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::NativeZ3 => write!(f, "z3"),
            Self::NativeCvc5 => write!(f, "cvc5"),
            Self::UvPythonZ3 => write!(f, "z3-solver (via uv)"),
            Self::PureRustFallback => write!(f, "pure-rust bounded fallback"),
        }
    }
}

/// Raw satisfiability status returned by an SMT solver invocation.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub enum SmtStatus {
    /// Formula is unsatisfiable (proves the negated universal property).
    Unsat,
    /// Formula is satisfiable with concrete model assignments.
    Sat(BTreeMap<String, String>),
    /// Solver returned `unknown` or was unavailable.
    Unknown(String),
}

/// Complete record of a single SMT-LIB2 solver run.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SmtRunResult {
    /// Backend that executed the query.
    pub engine: SolverEngine,
    /// Satisfiability status and optional model.
    pub status: SmtStatus,
    /// Full SMT-LIB2 script submitted.
    pub smt2_script: String,
}

/// Auto-discover the best available SMT-LIB2 solver on this machine.
pub fn detect_solver() -> SolverEngine {
    if command_exists("z3", &["--version"]) {
        return SolverEngine::NativeZ3;
    }
    if command_exists("cvc5", &["--version"]) {
        return SolverEngine::NativeCvc5;
    }
    if uv_z3_available() {
        return SolverEngine::UvPythonZ3;
    }
    SolverEngine::PureRustFallback
}

fn command_exists(bin: &str, args: &[&str]) -> bool {
    Command::new(bin)
        .args(args)
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|s| s.success())
}

fn find_uv_bin() -> Option<String> {
    if command_exists("uv", &["--version"]) {
        return Some("uv".to_string());
    }
    if let Ok(home) = std::env::var("HOME") {
        let local_uv = format!("{home}/.local/bin/uv");
        if command_exists(&local_uv, &["--version"]) {
            return Some(local_uv);
        }
    }
    None
}

fn uv_z3_available() -> bool {
    let Some(uv) = find_uv_bin() else {
        return false;
    };
    Command::new(uv)
        .args(["run", "--with", "z3-solver", "python3", "-c", "import z3"])
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .is_ok_and(|s| s.success())
}

/// Run an SMT-LIB2 script on the detected solver backend.
pub fn run_smt2(script: &str, tracked_vars: &[String]) -> SmtRunResult {
    let engine = detect_solver();
    let status = match engine {
        SolverEngine::NativeZ3 => run_native_cli("z3", &["-in"], script, tracked_vars),
        SolverEngine::NativeCvc5 => run_native_cli(
            "cvc5",
            &["--lang", "smt2", "--produce-models"],
            script,
            tracked_vars,
        ),
        SolverEngine::UvPythonZ3 => run_uv_python_z3(script, tracked_vars),
        SolverEngine::PureRustFallback => {
            SmtStatus::Unknown("no external SMT solver installed".to_string())
        }
    };
    SmtRunResult {
        engine,
        status,
        smt2_script: script.to_string(),
    }
}

fn run_native_cli(bin: &str, args: &[&str], script: &str, tracked_vars: &[String]) -> SmtStatus {
    let mut child = match Command::new(bin)
        .args(args)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
    {
        Ok(c) => c,
        Err(e) => return SmtStatus::Unknown(format!("failed to spawn {bin}: {e}")),
    };

    if let Some(mut stdin) = child.stdin.take() {
        let _ = stdin.write_all(script.as_bytes());
    }

    let output = match child.wait_with_output() {
        Ok(o) => o,
        Err(e) => return SmtStatus::Unknown(format!("failed waiting on {bin}: {e}")),
    };
    let stdout = String::from_utf8_lossy(&output.stdout);
    let mut lines = stdout.lines().map(str::trim).filter(|l| !l.is_empty());
    match lines.next() {
        Some("unsat") => SmtStatus::Unsat,
        Some("sat") => SmtStatus::Sat(parse_smt_model(&stdout, tracked_vars)),
        other => SmtStatus::Unknown(format!(
            "{bin} returned {:?}: {}",
            other,
            String::from_utf8_lossy(&output.stderr)
        )),
    }
}

fn run_uv_python_z3(script: &str, tracked_vars: &[String]) -> SmtStatus {
    let Some(uv) = find_uv_bin() else {
        return SmtStatus::Unknown("uv not found".to_string());
    };

    let filtered_script: String = script
        .lines()
        .filter(|l| {
            let t = l.trim();
            t != "(check-sat)" && t != "(get-model)"
        })
        .collect::<Vec<_>>()
        .join("\n");

    let py_bridge = r#"
import sys, json, z3
payload = json.loads(sys.stdin.read())
smt2 = payload["smt2"]
tracked = set(payload["tracked"])
s = z3.Solver()
assertions = z3.parse_smt2_string(smt2)
s.add(assertions)
res = s.check()
if res == z3.unsat:
    print(json.dumps({"status": "unsat"}))
elif res == z3.sat:
    m = s.model()
    out = {}
    for d in m.decls():
        name = d.name()
        if not tracked or name in tracked:
            val = m[d]
            if z3.is_rational_value(val):
                out[name] = val.as_decimal(6).rstrip('?')
            else:
                out[name] = str(val)
    print(json.dumps({"status": "sat", "model": out}))
else:
    print(json.dumps({"status": "unknown", "reason": str(res)}))
"#;

    let payload = serde_json::json!({
        "smt2": filtered_script,
        "tracked": tracked_vars,
    });

    let mut child = match Command::new(uv)
        .args(["run", "--with", "z3-solver", "python3", "-c", py_bridge])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
    {
        Ok(c) => c,
        Err(e) => return SmtStatus::Unknown(format!("failed to spawn uv z3 bridge: {e}")),
    };

    if let Some(mut stdin) = child.stdin.take() {
        let _ = stdin.write_all(payload.to_string().as_bytes());
    }

    let output = match child.wait_with_output() {
        Ok(o) => o,
        Err(e) => return SmtStatus::Unknown(format!("failed waiting on uv z3 bridge: {e}")),
    };

    let stdout = String::from_utf8_lossy(&output.stdout);
    let last_json = stdout
        .lines()
        .rev()
        .find(|l| l.trim_start().starts_with('{'))
        .unwrap_or("");
    let parsed: serde_json::Value = match serde_json::from_str(last_json) {
        Ok(v) => v,
        Err(e) => {
            return SmtStatus::Unknown(format!(
                "invalid JSON from z3 bridge ({e}): stdout={stdout} stderr={}",
                String::from_utf8_lossy(&output.stderr)
            ));
        }
    };

    match parsed.get("status").and_then(serde_json::Value::as_str) {
        Some("unsat") => SmtStatus::Unsat,
        Some("sat") => {
            let mut model = BTreeMap::new();
            if let Some(obj) = parsed.get("model").and_then(serde_json::Value::as_object) {
                for (k, v) in obj {
                    if let Some(sv) = v.as_str() {
                        model.insert(k.clone(), sv.to_string());
                    }
                }
            }
            SmtStatus::Sat(model)
        }
        _ => SmtStatus::Unknown(
            parsed
                .get("reason")
                .and_then(serde_json::Value::as_str)
                .unwrap_or("unknown")
                .to_string(),
        ),
    }
}

fn parse_smt_model(stdout: &str, tracked_vars: &[String]) -> BTreeMap<String, String> {
    let mut map = BTreeMap::new();
    let lines: Vec<&str> = stdout.lines().collect();
    for (idx, line) in lines.iter().enumerate() {
        let t = line.trim();
        if let Some(rest) = t.strip_prefix("(define-fun ")
            && let Some(name) = rest.split_whitespace().next()
            && (tracked_vars.is_empty() || tracked_vars.iter().any(|tv| tv == name))
            && let Some(val_line) = lines.get(idx + 1)
        {
            let cleaned = val_line.trim().trim_end_matches(')').trim().to_string();
            map.insert(name.to_string(), cleaned);
        }
    }
    map
}
