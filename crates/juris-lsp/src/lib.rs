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

//! # `juris-lsp`: Pure-Rust Language Server for `juris`
//!
//! Provides live IDE intelligence for `.law` and literate `.law.md` legal codebases over standard
//! `Content-Length`-framed LSP JSON-RPC 2.0 on stdio:
//! - Live syntax-recovered diagnostics, cross-file multi-span `relatedInformation`, and zombie-precedent warnings
//! - Rich Markdown hover (signatures, authority tiers, `non_derogable` status, bitemporal dates, and `GoodLaw`/`Overruled` precedent status)
//! - Cross-file go-to-definition across `juris.toml` packages and `import` graphs
//! - Document outline (`documentSymbol`), context-aware completions, `codeLens`, and canonical `juris fmt` formatting
//!
//! ## Example
//!
//! ```rust
//! use juris_lsp::LspServer;
//! use serde_json::json;
//!
//! let mut server = LspServer::new();
//! let out = server.handle_message(&json!({"jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {}}));
//! assert_eq!(out[0]["result"]["serverInfo"]["name"], "juris-lsp");
//! ```

use juris_core::checker::CheckDiagnostic;
use juris_core::ir::{CheckedHolding, CheckedProgram, CheckedRule};
use juris_core::loader::LoadError;
use juris_core::{check_program, lint_checked_program, load_and_check_path};
use juris_syntax::ast::{Item, Program};
use juris_syntax::span::Span;
use juris_syntax::{SyntaxError, format_source, parse_source_recovering};
use serde_json::{Value as JsonValue, json};
use std::collections::BTreeMap;
use std::fmt::Write as _;
use std::io::{BufRead, BufReader, Write};
use std::path::{Path, PathBuf};

/// Cached parse and type-check snapshot for one open document URI.
#[derive(Debug, Clone)]
struct DocumentState {
    text: String,
    program: Program,
    checked: Option<CheckedProgram>,
    base_dir: Option<PathBuf>,
}

/// Stateful Language Server instance usable over stdio or directly in tests.
#[derive(Debug, Default)]
pub struct LspServer {
    documents: BTreeMap<String, DocumentState>,
    shutdown_requested: bool,
    exit_requested: bool,
}

impl LspServer {
    /// Construct a new empty [`LspServer`].
    pub const fn new() -> Self {
        Self {
            documents: BTreeMap::new(),
            shutdown_requested: false,
            exit_requested: false,
        }
    }

    /// Return `true` once the client has sent an `exit` notification.
    pub const fn should_exit(&self) -> bool {
        self.exit_requested
    }

    /// Process one incoming LSP JSON-RPC 2.0 message and return zero or more outgoing
    /// JSON-RPC responses and notifications (e.g., `textDocument/publishDiagnostics`).
    pub fn handle_message(&mut self, msg: &JsonValue) -> Vec<JsonValue> {
        let id = msg.get("id").cloned();
        let method = msg.get("method").and_then(JsonValue::as_str).unwrap_or("");
        let params = msg.get("params").cloned().unwrap_or_else(|| json!({}));

        match method {
            "initialize" => vec![ok_response(
                id,
                &json!({
                    "capabilities": {
                        "textDocumentSync": {
                            "openClose": true,
                            "change": 1,
                            "save": { "includeText": true }
                        },
                        "hoverProvider": true,
                        "definitionProvider": true,
                        "documentSymbolProvider": true,
                        "documentFormattingProvider": true,
                        "completionProvider": {
                            "triggerCharacters": [".", ":"]
                        },
                        "codeLensProvider": {
                            "resolveProvider": false
                        }
                    },
                    "serverInfo": {
                        "name": "juris-lsp",
                        "version": env!("CARGO_PKG_VERSION")
                    }
                }),
            )],
            "initialized" | "$/cancelRequest" | "$/setTrace" => Vec::new(),
            "shutdown" => {
                self.shutdown_requested = true;
                vec![ok_response(id, &JsonValue::Null)]
            }
            "exit" => {
                self.exit_requested = true;
                Vec::new()
            }
            "textDocument/didOpen" => {
                let uri = params
                    .pointer("/textDocument/uri")
                    .and_then(JsonValue::as_str)
                    .unwrap_or("");
                let text = params
                    .pointer("/textDocument/text")
                    .and_then(JsonValue::as_str)
                    .unwrap_or("");
                if uri.is_empty() {
                    Vec::new()
                } else {
                    vec![self.analyze_and_publish(uri, text, false)]
                }
            }
            "textDocument/didChange" => {
                let uri = params
                    .pointer("/textDocument/uri")
                    .and_then(JsonValue::as_str)
                    .unwrap_or("");
                let text = params
                    .pointer("/contentChanges/0/text")
                    .and_then(JsonValue::as_str)
                    .unwrap_or("");
                if uri.is_empty() {
                    Vec::new()
                } else {
                    vec![self.analyze_and_publish(uri, text, false)]
                }
            }
            "textDocument/didSave" => {
                let uri = params
                    .pointer("/textDocument/uri")
                    .and_then(JsonValue::as_str)
                    .unwrap_or("");
                let text = params
                    .get("text")
                    .and_then(JsonValue::as_str)
                    .map(ToString::to_string)
                    .or_else(|| self.documents.get(uri).map(|d| d.text.clone()))
                    .or_else(|| uri_to_path(uri).and_then(|p| std::fs::read_to_string(p).ok()));
                match text {
                    Some(t) if !uri.is_empty() => vec![self.analyze_and_publish(uri, &t, true)],
                    _ => Vec::new(),
                }
            }
            "textDocument/didClose" => {
                if let Some(uri) = params
                    .pointer("/textDocument/uri")
                    .and_then(JsonValue::as_str)
                {
                    self.documents.remove(uri);
                    vec![json!({
                        "jsonrpc": "2.0",
                        "method": "textDocument/publishDiagnostics",
                        "params": {
                            "uri": uri,
                            "diagnostics": []
                        }
                    })]
                } else {
                    Vec::new()
                }
            }
            "textDocument/hover" => {
                let res = self.handle_hover(&params);
                vec![ok_response(id, &res)]
            }
            "textDocument/definition" => {
                let res = self.handle_definition(&params);
                vec![ok_response(id, &res)]
            }
            "textDocument/documentSymbol" => {
                let res = self.handle_document_symbols(&params);
                vec![ok_response(id, &res)]
            }
            "textDocument/completion" => {
                let res = self.handle_completion(&params);
                vec![ok_response(id, &res)]
            }
            "textDocument/formatting" => {
                let res = self.handle_formatting(&params);
                vec![ok_response(id, &res)]
            }
            "textDocument/codeLens" => {
                let res = self.handle_code_lens(&params);
                vec![ok_response(id, &res)]
            }
            other => {
                if id.is_some() {
                    vec![err_response(
                        id,
                        -32601,
                        &format!("Method not found: {other}"),
                    )]
                } else {
                    Vec::new()
                }
            }
        }
    }

