//! Pure-Rust `#![forbid(unsafe_code)]`, zero-dependency HTTP/1.1 Contestable Decision Engine (`juris serve`).
//!
//! Exposes any checked `.law` / `.law.md` statute or package over deterministic JSON endpoints:
//! - `GET  /health`   — service status, version, and loaded statute summary
//! - `GET  /schema`   — full typed rule signatures, flattened intake fields, enum choices, and citations
//! - `POST /intake`   — Kleene 3-valued minimal-fact adaptive intake (`next_questions`)
//! - `POST /decide`   — exact-decimal determination + citation proof trace + `NeedsAdjudication` escalation
//! - `POST /recourse` — Z3 counterfactual abduction ("how to flip" an adverse decision) + plain-language notice

use juris_core::CheckedProgram;
use juris_core::date::{default_today, parse_iso_date};
use juris_eval::{
    EvalOptions, EvalVal, OracleMap, Value, eval_rule_from_json, next_questions, rule_input_schema,
};
use juris_smt::explain_rule;
use serde_json::{Value as JsonValue, json};
use std::io::{BufRead, BufReader, Read, Write};
use std::net::{TcpListener, TcpStream};
use std::time::Duration;

const MAX_BODY_BYTES: usize = 1024 * 1024; // 1 MiB safety cap

/// Start the blocking HTTP/1.1 Contestable Decision Engine bound to `bind_addr` (e.g., `127.0.0.1:8080`).
pub fn serve_program(program: &CheckedProgram, bind_addr: &str) -> Result<(), String> {
    let listener = TcpListener::bind(bind_addr)
        .map_err(|e| format!("failed to bind HTTP server on `{bind_addr}`: {e}"))?;
    let local = listener
        .local_addr()
        .map_or_else(|_| bind_addr.to_string(), |a| a.to_string());
    println!(
        "juris serve v{} listening on http://{local} (statute: {}, {} rule(s))",
        env!("CARGO_PKG_VERSION"),
        program.source_name,
        program.rules.len()
    );
    println!("  GET  /health   - service status");
    println!("  GET  /schema   - typed rule & intake field catalog");
    println!("  POST /intake   - Kleene minimal-fact next question(s)");
    println!("  POST /decide   - citation-backed exact-decimal determination");
    println!("  POST /recourse - Z3 counterfactual appeal & challenge paths");

    for stream_res in listener.incoming() {
        match stream_res {
            Ok(stream) => handle_connection(program, stream),
            Err(e) => eprintln!("juris serve accept error: {e}"),
        }
    }
    Ok(())
}

fn handle_connection(program: &CheckedProgram, mut stream: TcpStream) {
    let _ = stream.set_read_timeout(Some(Duration::from_secs(10)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(10)));

    let mut reader = BufReader::new(match stream.try_clone() {
        Ok(s) => s,
        Err(_) => return,
    });

    let mut request_line = String::new();
    if reader.read_line(&mut request_line).unwrap_or(0) == 0 {
        return;
    }
    let parts: Vec<&str> = request_line.split_whitespace().collect();
    if parts.len() < 2 {
        write_http_response(
            &mut stream,
            400,
            &json!({"ok": false, "error": "malformed HTTP request line"}),
        );
        return;
    }
    let method = parts[0];
    let raw_path = parts[1];
    let path = raw_path.split('?').next().unwrap_or(raw_path);

    let mut content_length: usize = 0;
    loop {
        let mut header_line = String::new();
        match reader.read_line(&mut header_line) {
            Ok(0) | Err(_) => break,
            Ok(_) => {
                let trimmed = header_line.trim();
                if trimmed.is_empty() {
                    break;
                }
                if let Some((k, v)) = trimmed.split_once(':')
                    && k.trim().eq_ignore_ascii_case("content-length")
                {
                    content_length = v.trim().parse::<usize>().unwrap_or(0);
                }
            }
        }
    }

    if content_length > MAX_BODY_BYTES {
        write_http_response(
            &mut stream,
            413,
            &json!({"ok": false, "error": "request body exceeds 1 MiB limit"}),
        );
        return;
    }

    let mut body_bytes = vec![0u8; content_length];
    if content_length > 0 && reader.read_exact(&mut body_bytes).is_err() {
        write_http_response(
            &mut stream,
            400,
            &json!({"ok": false, "error": "incomplete HTTP request body"}),
        );
        return;
    }

    if method == "OPTIONS" {
        let resp = "HTTP/1.1 204 No Content\r\nAccess-Control-Allow-Origin: *\r\nAccess-Control-Allow-Methods: GET, POST, OPTIONS\r\nAccess-Control-Allow-Headers: Content-Type\r\nContent-Length: 0\r\nConnection: close\r\n\r\n";
        let _ = stream.write_all(resp.as_bytes());
        let _ = stream.flush();
        return;
    }

    let body_str = String::from_utf8_lossy(&body_bytes);
    let (status, payload) = route_request(program, method, path, &body_str);
    write_http_response(&mut stream, status, &payload);
}

