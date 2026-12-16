import { PRESETS } from "./presets.js";

const el = {
  status: document.getElementById("wasm-status"),
  presetSelect: document.getElementById("preset-select"),
  btnRun: document.getElementById("btn-run"),
  btnFormat: document.getElementById("btn-format"),
  btnUpload: document.getElementById("btn-upload"),
  btnDownloadDocx: document.getElementById("btn-download-docx"),
  fileUpload: document.getElementById("file-upload"),
  btnEval: document.getElementById("btn-eval"),
  btnTests: document.getElementById("btn-tests"),
  btnSimulate: document.getElementById("btn-simulate"),
  btnCopyCompile: document.getElementById("btn-copy-compile"),
  btnIntakeReset: document.getElementById("btn-intake-reset"),
  intakeBadge: document.getElementById("intake-badge"),
  intakeForm: document.getElementById("intake-form"),
  intakeFields: document.getElementById("intake-fields"),
  intakeSubmitRow: document.getElementById("intake-submit-row"),
  intakeResult: document.getElementById("intake-result"),
  outIntake: document.getElementById("out-intake"),
  filename: document.getElementById("filename-input"),
  modeBadge: document.getElementById("mode-badge"),
  source: document.getElementById("source-editor"),
  rule: document.getElementById("rule-input"),
  asOf: document.getElementById("asof-input"),
  court: document.getElementById("court-input"),
  facts: document.getElementById("facts-input"),
  events: document.getElementById("events-input"),
  diagSummary: document.getElementById("diag-summary"),
  checkCards: document.getElementById("check-cards"),
  outCheck: document.getElementById("out-check"),
  outReport: document.getElementById("out-report"),
  outCompile: document.getElementById("out-compile"),
  compileTarget: document.getElementById("compile-target"),
  outEval: document.getElementById("out-eval"),
  evalBadge: document.getElementById("eval-badge"),
  outTests: document.getElementById("out-tests"),
  testsBadge: document.getElementById("tests-badge"),
  outSimulate: document.getElementById("out-simulate"),
  outAudit: document.getElementById("out-audit"),
  outGraph: document.getElementById("out-graph"),
  graphFormat: document.getElementById("graph-format"),
  outLean: document.getElementById("out-lean"),
  tablist: document.querySelector('[role="tablist"]'),
  tabs: Array.from(document.querySelectorAll('[role="tab"]')),
  panels: Array.from(document.querySelectorAll('[role="tabpanel"]')),
};

let wasm = null;
let debounceTimer = null;
let activeBaseXml = null;
let activeDocxBytes = null;
let lastDocxFindings = null;
let intakeFacts = {};
let activeIntakeQuestions = [];
const uscShardCache = new Map();
let uscManifestCache = undefined;

function selectTab(targetTab, moveFocus = false) {
  for (const tab of el.tabs) {
    const active = tab === targetTab;
    tab.setAttribute("aria-selected", active ? "true" : "false");
    tab.tabIndex = active ? 0 : -1;
    const panelId = tab.id.replace("tab-", "panel-");
    const panel = document.getElementById(panelId);
    if (panel) {
      if (active) {
        panel.removeAttribute("hidden");
        panel.tabIndex = 0;
      } else {
        panel.setAttribute("hidden", "until-found");
        panel.removeAttribute("tabindex");
      }
    }
  }
  targetTab.scrollIntoView({ block: "nearest", inline: "nearest" });
  if (moveFocus) {
    targetTab.focus();
  }
}

el.tablist.addEventListener("click", (ev) => {
  const tab = ev.target.closest('[role="tab"]');
  if (tab) {
    selectTab(tab);
  }
});

el.tablist.addEventListener("keydown", (ev) => {
  const idx = el.tabs.indexOf(document.activeElement);
  if (idx === -1) return;
  let nextIdx = null;
  if (ev.key === "ArrowRight") nextIdx = (idx + 1) % el.tabs.length;
  else if (ev.key === "ArrowLeft") nextIdx = (idx - 1 + el.tabs.length) % el.tabs.length;
  else if (ev.key === "Home") nextIdx = 0;
  else if (ev.key === "End") nextIdx = el.tabs.length - 1;
  if (nextIdx !== null) {
    ev.preventDefault();
    selectTab(el.tabs[nextIdx], true);
  }
});

