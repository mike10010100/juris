use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::io::{BufRead, BufReader, Write};
use std::process::{Command, Stdio};
use std::sync::OnceLock;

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

/// Specification for a single SMT-LIB2 optimization (`maximize`/`minimize`) query.
#[derive(Debug, Clone)]
pub struct SmtOptimizeQuery {
    /// Complete SMT-LIB2 script defining declarations, assertions, and the objective symbol.
    pub smt2_body: String,
    /// Declared SMT constant representing the objective value (e.g., `"__juris_objective"`).
    pub objective_var: String,
    /// SMT sort of `objective_var` (`"Real"` or `"Int"`).
    pub objective_sort: String,
    /// `true` to maximize, `false` to minimize.
    pub maximize: bool,
    /// Tracked symbolic variables to extract from the optimal witness model.
    pub tracked_vars: Vec<String>,
}

/// Outcome of an SMT-LIB2 optimization run.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub enum SmtOptimizeStatus {
    /// Exact global optimum attained at a concrete feasible point.
    Optimal {
        /// Exact optimal value formatted as a clean decimal/integer string.
        value: String,
        /// Concrete witness assignments attaining the optimum.
        model: BTreeMap<String, String>,
    },
    /// Exact supremum or infimum approached asymptotically across a strict inequality (`± ε`).
    SupremumOrInfimum {
        /// Finite limiting optimal value as `ε -> 0+`.
        bound: String,
        /// Raw solver objective expression including the infinitesimal `epsilon` term.
        raw_bound: String,
        /// Concrete boundary witness assignments reported by the solver.
        model: BTreeMap<String, String>,
    },
    /// Objective is unbounded (`+oo` or `-oo`) under the given domain constraints.
    Unbounded {
        /// Unbounded symbol (`"+oo"` or `"-oo"`).
        bound: String,
    },
    /// Domain constraints are unsatisfiable (no feasible input exists).
    Unsat,
    /// Solver timed out, returned `unknown`, or backend does not support optimization.
    Unknown(String),
}

/// Complete record of a single SMT-LIB2 optimization run.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SmtOptimizeRunResult {
    /// Backend that executed the optimization query.
    pub engine: SolverEngine,
    /// Optimization status, value, and concrete witness model.
    pub status: SmtOptimizeStatus,
    /// Full SMT-LIB2 optimization script submitted.
    pub smt2_script: String,
}