fn route_request(
    program: &CheckedProgram,
    method: &str,
    path: &str,
    body_str: &str,
) -> (u16, JsonValue) {
    match (method, path) {
        ("GET", "/health") => (
            200,
            json!({
                "ok": true,
                "status": "ok",
                "version": env!("CARGO_PKG_VERSION"),
                "source": program.source_name,
                "rules": program.rules.len(),
                "interpretations": program.interpretations.len(),
                "holdings": program.holdings.len(),
            }),
        ),
        ("GET", "/schema") => {
            let mut rules_json = Vec::with_capacity(program.rules.len());
            for r in &program.rules {
                let fields = rule_input_schema(program, &r.name).unwrap_or_default();
                let adjs: Vec<&String> = r
                    .inferred_effects
                    .discretionary_adjudicators
                    .iter()
                    .collect();
                rules_json.push(json!({
                    "name": r.name,
                    "authority": r.authority.to_string(),
                    "preemption": r.preemption.to_string(),
                    "domain": r.domain,
                    "citation": r.decl.cite,
                    "source_uri": r.decl.source_binding.uri,
                    "return_type": r.return_type.to_string(),
                    "pure": r.inferred_effects.is_pure(),
                    "discretionary_adjudicators": adjs,
                    "fields": fields,
                }));
            }
            (
                200,
                json!({
                    "ok": true,
                    "source": program.source_name,
                    "rules": rules_json,
                }),
            )
        }
        ("POST", "/intake") => handle_post_intake(program, body_str),
        ("POST", "/decide") => handle_post_decide(program, body_str),
        ("POST", "/recourse") => handle_post_recourse(program, body_str),
        _ => (
            404,
            json!({
                "ok": false,
                "error": format!("unknown route `{method} {path}` (expected GET /health, GET /schema, POST /intake, POST /decide, POST /recourse)")
            }),
        ),
    }
}

fn parse_request_body(body_str: &str) -> Result<JsonValue, (u16, JsonValue)> {
    let trimmed = body_str.trim();
    if trimmed.is_empty() {
        return Ok(json!({}));
    }
    serde_json::from_str(trimmed).map_err(|e| {
        (
            400,
            json!({"ok": false, "error": format!("invalid JSON body: {e}")}),
        )
    })
}

fn parse_eval_options_from_json(
    program: &CheckedProgram,
    body: &JsonValue,
) -> Result<EvalOptions, String> {
    let mut opts = EvalOptions {
        event_date: default_today(),
        as_of: default_today(),
        oracles: OracleMap::new(),
        court: body
            .get("court")
            .and_then(JsonValue::as_str)
            .filter(|s| !s.trim().is_empty())
            .map(ToString::to_string),
    };
    if let Some(ed) = body.get("event_date").and_then(JsonValue::as_str)
        && !ed.trim().is_empty()
    {
        opts.event_date = parse_iso_date(ed)?;
    }
    if let Some(ao) = body.get("as_of").and_then(JsonValue::as_str)
        && !ao.trim().is_empty()
    {
        opts.as_of = parse_iso_date(ao)?;
    }
    if let Some(oracles) = body.get("oracles").and_then(JsonValue::as_object) {
        for (k, v) in oracles {
            let val = json_to_oracle_val(program, k, v)?;
            opts.oracles
                .insert(k.clone(), val, Some("HTTP API oracle".to_string()));
        }
    }
    Ok(opts)
}

