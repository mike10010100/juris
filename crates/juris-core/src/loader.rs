use crate::checker::{CheckDiagnostic, ModuleCheckInput, check_program_units};
use crate::ir::CheckedProgram;
use crate::manifest::{JurisManifest, ManifestError, PackageSummary, discover_manifest};
use juris_syntax::ast::{
    ActionPattern, Block, BreachHandler, DeonticClause, Expr, ExprKind, Item, Pattern, Program,
    Stmt, TypeExpr, VerifyKind,
};
use juris_syntax::span::Span;
use juris_syntax::{SyntaxError, parse_source_recovering};
use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use thiserror::Error;

/// Error returned while loading, linking, or statically checking a single-file or multi-file `juris` target.
#[derive(Debug, Error)]
pub enum LoadError {
    /// Failed to read a source file from disk.
    #[error("failed to read `{path}`: {source}")]
    Io {
        /// File path that could not be read.
        path: String,
        /// Underlying I/O error.
        source: std::io::Error,
    },
    /// Failed to parse or validate a `juris.toml` package manifest.
    #[error(transparent)]
    Manifest(#[from] ManifestError),
    /// One or more lexer/parser errors in a `.law` or `.law.md` file.
    #[error("syntax error in `{path}` ({} error(s))", errors.len())]
    Syntax {
        /// File path where parsing failed.
        path: String,
        /// Full source text for snippet rendering.
        source_text: String,
        /// All recovered syntax errors encountered in this file.
        errors: Vec<SyntaxError>,
    },
    /// An `import "..."` specifier could not be resolved to any file or package module.
    #[error("unresolved import `{specifier}` in `{from_file}` at {span}")]
    ImportNotFound {
        /// Raw import string literal.
        specifier: String,
        /// Importing file path.
        from_file: String,
        /// Candidate locations searched.
        searched: Vec<String>,
        /// Source span of the `import` declaration.
        span: Box<Span>,
        /// Importing file source text.
        source_text: String,
    },
    /// Cyclic import chain detected across files.
    #[error("cyclic import detected: {}", cycle.join(" -> "))]
    ImportCycle {
        /// Ordered cycle of module paths ending where it began.
        cycle: Vec<String>,
        /// Source span of the back-edge `import` declaration.
        span: Box<Span>,
        /// Source text of the file containing the cyclic import.
        source_text: String,
    },
    /// Alias linking or static type/effect/authority checking produced diagnostics.
    #[error("check failed with {} diagnostic(s)", diagnostics.len())]
    Check {
        /// Static diagnostics produced during linking or checking.
        diagnostics: Vec<CheckDiagnostic>,
        /// Multi-file source map keyed by `span.file`.
        sources: BTreeMap<String, String>,
    },
}

impl LoadError {
    /// Render a rich, compiler-style diagnostic message with exact source snippets.
    pub fn render(&self) -> String {
        match self {
            Self::Io { path, source } => format!("error: failed to read `{path}`: {source}"),
            Self::Manifest(e) => format!("error: {e}"),
            Self::Syntax {
                source_text,
                errors,
                ..
            } => errors
                .iter()
                .map(|e| e.render(source_text))
                .collect::<Vec<_>>()
                .join("\n"),
            Self::ImportNotFound {
                specifier,
                searched,
                span,
                source_text,
                ..
            } => {
                let mut msg = format!("unresolved import `{specifier}`");
                if !searched.is_empty() {
                    let _ = write!(msg, " (searched: {})", searched.join(", "));
                }
                span.render_snippet(source_text, &msg)
            }
            Self::ImportCycle {
                cycle,
                span,
                source_text,
            } => span.render_snippet(
                source_text,
                &format!("cyclic import detected: {}", cycle.join(" -> ")),
            ),
            Self::Check {
                diagnostics,
                sources,
            } => diagnostics
                .iter()
                .map(|d| d.render_with_sources(sources))
                .collect::<Vec<_>>()
                .join("\n"),
        }
    }
}

/// Complete loaded and checked single-file or multi-file `juris` workspace.
#[derive(Debug, Clone)]
pub struct LoadedWorkspace {
    /// Root display name (entry file or package name).
    pub root_name: String,
    /// Optional discovered `juris.toml` package summary.
    pub package: Option<PackageSummary>,
    /// Multi-file source text map keyed by `span.file`.
    pub sources: BTreeMap<String, String>,
    /// Unified checked Core IR across all loaded modules.
    pub program: CheckedProgram,
}

/// Load and statically check a `.law`/`.law.md` file, `juris.toml` manifest, or package directory.
///
/// Resolves all transitive `import`s and `juris.toml` dependencies, detects import cycles,
/// deduplicates diamond imports, validates and canonicalizes module aliases, and enforces
/// cross-file type, evidentiary, discretionary-effect, and `non_derogable` authority supremacy.
pub fn load_and_check_path(target: &Path) -> Result<LoadedWorkspace, LoadError> {
    let mut loader = GraphLoader::new(target)?;
    let (root_name, root_is_literate, package, entry_paths) = loader.resolve_target(target)?;

    for entry in entry_paths {
        loader.visit_file(&entry, None, None)?;
    }

    let mut diagnostics = Vec::new();
    loader.canonicalize_aliases(&mut diagnostics);
    if !diagnostics.is_empty() {
        return Err(LoadError::Check {
            diagnostics,
            sources: loader.sources,
        });
    }

    let units: Vec<ModuleCheckInput> = loader
        .ordered_modules
        .into_iter()
        .map(|m| ModuleCheckInput {
            path: m.display_name,
            canonical_path: Some(m.canonical_path.to_string_lossy().replace('\\', "/")),
            package: m.package_name,
            imports: m.resolved_imports,
            program: m.program,
        })
        .collect();

    let checked = check_program_units(&root_name, root_is_literate, package.clone(), &units)
        .map_err(|diagnostics| LoadError::Check {
            diagnostics,
            sources: loader.sources.clone(),
        })?;

    Ok(LoadedWorkspace {
        root_name,
        package,
        sources: loader.sources,
        program: checked,
    })
}

struct LoadedModule {
    canonical_path: PathBuf,
    display_name: String,
    package_name: Option<String>,
    program: Program,
    resolved_imports: Vec<(String, Option<String>)>,
    alias_targets: BTreeMap<String, PathBuf>,
}

struct ManifestCacheEntry {
    manifest_path: PathBuf,
    manifest_dir: PathBuf,
    manifest: JurisManifest,
}

struct GraphLoader {
    base_dir: PathBuf,
    manifest_cache: BTreeMap<PathBuf, Option<ManifestCacheEntry>>,
    visiting: Vec<(PathBuf, String)>,
    visited: BTreeSet<PathBuf>,
    ordered_modules: Vec<LoadedModule>,
    sources: BTreeMap<String, String>,
}

impl GraphLoader {
    fn new(target: &Path) -> Result<Self, LoadError> {
        let canonical = canonicalize_or_abs(target)?;
        let base_dir = if canonical.is_dir() {
            canonical
        } else {
            canonical
                .parent()
                .map_or_else(|| PathBuf::from("."), Path::to_path_buf)
        };
        Ok(Self {
            base_dir,
            manifest_cache: BTreeMap::new(),
            visiting: Vec::new(),
            visited: BTreeSet::new(),
            ordered_modules: Vec::new(),
            sources: BTreeMap::new(),
        })
    }

