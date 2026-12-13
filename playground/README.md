# Juris Browser Playground (WebAssembly)

Zero-install, 100% client-side interactive browser playground powered by `crates/juris-wasm`.

**Live deployment:** https://mike10010100.github.io/juris/

## Features

- Live syntax/type/authority/precedent checking + structural lint (`L001`–`L012`) with **Ramseyer Before/After redline diff cards**
- **Plain-English Lawyer Brief** tab (`juris report`) with rule-by-rule decision tables and statutory citations
- **Production Code Compiler** tab (`juris compile`) targeting zero-dependency exact-decimal **Python**, **TypeScript**, and **Rust** (with one-click copy)
- Canonical comment- and Markdown-preserving formatter (`juris fmt`)
- Kleene 3-valued partial-fact & forum-aware evaluation (`juris eval`)
- In-file `test "..." { ... }` execution (`juris test`)
- Event-driven deontic contract timeline simulator (`juris simulate`)
- Legal Soundness Audit (`juris audit`)
- Statutory & case-law precedent graphs (Text / Mermaid / DOT)
- Zero-`sorry` Lean 4.36 formalization export (`juris export --target lean4`)
- Live official legislative XML & Word linting: USLM 2.0 Public Laws, **H.R. 9086 vs. 22 U.S.C. live Ramseyer bill simulation**, **OASIS LegalDocML Akoma Ntoso**, eCFR, and client-side **`Open File…`** upload for **`.docx`**, `.xml`, `.law`, and `.law.md`

## Local Build & Run

```bash
chmod +x playground/build.sh
./playground/build.sh
python3 -m http.server -d playground 8080
# Open http://localhost:8080
```

> Note: `playground/pkg/` is gitignored and generated at build time (or automatically deployed via `.github/workflows/pages.yml`).