fn json_to_oracle_val(
    program: &CheckedProgram,
    oracle_key: &str,
    v: &JsonValue,
) -> Result<Value, String> {
    let expected_return = program
        .all_discretionary_sites()
        .into_iter()
        .find(|s| {
            s.citation == oracle_key || format!("{}@{}", s.citation, s.adjudicator) == oracle_key
        })
        .map(|s| s.return_type.as_str());

    if let Some(b) = v.as_bool() {
        Ok(Value::Bool(b))
    } else if let Some(i) = v.as_i64() {
        if expected_return.is_some_and(|rt| rt.starts_with("Decimal")) {
            Ok(Value::Decimal(juris_core::decimal::ExactDecimal::from_int(
                i128::from(i),
            )))
        } else {
            Ok(Value::Int(i128::from(i)))
        }
    } else if let Some(f) = v.as_f64() {
        let dec = juris_core::decimal::ExactDecimal::parse(&f.to_string())?;
        Ok(Value::Decimal(dec))
    } else if let Some(s) = v.as_str() {
        let t = s.trim();
        if let Some((ename, variant)) = t.split_once("::")
            && program.enums.contains_key(ename)
        {
            return Ok(Value::Enum {
                enum_name: ename.to_string(),
                variant: variant.to_string(),
                payload: None,
            });
        }
        if let Some(rt) = expected_return
            && let Some(einfo) = program.enums.get(rt)
            && einfo.variants.iter().any(|(vn, _)| vn == t)
        {
            return Ok(Value::Enum {
                enum_name: einfo.name.clone(),
                variant: t.to_string(),
                payload: None,
            });
        }
        if let Some(rest) = t.strip_prefix('$') {
            let dec = juris_core::decimal::ExactDecimal::parse(&rest.replace(',', ""))?;
            return Ok(Value::Money {
                currency: "USD".to_string(),
                amount: dec,
            });
        }
        if let Some((cur, rest)) = t.split_once(' ')
            && cur.len() == 3
            && cur.chars().all(|c| c.is_ascii_uppercase())
            && let Ok(dec) = juris_core::decimal::ExactDecimal::parse(&rest.trim().replace(',', ""))
        {
            return Ok(Value::Money {
                currency: cur.to_string(),
                amount: dec,
            });
        }
        if let Some(pct) = t.strip_suffix('%') {
            let dec = juris_core::decimal::ExactDecimal::parse_percent(pct)?;
            return Ok(Value::Percent(dec));
        }
        if t.len() == 10
            && t.as_bytes().get(4) == Some(&b'-')
            && t.as_bytes().get(7) == Some(&b'-')
            && let Ok(d) = parse_iso_date(t)
        {
            return Ok(Value::Date(d));
        }
        if expected_return.is_some_and(|rt| rt.starts_with("Decimal"))
            && let Ok(dec) = juris_core::decimal::ExactDecimal::parse(t)
        {
            return Ok(Value::Decimal(dec));
        }
        Ok(Value::String(t.to_string()))
    } else {
        Err(format!("unsupported oracle JSON value: {v}"))
    }
}

fn handle_post_intake(program: &CheckedProgram, body_str: &str) -> (u16, JsonValue) {
    let body = match parse_request_body(body_str) {
        Ok(v) => v,
        Err(err) => return err,
    };
    let Some(rule) = body.get("rule").and_then(JsonValue::as_str) else {
        return (
            400,
            json!({"ok": false, "error": "missing required `rule` string field"}),
        );
    };
    let inputs = body
        .get("inputs")
        .and_then(JsonValue::as_object)
        .cloned()
        .unwrap_or_default();
    let opts = match parse_eval_options_from_json(program, &body) {
        Ok(o) => o,
        Err(e) => return (400, json!({"ok": false, "error": e})),
    };
    let event_date = opts.event_date.to_string();
    let as_of = opts.as_of.to_string();
    match next_questions(program, rule, &inputs, opts) {
        Ok(res) => (
            200,
            json!({"ok": true, "event_date": event_date, "as_of": as_of, "intake": res}),
        ),
        Err(e) => (422, json!({"ok": false, "error": e.to_string()})),
    }
}