    fn resolve_target(
        &mut self,
        target: &Path,
    ) -> Result<(String, bool, Option<PackageSummary>, Vec<PathBuf>), LoadError> {
        if target.is_dir() {
            let manifest_path = target.join("juris.toml");
            if !manifest_path.is_file() {
                return Err(LoadError::Io {
                    path: manifest_path.display().to_string(),
                    source: std::io::Error::new(
                        std::io::ErrorKind::NotFound,
                        "directory does not contain a `juris.toml` manifest",
                    ),
                });
            }
            return self.resolve_manifest_target(&manifest_path);
        }

        if target.file_name().and_then(|f| f.to_str()) == Some("juris.toml") {
            return self.resolve_manifest_target(target);
        }

        let canonical_file = canonicalize_or_abs(target)?;
        let manifest_meta = self.manifest_for_file(&canonical_file)?.map(|entry| {
            (
                entry.manifest.to_summary(&entry.manifest_path),
                entry.manifest_dir.clone(),
            )
        });
        let package = if let Some((summary, mdir)) = manifest_meta {
            self.base_dir = mdir;
            Some(summary)
        } else {
            None
        };
        let is_literate = target
            .extension()
            .is_some_and(|e| e.eq_ignore_ascii_case("md"));
        let root_name = target.display().to_string();
        Ok((root_name, is_literate, package, vec![canonical_file]))
    }

    fn resolve_manifest_target(
        &mut self,
        manifest_path: &Path,
    ) -> Result<(String, bool, Option<PackageSummary>, Vec<PathBuf>), LoadError> {
        let canonical_manifest = canonicalize_or_abs(manifest_path)?;
        let manifest_dir = canonical_manifest
            .parent()
            .map_or_else(|| PathBuf::from("."), Path::to_path_buf);
        self.base_dir.clone_from(&manifest_dir);
        let manifest = JurisManifest::from_file(&canonical_manifest)?;
        let entries = manifest.root_entries(&canonical_manifest, &manifest_dir)?;
        let summary = manifest.to_summary(&canonical_manifest);
        let is_literate = entries
            .first()
            .is_some_and(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("md")));
        let root_name = format!("{} ({})", manifest.package.name, manifest_path.display());

