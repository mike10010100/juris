# Juris VS Code Extension

Syntax highlighting and Language Server Protocol (LSP) integration for **Juris** (`.law` and Literate Markdown `.law.md` fenced ` ```juris ` blocks).

## Features

- **TextMate grammar** for `.law` files (`source.juris`) and embedded ` ```juris ` / ` ```law ` code fences inside `.law.md` Markdown files.
- **Pure-Rust LSP client** wired directly to `juris lsp` over stdio:
  - Live syntax & static-check diagnostics (including cross-file `RelatedSpan` locations)
  - Hover documentation for rules, structs, enums, holdings, and deontic clauses
  - Go-to-definition (`textDocument/definition`)
  - Document outline symbols (`textDocument/documentSymbol`)
  - Keyword & symbol completion (`textDocument/completion`)
  - Canonical comment- and Markdown-preserving formatting (`textDocument/formatting`)

## Setup

1. Install the `juris` binary (or ensure `juris` is on your `PATH`, or configure `juris.serverPath` in VS Code settings).
2. Install the LSP client dependency and package or run in development host:

```bash
cd editors/vscode
npm install
# Launch directly in VS Code Extension Development Host:
code --extensionDevelopmentPath="$PWD"
# Or package a VSIX archive:
npx @vscode/vsce package
code --install-extension juris-lang-1.1.0.vsix
```

## Settings

| Setting | Default | Description |
| --- | --- | --- |
| `juris.serverPath` | `"juris"` | Path to the `juris` executable (`<serverPath> lsp`). |
| `juris.enableLsp` | `true` | Enable or disable the stdio LSP client. |