for (const panel of el.panels) {
  panel.addEventListener("beforematch", () => {
    const tabId = panel.id.replace("panel-", "tab-");
    const tab = document.getElementById(tabId);
    if (tab) selectTab(tab);
  });
}

function isXmlFile(name) {
  return name.trim().toLowerCase().endsWith(".xml");
}

function isDocxFile(name) {
  return name.trim().toLowerCase().endsWith(".docx");
}

function isCorpusFile(name) {
  return isXmlFile(name) || isDocxFile(name);
}

function updateModeBadge() {
  const name = el.filename.value.trim();
  if (isDocxFile(name)) {
    el.modeBadge.textContent = "DOCX";
  } else if (isXmlFile(name)) {
    el.modeBadge.textContent = "XML";
  } else if (name.endsWith(".law.md")) {
    el.modeBadge.textContent = ".law.md";
  } else {
    el.modeBadge.textContent = ".law";
  }
}

function resetBadge(badge) {
  badge.textContent = "—";
  delete badge.dataset.state;
}

function resetExecutionOutputs() {
  resetBadge(el.evalBadge);
  resetBadge(el.testsBadge);
  resetBadge(el.intakeBadge);
  intakeFacts = {};
  activeIntakeQuestions = [];
  el.intakeFields.replaceChildren();
  el.intakeResult.replaceChildren();
  el.intakeSubmitRow.hidden = true;
  el.outIntake.textContent = "Kleene 3-valued adaptive intake asks only the minimal decisive facts still affecting the rule outcome.";
  el.outEval.textContent = 'Select a rule and click "Evaluate Rule" (or "Run All") to inspect Kleene evaluation traces.';
  el.outTests.textContent = "";
  el.outSimulate.textContent = 'Provide a deontic contract name and timeline events, then click "Simulate Deontic Timeline".';
}

function applyXmlModePlaceholders() {
  resetBadge(el.evalBadge);
  resetBadge(el.testsBadge);
  resetBadge(el.intakeBadge);
  el.intakeFields.replaceChildren();
  el.intakeResult.replaceChildren();
  el.intakeSubmitRow.hidden = true;
  el.outIntake.textContent = "XML/DOCX corpus mode — switch to a .law or .law.md file to run Kleene adaptive intake.";
  el.outReport.textContent = "XML/DOCX corpus mode — see Check & Lint (including Ramseyer Before/After diffs) and Lean 4.36 certificate tabs.";
  el.outCompile.textContent = "XML/DOCX corpus mode — switch to a .law or .law.md file to compile production Python, TypeScript, or Rust.";
  el.outAudit.textContent = "XML/DOCX corpus mode — see Check & Lint and Lean 4.36 certificate tabs.";
  el.outGraph.textContent = "XML/DOCX corpus mode — switch to a .law or .law.md file for statute graphs.";
  el.outEval.textContent = "XML/DOCX corpus mode — switch to a .law or .law.md file to evaluate rules.";
  el.outTests.textContent = "XML/DOCX corpus mode — no in-file Juris tests.";
  el.outSimulate.textContent = "XML/DOCX corpus mode — switch to a .law file with deontic clauses.";
}

function renderCards(cards) {
  el.checkCards.replaceChildren();
  for (const card of cards) {
    const box = document.createElement("div");
    box.className = "diag-card";
    box.dataset.kind = card.kind;
    const title = document.createElement("strong");
    title.textContent = card.title;
    const body = document.createElement("p");
    body.textContent = card.body;
    box.append(title, body);
    if (card.ramseyer) {
      const diff = document.createElement("div");
      diff.className = "ramseyer-diff";
      const hdr = document.createElement("div");
      hdr.textContent = `Ramseyer (${card.ramseyer.provision}):`;
      const before = document.createElement("div");
      before.className = "ramseyer-before";
      before.textContent = `- BEFORE: ${card.ramseyer.before}`;
      const after = document.createElement("div");
      after.className = "ramseyer-after";
      after.textContent = `+ AFTER:  ${card.ramseyer.after}`;
      diff.append(hdr, before, after);
      box.append(diff);
    }
    el.checkCards.append(box);
  }
}