        let mut canonical_entries = Vec::with_capacity(entries.len());
        for entry in entries {
            canonical_entries.push(canonicalize_or_abs(&entry)?);
        }
        Ok((root_name, is_literate, Some(summary), canonical_entries))
    }

    fn manifest_for_file(&mut self, file: &Path) -> Result<Option<&ManifestCacheEntry>, LoadError> {
        let dir = file
            .parent()
            .map_or_else(|| PathBuf::from("."), Path::to_path_buf);
        if !self.manifest_cache.contains_key(&dir) {
            let entry = if let Some(mpath) = discover_manifest(&dir) {
                let canonical_mpath = canonicalize_or_abs(&mpath)?;
                let mdir = canonical_mpath
                    .parent()
                    .map_or_else(|| PathBuf::from("."), Path::to_path_buf);
                let manifest = JurisManifest::from_file(&canonical_mpath)?;
                Some(ManifestCacheEntry {
                    manifest_path: canonical_mpath,
                    manifest_dir: mdir,
                    manifest,
                })
            } else {
                None
            };
            self.manifest_cache.insert(dir.clone(), entry);
        }
        Ok(self.manifest_cache.get(&dir).and_then(Option::as_ref))
    }

    fn display_path(&self, canonical: &Path) -> String {
        if let Some(rel) = relative_path(&self.base_dir, canonical) {
            return rel;
        }
        canonical.to_string_lossy().replace('\\', "/")
    }

    fn visit_file(
        &mut self,
        path: &Path,
        import_span: Option<Span>,
        importer_source: Option<&str>,
    ) -> Result<String, LoadError> {
        let canonical = canonicalize_or_abs(path)?;
        let display = self.display_path(&canonical);

        if let Some(pos) = self.visiting.iter().position(|(p, _)| p == &canonical) {
            let mut cycle: Vec<String> = self.visiting[pos..]
                .iter()
                .map(|(_, d)| d.clone())
                .collect();
            cycle.push(display);
            return Err(LoadError::ImportCycle {
                cycle,
                span: Box::new(import_span.unwrap_or_default()),
                source_text: importer_source.unwrap_or("").to_string(),
            });
        }

        if self.visited.contains(&canonical) {
            return Ok(display);
        }

        let source = std::fs::read_to_string(&canonical).map_err(|source| LoadError::Io {
            path: canonical.display().to_string(),
            source,
        })?;
        let recovery = parse_source_recovering(&source, &display);
        if !recovery.errors.is_empty() {
            return Err(LoadError::Syntax {
                path: display,
                source_text: source,
                errors: recovery.errors,
            });
        }
        let program = recovery.program;

        self.sources.insert(display.clone(), source.clone());
        let package_name = self
            .manifest_for_file(&canonical)?
            .map(|m| m.manifest.package.name.clone());

        self.visiting.push((canonical.clone(), display.clone()));

        let mut resolved_imports = Vec::new();
        let mut alias_targets = BTreeMap::new();

        for item in &program.items {
            if let Item::Import(imp) = item {
                let target_path =
                    self.resolve_import_path(&canonical, &imp.path, &imp.span, &source)?;
                let target_canonical = canonicalize_or_abs(&target_path)?;
                let target_display =
                    self.visit_file(&target_canonical, Some(imp.span.clone()), Some(&source))?;
                resolved_imports.push((target_display, imp.alias.clone()));
                if let Some(alias) = &imp.alias {
                    alias_targets.insert(alias.clone(), target_canonical);
                }
            }
        }

        self.visiting.pop();
        self.visited.insert(canonical.clone());
        self.ordered_modules.push(LoadedModule {
            canonical_path: canonical,
            display_name: display.clone(),
            package_name,
            program,
            resolved_imports,
            alias_targets,
        });

        Ok(display)
    }