    fn analyze_and_publish(
        &mut self,
        uri: &str,
        text: &str,
        prefer_disk_package: bool,
    ) -> JsonValue {
        let path_opt = uri_to_path(uri);
        let filename = path_opt.as_ref().map_or_else(
            || uri.to_string(),
            |p| p.to_string_lossy().replace('\\', "/"),
        );
        let base_dir = path_opt
            .as_ref()
            .and_then(|p| p.parent().map(Path::to_path_buf));

        let recovery = parse_source_recovering(text, &filename);
        let has_imports = recovery
            .program
            .items
            .iter()
            .any(|it| matches!(it, Item::Import(_)));

        let mut lsp_diags: Vec<JsonValue> = recovery
            .errors
            .iter()
            .map(syntax_error_to_lsp_diag)
            .collect();

        let mut checked_opt: Option<CheckedProgram> = None;

        if recovery.errors.is_empty() {
            // If file has imports and exists on disk (especially on save or initial open),
            // run full multi-file package checking so cross-file types, floors, and holdings resolve!
            let use_loader = (prefer_disk_package || has_imports)
                && path_opt.as_ref().is_some_and(|p| p.exists())
                && path_opt
                    .as_ref()
                    .and_then(|p| std::fs::read_to_string(p).ok())
                    .is_some_and(|disk| disk == text);

            if use_loader && let Some(path) = &path_opt {
                match load_and_check_path(path) {
                    Ok(ws) => {
                        checked_opt = Some(ws.program);
                    }
                    Err(LoadError::Check { diagnostics, .. }) => {
                        for d in &diagnostics {
                            if span_matches_uri(&d.span, uri, base_dir.as_deref()) {
                                lsp_diags.push(check_diag_to_lsp_diag(d, uri, base_dir.as_deref()));
                            }
                        }
                    }
                    Err(LoadError::Syntax { errors, .. }) => {
                        for e in &errors {
                            lsp_diags.push(syntax_error_to_lsp_diag(e));
                        }
                    }
                    Err(other) => {
                        lsp_diags.push(json!({
                            "range": point_range(0, 0),
                            "severity": 1,
                            "source": "juris-core",
                            "message": other.to_string()
                        }));
                    }
                }
            } else if !has_imports {
                match check_program(&recovery.program) {
                    Ok(checked) => {
                        checked_opt = Some(checked);
                    }
                    Err(diags) => {
                        for d in &diags {
                            lsp_diags.push(check_diag_to_lsp_diag(d, uri, base_dir.as_deref()));
                        }
                    }
                }
            }
        }

        // Publish live structural lint diagnostics (L009 circular definitions, L012 zombie precedent)
        if let Some(checked) = &checked_opt {
            let lint_rep = lint_checked_program(checked);
            for f in &lint_rep.findings {
                let range = find_lint_site_range(checked, &f.site)
                    .map_or_else(|| point_range(0, 0), span_to_lsp_range);
                lsp_diags.push(json!({
                    "range": range,
                    "severity": 2,
                    "code": f.code,
                    "source": "juris-lint",
                    "message": f.message
                }));
            }
        }

        self.documents.insert(
            uri.to_string(),
            DocumentState {
                text: text.to_string(),
                program: recovery.program,
                checked: checked_opt,
                base_dir,
            },
        );

        json!({
            "jsonrpc": "2.0",
            "method": "textDocument/publishDiagnostics",
            "params": {
                "uri": uri,
                "diagnostics": lsp_diags
            }
        })
    }

    fn handle_hover(&self, params: &JsonValue) -> JsonValue {
        let Some((uri, line, ch)) = extract_text_position(params) else {
            return JsonValue::Null;
        };
        let Some(doc) = self.documents.get(uri) else {
            return JsonValue::Null;
        };
        let Some(word) = word_at_position(&doc.text, line, ch) else {
            return JsonValue::Null;
        };
        let target = word.rsplit("::").next().unwrap_or(&word);

        let markdown = doc
            .checked
            .as_ref()
            .and_then(|c| format_checked_hover(c, target))
            .or_else(|| format_ast_hover(&doc.program, target));

        markdown.map_or(JsonValue::Null, |md| {
            json!({
                "contents": {
                    "kind": "markdown",
                    "value": md
                }
            })
        })
    }