function renderXmlLintResult(res) {
  if (!res.ok) {
    el.diagSummary.textContent = "Document Error";
    el.diagSummary.dataset.state = "error";
    renderCards([{ kind: "error", title: "Parse Error", body: res.error || "Unknown error" }]);
    el.outCheck.textContent = res.error || "";
    el.outLean.textContent = "";
    return;
  }
  const findings = res.report?.findings || [];
  if (activeDocxBytes) {
    lastDocxFindings = findings;
  }
  el.diagSummary.textContent =
    findings.length === 0
      ? `${res.schema} — 0 findings`
      : `${res.schema} — ${findings.length} finding(s)`;
  el.diagSummary.dataset.state = findings.length === 0 ? "ok" : "warn";
  renderCards(
    findings.length === 0
      ? [{ kind: "ok", title: `${res.schema} Clean`, body: "0 structural or drafting defects found." }]
      : findings.map((f) => ({
          kind: f.severity === "Error" ? "error" : "warn",
          title: `[${f.code} | ${f.severity}] @ ${f.site}`,
          body: `${f.message}${f.suggestion ? ` — Fix: ${f.suggestion}` : ""}`,
          ramseyer: f.ramseyer || null,
        }))
  );
  el.outCheck.textContent = res.text || "";
  el.outLean.textContent = res.lean4_certificate || "";
}

function runCheckAndDerived() {
  if (!wasm) return;
  const src = el.source.value;
  const fname = el.filename.value.trim() || "playground.law";
  updateModeBadge();

  if (isDocxFile(fname)) {
    applyXmlModePlaceholders();
    if (!activeDocxBytes) {
      renderXmlLintResult({
        ok: false,
        error: "Use \"Open File…\" to load a .docx archive for browser-side structural linting.",
      });
      return;
    }
    const res = JSON.parse(wasm.lint_docx_bytes(activeDocxBytes, fname));
    renderXmlLintResult(res);
    return;
  }

  if (isXmlFile(fname)) {
    applyXmlModePlaceholders();
    const res = activeBaseXml
      ? JSON.parse(wasm.lint_bill_against_xml_source(activeBaseXml, src, fname))
      : JSON.parse(wasm.lint_xml_source(src, fname));
    renderXmlLintResult(res);
    return;
  }

  const chk = JSON.parse(wasm.check_source(src, fname));
  if (!chk.ok) {
    const count = chk.diagnostics.length;
    el.diagSummary.textContent = `${count} error(s)`;
    el.diagSummary.dataset.state = "error";
    renderCards(
      chk.diagnostics.map((d) => ({
        kind: "error",
        title: `[${d.code}] ${d.file}:${d.line}:${d.col}`,
        body: `${d.message}${d.help ? ` (Help: ${d.help})` : ""}`,
      }))
    );
    el.outCheck.textContent = JSON.stringify(chk.diagnostics, null, 2);
    el.outReport.textContent = "Fix check errors to generate a plain-English lawyer review packet.";
    el.outCompile.textContent = "Fix check errors to compile production code.";
    el.outAudit.textContent = "Fix check errors to generate a soundness audit.";
    el.outGraph.textContent = "Fix check errors to generate a statute graph.";
    el.outLean.textContent = "Fix check errors to export Lean 4.36.";
    return;
  }

  const lintFindings = chk.lint?.findings || [];
  const summary = chk.summary;
  el.diagSummary.textContent =
    lintFindings.length === 0
      ? `OK (${summary.rules.length} rules, ${summary.holdings.length} holdings)`
      : `Checked — ${lintFindings.length} lint finding(s)`;
  el.diagSummary.dataset.state = lintFindings.length === 0 ? "ok" : "warn";

  const cards = [
    {
      kind: "ok",
      title: "Static Check Passed",
      body: `Rules: ${summary.rules.length} | Holdings: ${summary.holdings.length} | Deontics: ${summary.deontics.length} | Verifies: ${summary.verify_count} | Tests: ${summary.test_count}`,
    },
    ...lintFindings.map((f) => ({
      kind: "warn",
      title: `[${f.code}] @ ${f.site}`,
      body: f.message,
    })),
  ];
  renderCards(cards);
  el.outCheck.textContent = JSON.stringify({ summary, lint_findings: lintFindings }, null, 2);

  const rep = JSON.parse(wasm.report_source(src, fname));
  el.outReport.textContent = rep.ok ? rep.report?.markdown || "" : rep.error || "";

  const compiled = JSON.parse(wasm.compile_source(src, fname, el.compileTarget.value));
  el.outCompile.textContent = compiled.ok ? compiled.artifact?.source || "" : compiled.error || "";

  const audit = JSON.parse(wasm.audit_source(src, fname));
  el.outAudit.textContent = audit.ok ? audit.text : audit.error || "";

  const graph = JSON.parse(wasm.graph_source(src, fname, el.graphFormat.value));
  el.outGraph.textContent = graph.ok ? graph.content : graph.error || "";

  const lean = JSON.parse(wasm.export_lean4_source(src, fname));
  el.outLean.textContent = lean.ok ? lean.lean4 : lean.error || "";
}

