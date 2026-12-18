# Contributing to `juris`

Contributions are welcome—especially real-world statutory, regulatory, and contract `.law.md` models (like TTB labeling rules, state agency schedules, or benefit/tax formulas), XML/eCFR linting edge cases, and engine improvements.

## Quick GitHub Workflow (Fork → Branch → Pull Request)

If you don't have direct push access to this repository, GitHub's standard contribution flow is:

1. **Fork** [`mike10010100/juris`](https://github.com/mike10010100/juris) using the **Fork** button at the top right of the repo page.
2. **Clone your fork** locally:
   ```bash
   git clone https://github.com/<your-username>/juris.git
   cd juris
   git remote add upstream https://github.com/mike10010100/juris.git
   ```
3. **Create a feature branch** from `main`:
   ```bash
   git checkout -b feat/my-ttb-updates
   ```
4. **Add or edit your `.law.md` model** (or engine code), then verify locally (see below). You can also prototype directly in the zero-install [WebAssembly Playground](https://mike10010100.github.io/juris/) before copying into the repo.
5. **Commit and push** your branch to your fork:
   ```bash
   git add -A
   git commit -m "feat: add wine/spirits COLA rules"
   git push -u origin feat/my-ttb-updates
   ```
6. **Open a Pull Request** on GitHub from `<your-username>/juris` (`feat/my-ttb-updates`) into `mike10010100/juris` (`main`). CI will automatically run formatting, tests, Z3 verification, and Lean 4.36 checks on your PR.

## Local Checks Before Opening a PR

### For `.law` / `.law.md` Statutory or Regulatory Models
```bash
cargo build --release --bin juris
./target/release/juris fmt --check path/to/your_file.law.md
./target/release/juris check path/to/your_file.law.md
./target/release/juris test path/to/your_file.law.md
./target/release/juris verify path/to/your_file.law.md
./target/release/juris export path/to/your_file.law.md --target lean4 --verify
```

**Statutory modeling conventions:**
- Pin official U.S. Code / eCFR citations with `#[cite("...")]` (and `#[usc(...)]` / `#[cfr(...)]` + `#[provision_hash(...)]` when pinning to XML).
- Mark genuinely subjective/adjudicative standards explicitly with `discretionary` blocks rather than encoding guesses as deterministic rules.
- Include in-file `test "..." { ... }` blocks covering both happy paths and statutory edge cases, and clearly document upstream classification boundaries in a short `README.md` or header note.

### For Rust Engine Changes
See [AGENTS.md](AGENTS.md) for the full quality gate (`cargo fmt --all -- --check`, `cargo clippy --workspace --all-targets --all-features -- -D warnings`, `cargo nextest run --all-features`, `cargo test --doc --all-features`, `cargo deny check`, `cargo audit`, and `wasm32-unknown-unknown` compatibility). All crates enforce `#![forbid(unsafe_code)]` and zero production `.unwrap()`/`.expect()`/`panic!`.
