# Juris Browser Playground (WebAssembly)

Zero-install, 100% client-side interactive browser playground powered by `crates/juris-wasm`.

**Live deployment:** https://mike10010100.github.io/juris/

## Features

- Live syntax/type/authority/precedent checking + structural lint (`L001`–`L012`)
- Canonical comment- and Markdown-preserving formatter (`juris fmt`)
- Kleene 3-valued partial-fact & forum-aware evaluation (`juris eval`)
- In-file `test "..." { ... }` execution (`juris test`)
- Event-driven deontic contract timeline simulator (`juris simulate`)
- Legal Soundness Audit (`juris audit`)
- Statutory & case-law precedent graphs (Text / Mermaid / DOT)
- Zero-`sorry` Lean 4.36 formalization export (`juris export --target lean4`)
- Live official federal XML linting (USLM 2.0 Public Laws, Congress Bill DTD, eCFR)

## Local Build & Run

```bash
chmod +x playground/build.sh
./playground/build.sh
python3 -m http.server -d playground 8080
# Open http://localhost:8080
```

> Note: `playground/pkg/` is gitignored and generated at build time (or automatically deployed via `.github/workflows/pages.yml`).