function runEval() {
  if (!wasm || isCorpusFile(el.filename.value)) return;
  const res = JSON.parse(
    wasm.eval_source(
      el.source.value,
      el.filename.value.trim() || "playground.law",
      el.rule.value.trim(),
      el.facts.value,
      el.asOf.value.trim(),
      el.court.value.trim()
    )
  );
  if (res.ok) {
    el.evalBadge.textContent = res.rendered_value || "OK";
    el.evalBadge.dataset.state = "ok";
    el.outEval.textContent = `Result: ${res.rendered_value}\n\n${res.rendered_trace || ""}`;
  } else {
    el.evalBadge.textContent = "Error";
    el.evalBadge.dataset.state = "error";
    el.outEval.textContent = res.error || "Evaluation failed";
  }
}

function runTests() {
  if (!wasm || isCorpusFile(el.filename.value)) return;
  const res = JSON.parse(wasm.run_tests_source(el.source.value, el.filename.value.trim() || "playground.law"));
  if (res.error) {
    el.testsBadge.textContent = "Error";
    el.testsBadge.dataset.state = "error";
    el.outTests.textContent = res.error;
    return;
  }
  const total = res.passed + res.failed;
  el.testsBadge.textContent = `${res.passed}/${total} passed`;
  el.testsBadge.dataset.state = res.failed === 0 ? "ok" : "error";
  el.outTests.textContent =
    total === 0
      ? "No in-file `test \"...\" { ... }` blocks declared."
      : res.results
          .map((r) => `${r.passed ? "PASS" : "FAIL"} — ${r.name}${r.error ? `\n  ${r.error}` : ""}`)
          .join("\n");
}

function runSimulate() {
  if (!wasm || isCorpusFile(el.filename.value)) return;
  const res = JSON.parse(
    wasm.simulate_deontic_source(
      el.source.value,
      el.filename.value.trim() || "playground.law",
      el.rule.value.trim(),
      el.facts.value,
      el.events.value,
      el.asOf.value.trim()
    )
  );
  el.outSimulate.textContent = res.ok ? res.text : res.error || "Simulation failed";
}

function setNestedFact(target, fieldPath, value) {
  const parts = fieldPath.split(".");
  let cursor = target;
  for (let i = 0; i < parts.length - 1; i += 1) {
    const key = parts[i];
    if (typeof cursor[key] !== "object" || cursor[key] === null || Array.isArray(cursor[key])) {
      cursor[key] = {};
    }
    cursor = cursor[key];
  }
  cursor[parts[parts.length - 1]] = value;
}

