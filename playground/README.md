# Juris Browser Playground (WebAssembly)

Zero-install, 100% client-side interactive browser playground powered by `crates/juris-wasm`.

**Live deployment:** https://mike10010100.github.io/juris/ · **Live Congress Radar:** https://mike10010100.github.io/juris/watch/

## Features

- **Adaptive Intake** tab (`intake_source`) running strong Kleene 3-valued minimal-fact questioning in the browser (including **Preset 8: 2026 Federal SNAP Eligibility**, skipping 10 of 13 fields on asset over-limit, **Preset 9: TTB Malt Beverage COLA Pre-Flight**, skipping 28 of 32 fields for intrastate `< 0.5%` products, and **Preset 10: Business-Day Calendars & Deadline Rollover** covering `USFederal`, `USBanking`, `OregonLegal`/`OregonAgency`, and deontic rollover simulation; deep-link any preset via `?preset=business_days` or `?preset=ttb_cola`)
- Live syntax/type/authority/precedent checking + structural & semantic lint (`L001`–`L017`) with **Ramseyer Before/After redline diff cards** and on-demand 58-title gzipped U.S. Code shard fetching (`/shards/`)
- **Plain-English Lawyer Brief** tab (`juris report`) with rule-by-rule decision tables and statutory citations
- **Production Code Compiler** tab (`juris compile`) targeting zero-dependency exact-decimal **Python**, **TypeScript**, and **Rust** (with one-click copy)
- Canonical comment- and Markdown-preserving formatter (`juris fmt`)
- Kleene 3-valued partial-fact & forum-aware evaluation (`juris eval`)
- In-file `test "..." { ... }` execution (`juris test`)
- Event-driven deontic contract timeline simulator (`juris simulate`)
- Legal Soundness Audit (`juris audit`), Hohfeldian delegation cascade analysis (`cascade_source`), and clause-bound XML drift sync (`sync_source`)
- Statutory & case-law precedent graphs (Text / Mermaid / DOT)
- Zero-`sorry` Lean 4.36 formalization export (`juris export --target lean4`)
- Live official legislative XML & Word linting (`L001`–`L017`): USLM 2.0 Public Laws, **H.R. 9086 vs. 22 U.S.C. live Ramseyer bill simulation**, **OASIS LegalDocML Akoma Ntoso**, eCFR, and client-side **`Open File…`** upload for **`.docx`** (with one-click **`Download Commented .docx`** injecting native Microsoft Word margin comments!), `.xml`, `.law`, and `.law.md`

## Local Build & Run

```bash
chmod +x playground/build.sh
./playground/build.sh
python3 -m http.server -d playground 8080
# Open http://localhost:8080
```

> Note: `playground/pkg/` is gitignored and generated at build time (or automatically deployed via `.github/workflows/pages.yml`).