    fn handle_definition(&self, params: &JsonValue) -> JsonValue {
        let Some((uri, line, ch)) = extract_text_position(params) else {
            return JsonValue::Null;
        };
        let Some(doc) = self.documents.get(uri) else {
            return JsonValue::Null;
        };
        let Some(word) = word_at_position(&doc.text, line, ch) else {
            return JsonValue::Null;
        };
        let target = word.rsplit("::").next().unwrap_or(&word);

        // 1. Search checked program (includes all imported modules across the package!)
        if let Some(checked) = &doc.checked
            && let Some(span) = find_symbol_span_in_checked(checked, target)
        {
            return span_to_lsp_location(&span, uri, doc.base_dir.as_deref());
        }

        // 2. Fallback to current document AST (works even when the file has errors elsewhere!)
        if let Some(span) = find_symbol_span_in_ast(&doc.program, target) {
            return json!({
                "uri": uri,
                "range": span_to_lsp_range(&span)
            });
        }

        JsonValue::Null
    }

    fn handle_document_symbols(&self, params: &JsonValue) -> JsonValue {
        let Some(uri) = params
            .pointer("/textDocument/uri")
            .and_then(JsonValue::as_str)
        else {
            return json!([]);
        };
        let Some(doc) = self.documents.get(uri) else {
            return json!([]);
        };

        let mut symbols = Vec::new();
        for item in &doc.program.items {
            let (name, detail, kind, span) = match item {
                Item::Struct(s) => (
                    s.name.clone(),
                    format!("struct ({} fields)", s.fields.len()),
                    23, // Struct
                    &s.span,
                ),
                Item::Enum(e) => (
                    e.name.clone(),
                    format!("enum ({} variants)", e.variants.len()),
                    10, // Enum
                    &e.span,
                ),
                Item::Rule(r) => (
                    r.name.clone(),
                    if r.is_fixpoint {
                        "fixpoint rule".to_string()
                    } else if r.explicitly_pure {
                        "pure rule".to_string()
                    } else {
                        "rule".to_string()
                    },
                    12, // Function
                    &r.span,
                ),
                Item::Holding(h) => (
                    h.name.clone(),
                    format!("holding ({})", h.court),
                    11, // Interface / Judicial precedent
                    &h.span,
                ),
                Item::Interpretation(interp) => (
                    interp.name.clone(),
                    format!("interpretation of {}", interp.target),
                    12, // Function
                    &interp.span,
                ),
                Item::Deontic(d) => (
                    d.name.clone(),
                    format!("deontic ({} clauses)", d.clauses.len()),
                    5, // Class
                    &d.span,
                ),
                Item::Calendar(cal) => (
                    cal.name.clone(),
                    cal.extends.as_deref().map_or_else(
                        || "calendar".to_string(),
                        |p| format!("calendar extends {p}"),
                    ),
                    13, // Enum / Calendar
                    &cal.span,
                ),
                Item::Verify(v) => (
                    format!("verify \"{}\"", v.name),
                    "formal verification".to_string(),
                    24, // Event / Verification
                    &v.span,
                ),
                Item::Optimize(o) => (
                    format!("optimize \"{}\"", o.name),
                    format!("{} objective", o.direction),
                    24,
                    &o.span,
                ),
                Item::Test(t) => (
                    format!("test \"{}\"", t.name),
                    "legal test".to_string(),
                    24,
                    &t.span,
                ),
                _ => continue,
            };
            let range = span_to_lsp_range(span);
            symbols.push(json!({
                "name": name,
                "detail": detail,
                "kind": kind,
                "range": range,
                "selectionRange": range
            }));
        }
        json!(symbols)
    }

