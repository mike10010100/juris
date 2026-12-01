use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use thiserror::Error;

/// Error returned while reading or validating a `juris.toml` legal package manifest.
#[derive(Debug, Error)]
pub enum ManifestError {
    /// Failed to read the manifest file from disk.
    #[error("failed to read manifest `{path}`: {source}")]
    Io {
        /// Manifest path.
        path: String,
        /// Underlying I/O error.
        source: std::io::Error,
    },
    /// Failed to parse TOML syntax or schema.
    #[error("invalid `juris.toml` manifest at `{path}`: {source}")]
    Parse {
        /// Manifest path.
        path: String,
        /// Underlying TOML parse error.
        source: toml::de::Error,
    },
    /// Manifest failed structural validation (e.g. missing entry point).
    #[error("invalid `juris.toml` at `{path}`: {message}")]
    Validation {
        /// Manifest path.
        path: String,
        /// Human-readable validation explanation.
        message: String,
    },
}

/// Parsed representation of a `juris.toml` multi-file statutory package manifest.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct JurisManifest {
    /// Package identity, jurisdiction metadata, and entry points.
    pub package: PackageMeta,
    /// Named local dependencies (`dep_name = { path = "../other" }` or `dep_name = "../other"`).
    #[serde(default)]
    pub dependencies: BTreeMap<String, DependencySpec>,
    /// Logical module aliases mapped to relative `.law` / `.law.md` file paths.
    #[serde(default)]
    pub modules: BTreeMap<String, String>,
}

/// `[package]` metadata section of `juris.toml`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PackageMeta {
    /// Canonical package name (e.g., `"bay-city-housing-code"`).
    pub name: String,
    /// Semantic version string (e.g., `"0.1.0"`).
    #[serde(default = "default_version")]
    pub version: String,
    /// Optional jurisdiction identifier (e.g., `"US-CA"`, `"US-Federal"`, `"US-TX-Austin"`).
    #[serde(default)]
    pub jurisdiction: Option<String>,
    /// Optional human-readable package description.
    #[serde(default)]
    pub description: Option<String>,
    /// Primary entry `.law` or `.law.md` file relative to `juris.toml`.
    #[serde(default)]
    pub entry: Option<String>,
    /// Optional multiple entry `.law` / `.law.md` files loaded together as one statutory graph.
    #[serde(default)]
    pub entries: Vec<String>,
}

fn default_version() -> String {
    "0.1.0".to_string()
}

/// Dependency specification in `[dependencies]`.
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(untagged)]
pub enum DependencySpec {
    /// Shorthand local path string (`federal = "../federal"`).
    PathString(String),
    /// Structured local path table (`federal = { path = "../federal" }`).
    Detailed {
        /// Relative or absolute path to a dependency directory, `juris.toml`, or `.law` file.
        path: String,
    },
}

impl DependencySpec {
    /// Return the configured filesystem path string for this dependency.
    pub const fn path_str(&self) -> &str {
        match self {
            Self::PathString(p) => p.as_str(),
            Self::Detailed { path } => path.as_str(),
        }
    }
}

/// Compact package summary carried inside [`crate::ir::CheckedProgram`].
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct PackageSummary {
    /// Package name from `juris.toml`.
    pub name: String,
    /// Package version from `juris.toml`.
    pub version: String,
    /// Optional jurisdiction tag from `juris.toml`.
    pub jurisdiction: Option<String>,
    /// Optional package description.
    pub description: Option<String>,
    /// Path to the `juris.toml` manifest file.
    pub manifest_path: String,
}

impl JurisManifest {
    /// Read, parse, and validate a `juris.toml` manifest from disk.
    pub fn from_file(path: &Path) -> Result<Self, ManifestError> {
        let path_str = path.display().to_string();
        let raw = std::fs::read_to_string(path).map_err(|source| ManifestError::Io {
            path: path_str.clone(),
            source,
        })?;
        let manifest: Self = toml::from_str(&raw).map_err(|source| ManifestError::Parse {
            path: path_str.clone(),
            source,
        })?;
        if manifest.package.name.trim().is_empty() {
            return Err(ManifestError::Validation {
                path: path_str,
                message: "`[package].name` must not be empty".to_string(),
            });
        }
        Ok(manifest)
    }

    /// Resolve the root entry file(s) declared by `entries` or `entry` relative to `manifest_dir`.
    pub fn root_entries(
        &self,
        manifest_path: &Path,
        manifest_dir: &Path,
    ) -> Result<Vec<PathBuf>, ManifestError> {
        let mut raw_entries = Vec::new();
        if let Some(entry) = &self.package.entry {
            raw_entries.push(entry.clone());
        }
        for e in &self.package.entries {
            if !raw_entries.contains(e) {
                raw_entries.push(e.clone());
            }
        }
        if raw_entries.is_empty() {
            return Err(ManifestError::Validation {
                path: manifest_path.display().to_string(),
                message: "manifest must declare `[package].entry` or `[package].entries`"
                    .to_string(),
            });
        }
        Ok(raw_entries
            .into_iter()
            .map(|rel| manifest_dir.join(rel))
            .collect())
    }

    /// Convert manifest metadata into a serializable [`PackageSummary`].
    pub fn to_summary(&self, manifest_path: &Path) -> PackageSummary {
        PackageSummary {
            name: self.package.name.clone(),
            version: self.package.version.clone(),
            jurisdiction: self.package.jurisdiction.clone(),
            description: self.package.description.clone(),
            manifest_path: manifest_path.display().to_string(),
        }
    }
}

/// Walk upward from `start` (file or directory) to locate the nearest enclosing `juris.toml`.
pub fn discover_manifest(start: &Path) -> Option<PathBuf> {
    let mut cur = if start.is_dir() {
        start.to_path_buf()
    } else {
        start.parent()?.to_path_buf()
    };
    loop {
        let candidate = cur.join("juris.toml");
        if candidate.is_file() {
            return Some(candidate);
        }
        if !cur.pop() {
            return None;
        }
    }
}