/// Auto-discover the best available SMT-LIB2 solver on this machine (cached per process).
pub fn detect_solver() -> SolverEngine {
    static DETECTED: OnceLock<SolverEngine> = OnceLock::new();
    DETECTED
        .get_or_init(|| {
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
        })
        .clone()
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

const DEFAULT_SMT_TIMEOUT_MS: u64 = 25_000;

fn smt_timeout_ms() -> u64 {
    std::env::var("JURIS_SMT_TIMEOUT_MS")
        .ok()
        .and_then(|s| s.parse::<u64>().ok())
        .filter(|&ms| ms > 0)
        .unwrap_or(DEFAULT_SMT_TIMEOUT_MS)
}

/// Run an SMT-LIB2 script on the detected solver backend.
pub fn run_smt2(script: &str, tracked_vars: &[String]) -> SmtRunResult {
    let engine = detect_solver();
    let timeout_ms = smt_timeout_ms();
    let status = match engine {
        SolverEngine::NativeZ3 => {
            let t_arg = format!("-T:{}", timeout_ms.div_ceil(1000).max(1));
            run_native_cli("z3", &["-in", &t_arg], script, tracked_vars)
        }
        SolverEngine::NativeCvc5 => {
            let t_arg = format!("--tlimit={timeout_ms}");
            run_native_cli(
                "cvc5",
                &["--lang", "smt2", "--produce-models", &t_arg],
                script,
                tracked_vars,
            )
        }
        SolverEngine::UvPythonZ3 => run_uv_python_z3(script, tracked_vars, timeout_ms),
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

/// Run a batch of SMT-LIB2 scripts, amortizing Python/Z3 startup across all queries when using `uv`.
pub fn run_smt2_batch(queries: &[(String, Vec<String>)]) -> Vec<SmtRunResult> {
    if queries.is_empty() {
        return Vec::new();
    }
    let engine = detect_solver();
    let timeout_ms = smt_timeout_ms();
    match engine {
        SolverEngine::UvPythonZ3 => run_uv_python_z3_batch(queries, timeout_ms),
        _ => queries
            .iter()
            .map(|(script, tracked)| run_smt2(script, tracked))
            .collect(),
    }
}

fn run_uv_python_z3_batch(queries: &[(String, Vec<String>)], timeout_ms: u64) -> Vec<SmtRunResult> {
    let Some(uv) = find_uv_bin() else {
        return queries
            .iter()
            .map(|(script, _)| SmtRunResult {
                engine: SolverEngine::UvPythonZ3,
                status: SmtStatus::Unknown("uv not found".to_string()),
                smt2_script: script.clone(),
            })
            .collect();
    };

    let items: Vec<serde_json::Value> = queries
        .iter()
        .map(|(script, tracked)| {
            let filtered: String = script
                .lines()
                .filter(|l| {
                    let t = l.trim();
                    t != "(check-sat)" && t != "(get-model)"
                })
                .collect::<Vec<_>>()
                .join("\n");
            serde_json::json!({
                "smt2": filtered,
                "tracked": tracked,
                "timeout_ms": timeout_ms,
            })
        })
        .collect();

    #[allow(clippy::literal_string_with_formatting_args)]
    let py_bridge = r#"
import sys, json, z3
items = json.loads(sys.stdin.read())
results = []
for item in items:
    try:
        smt2 = item["smt2"]
        tracked = set(item["tracked"])
        timeout_ms = int(item.get("timeout_ms", 25000))
        s = z3.Solver()
        s.set("timeout", timeout_ms)
        assertions = z3.parse_smt2_string(smt2)
        s.add(assertions)
        res = s.check()
        if res == z3.unsat:
            results.append({"status": "unsat"})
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
            results.append({"status": "sat", "model": out})
        else:
            reason = s.reason_unknown() or str(res)
            results.append({"status": "unknown", "reason": f"{reason} (timeout={timeout_ms}ms)"})
    except Exception as exc:
        results.append({"status": "unknown", "reason": str(exc)})
print(json.dumps(results))
"#;

    let mut child = match Command::new(uv)
        .args(["run", "--with", "z3-solver", "python3", "-c", py_bridge])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
    {
        Ok(c) => c,
        Err(e) => {
            return queries
                .iter()
                .map(|(script, _)| SmtRunResult {
                    engine: SolverEngine::UvPythonZ3,
                    status: SmtStatus::Unknown(format!("failed to spawn uv z3 bridge: {e}")),
                    smt2_script: script.clone(),
                })
                .collect();
        }
    };

    if let Some(mut stdin) = child.stdin.take() {
        let _ = stdin.write_all(serde_json::Value::Array(items).to_string().as_bytes());
    }

    let output = match child.wait_with_output() {
        Ok(o) => o,
        Err(e) => {
            return queries
                .iter()
                .map(|(script, _)| SmtRunResult {
                    engine: SolverEngine::UvPythonZ3,
                    status: SmtStatus::Unknown(format!("failed waiting on uv z3 bridge: {e}")),
                    smt2_script: script.clone(),
                })
                .collect();
        }
    };

    let stdout = String::from_utf8_lossy(&output.stdout);
    let last_json = stdout
        .lines()
        .rev()
        .find(|l| l.trim_start().starts_with('['))
        .unwrap_or("");
    let parsed: Vec<serde_json::Value> = match serde_json::from_str(last_json) {
        Ok(v) => v,
        Err(e) => {
            let reason = format!(
                "invalid JSON array from z3 batch bridge ({e}): stdout={stdout} stderr={}",
                String::from_utf8_lossy(&output.stderr)
            );
            return queries
                .iter()
                .map(|(script, _)| SmtRunResult {
                    engine: SolverEngine::UvPythonZ3,
                    status: SmtStatus::Unknown(reason.clone()),
                    smt2_script: script.clone(),
                })
                .collect();
        }
    };

    queries
        .iter()
        .enumerate()
        .map(|(idx, (script, _))| {
            let status = parsed.get(idx).map_or_else(
                || SmtStatus::Unknown("missing batch result entry".to_string()),
                parse_py_z3_entry,
            );
            SmtRunResult {
                engine: SolverEngine::UvPythonZ3,
                status,
                smt2_script: script.clone(),
            }
        })
        .collect()
}

fn parse_py_z3_entry(entry: &serde_json::Value) -> SmtStatus {
    match entry.get("status").and_then(serde_json::Value::as_str) {
        Some("unsat") => SmtStatus::Unsat,
        Some("sat") => {
            let mut model = BTreeMap::new();
            if let Some(obj) = entry.get("model").and_then(serde_json::Value::as_object) {
                for (k, v) in obj {
                    if let Some(sv) = v.as_str() {
                        model.insert(k.clone(), sv.to_string());
                    }
                }
            }
            SmtStatus::Sat(model)
        }
        _ => SmtStatus::Unknown(
            entry
                .get("reason")
                .and_then(serde_json::Value::as_str)
                .unwrap_or("unknown")
                .to_string(),
        ),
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

fn run_uv_python_z3(script: &str, tracked_vars: &[String], timeout_ms: u64) -> SmtStatus {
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

    #[allow(clippy::literal_string_with_formatting_args)]
    let py_bridge = r#"
import sys, json, z3
payload = json.loads(sys.stdin.read())
smt2 = payload["smt2"]
tracked = set(payload["tracked"])
timeout_ms = int(payload.get("timeout_ms", 25000))
s = z3.Solver()
s.set("timeout", timeout_ms)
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
    reason = s.reason_unknown() or str(res)
    print(json.dumps({"status": "unknown", "reason": f"{reason} (timeout={timeout_ms}ms)"}))
"#;

    let payload = serde_json::json!({
        "smt2": filtered_script,
        "tracked": tracked_vars,
        "timeout_ms": timeout_ms,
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
            let raw = strip_trailing_define_fun_paren(val_line.trim());
            map.insert(name.to_string(), normalize_smt_num(raw));
        }
    }
    map
}

fn strip_trailing_define_fun_paren(s: &str) -> &str {
    // `(define-fun x () Real\n  (/ 3.0 2.0))` has one extra closing `)` for the outer `define-fun`.
    let opens = s.chars().filter(|&c| c == '(').count();
    let closes = s.chars().filter(|&c| c == ')').count();
    if closes > opens {
        s.strip_suffix(')').unwrap_or(s).trim()
    } else {
        s.trim()
    }
}

/// Normalize an SMT-LIB2 numeric term such as `(- 5.0)`, `(/ 23.0 2.0)`, or `(- (/ 3.0 4.0))`
/// into a clean decimal string (up to 6 decimal places, trailing zeros trimmed).
pub(crate) fn normalize_smt_num(raw: &str) -> String {
    let t = raw.trim();
    if let Some(val) = eval_simple_smt_rational(t) {
        return format_f64_clean(val);
    }
    t.to_string()
}

fn eval_simple_smt_rational(s: &str) -> Option<f64> {
    let t = s.trim();
    if let Ok(v) = t.parse::<f64>() {
        return Some(v);
    }
    if let Some(inner) = t.strip_prefix('(').and_then(|x| x.strip_suffix(')')) {
        let inner = inner.trim();
        let mut parts = split_sexpr_args(inner);
        let op = parts.first()?.as_str();
        match (op, parts.len()) {
            ("-", 2) => Some(-eval_simple_smt_rational(&parts[1])?),
            ("-", 3) => {
                Some(eval_simple_smt_rational(&parts[1])? - eval_simple_smt_rational(&parts[2])?)
            }
            ("+", 3) => {
                Some(eval_simple_smt_rational(&parts[1])? + eval_simple_smt_rational(&parts[2])?)
            }
            ("*", 3) => {
                Some(eval_simple_smt_rational(&parts[1])? * eval_simple_smt_rational(&parts[2])?)
            }
            ("/", 3) => {
                let den = eval_simple_smt_rational(&parts[2])?;
                if den == 0.0 {
                    None
                } else {
                    Some(eval_simple_smt_rational(&parts[1])? / den)
                }
            }
            _ => {
                parts.clear();
                None
            }
        }
    } else {
        None
    }
}

fn split_sexpr_args(s: &str) -> Vec<String> {
    let mut out = Vec::new();
    let mut cur = String::new();
    let mut depth = 0usize;
    for ch in s.chars() {
        match ch {
            '(' => {
                depth += 1;
                cur.push(ch);
            }
            ')' => {
                depth = depth.saturating_sub(1);
                cur.push(ch);
            }
            c if c.is_whitespace() && depth == 0 => {
                if !cur.is_empty() {
                    out.push(std::mem::take(&mut cur));
                }
            }
            _ => cur.push(ch),
        }
    }
    if !cur.is_empty() {
        out.push(cur);
    }
    out
}

fn format_f64_clean(v: f64) -> String {
    if !v.is_finite() {
        return v.to_string();
    }
    let rounded = if v.abs() < 1e-12 { 0.0 } else { v };
    let s = format!("{rounded:.6}");
    if s.contains('.') {
        let trimmed = s.trim_end_matches('0').trim_end_matches('.');
        if trimmed == "-0" || trimmed.is_empty() {
            "0".to_string()
        } else {
            trimmed.to_string()
        }
    } else {
        s
    }
}

/// Run a single SMT-LIB2 optimization query (`maximize` / `minimize`) using Z3's `Optimize` engine.
pub fn run_smt2_optimize(query: &SmtOptimizeQuery) -> SmtOptimizeRunResult {
    let mut batch = run_smt2_optimize_batch(std::slice::from_ref(query));
    batch.pop().unwrap_or_else(|| SmtOptimizeRunResult {
        engine: detect_solver(),
        status: SmtOptimizeStatus::Unknown("empty optimize batch".to_string()),
        smt2_script: build_full_optimize_script(query),
    })
}

/// Run a batch of SMT-LIB2 optimization queries, amortizing Python/Z3 startup when using `uv`.
pub fn run_smt2_optimize_batch(queries: &[SmtOptimizeQuery]) -> Vec<SmtOptimizeRunResult> {
    if queries.is_empty() {
        return Vec::new();
    }
    let engine = detect_solver();
    let timeout_ms = smt_timeout_ms();
    match engine {
        SolverEngine::UvPythonZ3 => run_uv_python_z3_optimize_batch(queries, timeout_ms),
        SolverEngine::NativeZ3 => queries
            .iter()
            .map(|q| run_native_z3_optimize(q, timeout_ms))
            .collect(),
        SolverEngine::NativeCvc5 => queries
            .iter()
            .map(|q| SmtOptimizeRunResult {
                engine: SolverEngine::NativeCvc5,
                status: SmtOptimizeStatus::Unknown(
                    "SMT optimization requires Z3 (`z3` or `uv` `z3-solver`); cvc5 does not support `(maximize)`/`(minimize)`".to_string(),
                ),
                smt2_script: build_full_optimize_script(q),
            })
            .collect(),
        SolverEngine::PureRustFallback => queries
            .iter()
            .map(|q| SmtOptimizeRunResult {
                engine: SolverEngine::PureRustFallback,
                status: SmtOptimizeStatus::Unknown(
                    "no Z3 solver installed for optimization".to_string(),
                ),
                smt2_script: build_full_optimize_script(q),
            })
            .collect(),
    }
}

fn build_full_optimize_script(q: &SmtOptimizeQuery) -> String {
    let dir = if q.maximize { "maximize" } else { "minimize" };
    format!(
        "{}\n({dir} {})\n(check-sat)\n(get-objectives)\n(get-model)\n",
        q.smt2_body.trim_end(),
        q.objective_var
    )
}

fn run_native_z3_optimize(query: &SmtOptimizeQuery, timeout_ms: u64) -> SmtOptimizeRunResult {
    let script = build_full_optimize_script(query);
    let t_arg = format!("-T:{}", timeout_ms.div_ceil(1000).max(1));
    let mut child = match Command::new("z3")
        .args(["-in", &t_arg])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
    {
        Ok(c) => c,
        Err(e) => {
            return SmtOptimizeRunResult {
                engine: SolverEngine::NativeZ3,
                status: SmtOptimizeStatus::Unknown(format!("failed to spawn z3: {e}")),
                smt2_script: script,
            };
        }
    };

    if let Some(mut stdin) = child.stdin.take() {
        let _ = stdin.write_all(script.as_bytes());
    }

    let output = match child.wait_with_output() {
        Ok(o) => o,
        Err(e) => {
            return SmtOptimizeRunResult {
                engine: SolverEngine::NativeZ3,
                status: SmtOptimizeStatus::Unknown(format!("failed waiting on z3: {e}")),
                smt2_script: script,
            };
        }
    };

    let stdout = String::from_utf8_lossy(&output.stdout);
    let stderr = String::from_utf8_lossy(&output.stderr);
    let mut status = parse_native_z3_optimize_output(
        &stdout,
        &stderr,
        &query.objective_var,
        &query.tracked_vars,
    );
    if matches!(status, SmtOptimizeStatus::Unknown(_)) {
        status = run_native_z3_nlsat_bisect(query, timeout_ms);
    }
    SmtOptimizeRunResult {
        engine: SolverEngine::NativeZ3,
        status,
        smt2_script: script,
    }
}

fn run_native_z3_nlsat_bisect(query: &SmtOptimizeQuery, timeout_ms: u64) -> SmtOptimizeStatus {
    let t_arg = format!("-T:{}", timeout_ms.div_ceil(1000).max(1));
    let mut child = match Command::new("z3")
        .args(["-in", &t_arg])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
    {
        Ok(c) => c,
        Err(e) => return SmtOptimizeStatus::Unknown(format!("failed to spawn z3 nlsat: {e}")),
    };

    let (Some(mut stdin), Some(stdout)) = (child.stdin.take(), child.stdout.take()) else {
        return SmtOptimizeStatus::Unknown("failed to attach z3 nlsat stdio".to_string());
    };
    let mut reader = BufReader::new(stdout);

    let send_and_read_status = |stdin: &mut std::process::ChildStdin,
                                reader: &mut BufReader<std::process::ChildStdout>,
                                cmd: &str|
     -> Option<String> {
        stdin.write_all(cmd.as_bytes()).ok()?;
        stdin.flush().ok()?;
        let mut line = String::new();
        while reader.read_line(&mut line).ok()? > 0 {
            let t = line.trim();
            if matches!(t, "sat" | "unsat" | "unknown") {
                return Some(t.to_string());
            }
            line.clear();
        }
        None
    };

    let read_get_value_block = |stdin: &mut std::process::ChildStdin,
                                reader: &mut BufReader<std::process::ChildStdout>,
                                vars: &[String]|
     -> BTreeMap<String, String> {
        let mut out = BTreeMap::new();
        if vars.is_empty() {
            return out;
        }
        let cmd = format!("(get-value ({}))\n", vars.join(" "));
        if stdin.write_all(cmd.as_bytes()).is_err() || stdin.flush().is_err() {
            return out;
        }
        let mut buf = String::new();
        let mut depth = 0i32;
        let mut started = false;
        let mut line = String::new();
        while reader.read_line(&mut line).ok().unwrap_or(0) > 0 {
            for ch in line.chars() {
                if ch == '(' {
                    depth += 1;
                    started = true;
                } else if ch == ')' {
                    depth -= 1;
                }
            }
            buf.push_str(&line);
            line.clear();
            if started && depth <= 0 {
                break;
            }
        }
        let trimmed = buf.trim();
        if let Some(inner) = trimmed.strip_prefix('(').and_then(|s| s.strip_suffix(')')) {
            for pair in split_sexpr_args(inner.trim()) {
                if let Some(p) = pair.strip_prefix('(').and_then(|s| s.strip_suffix(')')) {
                    let parts = split_sexpr_args(p.trim());
                    if parts.len() == 2 {
                        out.insert(parts[0].clone(), normalize_smt_num(&parts[1]));
                    }
                }
            }
        }
        out
    };

    let mut all_vars = vec![query.objective_var.clone()];
    for tv in &query.tracked_vars {
        if tv != &query.objective_var {
            all_vars.push(tv.clone());
        }
    }

    let init_script = format!("{}\n(check-sat)\n", query.smt2_body.trim_end());
    match send_and_read_status(&mut stdin, &mut reader, &init_script).as_deref() {
        Some("unsat") => {
            let _ = stdin.write_all(b"(exit)\n");
            let _ = child.wait();
            return SmtOptimizeStatus::Unsat;
        }
        Some("sat") => {}
        other => {
            let _ = child.kill();
            let _ = child.wait();
            return SmtOptimizeStatus::Unknown(format!(
                "z3 nlsat bisection initial check returned {other:?}"
            ));
        }
    }

    let mut best_vals = read_get_value_block(&mut stdin, &mut reader, &all_vars);
    let Some(init_obj) = best_vals
        .get(&query.objective_var)
        .and_then(|s| s.parse::<f64>().ok())
    else {
        let _ = child.kill();
        let _ = child.wait();
        return SmtOptimizeStatus::Unknown(
            "z3 nlsat bisection could not parse initial objective value".to_string(),
        );
    };

    let is_int = query.objective_sort == "Int";
    let fmt_bound = |v: f64| -> String {
        if is_int {
            #[allow(clippy::cast_possible_truncation)]
            let i = v.round() as i128;
            if i < 0 {
                format!("(- {})", -i)
            } else {
                i.to_string()
            }
        } else if v < 0.0 {
            format!("(- {:.10})", -v)
        } else {
            format!("{v:.10}")
        }
    };

    let mut feasible = init_obj;
    let mut step = (init_obj.abs() + 1.0).max(1.0);
    let mut proved_bound: Option<f64> = None;

    for _ in 0..64 {
        let probe = if query.maximize {
            feasible + step
        } else {
            feasible - step
        };
        let cmp = if query.maximize { ">=" } else { "<=" };
        let cmd = format!(
            "(push)\n(assert ({cmp} {} {}))\n(check-sat)\n",
            query.objective_var,
            fmt_bound(probe)
        );
        match send_and_read_status(&mut stdin, &mut reader, &cmd).as_deref() {
            Some("sat") => {
                let vals = read_get_value_block(&mut stdin, &mut reader, &all_vars);
                let _ = stdin.write_all(b"(pop)\n");
                let _ = stdin.flush();
                let new_v = vals
                    .get(&query.objective_var)
                    .and_then(|s| s.parse::<f64>().ok())
                    .unwrap_or(probe);
                feasible = if query.maximize {
                    new_v.max(probe)
                } else {
                    new_v.min(probe)
                };
                best_vals = vals;
                step *= 2.0;
                if step > 1e14 {
                    let _ = stdin.write_all(b"(exit)\n");
                    let _ = child.wait();
                    return SmtOptimizeStatus::Unbounded {
                        bound: if query.maximize { "+oo" } else { "-oo" }.to_string(),
                    };
                }
            }
            Some("unsat") => {
                let _ = stdin.write_all(b"(pop)\n");
                let _ = stdin.flush();
                proved_bound = Some(probe);
                break;
            }
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                return SmtOptimizeStatus::Unknown(
                    "z3 nlsat bisection returned unknown while bracketing".to_string(),
                );
            }
        }
    }

    let Some(mut bound) = proved_bound else {
        let _ = child.kill();
        let _ = child.wait();
        return SmtOptimizeStatus::Unknown("z3 nlsat bisection failed to bracket".to_string());
    };

    let tol = if is_int { 1.0 } else { 1e-4 };
    for _ in 0..48 {
        if (bound - feasible).abs() <= tol {
            break;
        }
        let mid = if is_int {
            let m = if query.maximize {
                f64::midpoint(feasible, bound).ceil()
            } else {
                f64::midpoint(feasible, bound).floor()
            };
            if (m - feasible).abs() < 0.5 || (m - bound).abs() < 0.5 {
                break;
            }
            m
        } else {
            f64::midpoint(feasible, bound)
        };
        let cmp = if query.maximize { ">=" } else { "<=" };
        let cmd = format!(
            "(push)\n(assert ({cmp} {} {}))\n(check-sat)\n",
            query.objective_var,
            fmt_bound(mid)
        );
        match send_and_read_status(&mut stdin, &mut reader, &cmd).as_deref() {
            Some("sat") => {
                let vals = read_get_value_block(&mut stdin, &mut reader, &all_vars);
                let _ = stdin.write_all(b"(pop)\n");
                let _ = stdin.flush();
                let new_v = vals
                    .get(&query.objective_var)
                    .and_then(|s| s.parse::<f64>().ok())
                    .unwrap_or(mid);
                feasible = if query.maximize {
                    new_v.max(mid)
                } else {
                    new_v.min(mid)
                };
                best_vals = vals;
            }
            Some("unsat") => {
                let _ = stdin.write_all(b"(pop)\n");
                let _ = stdin.flush();
                bound = mid;
            }
            _ => {
                let _ = stdin.write_all(b"(pop)\n");
                let _ = stdin.flush();
                break;
            }
        }
    }

    let _ = stdin.write_all(b"(exit)\n");
    let _ = child.wait();

    best_vals.remove(&query.objective_var);
    if is_int {
        #[allow(clippy::cast_possible_truncation)]
        let rounded = feasible.round() as i128;
        SmtOptimizeStatus::Optimal {
            value: format!("{rounded}"),
            model: best_vals,
        }
    } else {
        let (lo, hi) = if query.maximize {
            (feasible, bound)
        } else {
            (bound, feasible)
        };
        SmtOptimizeStatus::SupremumOrInfimum {
            bound: format_f64_clean(feasible),
            raw_bound: format!("[{lo:.6}, {hi:.6}] (Z3 nlsat certified bracket)"),
            model: best_vals,
        }
    }
}

/// Parse stdout/stderr of native `z3 -in` on `(maximize|minimize ...) (check-sat) (get-objectives) (get-model)`.
pub(crate) fn parse_native_z3_optimize_output(
    stdout: &str,
    stderr: &str,
    objective_var: &str,
    tracked_vars: &[String],
) -> SmtOptimizeStatus {
    let mut lines = stdout.lines().map(str::trim).filter(|l| !l.is_empty());
    match lines.next() {
        Some("unsat") => SmtOptimizeStatus::Unsat,
        Some("sat") => {
            let model = parse_smt_model(stdout, tracked_vars);
            let raw_obj = extract_native_objective_expr(stdout, objective_var);
            let Some(raw) = raw_obj else {
                // Fallback to objective variable value in model if `(objectives ...)` wasn't printed
                if let Some(v) =
                    parse_smt_model(stdout, &[objective_var.to_string()]).remove(objective_var)
                {
                    return SmtOptimizeStatus::Optimal { value: v, model };
                }
                return SmtOptimizeStatus::Unknown(
                    "z3 returned sat but objective value could not be parsed".to_string(),
                );
            };
            if raw.contains("oo") {
                let bound = if raw.contains('-') { "-oo" } else { "+oo" }.to_string();
                return SmtOptimizeStatus::Unbounded { bound };
            }
            if raw.contains("epsilon") {
                let replaced = raw.replace("epsilon", "0.0");
                let bound = normalize_smt_num(&replaced);
                return SmtOptimizeStatus::SupremumOrInfimum {
                    bound,
                    raw_bound: raw,
                    model,
                };
            }
            SmtOptimizeStatus::Optimal {
                value: normalize_smt_num(&raw),
                model,
            }
        }
        other => SmtOptimizeStatus::Unknown(format!("z3 returned {other:?}: {stderr}")),
    }
}

fn extract_native_objective_expr(stdout: &str, objective_var: &str) -> Option<String> {
    let start_idx = stdout.find("(objectives")?;
    let after = &stdout[start_idx..];
    // Find balanced `(objectives ...)` block
    let mut depth = 0usize;
    let mut end_idx = after.len();
    for (idx, ch) in after.char_indices() {
        match ch {
            '(' => depth += 1,
            ')' => {
                depth = depth.saturating_sub(1);
                if depth == 0 {
                    end_idx = idx + 1;
                    break;
                }
            }
            _ => {}
        }
    }
    let block = &after[..end_idx];
    let needle = format!("({objective_var} ");
    let entry_start = block.find(&needle)?;
    let entry_slice = &block[entry_start + needle.len()..];
    // Scan until matching `)` for `(objective_var <expr>)`
    let mut d = 1usize;
    let mut expr_end = 0usize;
    for (idx, ch) in entry_slice.char_indices() {
        match ch {
            '(' => d += 1,
            ')' => {
                d -= 1;
                if d == 0 {
                    expr_end = idx;
                    break;
                }
            }
            _ => {}
        }
    }
    Some(entry_slice[..expr_end].trim().to_string())
}

fn run_uv_python_z3_optimize_batch(
    queries: &[SmtOptimizeQuery],
    timeout_ms: u64,
) -> Vec<SmtOptimizeRunResult> {
    let Some(uv) = find_uv_bin() else {
        return queries
            .iter()
            .map(|q| SmtOptimizeRunResult {
                engine: SolverEngine::UvPythonZ3,
                status: SmtOptimizeStatus::Unknown("uv not found".to_string()),
                smt2_script: build_full_optimize_script(q),
            })
            .collect();
    };

    let items: Vec<serde_json::Value> = queries
        .iter()
        .map(|q| {
            let filtered: String = q
                .smt2_body
                .lines()
                .filter(|l| {
                    let t = l.trim();
                    t != "(check-sat)" && t != "(get-model)" && t != "(get-objectives)"
                })
                .collect::<Vec<_>>()
                .join("\n");
            serde_json::json!({
                "smt2": filtered,
                "obj_var": q.objective_var,
                "obj_sort": q.objective_sort,
                "maximize": q.maximize,
                "tracked": q.tracked_vars,
                "timeout_ms": timeout_ms,
            })
        })
        .collect();

    #[allow(clippy::literal_string_with_formatting_args)]
    let py_bridge = r#"
import sys, json, z3

def fmt_val(v):
    if z3.is_int_value(v):
        return str(v.as_long())
    if z3.is_rational_value(v):
        s = v.as_decimal(6).rstrip('?')
        if '.' in s:
            s = s.rstrip('0').rstrip('.')
        return '0' if s in ('', '-0') else s
    if z3.is_algebraic_value(v):
        s = v.approx(8).as_decimal(6).rstrip('?')
        if '.' in s:
            s = s.rstrip('0').rstrip('.')
        return '0' if s in ('', '-0') else s
    return str(v)

def fmt_float(x):
    if abs(x) < 1e-12:
        return '0'
    s = f"{x:.6f}"
    if '.' in s:
        s = s.rstrip('0').rstrip('.')
    return '0' if s in ('', '-0') else s

def to_float(v):
    if z3.is_int_value(v):
        return float(v.as_long())
    if z3.is_rational_value(v):
        return float(v.as_fraction())
    if z3.is_algebraic_value(v):
        return float(v.approx(12).as_fraction())
    return float(str(v))

def is_zero_expr(v):
    if z3.is_int_value(v):
        return v.as_long() == 0
    if z3.is_rational_value(v):
        return v.numerator_as_long() == 0
    return str(v) in ('0', '0.0')

def extract_model(m, tracked):
    out = {}
    for d in m.decls():
        name = d.name()
        if not tracked or name in tracked:
            out[name] = fmt_val(m[d])
    return out

def expr_has_nonlinear(exprs):
    seen = set()
    stack = list(exprs)
    while stack:
        e = stack.pop()
        eid = e.get_id()
        if eid in seen:
            continue
        seen.add(eid)
        if z3.is_app(e):
            kind = e.decl().kind()
            if kind in (z3.Z3_OP_MUL, z3.Z3_OP_DIV, z3.Z3_OP_IDIV):
                non_const = sum(1 for c in e.children() if not (z3.is_int_value(c) or z3.is_rational_value(c)))
                if non_const >= 2:
                    return True
            for c in e.children():
                stack.append(c)
    return False

def nlsat_bisect(assertions, sym, obj_sort, maximize, tracked, timeout_ms):
    g = z3.Goal()
    for a in assertions:
        g.add(a)
    try:
        simp = z3.Tactic("ctx-solver-simplify")(g)
        s = z3.Solver()
        for sg in simp:
            s.add(sg)
    except Exception:
        s = z3.Solver()
        s.add(assertions)
    s.set("timeout", min(timeout_ms, 8000))
    r0 = s.check()
    if r0 == z3.unsat:
        return {"status": "unsat"}
    if r0 != z3.sat:
        return {"status": "unknown", "reason": f"nlsat initial check: {s.reason_unknown() or str(r0)}"}

    best_m = s.model()
    feasible = to_float(best_m.eval(sym, model_completion=True))
    is_int = (obj_sort == "Int")

    def mk_val(x):
        return z3.IntVal(int(round(x))) if is_int else z3.RealVal(f"{x:.12f}")

    step = max(1.0, abs(feasible) + 1.0)
    proved_bound = None
    for _ in range(64):
        probe = (feasible + step) if maximize else (feasible - step)
        s.push()
        s.add(sym >= mk_val(probe) if maximize else sym <= mk_val(probe))
        r = s.check()
        if r == z3.sat:
            best_m = s.model()
            val = to_float(best_m.eval(sym, model_completion=True))
            feasible = max(val, probe) if maximize else min(val, probe)
            s.pop()
            step *= 2.0
            if step > 1e14:
                return {"status": "unbounded", "bound": "+oo" if maximize else "-oo"}
        elif r == z3.unsat:
            s.pop()
            proved_bound = probe
            break
        else:
            s.pop()
            return {"status": "unknown", "reason": f"nlsat bracketing returned {s.reason_unknown() or str(r)}"}

    if proved_bound is None:
        return {"status": "unknown", "reason": "nlsat bracketing exhausted"}

    tol = 1.0 if is_int else 1e-4
    for _ in range(48):
        if abs(proved_bound - feasible) <= tol:
            break
        if is_int:
            mid = int(round((feasible + proved_bound) / 2.0))
            if mid == int(round(feasible)) or mid == int(round(proved_bound)):
                break
        else:
            mid = (feasible + proved_bound) / 2.0
        s.push()
        s.add(sym >= mk_val(mid) if maximize else sym <= mk_val(mid))
        r = s.check()
        if r == z3.sat:
            best_m = s.model()
            val = to_float(best_m.eval(sym, model_completion=True))
            feasible = max(val, float(mid)) if maximize else min(val, float(mid))
        elif r == z3.unsat:
            proved_bound = float(mid)
        else:
            s.pop()
            break
        s.pop()

    out = extract_model(best_m, tracked)
    if is_int:
        return {"status": "optimal", "value": str(int(round(feasible))), "model": out}
    lo, hi = (feasible, proved_bound) if maximize else (proved_bound, feasible)
    return {
        "status": "supremum",
        "bound": fmt_float(feasible),
        "raw_bound": f"[{lo:.6f}, {hi:.6f}] (Z3 nlsat certified bracket)",
        "model": out,
    }

items = json.loads(sys.stdin.read())
results = []
for item in items:
    try:
        smt2 = item["smt2"]
        obj_var = item["obj_var"]
        obj_sort = item["obj_sort"]
        maximize = bool(item["maximize"])
        tracked = set(item["tracked"])
        timeout_ms = int(item.get("timeout_ms", 25000))

        assertions = z3.parse_smt2_string(smt2)
        sym = z3.Int(obj_var) if obj_sort == "Int" else z3.Real(obj_var)
        nonlin = expr_has_nonlinear(assertions)

        opt = z3.Optimize()
        opt.set("timeout", min(timeout_ms, 2000) if nonlin else timeout_ms)
        opt.add(assertions)
        h = opt.maximize(sym) if maximize else opt.minimize(sym)
        res = opt.check()
        if res == z3.unsat:
            results.append({"status": "unsat"})
        elif res == z3.sat:
            vals = opt.upper_values(h) if maximize else opt.lower_values(h)
            raw_bound = str(opt.upper(h) if maximize else opt.lower(h))
            inf_c, fin_v, eps_c = vals[0], vals[1], vals[2]
            if not is_zero_expr(inf_c):
                sign = "+oo" if maximize else "-oo"
                results.append({"status": "unbounded", "bound": sign})
            else:
                out = extract_model(opt.model(), tracked)
                if not is_zero_expr(eps_c):
                    results.append({
                        "status": "supremum",
                        "bound": fmt_val(fin_v),
                        "raw_bound": raw_bound,
                        "model": out,
                    })
                else:
                    results.append({
                        "status": "optimal",
                        "value": fmt_val(fin_v),
                        "model": out,
                    })
        else:
            if nonlin:
                results.append(nlsat_bisect(assertions, sym, obj_sort, maximize, tracked, timeout_ms))
            else:
                reason = opt.reason_unknown() or str(res)
                results.append({"status": "unknown", "reason": f"{reason} (timeout={timeout_ms}ms)"})
    except Exception as exc:
        results.append({"status": "unknown", "reason": str(exc)})
print(json.dumps(results))
"#;

    let mut child = match Command::new(uv)
        .args(["run", "--with", "z3-solver", "python3", "-c", py_bridge])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
    {
        Ok(c) => c,
        Err(e) => {
            return queries
                .iter()
                .map(|q| SmtOptimizeRunResult {
                    engine: SolverEngine::UvPythonZ3,
                    status: SmtOptimizeStatus::Unknown(format!(
                        "failed to spawn uv z3 optimize bridge: {e}"
                    )),
                    smt2_script: build_full_optimize_script(q),
                })
                .collect();
        }
    };

    if let Some(mut stdin) = child.stdin.take() {
        let _ = stdin.write_all(serde_json::Value::Array(items).to_string().as_bytes());
    }

    let output = match child.wait_with_output() {
        Ok(o) => o,
        Err(e) => {
            return queries
                .iter()
                .map(|q| SmtOptimizeRunResult {
                    engine: SolverEngine::UvPythonZ3,
                    status: SmtOptimizeStatus::Unknown(format!(
                        "failed waiting on uv z3 optimize bridge: {e}"
                    )),
                    smt2_script: build_full_optimize_script(q),
                })
                .collect();
        }
    };

    let stdout = String::from_utf8_lossy(&output.stdout);
    let last_json = stdout
        .lines()
        .rev()
        .find(|l| l.trim_start().starts_with('['))
        .unwrap_or("");
    let parsed: Vec<serde_json::Value> = match serde_json::from_str(last_json) {
        Ok(v) => v,
        Err(e) => {
            let reason = format!(
                "invalid JSON array from z3 optimize bridge ({e}): stdout={stdout} stderr={}",
                String::from_utf8_lossy(&output.stderr)
            );
            return queries
                .iter()
                .map(|q| SmtOptimizeRunResult {
                    engine: SolverEngine::UvPythonZ3,
                    status: SmtOptimizeStatus::Unknown(reason.clone()),
                    smt2_script: build_full_optimize_script(q),
                })
                .collect();
        }
    };

    queries
        .iter()
        .enumerate()
        .map(|(idx, q)| {
            let status = parsed.get(idx).map_or_else(
                || SmtOptimizeStatus::Unknown("missing optimize batch entry".to_string()),
                parse_py_z3_optimize_entry,
            );
            SmtOptimizeRunResult {
                engine: SolverEngine::UvPythonZ3,
                status,
                smt2_script: build_full_optimize_script(q),
            }
        })
        .collect()
}

fn parse_py_z3_optimize_entry(entry: &serde_json::Value) -> SmtOptimizeStatus {
    let parse_model = |e: &serde_json::Value| -> BTreeMap<String, String> {
        let mut model = BTreeMap::new();
        if let Some(obj) = e.get("model").and_then(serde_json::Value::as_object) {
            for (k, v) in obj {
                if let Some(sv) = v.as_str() {
                    model.insert(k.clone(), sv.to_string());
                }
            }
        }
        model
    };

    match entry.get("status").and_then(serde_json::Value::as_str) {
        Some("unsat") => SmtOptimizeStatus::Unsat,
        Some("unbounded") => SmtOptimizeStatus::Unbounded {
            bound: entry
                .get("bound")
                .and_then(serde_json::Value::as_str)
                .unwrap_or("oo")
                .to_string(),
        },
        Some("optimal") => SmtOptimizeStatus::Optimal {
            value: entry
                .get("value")
                .and_then(serde_json::Value::as_str)
                .unwrap_or("0")
                .to_string(),
            model: parse_model(entry),
        },
        Some("supremum") => SmtOptimizeStatus::SupremumOrInfimum {
            bound: entry
                .get("bound")
                .and_then(serde_json::Value::as_str)
                .unwrap_or("0")
                .to_string(),
            raw_bound: entry
                .get("raw_bound")
                .and_then(serde_json::Value::as_str)
                .unwrap_or("")
                .to_string(),
            model: parse_model(entry),
        },
        _ => SmtOptimizeStatus::Unknown(
            entry
                .get("reason")
                .and_then(serde_json::Value::as_str)
                .unwrap_or("unknown")
                .to_string(),
        ),
    }
}