    fn handle_completion(&self, params: &JsonValue) -> JsonValue {
        let Some((uri, line, ch)) = extract_text_position(params) else {
            return json!([]);
        };
        let Some(doc) = self.documents.get(uri) else {
            return json!([]);
        };

        let prefix = line_prefix(&doc.text, line, ch);
        let mut items: Vec<JsonValue> = Vec::new();

        // 1. Enum variant completion: `EnumName::`
        if let Some(before_colon) = prefix.strip_suffix("::") {
            let enum_name = trailing_ident(before_colon);
            if let Some(checked) = &doc.checked
                && let Some(einfo) = checked.enums.get(enum_name)
            {
                for (vname, payload) in &einfo.variants {
                    let detail = payload.as_ref().map_or_else(
                        || format!("{enum_name}::{vname}"),
                        |pty| format!("{enum_name}::{vname}({pty})"),
                    );
                    items.push(json!({
                        "label": vname,
                        "kind": 20, // EnumMember
                        "detail": detail
                    }));
                }
                return json!(items);
            }
        }

        // 2. Struct field completion: `ident.`
        if let Some(before_dot) = prefix.strip_suffix('.') {
            let var_name = trailing_ident(before_dot);
            if let Some(checked) = &doc.checked {
                // Match parameter names in any rule to a known struct type
                let mut struct_candidates: Vec<&str> = Vec::new();
                for r in &checked.rules {
                    for (pname, pty) in &r.param_types {
                        if pname == var_name
                            && let juris_core::types::Ty::Struct(sname) = pty.base_type()
                            && !struct_candidates.contains(&sname.as_str())
                        {
                            struct_candidates.push(sname.as_str());
                        }
                    }
                }
                for sname in struct_candidates {
                    if let Some(sinfo) = checked.structs.get(sname) {
                        for (fname, fty) in &sinfo.fields {
                            items.push(json!({
                                "label": fname,
                                "kind": 5, // Field
                                "detail": format!("{sname}.{fname}: {fty}")
                            }));
                        }
                    }
                }
                if !items.is_empty() {
                    return json!(items);
                }
            }
        }

        // 3. General completions: rules, holdings, structs, enums, adjudicators, keywords
        if let Some(checked) = &doc.checked {
            for r in &checked.rules {
                items.push(json!({
                    "label": r.name,
                    "kind": 3, // Function
                    "detail": format!("rule -> {} ({})", r.return_type, r.authority)
                }));
            }
            for h in &checked.holdings {
                items.push(json!({
                    "label": h.name,
                    "kind": 8, // Interface
                    "detail": format!("holding ({}) [{}]", h.court, h.status)
                }));
            }
            for s in checked.structs.values() {
                items.push(json!({
                    "label": s.name,
                    "kind": 22, // Struct
                    "detail": format!("struct ({} fields)", s.fields.len())
                }));
            }
            for e in checked.enums.values() {
                items.push(json!({
                    "label": e.name,
                    "kind": 13, // Enum
                    "detail": format!("enum ({} variants)", e.variants.len())
                }));
            }
            for cal in checked.calendars.values() {
                items.push(json!({
                    "label": cal.name,
                    "kind": 21, // Constant / Calendar
                    "detail": format!("calendar ({} holiday rules)", cal.holidays.len())
                }));
            }
        } else {
            for item in &doc.program.items {
                match item {
                    Item::Rule(r) => items.push(json!({"label": r.name, "kind": 3})),
                    Item::Interpretation(interp) => {
                        items.push(json!({"label": interp.name, "kind": 3}));
                    }
                    Item::Holding(h) => items.push(json!({"label": h.name, "kind": 8})),
                    Item::Struct(s) => items.push(json!({"label": s.name, "kind": 22})),
                    Item::Enum(e) => items.push(json!({"label": e.name, "kind": 13})),
                    Item::Calendar(c) => items.push(json!({"label": c.name, "kind": 21})),
                    _ => {}
                }
            }
        }

        for builtin_cal in ["USFederal", "USBanking", "Weekdays"] {
            items.push(json!({
                "label": builtin_cal,
                "kind": 21,
                "detail": "built-in business-day calendar"
            }));
        }
        for builtin_fn in [
            "day_of_week",
            "is_weekend",
            "is_business_day",
            "next_business_day",
            "prev_business_day",
            "add_business_days",
            "business_days_between",
        ] {
            items.push(json!({
                "label": builtin_fn,
                "kind": 3,
                "detail": "business-day date built-in"
            }));
        }

        for kw in [
            "authority",
            "domain",
            "import",
            "adjudicator",
            "party",
            "calendar",
            "extends",
            "rollover",
            "business_days",
            "struct",
            "enum",
            "pure",
            "rule",
            "fixpoint",
            "holding",
            "court",
            "decided",
            "interprets",
            "overrules",
            "follows",
            "distinguishes",
            "abrogated_by",
            "deontic",
            "discretionary",
            "safe_harbor",
            "require",
            "verify",
            "optimize",
            "test",
            "no_zombie_precedent",
            "no_circuit_split",
        ] {
            items.push(json!({
                "label": kw,
                "kind": 14 // Keyword
            }));
        }

        json!(items)
    }

    fn handle_formatting(&self, params: &JsonValue) -> JsonValue {
        let Some(uri) = params
            .pointer("/textDocument/uri")
            .and_then(JsonValue::as_str)
        else {
            return json!([]);
        };
        let Some(doc) = self.documents.get(uri) else {
            return json!([]);
        };
        let filename = uri_to_path(uri).map_or_else(
            || uri.to_string(),
            |p| p.to_string_lossy().replace('\\', "/"),
        );
        let Ok(formatted) = format_source(&doc.text, &filename) else {
            return json!([]);
        };
        if formatted == doc.text {
            return json!([]);
        }
        let line_count = doc.text.lines().count();
        let last_line_len = doc.text.lines().last().map_or(0, str::len);
        json!([{
            "range": {
                "start": { "line": 0, "character": 0 },
                "end": { "line": line_count + 1, "character": last_line_len }
            },
            "newText": formatted
        }])
    }

    fn handle_code_lens(&self, params: &JsonValue) -> JsonValue {
        let Some(uri) = params
            .pointer("/textDocument/uri")
            .and_then(JsonValue::as_str)
        else {
            return json!([]);
        };
        let Some(doc) = self.documents.get(uri) else {
            return json!([]);
        };

        let mut lenses = Vec::new();
        for item in &doc.program.items {
            match item {
                Item::Verify(v) => {
                    lenses.push(json!({
                        "range": span_to_lsp_range(&v.span),
                        "command": {
                            "title": "Verify with Z3 (`juris verify`)",
                            "command": "juris.verify",
                            "arguments": [uri, v.name]
                        }
                    }));
                }
                Item::Optimize(o) => {
                    lenses.push(json!({
                        "range": span_to_lsp_range(&o.span),
                        "command": {
                            "title": "Solve Extrema (`juris optimize`)",
                            "command": "juris.optimize",
                            "arguments": [uri, o.name]
                        }
                    }));
                }
                Item::Test(t) => {
                    lenses.push(json!({
                        "range": span_to_lsp_range(&t.span),
                        "command": {
                            "title": "Run Legal Test (`juris test`)",
                            "command": "juris.test",
                            "arguments": [uri, t.name]
                        }
                    }));
                }
                _ => {}
            }
        }
        json!(lenses)
    }
}