function coerceIntakeInput(question, rawValue) {
  const trimmed = String(rawValue ?? "").trim();
  if (question.input_kind === "bool") {
    return trimmed.toLowerCase() === "true";
  }
  if (question.input_kind === "int") {
    const parsed = Number.parseInt(trimmed.replace(/[,_\s]/g, ""), 10);
    return Number.isNaN(parsed) ? trimmed : parsed;
  }
  if (question.input_kind === "money" && trimmed && !trimmed.startsWith("$") && !/^[A-Z]{3}\s/.test(trimmed)) {
    return `$${trimmed}`;
  }
  if (question.input_kind === "percent" && trimmed && !trimmed.endsWith("%")) {
    return `${trimmed}%`;
  }
  if (question.input_kind === "physical" && trimmed && /^-?\d+(?:\.\d+)?$/.test(trimmed)) {
    const unitMap = { Feet: "ft", SqFt: "sqft", Mph: "mph", Acres: "acres" };
    const suffix = unitMap[question.ty];
    if (suffix) {
      return `${trimmed}.${suffix}`;
    }
  }
  return trimmed;
}

function renderIntakeQuestionControl(q, idx) {
  const controlId = `intake-q-${idx}`;
  if (q.choices && q.choices.length >= 2 && q.choices.length <= 5) {
    const fs = document.createElement("fieldset");
    fs.className = "intake-fieldset";
    const legend = document.createElement("legend");
    legend.textContent = `${q.prompt} (${q.field})`;
    fs.append(legend);
    const group = document.createElement("div");
    group.className = "intake-radio-group";
    q.choices.forEach((choice, cidx) => {
      const wrap = document.createElement("div");
      wrap.className = "intake-radio-item";
      const radio = document.createElement("input");
      radio.type = "radio";
      radio.id = `${controlId}-${cidx}`;
      radio.name = q.field;
      radio.value = choice;
      radio.required = true;
      const lbl = document.createElement("label");
      lbl.htmlFor = radio.id;
      lbl.textContent = choice;
      wrap.append(radio, lbl);
      group.append(wrap);
    });
    fs.append(group);
    return fs;
  }

  const group = document.createElement("div");
  group.className = "intake-field";
  const lbl = document.createElement("label");
  lbl.htmlFor = controlId;
  lbl.textContent = q.prompt;
  const hint = document.createElement("span");
  hint.id = `${controlId}-hint`;
  hint.className = "intake-hint";
  hint.textContent = `Field: ${q.field} · Type: ${q.ty}`;

  if (q.choices && q.choices.length > 5) {
    const sel = document.createElement("select");
    sel.id = controlId;
    sel.name = q.field;
    sel.required = true;
    sel.setAttribute("aria-describedby", hint.id);
    const placeholder = document.createElement("option");
    placeholder.value = "";
    placeholder.textContent = "Choose an option…";
    sel.append(placeholder);
    for (const choice of q.choices) {
      const opt = document.createElement("option");
      opt.value = choice;
      opt.textContent = choice;
      sel.append(opt);
    }
    group.append(lbl, sel, hint);
    return group;
  }

  const input = document.createElement("input");
  input.id = controlId;
  input.name = q.field;
  input.required = true;
  input.setAttribute("aria-describedby", hint.id);
  input.setAttribute("enterkeyhint", "next");
  input.spellcheck = false;
  if (q.input_kind === "date") {
    input.type = "date";
  } else {
    input.type = "text";
    if (q.input_kind === "int") {
      input.inputMode = "numeric";
    } else if (q.input_kind === "money" || q.input_kind === "decimal" || q.input_kind === "percent") {
      input.inputMode = "decimal";
    }
  }
  group.append(lbl, input, hint);
  return group;
}