fn handle_post_decide(program: &CheckedProgram, body_str: &str) -> (u16, JsonValue) {
    let body = match parse_request_body(body_str) {
        Ok(v) => v,
        Err(err) => return err,
    };
    let Some(rule) = body.get("rule").and_then(JsonValue::as_str) else {
        return (
            400,
            json!({"ok": false, "error": "missing required `rule` string field"}),
        );
    };
    let inputs = body
        .get("inputs")
        .and_then(JsonValue::as_object)
        .cloned()
        .unwrap_or_default();
    let opts = match parse_eval_options_from_json(program, &body) {
        Ok(o) => o,
        Err(e) => return (400, json!({"ok": false, "error": e})),
    };
    let event_date = opts.event_date.to_string();
    let as_of = opts.as_of.to_string();
    match eval_rule_from_json(program, rule, &inputs, opts) {
        Ok(out) => {
            let (status, value, adjudication, missing_facts) = match &out.result {
                EvalVal::Known { value, .. } => ("Resolved", Some(value.to_string()), None, None),
                EvalVal::NeedsAdjudication(req) => ("NeedsAdjudication", None, Some(req), None),
                EvalVal::Unknown { missing_facts } => {
                    let missing: Vec<String> = missing_facts.iter().cloned().collect();
                    ("Unknown", None, None, Some(missing))
                }
            };
            (
                200,
                json!({
                    "ok": true,
                    "rule": rule,
                    "event_date": event_date,
                    "as_of": as_of,
                    "status": status,
                    "value": value,
                    "adjudication": adjudication,
                    "missing_facts": missing_facts,
                    "controlling_citations": out.trace.citations_touched,
                    "trace": out.trace,
                }),
            )
        }
        Err(e) => (422, json!({"ok": false, "error": e.to_string()})),
    }
}

fn handle_post_recourse(program: &CheckedProgram, body_str: &str) -> (u16, JsonValue) {
    let body = match parse_request_body(body_str) {
        Ok(v) => v,
        Err(err) => return err,
    };
    let Some(rule) = body.get("rule").and_then(JsonValue::as_str) else {
        return (
            400,
            json!({"ok": false, "error": "missing required `rule` string field"}),
        );
    };
    let inputs = body
        .get("inputs")
        .and_then(JsonValue::as_object)
        .cloned()
        .unwrap_or_default();
    let opts = match parse_eval_options_from_json(program, &body) {
        Ok(o) => o,
        Err(e) => return (400, json!({"ok": false, "error": e})),
    };
    let flip_to = body.get("flip_to").and_then(JsonValue::as_str);
    match explain_rule(program, rule, &inputs, opts, flip_to) {
        Ok(report) => {
            let plain_language = report.render_plain_language();
            (
                200,
                json!({
                    "ok": true,
                    "report": report,
                    "plain_language": plain_language,
                }),
            )
        }
        Err(e) => (422, json!({"ok": false, "error": e})),
    }
}

fn write_http_response(stream: &mut TcpStream, status: u16, payload: &JsonValue) {
    let reason = match status {
        200 => "OK",
        400 => "Bad Request",
        404 => "Not Found",
        413 => "Payload Too Large",
        422 => "Unprocessable Entity",
        _ => "Internal Server Error",
    };
    let body = serde_json::to_string_pretty(payload)
        .unwrap_or_else(|_| "{\"ok\":false,\"error\":\"serialization failure\"}".to_string());
    let resp = format!(
        "HTTP/1.1 {status} {reason}\r\nContent-Type: application/json; charset=utf-8\r\nAccess-Control-Allow-Origin: *\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    let _ = stream.write_all(resp.as_bytes());
    let _ = stream.flush();
}