/// Run the `juris` Language Server over stdio using standard LSP `Content-Length` framing.
pub fn run_stdio_lsp_server() -> std::io::Result<()> {
    let stdin = std::io::stdin();
    let stdout = std::io::stdout();
    let mut reader = BufReader::new(stdin.lock());
    let mut writer = stdout.lock();
    let mut server = LspServer::new();

    while let Some(msg) = read_lsp_message(&mut reader)? {
        let outgoing = server.handle_message(&msg);
        for resp in outgoing {
            write_lsp_message(&mut writer, &resp)?;
        }
        if server.should_exit() {
            break;
        }
    }
    Ok(())
}

/// Read one `Content-Length`-framed JSON-RPC 2.0 message from `reader`.
pub fn read_lsp_message<R: BufRead>(reader: &mut R) -> std::io::Result<Option<JsonValue>> {
    let mut content_length: Option<usize> = None;
    let mut header_line = String::new();
    loop {
        header_line.clear();
        let n = reader.read_line(&mut header_line)?;
        if n == 0 {
            return Ok(None);
        }
        let trimmed = header_line.trim();
        if trimmed.is_empty() {
            break;
        }
        if let Some(rest) = trimmed
            .strip_prefix("Content-Length:")
            .or_else(|| trimmed.strip_prefix("content-length:"))
            && let Ok(len) = rest.trim().parse::<usize>()
        {
            content_length = Some(len);
        }
    }
    let Some(len) = content_length else {
        return Ok(None);
    };
    let mut buf = vec![0u8; len];
    reader.read_exact(&mut buf)?;
    let val: JsonValue = serde_json::from_slice(&buf)
        .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
    Ok(Some(val))
}

/// Write one `Content-Length`-framed JSON-RPC 2.0 message to `writer`.
pub fn write_lsp_message<W: Write>(writer: &mut W, msg: &JsonValue) -> std::io::Result<()> {
    let body = serde_json::to_vec(msg)
        .map_err(|e| std::io::Error::new(std::io::ErrorKind::InvalidData, e))?;
    write!(writer, "Content-Length: {}\r\n\r\n", body.len())?;
    writer.write_all(&body)?;
    writer.flush()
}

fn ok_response(id: Option<JsonValue>, result: &JsonValue) -> JsonValue {
    json!({
        "jsonrpc": "2.0",
        "id": id.unwrap_or(JsonValue::Null),
        "result": result
    })
}

fn err_response(id: Option<JsonValue>, code: i32, message: &str) -> JsonValue {
    json!({
        "jsonrpc": "2.0",
        "id": id.unwrap_or(JsonValue::Null),
        "error": {
            "code": code,
            "message": message
        }
    })
}

fn point_range(line: usize, ch: usize) -> JsonValue {
    json!({
        "start": { "line": line, "character": ch },
        "end": { "line": line, "character": ch + 1 }
    })
}

fn span_to_lsp_range(span: &Span) -> JsonValue {
    let line = span.line.saturating_sub(1);
    let col = span.col.saturating_sub(1);
    let width = span.end.saturating_sub(span.start).clamp(1, 80);
    json!({
        "start": { "line": line, "character": col },
        "end": { "line": line, "character": col + width }
    })
}

fn syntax_error_to_lsp_diag(err: &SyntaxError) -> JsonValue {
    let msg = match err {
        SyntaxError::Lex(e) => e.message.clone(),
        SyntaxError::Parse(e) => e.message.clone(),
    };
    json!({
        "range": span_to_lsp_range(err.span()),
        "severity": 1,
        "source": "juris-syntax",
        "message": msg
    })
}

fn check_diag_to_lsp_diag(
    d: &CheckDiagnostic,
    doc_uri: &str,
    base_dir: Option<&Path>,
) -> JsonValue {
    let related: Vec<JsonValue> = d
        .related
        .iter()
        .map(|rel| {
            json!({
                "location": span_to_lsp_location(&rel.span, doc_uri, base_dir),
                "message": rel.label
            })
        })
        .collect();
    let mut obj = json!({
        "range": span_to_lsp_range(&d.span),
        "severity": 1,
        "code": d.code,
        "source": "juris-core",
        "message": d.message
    });
    if !related.is_empty()
        && let Some(map) = obj.as_object_mut()
    {
        map.insert("relatedInformation".to_string(), JsonValue::Array(related));
    }
    obj
}

fn span_to_lsp_location(span: &Span, fallback_uri: &str, base_dir: Option<&Path>) -> JsonValue {
    let uri = resolve_span_uri(&span.file, fallback_uri, base_dir);
    json!({
        "uri": uri,
        "range": span_to_lsp_range(span)
    })
}

fn resolve_span_uri(span_file: &str, fallback_uri: &str, base_dir: Option<&Path>) -> String {
    if span_file.is_empty() {
        return fallback_uri.to_string();
    }
    if span_file.starts_with("file://") {
        return span_file.to_string();
    }
    let p = Path::new(span_file);
    if p.is_absolute() {
        return path_to_uri(p);
    }
    if let Some(base) = base_dir {
        let joined = base.join(p);
        if joined.exists() {
            return path_to_uri(&joined);
        }
        // Walk up parent directory for package-relative paths
        if let Some(parent) = base.parent() {
            let up = parent.join(p);
            if up.exists() {
                return path_to_uri(&up);
            }
        }
    }
    fallback_uri.to_string()
}