    fn resolve_import_path(
        &mut self,
        from_file: &Path,
        specifier: &str,
        span: &Span,
        source_text: &str,
    ) -> Result<PathBuf, LoadError> {
        let mut searched = Vec::new();
        let from_dir = from_file
            .parent()
            .map_or_else(|| PathBuf::from("."), Path::to_path_buf);

        // 1. Explicit relative paths `./...` or `../...`
        if specifier.starts_with("./") || specifier.starts_with("../") {
            let candidate = from_dir.join(specifier);
            if let Some(found) = try_file_candidates(&candidate, &mut searched) {
                return Ok(found);
            }
            return Err(LoadError::ImportNotFound {
                specifier: specifier.to_string(),
                from_file: self.display_path(from_file),
                searched,
                span: Box::new(span.clone()),
                source_text: source_text.to_string(),
            });
        }

        // Clone manifest fields we need before mutating self
        let manifest_info = self
            .manifest_for_file(from_file)?
            .map(|entry| (entry.manifest_dir.clone(), entry.manifest.clone()));

        if let Some((manifest_dir, manifest)) = manifest_info {
            // 2. Named `[modules]` alias in `juris.toml`
            if let Some(rel) = manifest.modules.get(specifier) {
                let candidate = manifest_dir.join(rel);
                if let Some(found) = try_file_candidates(&candidate, &mut searched) {
                    return Ok(found);
                }
            }

            // 3. Named `[dependencies]` lookup (`dep` or `dep/subpath`)
            let (dep_key, subpath) = specifier
                .split_once('/')
                .map_or((specifier, None), |(k, rest)| (k, Some(rest)));
            if let Some(dep_spec) = manifest.dependencies.get(dep_key) {
                let dep_root = manifest_dir.join(dep_spec.path_str());
                if let Some(sub) = subpath {
                    // Check dependency's own `[modules]` table if it has a `juris.toml`
                    let dep_manifest_path = dep_root.join("juris.toml");
                    if dep_manifest_path.is_file()
                        && let Ok(dep_manifest) = JurisManifest::from_file(&dep_manifest_path)
                        && let Some(rel) = dep_manifest.modules.get(sub)
                        && let Some(found) = try_file_candidates(&dep_root.join(rel), &mut searched)
                    {
                        return Ok(found);
                    }
                    if let Some(found) = try_file_candidates(&dep_root.join(sub), &mut searched) {
                        return Ok(found);
                    }
                } else if dep_root.is_file() {
                    if dep_root.file_name().and_then(|n| n.to_str()) == Some("juris.toml") {
                        let dep_manifest = JurisManifest::from_file(&dep_root)?;
                        let dep_dir = dep_root
                            .parent()
                            .map_or_else(|| PathBuf::from("."), Path::to_path_buf);
                        let entries = dep_manifest.root_entries(&dep_root, &dep_dir)?;
                        if let Some(first) = entries.first()
                            && let Some(found) = try_file_candidates(first, &mut searched)
                        {
                            return Ok(found);
                        }
                    } else {
                        return Ok(dep_root);
                    }
                } else if dep_root.is_dir() {
                    let dep_manifest_path = dep_root.join("juris.toml");
                    if dep_manifest_path.is_file() {
                        let dep_manifest = JurisManifest::from_file(&dep_manifest_path)?;
                        let entries = dep_manifest.root_entries(&dep_manifest_path, &dep_root)?;
                        if let Some(first) = entries.first()
                            && let Some(found) = try_file_candidates(first, &mut searched)
                        {
                            return Ok(found);
                        }
                    }
                }
            }

            // 4. Relative to current file dir, then relative to package manifest dir
            if let Some(found) = try_file_candidates(&from_dir.join(specifier), &mut searched) {
                return Ok(found);
            }
            if let Some(found) = try_file_candidates(&manifest_dir.join(specifier), &mut searched) {
                return Ok(found);
            }
        } else if let Some(found) = try_file_candidates(&from_dir.join(specifier), &mut searched) {
            return Ok(found);
        }

        Err(LoadError::ImportNotFound {
            specifier: specifier.to_string(),
            from_file: self.display_path(from_file),
            searched,
            span: Box::new(span.clone()),
            source_text: source_text.to_string(),
        })
    }

    fn canonicalize_aliases(&mut self, diagnostics: &mut Vec<CheckDiagnostic>) {
        // Compute direct + transitive exported symbols per canonical module path.
        // Because `ordered_modules` is in topological post-order, every dependency's
        // exports are already computed before its importers.
        let mut exports_by_path: BTreeMap<PathBuf, ModuleExports> = BTreeMap::new();
        let display_to_canonical: BTreeMap<String, PathBuf> = self
            .ordered_modules
            .iter()
            .map(|m| (m.display_name.clone(), m.canonical_path.clone()))
            .collect();

        for m in &self.ordered_modules {
            let mut ex = ModuleExports::default();
            for item in &m.program.items {
                match item {
                    Item::Struct(s) => {
                        ex.types.insert(s.name.clone());
                    }
                    Item::Enum(e) => {
                        ex.types.insert(e.name.clone());
                        ex.enums.insert(e.name.clone());
                    }
                    Item::Rule(r) => {
                        ex.rules.insert(r.name.clone());
                    }
                    Item::Interpretation(interp) => {
                        ex.rules.insert(interp.name.clone());
                    }
                    Item::Holding(h) => {
                        ex.holdings.insert(h.name.clone());
                    }
                    Item::Deontic(d) => {
                        ex.deontics.insert(d.name.clone());
                    }
                    Item::Party(p) => {
                        for n in &p.names {
                            ex.parties.insert(n.clone());
                        }
                    }
                    _ => {}
                }
            }
            // Merge transitive exports from imported modules so aliased packages re-export shared types
            for (imp_display, _) in &m.resolved_imports {
                if let Some(imp_canon) = display_to_canonical.get(imp_display)
                    && let Some(imp_ex) = exports_by_path.get(imp_canon)
                {
                    ex.extend_from(imp_ex);
                }
            }
            exports_by_path.insert(m.canonical_path.clone(), ex);
        }

        for m in &mut self.ordered_modules {
            let mut resolver = AliasResolver {
                alias_targets: &m.alias_targets,
                exports_by_path: &exports_by_path,
                diagnostics,
            };
            resolver.rewrite_program(&mut m.program);
        }
    }
}