function runIntake() {
  if (!wasm || isCorpusFile(el.filename.value)) return;
  const ruleName = el.rule.value.trim();
  if (!ruleName) {
    el.intakeFields.replaceChildren();
    el.intakeResult.replaceChildren();
    el.intakeSubmitRow.hidden = true;
    el.intakeBadge.textContent = "No Rule";
    el.outIntake.textContent = "Enter a rule name in Evaluation & Simulation Inputs to start Kleene adaptive intake.";
    return;
  }
  const res = JSON.parse(
    wasm.intake_source(
      el.source.value,
      el.filename.value.trim() || "playground.law",
      ruleName,
      JSON.stringify(intakeFacts),
      el.asOf.value.trim(),
      el.court.value.trim()
    )
  );
  el.intakeFields.replaceChildren();
  el.intakeResult.replaceChildren();

  if (!res.ok || !res.intake) {
    el.intakeBadge.textContent = "Error";
    el.intakeBadge.dataset.state = "error";
    el.intakeSubmitRow.hidden = true;
    el.outIntake.textContent = res.error || "Intake evaluation failed";
    return;
  }

  const intake = res.intake;
  activeIntakeQuestions = intake.next_questions || [];
  if (intake.done) {
    el.intakeSubmitRow.hidden = true;
    const isAdj = intake.status === "NeedsAdjudication";
    el.intakeBadge.textContent = isAdj
      ? "Human Adjudication"
      : `Resolved (${intake.outcome})`;
    el.intakeBadge.dataset.state = isAdj ? "warn" : "ok";

    const card = document.createElement("div");
    card.className = "diag-card";
    card.dataset.kind = isAdj ? "warn" : "ok";
    const title = document.createElement("strong");
    title.textContent = isAdj
      ? `Escalated to ${intake.adjudication?.adjudicator || "Adjudicator"}`
      : `Determination: ${intake.outcome}`;
    const body = document.createElement("p");
    body.textContent = isAdj
      ? `[${intake.adjudication?.citation || ""}] ${intake.adjudication?.prompt || ""}`
      : `Answered ${intake.known_inputs_count}/${intake.total_fields_count} fields (${intake.skipped_questions_count} skipped via Kleene short-circuiting).`;
    card.append(title, body);
    el.intakeResult.append(card);
  } else {
    el.intakeBadge.textContent = `${intake.known_inputs_count}/${intake.total_fields_count} answered · ${activeIntakeQuestions.length} decisive question(s)`;
    el.intakeBadge.dataset.state = "warn";
    activeIntakeQuestions.forEach((q, idx) => {
      el.intakeFields.append(renderIntakeQuestionControl(q, idx));
    });
    el.intakeSubmitRow.hidden = false;
  }

  el.outIntake.textContent = JSON.stringify(
    {
      rule: intake.rule,
      status: intake.status,
      done: intake.done,
      answered_facts: intakeFacts,
      skipped_questions_count: intake.skipped_questions_count,
      controlling_citations: intake.controlling_citations,
    },
    null,
    2
  );
}

function runAll() {
  resetExecutionOutputs();
  runCheckAndDerived();
  if (!isCorpusFile(el.filename.value)) {
    runTests();
    if (el.events.value.trim() && el.events.value.trim() !== "[]") {
      runSimulate();
    } else if (el.rule.value.trim()) {
      runEval();
      runIntake();
    }
  }
}

async function fetchGzipText(url) {
  if (uscShardCache.has(url)) return uscShardCache.get(url);
  const resp = await fetch(url);
  if (!resp.ok) return null;
  let text;
  if (url.endsWith(".gz") && typeof DecompressionStream !== "undefined" && resp.body) {
    const decompressed = resp.body.pipeThrough(new DecompressionStream("gzip"));
    text = await new Response(decompressed).text();
  } else {
    text = await resp.text();
  }
  uscShardCache.set(url, text);
  return text;
}

async function loadUscShardManifest() {
  if (uscManifestCache !== undefined) return uscManifestCache;
  try {
    const resp = await fetch("./shards/manifest.json");
    if (!resp.ok) {
      uscManifestCache = null;
      return null;
    }
    uscManifestCache = await resp.json();
    return uscManifestCache;
  } catch {
    uscManifestCache = null;
    return null;
  }
}