fn span_matches_uri(span: &Span, uri: &str, base_dir: Option<&Path>) -> bool {
    let resolved = resolve_span_uri(&span.file, uri, base_dir);
    resolved == uri
        || uri.ends_with(&format!("/{}", span.file))
        || span.file == uri
        || span.file.is_empty()
}

fn uri_to_path(uri: &str) -> Option<PathBuf> {
    let rest = uri.strip_prefix("file://")?;
    let decoded = rest.replace("%20", " ");
    Some(PathBuf::from(decoded))
}

fn path_to_uri(path: &Path) -> String {
    let abs = std::fs::canonicalize(path).unwrap_or_else(|_| path.to_path_buf());
    format!(
        "file://{}",
        abs.to_string_lossy().replace('\\', "/").replace(' ', "%20")
    )
}

fn extract_text_position(params: &JsonValue) -> Option<(&str, usize, usize)> {
    let uri = params.pointer("/textDocument/uri")?.as_str()?;
    let line = usize::try_from(params.pointer("/position/line")?.as_u64()?).ok()?;
    let ch = usize::try_from(params.pointer("/position/character")?.as_u64()?).ok()?;
    Some((uri, line, ch))
}

fn line_prefix(text: &str, line: usize, ch: usize) -> &str {
    let Some(line_str) = text.lines().nth(line) else {
        return "";
    };
    let end = line_str
        .char_indices()
        .nth(ch)
        .map_or(line_str.len(), |(idx, _)| idx);
    &line_str[..end]
}

fn trailing_ident(s: &str) -> &str {
    let start = s
        .rfind(|c: char| !c.is_ascii_alphanumeric() && c != '_')
        .map_or(0, |idx| idx + 1);
    &s[start..]
}

fn word_at_position(text: &str, line: usize, ch: usize) -> Option<String> {
    let line_str = text.lines().nth(line)?;
    let chars: Vec<(usize, char)> = line_str.char_indices().collect();
    if chars.is_empty() {
        return None;
    }
    let idx = ch.min(chars.len().saturating_sub(1));
    let is_word_char = |c: char| c.is_ascii_alphanumeric() || c == '_' || c == ':';

    let mut center = idx;
    if !is_word_char(chars[center].1) {
        if center > 0 && is_word_char(chars[center - 1].1) {
            center -= 1;
        } else {
            return None;
        }
    }
    let mut left = center;
    while left > 0 && is_word_char(chars[left - 1].1) {
        left -= 1;
    }
    let mut right = center;
    while right + 1 < chars.len() && is_word_char(chars[right + 1].1) {
        right += 1;
    }
    let start_byte = chars[left].0;
    let end_byte = chars[right].0 + chars[right].1.len_utf8();
    let word = line_str[start_byte..end_byte].trim_matches(':');
    (!word.is_empty()).then(|| word.to_string())
}

fn format_checked_hover(program: &CheckedProgram, name: &str) -> Option<String> {
    if let Some(r) = program.rules.iter().find(|r| r.name == name) {
        return Some(format_rule_hover(r));
    }
    if let Some(h) = program.find_holding(name) {
        return Some(format_holding_hover(h));
    }
    if let Some(s) = program.structs.get(name) {
        let mut md = format!("```juris\nstruct {} {{\n", s.name);
        for (fname, fty) in &s.fields {
            let _ = writeln!(md, "    {fname}: {fty},");
        }
        md.push_str("}\n```");
        if let Some(c) = &s.decl.cite {
            let _ = write!(md, "\n\n**Citation:** `{c}`");
        }
        return Some(md);
    }
    if let Some(e) = program.enums.get(name) {
        let mut md = format!("```juris\nenum {} {{\n", e.name);
        for (vname, pty) in &e.variants {
            if let Some(t) = pty {
                let _ = writeln!(md, "    {vname}({t}),");
            } else {
                let _ = writeln!(md, "    {vname},");
            }
        }
        md.push_str("}\n```");
        return Some(md);
    }
    if let Some(d) = program.find_deontic(name) {
        let lock = if d.non_derogable {
            " `non_derogable`"
        } else {
            ""
        };
        return Some(format!(
            "```juris\ndeontic {}\n```\n\n**Authority:** `{}`{lock} | **Domain:** `{}` | **Clauses:** {}",
            d.name,
            d.authority,
            d.domain,
            d.decl.clauses.len()
        ));
    }
    None
}

fn format_rule_hover(r: &CheckedRule) -> String {
    let params = r
        .param_types
        .iter()
        .map(|(n, t)| format!("{n}: {t}"))
        .collect::<Vec<_>>()
        .join(", ");
    let prefix = if r.decl.is_fixpoint {
        "fixpoint"
    } else if r.inferred_effects.is_pure() {
        "pure rule"
    } else {
        "rule"
    };
    let eff = if r.inferred_effects.discretionary_adjudicators.is_empty() {
        String::new()
    } else {
        let adjs = r
            .inferred_effects
            .discretionary_adjudicators
            .iter()
            .cloned()
            .collect::<Vec<_>>()
            .join(", ");
        format!(" ! Discretionary<{adjs}>")
    };
    let mut md = format!(
        "```juris\n{prefix} {}({params}) -> {}{eff}\n```\n\n",
        r.name, r.return_type
    );
    let lock = if r.non_derogable {
        " (`non_derogable`)"
    } else {
        ""
    };
    let _ = write!(
        md,
        "**Authority:** `{}`{lock} | **Domain:** `{}`",
        r.authority, r.domain
    );
    if let Some(c) = &r.decl.cite {
        let _ = write!(md, " | **Cite:** `{c}`");
    }
    if let Some(start) = r.temporal.effective_start {
        let _ = write!(md, "\n\n**Effective:** `{start}..`");
        if let Some(en) = r.temporal.enacted {
            let _ = write!(md, " | **Enacted:** `{en}`");
        }
    }
    md
}