#[derive(Debug, Default, Clone)]
struct ModuleExports {
    types: BTreeSet<String>,
    enums: BTreeSet<String>,
    rules: BTreeSet<String>,
    holdings: BTreeSet<String>,
    deontics: BTreeSet<String>,
    parties: BTreeSet<String>,
}

impl ModuleExports {
    fn extend_from(&mut self, other: &Self) {
        self.types.extend(other.types.iter().cloned());
        self.enums.extend(other.enums.iter().cloned());
        self.rules.extend(other.rules.iter().cloned());
        self.holdings.extend(other.holdings.iter().cloned());
        self.deontics.extend(other.deontics.iter().cloned());
        self.parties.extend(other.parties.iter().cloned());
    }
}

#[derive(Clone, Copy)]
enum SymbolKind {
    Type,
    Enum,
    Rule,
    Holding,
    RuleOrHolding,
    Deontic,
    Party,
}

impl SymbolKind {
    const fn label(self) -> &'static str {
        match self {
            Self::Type => "type",
            Self::Enum => "enum",
            Self::Rule => "rule",
            Self::Holding => "holding",
            Self::RuleOrHolding => "rule or holding",
            Self::Deontic => "deontic contract",
            Self::Party => "party",
        }
    }
}

struct AliasResolver<'a> {
    alias_targets: &'a BTreeMap<String, PathBuf>,
    exports_by_path: &'a BTreeMap<PathBuf, ModuleExports>,
    diagnostics: &'a mut Vec<CheckDiagnostic>,
}