async function maybeLintUploadedAgainstLiveShards(fname, xmlText, docxBytes) {
  if (!wasm) return;
  const det = docxBytes
    ? JSON.parse(wasm.detect_docx_usc_titles_bytes(docxBytes, fname))
    : JSON.parse(wasm.detect_bill_usc_titles_source(xmlText, fname));
  if (!det.ok || !Array.isArray(det.titles) || det.titles.length === 0) return;

  const manifest = await loadUscShardManifest();
  if (!manifest || !manifest.shards) return;

  const wanted = det.titles.filter((t) => manifest.shards[t]).slice(0, 6);
  if (wanted.length === 0) return;

  el.diagSummary.textContent = `Fetching live U.S.C. Title(s) ${wanted.join(", ")}…`;
  const shardTexts = (
    await Promise.all(wanted.map((t) => fetchGzipText(`./shards/${manifest.shards[t]}.gz`)))
  ).filter(Boolean);
  if (shardTexts.length === 0) return;

  const backrefsText = manifest.backrefs_file
    ? (await fetchGzipText(`./shards/${manifest.backrefs_file}.gz`)) || ""
    : "";
  const shardsArrayJson = `[${shardTexts.join(",")}]`;
  const res = docxBytes
    ? JSON.parse(
        wasm.lint_docx_bill_against_shards_bytes(shardsArrayJson, docxBytes, fname, backrefsText)
      )
    : JSON.parse(
        wasm.lint_bill_against_shards_source(shardsArrayJson, xmlText, fname, backrefsText)
      );
  if (res.ok) {
    res.schema = `${res.schema} (Titles ${wanted.join(", ")})`;
    renderXmlLintResult(res);
  }
}

function loadPreset(presetId) {
  const preset = PRESETS.find((p) => p.id === presetId) || PRESETS[0];
  el.presetSelect.value = preset.id;
  intakeFacts = {};
  activeBaseXml = preset.baseXml || null;
  activeDocxBytes = null;
  lastDocxFindings = null;
  if (el.btnDownloadDocx) el.btnDownloadDocx.hidden = true;
  el.filename.value = preset.filename;
  el.source.value = preset.source;
  el.rule.value = preset.rule;
  el.asOf.value = preset.asOf;
  el.court.value = preset.court;
  el.facts.value = preset.facts;
  el.events.value = preset.events;
  const tab = document.getElementById(preset.defaultTab);
  if (tab) selectTab(tab);
  runAll();
}

for (const preset of PRESETS) {
  const opt = document.createElement("option");
  opt.value = preset.id;
  opt.textContent = preset.label;
  el.presetSelect.append(opt);
}