fn format_holding_hover(h: &CheckedHolding) -> String {
    let mut md = format!("```juris\nholding {} court {}\n```\n\n", h.name, h.court);
    let _ = write!(md, "**Status:** `{}`", h.status);
    if let Some(d) = h.decided {
        let _ = write!(md, " | **Decided:** `{d}`");
    }
    if let Some(c) = &h.decl.cite {
        let _ = write!(md, " | **Cite:** `{c}`");
    }
    if !h.interprets.is_empty() {
        let _ = write!(md, "\n\n**Interprets:** {}", h.interprets.join(", "));
    }
    if !h.overrules.is_empty() {
        let _ = write!(md, "\n\n**Overrules:** {}", h.overrules.join(", "));
    }
    if !h.follows.is_empty() {
        let _ = write!(md, "\n\n**Follows:** {}", h.follows.join(", "));
    }
    if let Some(rt) = &h.return_type {
        let params = h
            .param_types
            .iter()
            .map(|(n, t)| format!("{n}: {t}"))
            .collect::<Vec<_>>()
            .join(", ");
        let _ = write!(md, "\n\n**Executable Test:** `({params}) -> {rt}`");
    }
    md
}

fn format_ast_hover(program: &Program, name: &str) -> Option<String> {
    for item in &program.items {
        match item {
            Item::Rule(r) if r.name == name => {
                return Some(format!("```juris\nrule {}\n```", r.name));
            }
            Item::Holding(h) if h.name == name => {
                return Some(format!(
                    "```juris\nholding {} court {}\n```",
                    h.name, h.court
                ));
            }
            Item::Interpretation(interp) if interp.name == name => {
                return Some(format!(
                    "```juris\ninterpretation {} of {}\n```",
                    interp.name, interp.target
                ));
            }
            Item::Struct(s) if s.name == name => {
                return Some(format!("```juris\nstruct {}\n```", s.name));
            }
            Item::Enum(e) if e.name == name => {
                return Some(format!("```juris\nenum {}\n```", e.name));
            }
            Item::Calendar(c) if c.name == name => {
                return Some(format!("```juris\ncalendar {}\n```", c.name));
            }
            _ => {}
        }
    }
    None
}

fn find_symbol_span_in_checked(program: &CheckedProgram, name: &str) -> Option<Span> {
    if let Some(r) = program.rules.iter().find(|r| r.name == name) {
        return Some(r.decl.span.clone());
    }
    if let Some(h) = program.find_holding(name) {
        return Some(h.decl.span.clone());
    }
    if let Some(interp) = program.find_interpretation(name) {
        return Some(interp.decl.span.clone());
    }
    if let Some(s) = program.structs.get(name) {
        return Some(s.decl.span.clone());
    }
    if let Some(e) = program.enums.get(name) {
        return Some(e.decl.span.clone());
    }
    if let Some(d) = program.find_deontic(name) {
        return Some(d.decl.span.clone());
    }
    None
}

fn find_symbol_span_in_ast(program: &Program, name: &str) -> Option<Span> {
    for item in &program.items {
        match item {
            Item::Rule(r) if r.name == name => return Some(r.span.clone()),
            Item::Interpretation(interp) if interp.name == name => {
                return Some(interp.span.clone());
            }
            Item::Holding(h) if h.name == name => return Some(h.span.clone()),
            Item::Struct(s) if s.name == name => return Some(s.span.clone()),
            Item::Enum(e) if e.name == name => return Some(e.span.clone()),
            Item::Deontic(d) if d.name == name => return Some(d.span.clone()),
            Item::Calendar(c) if c.name == name => return Some(c.span.clone()),
            _ => {}
        }
    }
    None
}

fn find_lint_site_range<'a>(program: &'a CheckedProgram, site: &str) -> Option<&'a Span> {
    let trimmed = site
        .trim_start_matches("holding ")
        .trim_start_matches("rule ")
        .trim_matches('`');
    if let Some(h) = program.find_holding(trimmed) {
        return Some(&h.decl.span);
    }
    program
        .rules
        .iter()
        .find(|r| r.name == trimmed)
        .map(|r| &r.decl.span)
}

#[cfg(test)]
#[allow(clippy::unwrap_used, clippy::expect_used, clippy::panic, missing_docs)]
mod tests {
    use super::*;