impl AliasResolver<'_> {
    fn resolve_qualified_symbol(
        &mut self,
        raw: &str,
        kind: SymbolKind,
        span: &Span,
    ) -> Option<String> {
        let (alias, symbol) = raw.split_once("::")?;
        let Some(target_path) = self.alias_targets.get(alias) else {
            self.diagnostics.push(CheckDiagnostic::new(
                "E0604",
                format!("unknown module alias `{alias}` in `{raw}`"),
                span.clone(),
            ));
            return Some(symbol.to_string());
        };
        let found = self
            .exports_by_path
            .get(target_path)
            .is_some_and(|ex| match kind {
                SymbolKind::Type => ex.types.contains(symbol),
                SymbolKind::Enum => ex.enums.contains(symbol),
                SymbolKind::Rule => ex.rules.contains(symbol),
                SymbolKind::Holding => ex.holdings.contains(symbol),
                SymbolKind::RuleOrHolding => {
                    ex.rules.contains(symbol) || ex.holdings.contains(symbol)
                }
                SymbolKind::Deontic => ex.deontics.contains(symbol),
                SymbolKind::Party => ex.parties.contains(symbol),
            });
        if !found {
            self.diagnostics.push(CheckDiagnostic::new(
                "E0605",
                format!(
                    "module alias `{alias}` does not export {} `{symbol}`",
                    kind.label()
                ),
                span.clone(),
            ));
        }
        Some(symbol.to_string())
    }

    fn rewrite_program(&mut self, program: &mut Program) {
        for item in &mut program.items {
            match item {
                Item::Struct(s) => {
                    for f in &mut s.fields {
                        self.rewrite_type(&mut f.ty);
                    }
                }
                Item::Enum(e) => {
                    for v in &mut e.variants {
                        if let Some(ty) = &mut v.payload {
                            self.rewrite_type(ty);
                        }
                    }
                }
                Item::Rule(r) => {
                    for p in &mut r.params {
                        self.rewrite_type(&mut p.ty);
                    }
                    self.rewrite_type(&mut r.return_type);
                    if let Some(ov) = &r.overrides
                        && let Some(canon) =
                            self.resolve_qualified_symbol(ov, SymbolKind::Rule, &r.span)
                    {
                        r.overrides = Some(canon);
                    }
                    if let Some(am) = &r.amends
                        && let Some(canon) =
                            self.resolve_qualified_symbol(am, SymbolKind::Rule, &r.span)
                    {
                        r.amends = Some(canon);
                    }
                    for fol in &mut r.follows {
                        if let Some(canon) =
                            self.resolve_qualified_symbol(fol, SymbolKind::Holding, &r.span)
                        {
                            *fol = canon;
                        }
                    }
                    if let Some(gf) = &mut r.grandfather_if {
                        self.rewrite_expr(gf);
                    }
                    self.rewrite_block(&mut r.body);
                }
                Item::Interpretation(interp) => {
                    for p in &mut interp.params {
                        self.rewrite_type(&mut p.ty);
                    }
                    self.rewrite_type(&mut interp.return_type);
                    if interp.target.contains("::")
                        && let Some(canon) = self.resolve_qualified_symbol(
                            &interp.target,
                            SymbolKind::Rule,
                            &interp.span,
                        )
                    {
                        interp.target = canon;
                    }
                    for fol in &mut interp.follows {
                        if let Some(canon) =
                            self.resolve_qualified_symbol(fol, SymbolKind::Holding, &interp.span)
                        {
                            *fol = canon;
                        }
                    }
                    self.rewrite_block(&mut interp.body);
                }
                Item::Holding(h) => {
                    for p in &mut h.params {
                        self.rewrite_type(&mut p.ty);
                    }
                    if let Some(rt) = &mut h.return_type {
                        self.rewrite_type(rt);
                    }
                    for t in &mut h.interprets {
                        if t.contains("::")
                            && let Some(canon) =
                                self.resolve_qualified_symbol(t, SymbolKind::Rule, &h.span)
                        {
                            *t = canon;
                        }
                    }
                    for ov in &mut h.overrules {
                        if let Some(canon) =
                            self.resolve_qualified_symbol(ov, SymbolKind::Holding, &h.span)
                        {
                            *ov = canon;
                        }
                    }
                    for fol in &mut h.follows {
                        if let Some(canon) =
                            self.resolve_qualified_symbol(fol, SymbolKind::Holding, &h.span)
                        {
                            *fol = canon;
                        }
                    }
                    for dist in &mut h.distinguishes {
                        if let Some(canon) =
                            self.resolve_qualified_symbol(dist, SymbolKind::Holding, &h.span)
                        {
                            *dist = canon;
                        }
                    }
                    if let Some(ab) = &mut h.abrogated_by
                        && ab.by.contains("::")
                        && let Some(canon) =
                            self.resolve_qualified_symbol(&ab.by, SymbolKind::Rule, &h.span)
                    {
                        ab.by = canon;
                    }
                    if let Some(body) = &mut h.body {
                        self.rewrite_block(body);
                    }
                }
                Item::Repeal(rep) => {
                    if let Some(canon) =
                        self.resolve_qualified_symbol(&rep.target, SymbolKind::Rule, &rep.span)
                    {
                        rep.target = canon;
                    }
                    if let Some(gf) = &mut rep.grandfather_if {
                        self.rewrite_expr(gf);
                    }
                }
                Item::Deontic(d) => {
                    for p in &mut d.params {
                        self.rewrite_type(&mut p.ty);
                    }
                    for c in &mut d.clauses {
                        self.rewrite_deontic_clause(c);
                    }
                }
                Item::Verify(v) => match &mut v.kind {
                    VerifyKind::Forall { vars, guard, body } => {
                        for qv in vars {
                            self.rewrite_type(&mut qv.ty);
                        }
                        if let Some(g) = guard {
                            self.rewrite_expr(g);
                        }
                        self.rewrite_expr(body);
                    }
                    VerifyKind::DeonticConsistent { target } => {
                        if let Some(canon) =
                            self.resolve_qualified_symbol(target, SymbolKind::Deontic, &v.span)
                        {
                            *target = canon;
                        }
                    }
                    VerifyKind::NoCircuitSplit { target }
                    | VerifyKind::PreemptionSound { target } => {
                        if let Some(t) = target
                            && t.contains("::")
                            && let Some(canon) =
                                self.resolve_qualified_symbol(t, SymbolKind::Rule, &v.span)
                        {
                            *t = canon;
                        }
                    }
                    VerifyKind::ForbidRetroactive { .. }
                    | VerifyKind::NoConflicts
                    | VerifyKind::NoZombiePrecedent => {}
                },
                Item::Optimize(o) => {
                    for qv in &mut o.vars {
                        self.rewrite_type(&mut qv.ty);
                    }
                    if let Some(g) = &mut o.guard {
                        self.rewrite_expr(g);
                    }
                    self.rewrite_expr(&mut o.objective);
                }
                Item::Test(t) => {
                    self.rewrite_block(&mut t.body);
                }
                Item::Import(_)
                | Item::Authority(_)
                | Item::Domain(_)
                | Item::Adjudicator(_)
                | Item::Party(_)
                | Item::Calendar(_) => {}
            }
        }
    }

    fn rewrite_deontic_clause(&mut self, clause: &mut DeonticClause) {
        self.rewrite_action(&mut clause.action);
        if let Some(dl) = &mut clause.deadline {
            self.rewrite_expr(&mut dl.duration);
        }
        if let Some(bh) = &mut clause.on_breach {
            match bh.as_mut() {
                BreachHandler::Clause(inner) => self.rewrite_deontic_clause(inner),
                BreachHandler::Block(list) => {
                    for inner in list {
                        self.rewrite_deontic_clause(inner);
                    }
                }
                BreachHandler::Remedy(terms) => {
                    for t in terms {
                        for arg in &mut t.args {
                            self.rewrite_expr(arg);
                        }
                    }
                }
            }
        }
    }

    fn rewrite_action(&mut self, action: &mut ActionPattern) {
        for arg in &mut action.args {
            self.rewrite_expr(arg);
        }
    }

    fn rewrite_type(&mut self, ty: &mut TypeExpr) {
        match ty {
            TypeExpr::Named(name, span) => {
                if let Some(canon) = self.resolve_qualified_symbol(name, SymbolKind::Type, span) {
                    *name = canon;
                }
            }
            TypeExpr::Proven { inner, .. } | TypeExpr::List(inner, _) => {
                self.rewrite_type(inner);
            }
            TypeExpr::Presumed {
                inner,
                default_expr,
                ..
            } => {
                self.rewrite_type(inner);
                if let Some(def) = default_expr {
                    self.rewrite_expr(def);
                }
            }
            TypeExpr::Map(k, v, _) => {
                self.rewrite_type(k);
                self.rewrite_type(v);
            }
            TypeExpr::Bounded {
                inner, min, max, ..
            } => {
                self.rewrite_type(inner);
                self.rewrite_expr(min);
                self.rewrite_expr(max);
            }
            TypeExpr::Money { .. } => {}
        }
    }

    fn rewrite_block(&mut self, block: &mut Block) {
        for stmt in &mut block.stmts {
            match stmt {
                Stmt::Let { ty, value, .. } => {
                    if let Some(t) = ty {
                        self.rewrite_type(t);
                    }
                    self.rewrite_expr(value);
                }
                Stmt::Require {
                    cond, else_expr, ..
                } => {
                    self.rewrite_expr(cond);
                    self.rewrite_expr(else_expr);
                }
                Stmt::Return { value, .. } => self.rewrite_expr(value),
                Stmt::Expr { expr, .. } => self.rewrite_expr(expr),
            }
        }
        if let Some(tail) = &mut block.tail {
            self.rewrite_expr(tail);
        }
    }

    fn rewrite_expr(&mut self, expr: &mut Expr) {
        let span = expr.span.clone();
        match &mut expr.kind {
            ExprKind::StructLit { name, fields } => {
                if let Some(canon) = self.resolve_qualified_symbol(name, SymbolKind::Type, &span) {
                    *name = canon;
                }
                for (_, val) in fields {
                    self.rewrite_expr(val);
                }
            }
            ExprKind::Call { callee, args } => {
                if let ExprKind::Path(segs) = &callee.kind
                    && segs.len() == 2
                {
                    let is_known_enum = self
                        .exports_by_path
                        .values()
                        .any(|ex| ex.enums.contains(&segs[0]));
                    if !is_known_enum || self.alias_targets.contains_key(&segs[0]) {
                        let raw = format!("{}::{}", segs[0], segs[1]);
                        if let Some(canon) = self.resolve_qualified_symbol(
                            &raw,
                            SymbolKind::RuleOrHolding,
                            &callee.span,
                        ) {
                            callee.kind = ExprKind::Ident(canon);
                        }
                    }
                } else {
                    self.rewrite_expr(callee);
                }
                for a in args {
                    self.rewrite_expr(a);
                }
            }
            ExprKind::Path(segs) => {
                if segs.len() == 3 {
                    let raw = format!("{}::{}", segs[0], segs[1]);
                    if let Some(enum_name) =
                        self.resolve_qualified_symbol(&raw, SymbolKind::Enum, &span)
                    {
                        let variant = segs[2].clone();
                        *segs = vec![enum_name, variant];
                    }
                } else if segs.len() == 2 && self.alias_targets.contains_key(&segs[0]) {
                    let raw = format!("{}::{}", segs[0], segs[1]);
                    if let Some(party_name) =
                        self.resolve_qualified_symbol(&raw, SymbolKind::Party, &span)
                    {
                        expr.kind = ExprKind::Ident(party_name);
                    }
                }
            }
            ExprKind::ListLit(elems) => {
                for el in elems {
                    self.rewrite_expr(el);
                }
            }
            ExprKind::MapLit(entries) => {
                for (k, v) in entries {
                    self.rewrite_expr(k);
                    self.rewrite_expr(v);
                }
            }
            ExprKind::FieldAccess { target, .. } => self.rewrite_expr(target),
            ExprKind::Index { target, index } => {
                self.rewrite_expr(target);
                self.rewrite_expr(index);
            }
            ExprKind::Unary { expr: inner, .. } => self.rewrite_expr(inner),
            ExprKind::Binary { left, right, .. } => {
                self.rewrite_expr(left);
                self.rewrite_expr(right);
            }
            ExprKind::InList { item, list } => {
                self.rewrite_expr(item);
                self.rewrite_expr(list);
            }
            ExprKind::If {
                cond,
                then_branch,
                else_branch,
            } => {
                self.rewrite_expr(cond);
                self.rewrite_block(then_branch);
                if let Some(eb) = else_branch {
                    self.rewrite_expr(eb);
                }
            }
            ExprKind::Match { scrutinee, arms } => {
                self.rewrite_expr(scrutinee);
                for arm in arms {
                    if let Pattern::Variant { path: segs, .. } = &mut arm.pattern
                        && segs.len() == 3
                    {
                        let raw = format!("{}::{}", segs[0], segs[1]);
                        if let Some(enum_name) =
                            self.resolve_qualified_symbol(&raw, SymbolKind::Enum, &arm.span)
                        {
                            let variant = segs[2].clone();
                            *segs = vec![enum_name, variant];
                        }
                    }
                    self.rewrite_expr(&mut arm.body);
                }
            }
            ExprKind::Block(b) => self.rewrite_block(b),
            ExprKind::Lambda { body, .. } => self.rewrite_expr(body),
            ExprKind::Discretionary(d) => {
                self.rewrite_type(&mut d.return_type);
                for sh in &mut d.safe_harbors {
                    self.rewrite_expr(&mut sh.condition);
                    self.rewrite_expr(&mut sh.result);
                }
            }
            ExprKind::Presumed {
                default_expr,
                rebuttal,
                ..
            } => {
                self.rewrite_expr(default_expr);
                self.rewrite_expr(rebuttal);
            }
            ExprKind::IntLit(_)
            | ExprKind::DecimalLit(_)
            | ExprKind::MoneyLit { .. }
            | ExprKind::PercentLit(_)
            | ExprKind::DateLit(_)
            | ExprKind::DurationLit { .. }
            | ExprKind::PhysicalLit { .. }
            | ExprKind::BoolLit(_)
            | ExprKind::UnknownLit
            | ExprKind::StringLit(_)
            | ExprKind::Ident(_) => {}
        }
    }
}