el.presetSelect.addEventListener("change", () => loadPreset(el.presetSelect.value));
el.btnRun.addEventListener("click", runAll);
el.btnEval.addEventListener("click", () => {
  runEval();
  selectTab(document.getElementById("tab-eval"));
});
el.btnTests.addEventListener("click", () => {
  runTests();
  selectTab(document.getElementById("tab-tests"));
});
el.btnSimulate.addEventListener("click", () => {
  runSimulate();
  selectTab(document.getElementById("tab-simulate"));
});
el.btnIntakeReset.addEventListener("click", () => {
  intakeFacts = {};
  runIntake();
});
el.intakeForm.addEventListener("submit", (ev) => {
  ev.preventDefault();
  if (!el.intakeForm.reportValidity()) return;
  const formData = new FormData(el.intakeForm);
  for (const q of activeIntakeQuestions) {
    const raw = formData.get(q.field);
    if (raw !== null && String(raw).trim() !== "") {
      setNestedFact(intakeFacts, q.field, coerceIntakeInput(q, raw));
    }
  }
  runIntake();
});
el.graphFormat.addEventListener("change", runCheckAndDerived);
el.compileTarget.addEventListener("change", runCheckAndDerived);
el.btnCopyCompile.addEventListener("click", async () => {
  try {
    await navigator.clipboard.writeText(el.outCompile.textContent || "");
    el.btnCopyCompile.textContent = "Copied!";
    setTimeout(() => {
      el.btnCopyCompile.textContent = "Copy Code";
    }, 1200);
  } catch {
    el.btnCopyCompile.textContent = "Copy Failed";
  }
});
el.btnUpload.addEventListener("click", () => el.fileUpload.click());
if (el.btnDownloadDocx) {
  el.btnDownloadDocx.addEventListener("click", () => {
    if (!wasm || !activeDocxBytes) return;
    const origName = el.filename.value.trim() || "draft.docx";
    const annotated =
      lastDocxFindings && lastDocxFindings.length > 0
        ? wasm.annotate_docx_with_findings_bytes_wasm(
            activeDocxBytes,
            origName,
            JSON.stringify(lastDocxFindings)
          )
        : wasm.annotate_docx_bytes_wasm(activeDocxBytes, origName);
    if (!annotated || annotated.length === 0) return;
    const blob = new Blob([annotated], {
      type: "application/vnd.openxmlformats-officedocument.wordprocessingml.document",
    });
    const url = URL.createObjectURL(blob);
    const a = document.createElement("a");
    const stem = origName.replace(/\.docx$/i, "");
    a.href = url;
    a.download = `${stem}_juris_comments.docx`;
    document.body.append(a);
    a.click();
    a.remove();
    setTimeout(() => URL.revokeObjectURL(url), 1000);
  });
}
el.fileUpload.addEventListener("change", async () => {
  const file = el.fileUpload.files?.[0];
  if (!file || !wasm) return;
  activeBaseXml = null;
  activeDocxBytes = null;
  lastDocxFindings = null;
  if (el.btnDownloadDocx) el.btnDownloadDocx.hidden = true;
  el.filename.value = file.name;
  if (file.name.toLowerCase().endsWith(".docx")) {
    const bytes = new Uint8Array(await file.arrayBuffer());
    activeDocxBytes = bytes;
    if (el.btnDownloadDocx) el.btnDownloadDocx.hidden = false;
    el.source.value = `[Binary Word .docx loaded: ${file.name} (${bytes.length} bytes) — linted locally in WebAssembly; click "Download Commented .docx" for native Word margin comments]`;
    runCheckAndDerived();
    selectTab(document.getElementById("tab-check"));
    void maybeLintUploadedAgainstLiveShards(file.name, "", bytes);
  } else {
    const text = await file.text();
    el.source.value = text;
    runAll();
    if (isXmlFile(file.name)) {
      selectTab(document.getElementById("tab-check"));
      void maybeLintUploadedAgainstLiveShards(file.name, text, null);
    }
  }
  el.fileUpload.value = "";
});
el.btnFormat.addEventListener("click", () => {
  if (!wasm || isCorpusFile(el.filename.value)) return;
  const res = JSON.parse(wasm.format_source(el.source.value, el.filename.value.trim() || "playground.law"));
  if (res.ok && typeof res.formatted === "string") {
    el.source.value = res.formatted;
    runCheckAndDerived();
  } else {
    renderCards([{ kind: "error", title: "Format Error", body: res.error || "Unable to format source" }]);
  }
});

el.source.addEventListener("input", () => {
  clearTimeout(debounceTimer);
  debounceTimer = setTimeout(runCheckAndDerived, 220);
});
el.filename.addEventListener("input", () => {
  clearTimeout(debounceTimer);
  debounceTimer = setTimeout(runCheckAndDerived, 220);
});

async function boot() {
  const requestedPreset = new URLSearchParams(window.location.search).get("preset");
  const initialPreset = PRESETS.some((p) => p.id === requestedPreset) ? requestedPreset : PRESETS[0].id;
  loadPreset(initialPreset);
  try {
    const mod = await import("./pkg/juris_wasm.js");
    await mod.default();
    wasm = mod;
    el.status.textContent = `WASM v${wasm.juris_version()} Ready`;
    el.status.dataset.state = "ready";
    runAll();
  } catch (err) {
    el.status.textContent = "WASM Bundle Not Built";
    el.status.dataset.state = "error";
    renderCards([
      {
        kind: "warn",
        title: "Build the WebAssembly bundle first",
        body:
          "Run `./playground/build.sh` from the repository root (requires `wasm32-unknown-unknown` and `wasm-bindgen-cli`), " +
          "then serve `./playground` over HTTP (e.g., `python3 -m http.server -d playground 8080`). " +
          `Loader detail: ${err.message || err}`,
      },
    ]);
  }
}

boot();