    #[test]
    fn lsp_lifecycle_diagnostics_related_spans_hover_definition_completion_symbols_and_format() {
        let mut server = LspServer::new();

        // 1. Initialize
        let init = server.handle_message(&json!({
            "jsonrpc": "2.0", "id": 1, "method": "initialize", "params": {}
        }));
        assert_eq!(init.len(), 1);
        assert_eq!(init[0]["result"]["capabilities"]["hoverProvider"], true);
        assert_eq!(
            init[0]["result"]["capabilities"]["documentFormattingProvider"],
            true
        );

        // 2. Open valid precedent + rule file (with zombie precedent warning + messy spacing)
        let uri = "file:///tmp/juris_lsp_demo.law";
        let src = r#"authority Statute(Federal);
domain Tax;

enum Filing { Single, Joint }

struct Taxpayer { income: Money<USD> }

holding chevron court SupremeCourt decided 1984-06-25;
holding loper court SupremeCourt decided 2024-06-28 overrules chevron;
holding zombie_trial court Trial(SDNY) decided 2025-01-01 follows chevron;

pure rule tax_due(t:Taxpayer,f:Filing)->Money<USD> {
    match f {
        Filing::Single => t.income * 20%,
        Filing::Joint => t.income * 15%,
    }
}

verify "Non-negative" {
    forall inc: Money<USD> in $0.00..=$100_000.00 {
        tax_due(Taxpayer { income: inc }, Filing::Single) >= $0.00
    }
}
"#;
        let open_out = server.handle_message(&json!({
            "jsonrpc": "2.0",
            "method": "textDocument/didOpen",
            "params": {
                "textDocument": { "uri": uri, "languageId": "juris", "version": 1, "text": src }
            }
        }));
        assert_eq!(open_out.len(), 1);
        let diags = open_out[0]["params"]["diagnostics"].as_array().unwrap();
        assert!(
            diags.iter().any(|d| d["code"] == "L012"),
            "expected live L012 zombie precedent diagnostic, got: {diags:?}"
        );

        // 3. Hover over `chevron` -> shows Overruled status!
        let hover = server.handle_message(&json!({
            "jsonrpc": "2.0", "id": 2, "method": "textDocument/hover",
            "params": {
                "textDocument": { "uri": uri },
                "position": { "line": 8, "character": 64 }
            }
        }));
        let md = hover[0]["result"]["contents"]["value"].as_str().unwrap();
        assert!(md.contains("Overruled by `loper`"), "got hover: {md}");

        // 4. Go-to-definition from `follows chevron` -> jumps to line 7 (`holding chevron`)!
        let def = server.handle_message(&json!({
            "jsonrpc": "2.0", "id": 3, "method": "textDocument/definition",
            "params": {
                "textDocument": { "uri": uri },
                "position": { "line": 9, "character": 68 }
            }
        }));
        assert_eq!(def[0]["result"]["range"]["start"]["line"], 7);

        // 5. Document symbols + CodeLens
        let syms = server.handle_message(&json!({
            "jsonrpc": "2.0", "id": 4, "method": "textDocument/documentSymbol",
            "params": { "textDocument": { "uri": uri } }
        }));
        assert_eq!(syms[0]["result"].as_array().unwrap().len(), 7);

        let lenses = server.handle_message(&json!({
            "jsonrpc": "2.0", "id": 5, "method": "textDocument/codeLens",
            "params": { "textDocument": { "uri": uri } }
        }));
        assert_eq!(lenses[0]["result"].as_array().unwrap().len(), 1);

        // 6. Context-aware completions: `Filing::` variants & `t.` struct fields
        let comp_enum = server.handle_message(&json!({
            "jsonrpc": "2.0", "id": 6, "method": "textDocument/completion",
            "params": {
                "textDocument": { "uri": uri },
                "position": { "line": 13, "character": 16 }
            }
        }));
        let labels: Vec<&str> = comp_enum[0]["result"]
            .as_array()
            .unwrap()
            .iter()
            .filter_map(|i| i["label"].as_str())
            .collect();
        assert!(labels.contains(&"Single") && labels.contains(&"Joint"));

        // 7. Formatting normalizes `t:Taxpayer,f:Filing` -> `t: Taxpayer, f: Filing`
        let fmt = server.handle_message(&json!({
            "jsonrpc": "2.0", "id": 7, "method": "textDocument/formatting",
            "params": { "textDocument": { "uri": uri } }
        }));
        let edits = fmt[0]["result"].as_array().unwrap();
        assert_eq!(edits.len(), 1);
        assert!(
            edits[0]["newText"]
                .as_str()
                .unwrap()
                .contains("pure rule tax_due(t: Taxpayer, f: Filing) -> Money<USD>")
        );

        // 8. Multi-span relatedInformation on court hierarchy violation E0701
        let bad_uri = "file:///tmp/bad_court.law";
        let bad_src = "holding scotus court SupremeCourt decided 1984-06-25;\nholding rogue court Trial(SDNY) decided 2025-01-01 overrules scotus;\n";
        let bad_out = server.handle_message(&json!({
            "jsonrpc": "2.0",
            "method": "textDocument/didOpen",
            "params": {
                "textDocument": { "uri": bad_uri, "languageId": "juris", "version": 1, "text": bad_src }
            }
        }));
        let bad_diags = bad_out[0]["params"]["diagnostics"].as_array().unwrap();
        assert_eq!(bad_diags[0]["code"], "E0701");
        assert!(
            bad_diags[0]["relatedInformation"]
                .as_array()
                .is_some_and(|r| !r.is_empty()),
            "expected multi-span relatedInformation on E0701: {bad_diags:?}"
        );

        // 9. Content-Length framing round-trip
        let mut wire = Vec::new();
        write_lsp_message(
            &mut wire,
            &json!({"jsonrpc": "2.0", "id": 9, "method": "shutdown"}),
        )
        .unwrap();
        let mut cursor = std::io::Cursor::new(wire);
        let decoded = read_lsp_message(&mut cursor).unwrap().unwrap();
        assert_eq!(decoded["method"], "shutdown");
    }
}