fn try_file_candidates(base: &Path, searched: &mut Vec<String>) -> Option<PathBuf> {
    let mut candidates = vec![base.to_path_buf()];
    if base.extension().is_none() {
        let mut as_law = base.as_os_str().to_os_string();
        as_law.push(".law");
        candidates.push(PathBuf::from(as_law));

        let mut as_law_md = base.as_os_str().to_os_string();
        as_law_md.push(".law.md");
        candidates.push(PathBuf::from(as_law_md));
    }

    for cand in candidates {
        if cand.is_file() {
            return Some(cand);
        }
        searched.push(cand.display().to_string());
    }
    None
}

fn canonicalize_or_abs(path: &Path) -> Result<PathBuf, LoadError> {
    std::fs::canonicalize(path).map_err(|source| LoadError::Io {
        path: path.display().to_string(),
        source,
    })
}

fn relative_path(base: &Path, target: &Path) -> Option<String> {
    let base_comps: Vec<_> = base.components().collect();
    let target_comps: Vec<_> = target.components().collect();
    let common = base_comps
        .iter()
        .zip(&target_comps)
        .take_while(|(a, b)| a == b)
        .count();
    if common == 0 {
        return None;
    }
    let ups = base_comps.len().saturating_sub(common);
    let mut parts: Vec<String> =
        Vec::with_capacity(ups + target_comps.len().saturating_sub(common));
    for _ in 0..ups {
        parts.push("..".to_string());
    }
    for comp in &target_comps[common..] {
        parts.push(comp.as_os_str().to_string_lossy().into_owned());
    }
    if parts.is_empty() {
        None
    } else {
        Some(parts.join("/"))
    }
}
