//! Automated Congressional Bill CI report model, static HTML dashboard, and RSS 2.0 feed (`juris watch`).
//!
//! Pure-Rust, zero-external-asset rendering suitable for GitHub Actions / GitHub Pages
//! continuous legislative integrity monitoring.

use super::{CfrImpact, LintFinding, LintReport};
use serde::{Deserialize, Serialize};
use std::fmt::Write as _;

/// Single bill entry inside a [`WatchReport`].
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WatchBillEntry {
    /// Bill filename or canonical Congress.gov identifier (e.g., `"BILLS-119hr4465eh.xml"`).
    pub bill_id: String,
    /// Human-readable bill title extracted from XML metadata.
    pub title: String,
    /// Optional Congress.gov or `GovInfo` source URL.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source_url: Option<String>,
    /// U.S. Code titles amended/referenced by the bill.
    pub titles_touched: Vec<String>,
    /// Structural amendments applied during simulation.
    pub amendments_applied: usize,
    /// Structural error count.
    pub error_count: usize,
    /// Structural warning count.
    pub warning_count: usize,
    /// All lint findings (including Ramseyer Before/After diffs).
    pub findings: Vec<LintFinding>,
    /// Downstream eCFR regulations referencing or deriving `<AUTH>` authority from amended U.S.C. sections.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub downstream_cfr_impacts: Vec<CfrImpact>,
}

/// Complete continuous legislative lint sweep produced by `juris watch`.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct WatchReport {
    /// ISO-8601 date/timestamp label for this sweep.
    pub generated_at: String,
    /// Description of the bill source (e.g., `"119th Congress Session 2 (GovInfo)"` or directory path).
    pub source: String,
    /// Total bills analyzed.
    pub bills_checked: usize,
    /// Bills with at least one structural defect.
    pub bills_with_findings: usize,
    /// Total structural errors across all bills.
    pub total_errors: usize,
    /// Total structural warnings across all bills.
    pub total_warnings: usize,
    /// Total bill amendments simulated.
    pub total_amendments: usize,
    /// Total downstream eCFR regulatory authority/citation impacts across all bills.
    pub total_cfr_impacts: usize,
    /// Per-bill entries ordered deterministically (defects first, then bill ID).
    pub entries: Vec<WatchBillEntry>,
}

impl WatchReport {
    /// Create a new empty [`WatchReport`].
    pub fn new(generated_at: impl Into<String>, source: impl Into<String>) -> Self {
        Self {
            generated_at: generated_at.into(),
            source: source.into(),
            bills_checked: 0,
            bills_with_findings: 0,
            total_errors: 0,
            total_warnings: 0,
            total_amendments: 0,
            total_cfr_impacts: 0,
            entries: Vec::new(),
        }
    }

    /// Record one bill's [`LintReport`] into this sweep.
    pub fn push_bill(
        &mut self,
        bill_id: String,
        source_url: Option<String>,
        titles_touched: Vec<String>,
        report: LintReport,
    ) {
        let error_count = report.error_count();
        let warning_count = report.warning_count();
        let cfr_count = report.downstream_cfr_impacts.len();
        self.bills_checked += 1;
        if !report.findings.is_empty() {
            self.bills_with_findings += 1;
        }
        self.total_errors += error_count;
        self.total_warnings += warning_count;
        self.total_amendments += report.amendments_applied;
        self.total_cfr_impacts += cfr_count;

        let display_title = report
            .title
            .split(" applied to ")
            .next()
            .unwrap_or(&report.title)
            .to_string();

        self.entries.push(WatchBillEntry {
            bill_id,
            title: display_title,
            source_url,
            titles_touched,
            amendments_applied: report.amendments_applied,
            error_count,
            warning_count,
            findings: report.findings,
            downstream_cfr_impacts: report.downstream_cfr_impacts,
        });
    }

    /// Sort entries so bills with errors appear first, then CFR impacts, then bill ID.
    pub fn sort_by_severity(&mut self) {
        self.entries.sort_by(|a, b| {
            b.error_count
                .cmp(&a.error_count)
                .then_with(|| b.warning_count.cmp(&a.warning_count))
                .then_with(|| {
                    b.downstream_cfr_impacts
                        .len()
                        .cmp(&a.downstream_cfr_impacts.len())
                })
                .then_with(|| a.bill_id.cmp(&b.bill_id))
        });
    }

    /// Render a standalone, zero-external-asset HTML dashboard (`index.html`).
    pub fn render_html(&self) -> String {
        let mut out = String::with_capacity(8192);
        let _ = writeln!(
            out,
            r#"<!doctype html>
<html lang="en">
<head>
  <meta charset="utf-8" />
  <meta name="viewport" content="width=device-width, initial-scale=1" />
  <title>Juris Legislative CI — {}</title>
  <style>
    :root {{ color-scheme: dark light; --bg: #0f141c; --panel: #171e29; --border: #2a3547; --text: #e6edf3; --muted: #8b949e; --err: #f85149; --warn: #d29922; --ok: #3fb950; --accent: #58a6ff; }}
    body {{ margin: 0; font-family: system-ui, -apple-system, sans-serif; background: var(--bg); color: var(--text); line-height: 1.5; }}
    header {{ padding: 1.5rem 2rem; border-bottom: 1px solid var(--border); background: var(--panel); }}
    header h1 {{ margin: 0 0 0.35rem; font-size: 1.45rem; }}
    header p {{ margin: 0; color: var(--muted); font-size: 0.92rem; }}
    main {{ max-width: 1120px; margin: 0 auto; padding: 1.5rem 2rem 3rem; }}
    .kpis {{ display: grid; grid-template-columns: repeat(auto-fit, minmax(155px, 1fr)); gap: 0.75rem; margin-bottom: 1.25rem; }}
    .kpi {{ background: var(--panel); border: 1px solid var(--border); border-radius: 8px; padding: 0.85rem 1rem; }}
    .kpi .num {{ font-size: 1.6rem; font-weight: 700; display: block; }}
    .kpi .lbl {{ font-size: 0.8rem; color: var(--muted); text-transform: uppercase; letter-spacing: 0.04em; }}
    .filters {{ display: flex; gap: 0.5rem; margin-bottom: 1rem; flex-wrap: wrap; }}
    .filters button {{ background: var(--panel); color: var(--text); border: 1px solid var(--border); padding: 0.4rem 0.85rem; border-radius: 6px; cursor: pointer; font-size: 0.85rem; }}
    .filters button.active {{ border-color: var(--accent); color: var(--accent); font-weight: 600; }}
    .bill-card {{ background: var(--panel); border: 1px solid var(--border); border-radius: 8px; padding: 1rem 1.2rem; margin-bottom: 0.9rem; }}
    .bill-card.has-error {{ border-left: 4px solid var(--err); }}
    .bill-card.has-cfr {{ border-left: 4px solid var(--accent); }}
    .bill-head {{ display: flex; justify-content: space-between; align-items: baseline; gap: 1rem; flex-wrap: wrap; }}
    .bill-title {{ font-weight: 600; font-size: 1rem; }}
    .badges {{ display: flex; gap: 0.4rem; flex-wrap: wrap; }}
    .badge {{ font-size: 0.75rem; padding: 0.15rem 0.5rem; border-radius: 999px; font-weight: 600; }}
    .badge-err {{ background: rgba(248,81,73,0.18); color: var(--err); }}
    .badge-warn {{ background: rgba(210,153,34,0.18); color: var(--warn); }}
    .badge-ok {{ background: rgba(63,185,80,0.16); color: var(--ok); }}
    .badge-cfr {{ background: rgba(88,166,255,0.18); color: var(--accent); }}
    .meta {{ color: var(--muted); font-size: 0.82rem; margin-top: 0.25rem; }}
    .finding {{ margin-top: 0.7rem; padding: 0.65rem 0.8rem; background: rgba(0,0,0,0.22); border-radius: 6px; font-size: 0.88rem; }}
    .ramseyer {{ margin-top: 0.45rem; font-family: ui-monospace, SFMono-Regular, monospace; font-size: 0.8rem; border-left: 2px solid var(--border); padding-left: 0.65rem; }}
    .ram-before {{ color: #ff7b72; }}
    .ram-after {{ color: #7ee787; }}
    .cfr-list {{ margin-top: 0.65rem; font-size: 0.84rem; padding-left: 1.2rem; color: var(--muted); }}
    a {{ color: var(--accent); }}
    code {{ font-family: ui-monospace, SFMono-Regular, monospace; font-size: 0.85em; }}
  </style>
</head>
<body>
  <header>
    <h1>Juris Continuous Legislative &amp; Regulatory CI</h1>
    <p>Source: {} &middot; Generated: {} &middot; <a href="feed.json">JSON Feed</a> &middot; <a href="feed.xml">RSS Feed</a></p>
  </header>
  <main>
    <section class="kpis">
      <div class="kpi"><span class="num">{}</span><span class="lbl">Bills Checked</span></div>
      <div class="kpi"><span class="num">{}</span><span class="lbl">Bills With Defects</span></div>
      <div class="kpi"><span class="num">{}</span><span class="lbl">Structural Errors</span></div>
      <div class="kpi"><span class="num">{}</span><span class="lbl">Amendments Simulated</span></div>
      <div class="kpi"><span class="num">{}</span><span class="lbl">Downstream CFR Impacts</span></div>
    </section>
    <div class="filters">
      <button class="active" onclick="filterBills('defects', this)">With Defects ({})</button>
      <button onclick="filterBills('cfr', this)">With CFR Impact</button>
      <button onclick="filterBills('all', this)">All Bills ({})</button>
    </div>
    <section id="bills">"#,
            escape_html(&self.source),
            escape_html(&self.source),
            escape_html(&self.generated_at),
            self.bills_checked,
            self.bills_with_findings,
            self.total_errors,
            self.total_amendments,
            self.total_cfr_impacts,
            self.bills_with_findings,
            self.bills_checked,
        );

        for entry in &self.entries {
            let has_defects = !entry.findings.is_empty();
            let has_cfr = !entry.downstream_cfr_impacts.is_empty();
            let card_cls = if entry.error_count > 0 {
                "bill-card has-error"
            } else if has_cfr {
                "bill-card has-cfr"
            } else {
                "bill-card"
            };
            let _ = writeln!(
                out,
                r#"      <article class="{card_cls}" data-defects="{has_defects}" data-cfr="{has_cfr}">"#,
            );
            let _ = write!(
                out,
                r#"        <div class="bill-head"><span class="bill-title">"#
            );
            if let Some(url) = &entry.source_url {
                let _ = write!(
                    out,
                    r#"<a href="{}">{}</a>"#,
                    escape_html(url),
                    escape_html(&entry.title)
                );
            } else {
                out.push_str(&escape_html(&entry.title));
            }
            out.push_str(r#"</span><div class="badges">"#);
            if entry.error_count > 0 {
                let _ = write!(
                    out,
                    r#"<span class="badge badge-err">{} error(s)</span>"#,
                    entry.error_count
                );
            }
            if entry.warning_count > 0 {
                let _ = write!(
                    out,
                    r#"<span class="badge badge-warn">{} warning(s)</span>"#,
                    entry.warning_count
                );
            }
            if entry.error_count == 0 && entry.warning_count == 0 {
                out.push_str(r#"<span class="badge badge-ok">Clean</span>"#);
            }
            if has_cfr {
                let _ = write!(
                    out,
                    r#"<span class="badge badge-cfr">{} CFR impact(s)</span>"#,
                    entry.downstream_cfr_impacts.len()
                );
            }
            out.push_str("</div></div>\n");

            let titles_str = if entry.titles_touched.is_empty() {
                "none".to_string()
            } else {
                entry.titles_touched.join(", ")
            };
            let _ = writeln!(
                out,
                r#"        <div class="meta"><code>{}</code> &middot; Titles: {} &middot; Amendments applied: {}</div>"#,
                escape_html(&entry.bill_id),
                escape_html(&titles_str),
                entry.amendments_applied
            );

            for f in &entry.findings {
                let _ = writeln!(
                    out,
                    r#"        <div class="finding"><strong>[{} | {}]</strong> <code>{}</code>: {}"#,
                    escape_html(&f.code),
                    escape_html(&f.severity.to_string()),
                    escape_html(&f.site),
                    escape_html(&f.message),
                );
                if let Some(ram) = &f.ramseyer {
                    let _ = writeln!(
                        out,
                        r#"          <div class="ramseyer"><div>Ramseyer ({})</div><div class="ram-before">- BEFORE: {}</div><div class="ram-after">+ AFTER:  {}</div></div>"#,
                        escape_html(&ram.provision),
                        escape_html(&ram.before),
                        escape_html(&ram.after),
                    );
                }
                out.push_str("        </div>\n");
            }

            if has_cfr {
                out.push_str("        <ul class=\"cfr-list\">\n");
                for imp in entry.downstream_cfr_impacts.iter().take(12) {
                    let _ = writeln!(
                        out,
                        r"          <li><code>{}</code> ({}) [{}] &larr; <code>{}</code> ({})</li>",
                        escape_html(&imp.cfr_node),
                        escape_html(&imp.cfr_heading),
                        escape_html(&imp.edge_kind.to_string()),
                        escape_html(&imp.usc_target),
                        escape_html(&imp.raw_cite),
                    );
                }
                if entry.downstream_cfr_impacts.len() > 12 {
                    let _ = writeln!(
                        out,
                        "          <li>&hellip;and {} more downstream CFR link(s) (see feed.json)</li>",
                        entry.downstream_cfr_impacts.len() - 12
                    );
                }
                out.push_str("        </ul>\n");
            }

            out.push_str("      </article>\n");
        }

        out.push_str(
            r"    </section>
  </main>
  <script>
    function filterBills(mode, btn) {
      document.querySelectorAll('.filters button').forEach(b => b.classList.remove('active'));
      if (btn) btn.classList.add('active');
      document.querySelectorAll('.bill-card').forEach(card => {
        const d = card.dataset.defects === 'true';
        const c = card.dataset.cfr === 'true';
        const show = mode === 'all' || (mode === 'defects' && d) || (mode === 'cfr' && c);
        card.style.display = show ? '' : 'none';
      });
    }
    filterBills('defects', document.querySelector('.filters button'));
  </script>
</body>
</html>
",
        );
        out
    }

    /// Render a valid RSS 2.0 XML feed (`feed.xml`) of bills with structural defects or CFR impacts.
    pub fn render_rss(&self, site_url: &str) -> String {
        let mut out = String::with_capacity(2048);
        let _ = writeln!(out, r#"<?xml version="1.0" encoding="UTF-8"?>"#);
        let _ = writeln!(out, r#"<rss version="2.0"><channel>"#);
        let _ = writeln!(
            out,
            "  <title>Juris Legislative &amp; Regulatory CI ({})</title>",
            escape_xml(&self.source)
        );
        let _ = writeln!(out, "  <link>{}</link>", escape_xml(site_url));
        let _ = writeln!(
            out,
            "  <description>Automated deterministic structural lint and downstream CFR authority alerts ({} bills checked, {} defects, {} CFR impacts).</description>",
            self.bills_checked, self.total_errors, self.total_cfr_impacts
        );

        for entry in &self.entries {
            if entry.findings.is_empty() && entry.downstream_cfr_impacts.is_empty() {
                continue;
            }
            let item_link = entry.source_url.as_deref().unwrap_or(site_url);
            let mut desc = format!(
                "{} error(s), {} warning(s), {} amendment(s), {} downstream CFR impact(s).",
                entry.error_count,
                entry.warning_count,
                entry.amendments_applied,
                entry.downstream_cfr_impacts.len()
            );
            for f in entry.findings.iter().take(5) {
                let _ = write!(desc, " [{}] {}: {}", f.code, f.site, f.message);
            }
            let _ = writeln!(out, "  <item>");
            let _ = writeln!(
                out,
                "    <title>[{} err / {} CFR] {}</title>",
                entry.error_count,
                entry.downstream_cfr_impacts.len(),
                escape_xml(&entry.title)
            );
            let _ = writeln!(out, "    <link>{}</link>", escape_xml(item_link));
            let _ = writeln!(
                out,
                "    <guid isPermaLink=\"false\">juris-watch:{}:{}</guid>",
                escape_xml(&self.generated_at),
                escape_xml(&entry.bill_id)
            );
            let _ = writeln!(out, "    <description>{}</description>", escape_xml(&desc));
            let _ = writeln!(out, "  </item>");
        }
        out.push_str("</channel></rss>\n");
        out
    }
}

fn escape_html(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for ch in s.chars() {
        match ch {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&#39;"),
            _ => out.push(ch),
        }
    }
    out
}

fn escape_xml(s: &str) -> String {
    escape_html(s)
}
