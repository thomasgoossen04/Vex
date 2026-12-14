//! `vmm` (Vex Module Manager): project scaffolding, manifest (`vmm.toml`) & lockfile (`vmm.lock`),
//! local path and Git dependency resolution, native C interop (`[c]` + `pkg-config`), and content-hashed build caching.

use crate::driver::{self, CompileConfig, Output};
use crate::embed::EmbedPaths;
use crate::progress::Progress;
use crate::toolchain::{CcJob, CppShimJob, IncrementalJob, Optimize, Toolchain, update_compile_commands};
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, HashMap};
use std::io::IsTerminal;
use std::path::{Path, PathBuf};
use std::process::Command;

/// Parsed vmm.toml package manifest with package metadata, dependencies, native C/C++ linking configuration,
/// `[module_kinds]`, `[features]`, `[compute]` and `[[runtime_libs]]`. Note: `to_toml_string` does not write
/// `[compute]`.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Manifest {
    pub package: PackageMeta,
    #[serde(default)]
    pub dependencies: BTreeMap<String, DependencySpec>,
    #[serde(default)]
    pub c: CConfig,
    #[serde(default)]
    pub cpp: CppConfig,
    /// `[module_kinds]`: custom module kind keyword -> emitter package (spec/20-module-kinds.md).
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub module_kinds: BTreeMap<String, ModuleKindSpec>,
    /// `[features]`: feature name -> features it enables; `default` lists the ones on by default.
    #[serde(default)]
    pub features: BTreeMap<String, Vec<String>>,
    /// `[compute]`: GPU compute settings (`backend = "opencl" | "cuda"`).
    #[serde(default, skip_serializing_if = "ComputeConfig::is_empty")]
    pub compute: ComputeConfig,
    /// `[[runtime_libs]]`: shared libraries the program loads at runtime, copied next to built executables.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub runtime_libs: Vec<RuntimeLib>,
    /// `[feature.<name>.c]` / `[feature.<name>.cpp]`: native build settings that apply only while the feature
    /// is enabled.
    #[serde(default, rename = "feature", skip_serializing_if = "BTreeMap::is_empty")]
    pub feature_configs: BTreeMap<String, FeatureConfig>,
    /// `[[pre_build]]`: cross-platform scripts/commands executed before compilation.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub pre_build: Vec<PreBuildHook>,
    /// `[release]`: release build settings (only the root package's apply).
    #[serde(default, skip_serializing_if = "ReleaseConfig::is_empty")]
    pub release: ReleaseConfig,
}

/// `[release]` table in `vmm.toml`.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct ReleaseConfig {
    /// What release builds optimize for: `balanced` (default), `speed`, `size` or `build_time`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub optimize: Option<Optimize>,
}

impl ReleaseConfig {
    pub fn is_empty(&self) -> bool {
        self.optimize.is_none()
    }
}

/// `[compute]` table in `vmm.toml`.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct ComputeConfig {
    /// Compute backend: `"opencl"` (default) or `"cuda"`.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub backend: Option<String>,
}

impl ComputeConfig {
    pub fn is_empty(&self) -> bool {
        self.backend.is_none()
    }
}

/// `[package]` of vmm.toml. `std` (default true, serialized only when false) controls the implicit standard library.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct PackageMeta {
    pub name: String,
    #[serde(default = "default_version")]
    pub version: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub entry: Option<String>,
    /// `std = false` opts out of the implicit standard library (`import std.*` then fails to resolve
    /// unless `std` is declared as a dependency).
    #[serde(default = "default_true", skip_serializing_if = "is_true")]
    pub std: bool,
    /// Optional compiler version requirement (e.g. `">=0.1.37"` or `"0.1.37"`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub vex: Option<String>,
    /// Optional pinned toolchain version for `vexup` (e.g. `"0.1.37"`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub toolchain: Option<String>,
    /// Compiler-bundled opt-in first-party packages (e.g. `["gpu"]`).
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub vex_packages: Vec<String>,
    /// Library output kind for library packages (`"static"` (default) or `"shared"`).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub lib_kind: Option<String>,
}

fn default_version() -> String {
    "0.1.0".to_string()
}

fn default_true() -> bool {
    true
}

fn is_true(b: &bool) -> bool {
    *b
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct DependencySpec {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub git: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub tag: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub branch: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rev: Option<String>,
}

/// One `[module_kinds]` entry: `name = { path = "../my-kind" }` (an emitter package directory or `.vx` file,
/// relative to the manifest) or `name = { package = "dep" }` (the root of a dependency).
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct ModuleKindSpec {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub path: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub package: Option<String>,
}

/// One `[[runtime_libs]]` entry: a shared library the program `dlopen`s at runtime. When the build
/// target matches `os`, `vmm build` copies the first `search` hit next to the executable so the program
/// also runs on machines without the library installed. Missing libraries are not an error unless `required`.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct RuntimeLib {
    /// File name, e.g. `"libMoltenVK.dylib"`.
    pub name: String,
    /// Target OS it applies to (`"macos"`, `"linux"`, `"windows"`); every target when absent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub os: Option<String>,
    /// Directories to look in, in order; relative to the declaring manifest, `$VAR/...` expands an env var.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub search: Vec<String>,
    /// Fail the build when the library is not found (default: skip it, noted with `--verbose`).
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub required: bool,
}

/// Matches either a single OS string (`os = "windows"`) or a list (`os = ["linux", "macos"]`).
#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(untagged)]
pub enum OsFilter {
    One(String),
    Many(Vec<String>),
}

impl OsFilter {
    pub fn matches(&self, host_os: &str) -> bool {
        match self {
            OsFilter::One(s) => s.eq_ignore_ascii_case(host_os),
            OsFilter::Many(v) => v.iter().any(|s| s.eq_ignore_ascii_case(host_os)),
        }
    }
}

/// One `[[pre_build]]` entry: a cross-platform script or command executed before compilation.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct PreBuildHook {
    /// Optional human-readable label printed in build output.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub name: Option<String>,
    /// Host OS filter: `"linux"`, `"macos"`, `"windows"`, or a list like `["linux", "macos"]`; all OSes when absent.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub os: Option<OsFilter>,
    /// Path to a script relative to the declaring manifest (`.sh`, `.py`, `.ps1`, `.bat`, `.cmd`, or executable).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub script: Option<String>,
    /// Explicit command argv (alternative to `script`), e.g. `["python3", "scripts/gen.py"]`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub command: Vec<String>,
    /// Extra arguments appended to `script` or `command`.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub args: Vec<String>,
    /// Optional working directory relative to the declaring manifest (defaults to the manifest directory).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cwd: Option<String>,
    /// Optional output file paths (relative to the manifest). When non-empty and all exist, the hook is skipped.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub outputs: Vec<String>,
}

/// The settings of one `[feature.<name>]` table.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct FeatureConfig {
    #[serde(default, skip_serializing_if = "CConfig::is_empty")]
    pub c: CConfig,
    #[serde(default, skip_serializing_if = "CppConfig::is_empty")]
    pub cpp: CppConfig,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct CConfig {
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub include_dirs: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub lib_dirs: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub libs: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub cflags: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub c_sources: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub pkg_config: Vec<String>,
}

impl CConfig {
    pub fn is_empty(&self) -> bool {
        self.include_dirs.is_empty()
            && self.lib_dirs.is_empty()
            && self.libs.is_empty()
            && self.cflags.is_empty()
            && self.c_sources.is_empty()
            && self.pkg_config.is_empty()
    }
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct CppConfig {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub std: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub include_dirs: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub lib_dirs: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub libs: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub cxxflags: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub pkg_config: Vec<String>,
    /// C++ files compiled and linked into the program, relative to the manifest; `dir/*.cpp` takes a
    /// whole directory.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub sources: Vec<String>,
    /// File of extra linker arguments, one per line (typically written by a `[[pre_build]]` script).
    /// Lines starting with `-` are passed as they are; others are library files relative to the manifest.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub link_file: Option<String>,
}

impl CppConfig {
    pub fn is_empty(&self) -> bool {
        self.std.is_none()
            && self.include_dirs.is_empty()
            && self.lib_dirs.is_empty()
            && self.libs.is_empty()
            && self.cxxflags.is_empty()
            && self.pkg_config.is_empty()
            && self.sources.is_empty()
            && self.link_file.is_none()
    }
}

/// Deterministic vmm.lock lockfile pinning resolved path and Git dependencies to exact revisions.
#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq, Eq)]
pub struct Lockfile {
    pub version: u32,
    #[serde(default, rename = "package")]
    pub packages: Vec<LockedPackage>,
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
pub struct LockedPackage {
    pub name: String,
    pub source: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub rev: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub dependencies: Vec<String>,
}

#[derive(Clone, Debug, Default)]
pub struct MergedCConfig {
    pub include_dirs: Vec<PathBuf>,
    pub lib_dirs: Vec<PathBuf>,
    pub libs: Vec<String>,
    pub cflags: Vec<String>,
    pub c_sources: Vec<PathBuf>,
}

#[derive(Clone, Debug, Default)]
pub struct MergedCppConfig {
    pub std: String,
    pub include_dirs: Vec<PathBuf>,
    pub lib_dirs: Vec<PathBuf>,
    pub libs: Vec<String>,
    pub cxxflags: Vec<String>,
    pub sources: Vec<PathBuf>,
    /// `(link_file, directory its relative entries are resolved against)`.
    pub link_files: Vec<(PathBuf, PathBuf)>,
}

/// Resolved vmm project with dependency roots, merged C/C++ configuration, lockfile, selected toolchain, enabled
/// features, -D defines, resolved module kind emitter locations, and the `[[runtime_libs]]` of all packages as (entry,
/// declaring manifest dir, package name).
#[derive(Clone, Debug)]
pub struct ResolvedProject {
    pub root: PathBuf,
    pub manifest: Manifest,
    pub entry_file: PathBuf,
    pub is_lib: bool,
    pub package_roots: HashMap<String, PathBuf>,
    pub c_config: MergedCConfig,
    pub cpp_config: MergedCppConfig,
    pub lockfile: Lockfile,
    /// C toolchain and target to build with; auto-selected (native) when `None`.
    pub toolchain: Option<Toolchain>,
    /// `[features]` of the package and all its dependencies (features are build-wide).
    pub feature_defs: BTreeMap<String, Vec<String>>,
    /// Enabled features (closure over `feature_defs`); the `default` features unless changed by `select_features`.
    pub features: Vec<String>,
    /// `[feature.<name>]` settings of all packages as (feature, declaring manifest dir, settings).
    pub feature_configs: Vec<(String, PathBuf, FeatureConfig)>,
    /// `c_config` / `cpp_config` before any feature's settings are added.
    base_c_config: MergedCConfig,
    base_cpp_config: MergedCppConfig,
    /// `-D NAME[=VALUE]` defines for `@if(define("NAME"))`.
    pub defines: Vec<(String, String)>,
    /// `[module_kinds]` resolved to emitter locations.
    pub module_kinds: Vec<(String, PathBuf)>,
    /// `[[runtime_libs]]` of the package, its dependencies and bundled packages: `(lib, manifest dir, package)`.
    pub runtime_libs: Vec<(RuntimeLib, PathBuf, String)>,
    /// `[[pre_build]]` hooks of the package, its dependencies and bundled packages: `(hook, manifest dir, package)`.
    pub pre_build: Vec<(PreBuildHook, PathBuf, String)>,
    /// What release builds optimize for: the root manifest's `[release] optimize`, overridden by `--optimize`.
    pub optimize: Optimize,
    /// Build a library package as a shared library (`.so`/`.dylib`/`.dll`), set by `--shared` or `lib_kind = "shared"`.
    pub shared: bool,
    /// CLI progress/timing reporter (default: silent no-op).
    pub progress: Progress,
}

/// Result of build_project: generated C (file, or the build dir for incremental builds), executable, whether nothing
/// was rebuilt, and recompiled/total units for incremental builds.
#[derive(Clone, Debug)]
pub struct BuildArtifact {
    /// The generated C: one `.c` file, or (split debug and release builds) the directory holding the header and units.
    pub c_file: PathBuf,
    pub exe_file: PathBuf,
    /// Nothing was compiled or linked.
    pub cached: bool,
    /// Incremental builds: `(recompiled units, total units)`.
    pub units: Option<(usize, usize)>,
}

impl Manifest {
    pub fn load(path: &Path) -> Result<Self, String> {
        let text = std::fs::read_to_string(path).map_err(|e| format!("cannot read `{}`: {e}", path.display()))?;
        Self::parse(&text, path)
    }

    pub fn parse(text: &str, path: &Path) -> Result<Self, String> {
        let manifest: Manifest = toml::from_str(text).map_err(|e| format!("invalid `{}`: {e}", path.display()))?;
        validate_package_name(&manifest.package.name)?;
        for (dep_name, spec) in &manifest.dependencies {
            validate_package_name(dep_name)?;
            spec.validate(dep_name)?;
        }
        for (name, implied) in &manifest.features {
            for f in implied {
                // `default` may switch on a dependency's feature: checked once dependencies are resolved.
                if name != "default" && !manifest.features.contains_key(f) {
                    return Err(format!("invalid `{}`: feature `{name}` enables unknown feature `{f}`", path.display()));
                }
            }
        }
        if let Some(req) = &manifest.package.vex {
            let cur = crate::version::SemVer::current();
            if !cur.matches_req(req).map_err(|e| format!("invalid `{}`: {e}", path.display()))? {
                return Err(format!(
                    "package `{}` requires Vex compiler `{req}`, but running compiler is `{cur}` (run `vexup update`)",
                    manifest.package.name
                ));
            }
        }
        Ok(manifest)
    }

    pub fn to_toml_string(&self) -> String {
        let mut out = String::new();
        out.push_str("[package]\n");
        out.push_str(&format!("name = {:?}\n", self.package.name));
        out.push_str(&format!("version = {:?}\n", self.package.version));
        if let Some(entry) = &self.package.entry {
            out.push_str(&format!("entry = {:?}\n", entry));
        }
        if !self.package.std {
            out.push_str("std = false\n");
        }
        if let Some(vex) = &self.package.vex {
            out.push_str(&format!("vex = {:?}\n", vex));
        }
        if let Some(tc) = &self.package.toolchain {
            out.push_str(&format!("toolchain = {:?}\n", tc));
        }
        if !self.package.vex_packages.is_empty() {
            out.push_str(&format!("vex_packages = {:?}\n", self.package.vex_packages));
        }
        if let Some(kind) = &self.package.lib_kind {
            out.push_str(&format!("lib_kind = {:?}\n", kind));
        }
        out.push_str("\n[dependencies]\n");
        for (name, spec) in &self.dependencies {
            out.push_str(&format!("{name} = {}\n", spec.to_inline_toml()));
        }
        if !self.c.is_empty() {
            out.push_str("\n[c]\n");
            if !self.c.include_dirs.is_empty() {
                out.push_str(&format!("include_dirs = {:?}\n", self.c.include_dirs));
            }
            if !self.c.lib_dirs.is_empty() {
                out.push_str(&format!("lib_dirs = {:?}\n", self.c.lib_dirs));
            }
            if !self.c.libs.is_empty() {
                out.push_str(&format!("libs = {:?}\n", self.c.libs));
            }
            if !self.c.cflags.is_empty() {
                out.push_str(&format!("cflags = {:?}\n", self.c.cflags));
            }
            if !self.c.c_sources.is_empty() {
                out.push_str(&format!("c_sources = {:?}\n", self.c.c_sources));
            }
            if !self.c.pkg_config.is_empty() {
                out.push_str(&format!("pkg_config = {:?}\n", self.c.pkg_config));
            }
        }
        if !self.cpp.is_empty() {
            out.push_str("\n[cpp]\n");
            if let Some(std) = &self.cpp.std {
                out.push_str(&format!("std = {std:?}\n"));
            }
            if !self.cpp.include_dirs.is_empty() {
                out.push_str(&format!("include_dirs = {:?}\n", self.cpp.include_dirs));
            }
            if !self.cpp.lib_dirs.is_empty() {
                out.push_str(&format!("lib_dirs = {:?}\n", self.cpp.lib_dirs));
            }
            if !self.cpp.libs.is_empty() {
                out.push_str(&format!("libs = {:?}\n", self.cpp.libs));
            }
            if !self.cpp.cxxflags.is_empty() {
                out.push_str(&format!("cxxflags = {:?}\n", self.cpp.cxxflags));
            }
            if !self.cpp.pkg_config.is_empty() {
                out.push_str(&format!("pkg_config = {:?}\n", self.cpp.pkg_config));
            }
        }
        if !self.module_kinds.is_empty() {
            out.push_str("\n[module_kinds]\n");
            for (name, spec) in &self.module_kinds {
                let mut parts = Vec::new();
                if let Some(p) = &spec.path {
                    parts.push(format!("path = {p:?}"));
                }
                if let Some(p) = &spec.package {
                    parts.push(format!("package = {p:?}"));
                }
                out.push_str(&format!("{name} = {{ {} }}\n", parts.join(", ")));
            }
        }
        if !self.features.is_empty() {
            out.push_str("\n[features]\n");
            for (name, implied) in &self.features {
                out.push_str(&format!("{name} = {implied:?}\n"));
            }
        }
        for lib in &self.runtime_libs {
            out.push_str("\n[[runtime_libs]]\n");
            out.push_str(&format!("name = {:?}\n", lib.name));
            if let Some(os) = &lib.os {
                out.push_str(&format!("os = {os:?}\n"));
            }
            if !lib.search.is_empty() {
                out.push_str(&format!("search = {:?}\n", lib.search));
            }
            if lib.required {
                out.push_str("required = true\n");
            }
        }
        out
    }
}

impl DependencySpec {
    pub fn validate(&self, name: &str) -> Result<(), String> {
        match (&self.path, &self.git) {
            (Some(_), Some(_)) => Err(format!("dependency `{name}` cannot specify both `path` and `git`")),
            (None, None) => Err(format!("dependency `{name}` must specify either `path` or `git`")),
            (Some(_), None) => {
                if self.tag.is_some() || self.branch.is_some() || self.rev.is_some() {
                    return Err(format!("path dependency `{name}` cannot specify `tag`, `branch`, or `rev`"));
                }
                Ok(())
            }
            (None, Some(_)) => {
                let refs = usize::from(self.tag.is_some()) + usize::from(self.branch.is_some()) + usize::from(self.rev.is_some());
                if refs > 1 {
                    return Err(format!("git dependency `{name}` can specify at most one of `tag`, `branch`, or `rev`"));
                }
                Ok(())
            }
        }
    }

    pub fn source_string(&self) -> String {
        if let Some(p) = &self.path {
            format!("path+{p}")
        } else if let Some(g) = &self.git {
            if let Some(t) = &self.tag {
                format!("git+{g}?tag={t}")
            } else if let Some(b) = &self.branch {
                format!("git+{g}?branch={b}")
            } else if let Some(r) = &self.rev {
                format!("git+{g}?rev={r}")
            } else {
                format!("git+{g}")
            }
        } else {
            String::new()
        }
    }

    pub fn to_inline_toml(&self) -> String {
        let mut parts = Vec::new();
        if let Some(p) = &self.path {
            parts.push(format!("path = {p:?}"));
        }
        if let Some(g) = &self.git {
            parts.push(format!("git = {g:?}"));
        }
        if let Some(t) = &self.tag {
            parts.push(format!("tag = {t:?}"));
        }
        if let Some(b) = &self.branch {
            parts.push(format!("branch = {b:?}"));
        }
        if let Some(r) = &self.rev {
            parts.push(format!("rev = {r:?}"));
        }
        format!("{{ {} }}", parts.join(", "))
    }
}

impl Lockfile {
    pub fn load(path: &Path) -> Result<Option<Self>, String> {
        if !path.exists() {
            return Ok(None);
        }
        let text = std::fs::read_to_string(path).map_err(|e| format!("cannot read `{}`: {e}", path.display()))?;
        let lock: Lockfile = toml::from_str(&text).map_err(|e| format!("invalid `{}`: {e}", path.display()))?;
        Ok(Some(lock))
    }

    pub fn to_toml_string(&self) -> String {
        let mut out = String::from("# Auto-generated by vmm. Do not edit manually.\nversion = 1\n");
        for pkg in &self.packages {
            out.push_str("\n[[package]]\n");
            out.push_str(&format!("name = {:?}\n", pkg.name));
            out.push_str(&format!("source = {:?}\n", pkg.source));
            if let Some(rev) = &pkg.rev {
                out.push_str(&format!("rev = {:?}\n", rev));
            }
            if !pkg.dependencies.is_empty() {
                out.push_str(&format!("dependencies = {:?}\n", pkg.dependencies));
            }
        }
        out
    }

    pub fn save(&self, path: &Path) -> Result<(), String> {
        let content = self.to_toml_string();
        if path.exists() && std::fs::read_to_string(path).ok().as_deref() == Some(content.as_str()) {
            return Ok(());
        }
        std::fs::write(path, content).map_err(|e| format!("cannot write `{}`: {e}", path.display()))
    }
}

pub fn validate_package_name(name: &str) -> Result<(), String> {
    if name.is_empty() {
        return Err("package name cannot be empty".into());
    }
    let mut chars = name.chars();
    let first = chars.next().unwrap();
    if !(first.is_ascii_alphabetic() || first == '_') {
        return Err(format!("invalid package name `{name}`: must start with an ASCII letter or `_`"));
    }
    if !chars.all(|c| c.is_ascii_alphanumeric() || c == '_') {
        return Err(format!("invalid package name `{name}`: must contain only ASCII letters, digits, or `_` (valid Vex module identifier)"));
    }
    Ok(())
}

pub fn sanitize_package_name(raw: &str) -> String {
    let mut s = String::new();
    for (i, c) in raw.chars().enumerate() {
        if c.is_ascii_alphanumeric() || c == '_' {
            if i == 0 && c.is_ascii_digit() {
                s.push('_');
            }
            s.push(c);
        } else if c == '-' {
            s.push('_');
        }
    }
    if s.is_empty() { "vex_app".into() } else { s }
}

pub fn find_project_root(start: &Path) -> Result<PathBuf, String> {
    let mut cur = if start.is_absolute() {
        start.to_path_buf()
    } else {
        std::env::current_dir()
            .map_err(|e| format!("cannot determine current directory: {e}"))?
            .join(start)
    };
    loop {
        if cur.join("vmm.toml").is_file() {
            return Ok(cur);
        }
        if !cur.pop() {
            return Err(format!("could not find `vmm.toml` in `{}` or any parent directory", start.display()));
        }
    }
}

/// Scaffolds a new Vex project directory with vmm.toml, .gitignore, and src/main.vx or src/lib.vx.
pub fn new_project(dir: &Path, is_lib: bool) -> Result<PathBuf, String> {
    if dir.exists() {
        return Err(format!("destination `{}` already exists", dir.display()));
    }
    let raw_name = dir
        .file_name()
        .and_then(|n| n.to_str())
        .ok_or_else(|| format!("invalid project directory `{}`", dir.display()))?;
    let pkg_name = sanitize_package_name(raw_name);
    validate_package_name(&pkg_name)?;

    std::fs::create_dir_all(dir.join("src")).map_err(|e| format!("cannot create `{}`: {e}", dir.display()))?;
    write_scaffold(dir, &pkg_name, is_lib)?;
    Ok(dir.to_path_buf())
}

/// Initializes a vmm.toml package inside an existing directory.
pub fn init_project(dir: &Path, is_lib: bool) -> Result<PathBuf, String> {
    let manifest_path = dir.join("vmm.toml");
    if manifest_path.exists() {
        return Err(format!("`{}` already exists", manifest_path.display()));
    }
    let abs = if dir.is_absolute() {
        dir.to_path_buf()
    } else {
        std::env::current_dir().map_err(|e| e.to_string())?.join(dir)
    };
    let raw_name = abs.file_name().and_then(|n| n.to_str()).unwrap_or("vex_app");
    let pkg_name = sanitize_package_name(raw_name);
    validate_package_name(&pkg_name)?;

    std::fs::create_dir_all(dir.join("src")).map_err(|e| format!("cannot create `src` in `{}`: {e}", dir.display()))?;
    write_scaffold(dir, &pkg_name, is_lib)?;
    Ok(manifest_path)
}

fn write_scaffold(dir: &Path, pkg_name: &str, is_lib: bool) -> Result<(), String> {
    let manifest = Manifest {
        package: PackageMeta {
            name: pkg_name.to_string(),
            version: default_version(),
            entry: if is_lib { Some("src/lib.vx".into()) } else { None },
            std: true,
            vex: None,
            toolchain: None,
            vex_packages: Vec::new(),
            lib_kind: None,
        },
        dependencies: BTreeMap::new(),
        c: CConfig::default(),
        cpp: CppConfig::default(),
        module_kinds: BTreeMap::new(),
        features: BTreeMap::new(),
        feature_configs: BTreeMap::new(),
        runtime_libs: Vec::new(),
        pre_build: Vec::new(),
        release: ReleaseConfig::default(),
        compute: ComputeConfig::default(),
    };
    std::fs::write(dir.join("vmm.toml"), manifest.to_toml_string()).map_err(|e| e.to_string())?;

    let gitignore = dir.join(".gitignore");
    if !gitignore.exists() {
        std::fs::write(&gitignore, "/target/\n").map_err(|e| e.to_string())?;
    }

    if is_lib {
        let lib_file = dir.join("src/lib.vx");
        if !lib_file.exists() {
            let content = format!(
                "module {pkg_name};\n\nimport std.io;\n\n/// Prints a greeting.\npub void hello() {{\n    io.println(\"Hello from {pkg_name}!\");\n}}\n\npub int add(int a, int b) {{\n    return a + b;\n}}\n\ntest \"add works\" {{\n    assert_eq(add(2, 3), 5);\n}}\n"
            );
            std::fs::write(&lib_file, content).map_err(|e| e.to_string())?;
        }
    } else {
        let main_file = dir.join("src/main.vx");
        if !main_file.exists() {
            let content = "module main;\n\nimport std.io;\n\nint main() {\n    io.println(\"Hello from Vex!\");\n    return 0;\n}\n";
            std::fs::write(&main_file, content).map_err(|e| e.to_string())?;
        }
    }
    Ok(())
}

pub fn vmm_cache_dir() -> PathBuf {
    if let Ok(p) = std::env::var("VMM_HOME") {
        return PathBuf::from(p).join("cache/git");
    }
    if let Ok(home) = std::env::var("HOME") {
        return PathBuf::from(home).join(".vmm/cache/git");
    }
    std::env::temp_dir().join("vmm-cache/git")
}

pub fn fnv1a_64(bytes: &[u8]) -> u64 {
    let mut hash: u64 = 0xcbf29ce484222325;
    for &b in bytes {
        hash ^= b as u64;
        hash = hash.wrapping_mul(0x100000001b3);
    }
    hash
}

fn fetch_git_dependency(
    cache_base: &Path,
    name: &str,
    spec: &DependencySpec,
    locked_rev: Option<&str>,
    force_update: bool,
    progress: &Progress,
) -> Result<(PathBuf, String), String> {
    let url = spec.git.as_ref().ok_or_else(|| format!("missing git URL for `{name}`"))?;
    std::fs::create_dir_all(cache_base).map_err(|e| format!("cannot create cache dir `{}`: {e}", cache_base.display()))?;
    let hash = fnv1a_64(format!("{name}:{url}").as_bytes());
    let repo_dir = cache_base.join(format!("{name}-{hash:016x}"));

    if !repo_dir.join(".git").exists() {
        let timing_name = format!("git clone `{name}`");
        let _g = progress.slow_phase("Fetching", format!("`{name}` ({url})"), Some(&timing_name));
        let mut cmd = Command::new("git");
        cmd.args(["clone", "--quiet", url]).arg(&repo_dir);
        progress.verbose_cmd(&cmd);
        let status = cmd
            .status()
            .map_err(|e| format!("failed to run `git clone`: {e}"))?;
        if !status.success() {
            return Err(format!("`git clone {url}` failed for dependency `{name}`"));
        }
    } else if force_update || locked_rev.is_none() {
        let timing_name = format!("git fetch `{name}`");
        let _g = progress.slow_phase("Updating", format!("`{name}` ({url})"), Some(&timing_name));
        let mut cmd = Command::new("git");
        cmd.arg("-C")
            .arg(&repo_dir)
            .args(["fetch", "--all", "--tags", "--quiet"]);
        progress.verbose_cmd(&cmd);
        let _ = cmd.status();
    }

    let target_ref = if !force_update && let Some(rev) = locked_rev {
        rev.to_string()
    } else if let Some(rev) = &spec.rev {
        rev.clone()
    } else if let Some(tag) = &spec.tag {
        tag.clone()
    } else if let Some(branch) = &spec.branch {
        let origin_branch = format!("origin/{branch}");
        let check = Command::new("git")
            .arg("-C")
            .arg(&repo_dir)
            .args(["rev-parse", "--verify", "--quiet", &origin_branch])
            .output();
        if check.map(|o| o.status.success()).unwrap_or(false) {
            origin_branch
        } else {
            branch.clone()
        }
    } else {
        "HEAD".to_string()
    };

    let checkout = Command::new("git")
        .arg("-C")
        .arg(&repo_dir)
        .args(["checkout", "--quiet", "--force", &target_ref])
        .output()
        .map_err(|e| format!("failed to run `git checkout`: {e}"))?;
    if !checkout.status.success() {
        // Fetch and retry checkout once in case locked rev wasn't fetched yet
        let _ = Command::new("git")
            .arg("-C")
            .arg(&repo_dir)
            .args(["fetch", "--all", "--tags", "--quiet"])
            .status();
        let retry = Command::new("git")
            .arg("-C")
            .arg(&repo_dir)
            .args(["checkout", "--quiet", "--force", &target_ref])
            .status()
            .map_err(|e| format!("failed to run `git checkout`: {e}"))?;
        if !retry.success() {
            return Err(format!(
                "could not checkout `{target_ref}` in git dependency `{name}` ({url}): {}",
                String::from_utf8_lossy(&checkout.stderr).trim()
            ));
        }
    }

    let rev_out = Command::new("git")
        .arg("-C")
        .arg(&repo_dir)
        .args(["rev-parse", "HEAD"])
        .output()
        .map_err(|e| format!("failed to run `git rev-parse HEAD`: {e}"))?;
    if !rev_out.status.success() {
        return Err(format!("could not determine commit hash for git dependency `{name}`"));
    }
    let rev = String::from_utf8_lossy(&rev_out.stdout).trim().to_string();
    Ok((repo_dir, rev))
}

struct ResolvedDepNode {
    name: String,
    root: PathBuf,
    manifest: Manifest,
    source: String,
    rev: Option<String>,
}

struct DepResolver<'a> {
    cache_base: &'a Path,
    locked_revs: HashMap<String, (String, Option<String>)>,
    force_update: bool,
    nodes: HashMap<String, ResolvedDepNode>,
    visiting: Vec<String>,
    topo_order: Vec<String>,
    progress: &'a Progress,
}

impl DepResolver<'_> {
    fn resolve_deps_dfs(&mut self, parent_root: &Path, parent_manifest: &Manifest) -> Result<(), String> {
        for (dep_name, spec) in &parent_manifest.dependencies {
            if self.visiting.contains(dep_name) {
                let mut chain = self.visiting.clone();
                chain.push(dep_name.clone());
                return Err(format!("cyclic dependency detected: {}", chain.join(" -> ")));
            }
            if self.nodes.contains_key(dep_name) {
                continue;
            }

            let source = spec.source_string();
            let (dep_root, rev) = if let Some(rel_path) = &spec.path {
                let candidate = parent_root.join(rel_path);
                if !candidate.exists() {
                    return Err(format!("dependency `{dep_name}` path `{}` does not exist", candidate.display()));
                }
                (candidate, None)
            } else {
                let locked_rev = self.locked_revs.get(dep_name).and_then(|(s, r)| if s == &source { r.as_deref() } else { None });
                let (dir, rev) = fetch_git_dependency(self.cache_base, dep_name, spec, locked_rev, self.force_update, self.progress)?;
                (dir, Some(rev))
            };

            let dep_manifest_path = dep_root.join("vmm.toml");
            let dep_manifest = if dep_manifest_path.exists() {
                Manifest::load(&dep_manifest_path)?
            } else {
                Manifest {
                    package: PackageMeta {
                        name: dep_name.clone(),
                        version: default_version(),
                        entry: Some("src/lib.vx".into()),
                        std: true,
                        vex: None,
                        toolchain: None,
                        vex_packages: Vec::new(),
                        lib_kind: None,
                    },
                    dependencies: BTreeMap::new(),
                    c: CConfig::default(),
                    cpp: CppConfig::default(),
                    module_kinds: BTreeMap::new(),
                    features: BTreeMap::new(),
                    feature_configs: BTreeMap::new(),
                    compute: ComputeConfig::default(),
                    runtime_libs: Vec::new(),
                    pre_build: Vec::new(),
                    release: ReleaseConfig::default(),
                }
            };

            self.visiting.push(dep_name.clone());
            self.resolve_deps_dfs(&dep_root, &dep_manifest)?;
            self.visiting.pop();

            self.nodes.insert(
                dep_name.clone(),
                ResolvedDepNode {
                    name: dep_name.clone(),
                    root: dep_root,
                    manifest: dep_manifest,
                    source,
                    rev,
                },
            );
            self.topo_order.push(dep_name.clone());
        }
        Ok(())
    }
}

/// Resolves all transitive path and Git dependencies, merges `[c]` configurations, and writes `vmm.lock`.
pub fn resolve_project(project_root: &Path, force_update: bool) -> Result<ResolvedProject, String> {
    resolve_project_with_progress(project_root, force_update, &Progress::silent())
}

pub fn resolve_project_with_progress(project_root: &Path, force_update: bool, progress: &Progress) -> Result<ResolvedProject, String> {
    resolve_project_inner(project_root, force_update, &vmm_cache_dir(), progress)
}

pub fn resolve_project_with_cache(project_root: &Path, force_update: bool, cache_base: &Path) -> Result<ResolvedProject, String> {
    resolve_project_inner(project_root, force_update, cache_base, &Progress::silent())
}

fn resolve_project_inner(project_root: &Path, force_update: bool, cache_base: &Path, progress: &Progress) -> Result<ResolvedProject, String> {
    let manifest_path = project_root.join("vmm.toml");
    let manifest = Manifest::load(&manifest_path)?;
    let lock_path = project_root.join("vmm.lock");
    let existing_lock = Lockfile::load(&lock_path)?.unwrap_or_default();
    let mut locked_revs: HashMap<String, (String, Option<String>)> = HashMap::new();
    for pkg in &existing_lock.packages {
        locked_revs.insert(pkg.name.clone(), (pkg.source.clone(), pkg.rev.clone()));
    }

    let mut resolver = DepResolver {
        cache_base,
        locked_revs,
        force_update,
        nodes: HashMap::new(),
        visiting: vec![manifest.package.name.clone()],
        topo_order: Vec::new(),
        progress,
    };
    resolver.resolve_deps_dfs(project_root, &manifest)?;

    let mut package_roots = HashMap::new();
    let mut merged_c = MergedCConfig::default();
    let mut feature_defs = manifest.features.clone();
    let mut merged_cpp = MergedCppConfig { std: "c++20".to_string(), ..Default::default() };
    let mut feature_configs: Vec<(String, PathBuf, FeatureConfig)> = Vec::new();
    let mut runtime_libs: Vec<(RuntimeLib, PathBuf, String)> = Vec::new();
    let mut pre_build: Vec<(PreBuildHook, PathBuf, String)> = Vec::new();

    for dep_name in &resolver.topo_order {
        let node = &resolver.nodes[dep_name];
        for (name, implied) in &node.manifest.features {
            let e = feature_defs.entry(name.clone()).or_default();
            for f in implied {
                if !e.contains(f) {
                    e.push(f.clone());
                }
            }
        }
        let src_dir = if node.root.join("src").is_dir() {
            node.root.join("src")
        } else {
            node.root.clone()
        };
        package_roots.insert(dep_name.clone(), src_dir);
        for lib in &node.manifest.runtime_libs {
            runtime_libs.push((lib.clone(), node.root.clone(), dep_name.clone()));
        }
        for hook in &node.manifest.pre_build {
            pre_build.push((hook.clone(), node.root.clone(), dep_name.clone()));
        }
        merge_c_config(&mut merged_c, &node.manifest.c, &node.root)?;
        merge_cpp_config(&mut merged_cpp, &node.manifest.cpp, &node.root)?;
        collect_feature_configs(&mut feature_configs, &node.manifest, &node.root);
    }
    let mut module_kinds = Vec::new();
    // Resolve compiler-bundled opt-in packages (`vex_packages = ["gpu"]`) from root and deps.
    let mut bundled_names: Vec<String> = Vec::new();
    for dep_name in &resolver.topo_order {
        for p in &resolver.nodes[dep_name].manifest.package.vex_packages {
            if !bundled_names.contains(p) {
                bundled_names.push(p.clone());
            }
        }
    }
    for p in &manifest.package.vex_packages {
        if !bundled_names.contains(p) {
            bundled_names.push(p.clone());
        }
    }
    let mut idx = 0;
    while idx < bundled_names.len() {
        let pkg_name = bundled_names[idx].clone();
        idx += 1;
        if pkg_name == manifest.package.name || package_roots.contains_key(&pkg_name) {
            continue;
        }
        let pkg_dir = driver::bundled_package_dir(&pkg_name)
            .ok_or_else(|| format!("unknown bundled Vex package `{pkg_name}` (not found in `pkgs/{pkg_name}`)"))?;
        package_roots.insert(pkg_name.clone(), pkg_dir.join("src"));
        let pkg_manifest_path = pkg_dir.join("vmm.toml");
        if pkg_manifest_path.is_file() {
            let pkg_manifest = Manifest::load(&pkg_manifest_path)?;
            for dep_pkg in &pkg_manifest.package.vex_packages {
                if !bundled_names.contains(dep_pkg) {
                    bundled_names.push(dep_pkg.clone());
                }
            }
            for (name, implied) in &pkg_manifest.features {
                let e = feature_defs.entry(name.clone()).or_default();
                for f in implied {
                    if !e.contains(f) {
                        e.push(f.clone());
                    }
                }
            }
            merge_c_config(&mut merged_c, &pkg_manifest.c, &pkg_dir)?;
            merge_cpp_config(&mut merged_cpp, &pkg_manifest.cpp, &pkg_dir)?;
            collect_feature_configs(&mut feature_configs, &pkg_manifest, &pkg_dir);
            for lib in &pkg_manifest.runtime_libs {
                runtime_libs.push((lib.clone(), pkg_dir.clone(), pkg_name.clone()));
            }
            for hook in &pkg_manifest.pre_build {
                pre_build.push((hook.clone(), pkg_dir.clone(), pkg_name.clone()));
            }
            for (kname, spec) in &pkg_manifest.module_kinds {
                if let Some(p) = &spec.path {
                    module_kinds.push((kname.clone(), pkg_dir.join(p)));
                }
            }
        }
    }
    merge_c_config(&mut merged_c, &manifest.c, project_root)?;
    merge_cpp_config(&mut merged_cpp, &manifest.cpp, project_root)?;
    collect_feature_configs(&mut feature_configs, &manifest, project_root);
    for lib in &manifest.runtime_libs {
        runtime_libs.push((lib.clone(), project_root.to_path_buf(), manifest.package.name.clone()));
    }
    for hook in &manifest.pre_build {
        pre_build.push((hook.clone(), project_root.to_path_buf(), manifest.package.name.clone()));
    }

    let mut lock_packages: Vec<LockedPackage> = resolver
        .nodes
        .values()
        .map(|n| LockedPackage {
            name: n.name.clone(),
            source: n.source.clone(),
            rev: n.rev.clone(),
            dependencies: n.manifest.dependencies.keys().cloned().collect(),
        })
        .collect();
    lock_packages.sort_by(|a, b| a.name.cmp(&b.name));
    let lockfile = Lockfile {
        version: 1,
        packages: lock_packages,
    };
    if !lockfile.packages.is_empty() || lock_path.exists() {
        lockfile.save(&lock_path)?;
    }

    let (entry_file, is_lib) = determine_entry_file(project_root, &manifest)?;
    for (name, spec) in &manifest.module_kinds {
        let dir = match (&spec.path, &spec.package) {
            (Some(p), None) => project_root.join(p),
            (None, Some(dep)) => package_roots
                .get(dep)
                .and_then(|src| src.parent().map(Path::to_path_buf))
                .ok_or_else(|| format!("module kind `{name}` names package `{dep}`, which is not a dependency"))?,
            _ => return Err(format!("module kind `{name}` must specify exactly one of `path` or `package`")),
        };
        if let Some(existing) = module_kinds.iter_mut().find(|(n, _)| n == name) {
            existing.1 = dir;
        } else {
            module_kinds.push((name.clone(), dir));
        }
    }

    let mut defines = Vec::new();
    if let Some(backend) = &manifest.compute.backend {
        defines.push(("COMPUTE_BACKEND".to_string(), backend.clone()));
    }

    let optimize = manifest.release.optimize.unwrap_or_default();
    let shared = manifest.package.lib_kind.as_deref() == Some("shared");
    let mut proj = ResolvedProject {
        root: project_root.to_path_buf(),
        optimize,
        shared,
        manifest,
        entry_file,
        is_lib,
        package_roots,
        c_config: merged_c,
        cpp_config: merged_cpp,
        lockfile,
        toolchain: None,
        feature_defs,
        features: Vec::new(),
        feature_configs,
        base_c_config: MergedCConfig::default(),
        base_cpp_config: MergedCppConfig::default(),
        defines,
        module_kinds,
        runtime_libs,
        pre_build,
        progress: progress.clone(),
    };
    proj.base_c_config = proj.c_config.clone();
    proj.base_cpp_config = proj.cpp_config.clone();
    select_features(&mut proj, &[], false)?;
    Ok(proj)
}

/// Enables `requested` features (plus `default` unless `no_default`) and everything they imply, for `@if(feature(..))`.
pub fn select_features(proj: &mut ResolvedProject, requested: &[String], no_default: bool) -> Result<(), String> {
    let mut stack: Vec<String> = requested.to_vec();
    if !no_default {
        stack.extend(proj.feature_defs.get("default").into_iter().flatten().cloned());
    }
    let mut enabled: Vec<String> = Vec::new();
    while let Some(f) = stack.pop() {
        let Some(implied) = proj.feature_defs.get(&f) else {
            let mut known: Vec<&str> = proj.feature_defs.keys().map(String::as_str).filter(|k| *k != "default").collect();
            known.sort();
            return Err(if known.is_empty() {
                format!("unknown feature `{f}`: no `[features]` are declared in `vmm.toml`")
            } else {
                format!("unknown feature `{f}`; declared features: {}", known.join(", "))
            });
        };
        if f != "default" && !enabled.contains(&f) {
            enabled.push(f.clone());
        }
        stack.extend(implied.iter().filter(|i| !enabled.contains(i)).cloned());
    }
    enabled.sort();
    proj.features = enabled;
    proj.c_config = proj.base_c_config.clone();
    proj.cpp_config = proj.base_cpp_config.clone();
    for (feature, root, config) in &proj.feature_configs {
        if proj.features.contains(feature) {
            merge_c_config(&mut proj.c_config, &config.c, root)?;
            merge_cpp_config(&mut proj.cpp_config, &config.cpp, root)?;
        }
    }
    Ok(())
}

fn determine_entry_file(project_root: &Path, manifest: &Manifest) -> Result<(PathBuf, bool), String> {
    if let Some(entry) = &manifest.package.entry {
        let p = project_root.join(entry);
        let is_lib = entry.ends_with("lib.vx");
        return Ok((p, is_lib));
    }
    let main_vx = project_root.join("src/main.vx");
    if main_vx.exists() {
        return Ok((main_vx, false));
    }
    let lib_vx = project_root.join("src/lib.vx");
    if lib_vx.exists() {
        return Ok((lib_vx, true));
    }
    Ok((main_vx, false))
}

fn collect_feature_configs(out: &mut Vec<(String, PathBuf, FeatureConfig)>, manifest: &Manifest, root: &Path) {
    for (feature, config) in &manifest.feature_configs {
        out.push((feature.clone(), root.to_path_buf(), config.clone()));
    }
}

/// The files a source entry names: itself, or for `dir/*.ext` every file of `dir` with that extension.
fn expand_sources(root: &Path, entry: &str) -> Result<Vec<PathBuf>, String> {
    let path = root.join(entry);
    let name = path.file_name().and_then(|n| n.to_str()).unwrap_or_default();
    let Some(ext) = name.strip_prefix("*.") else {
        return Ok(vec![path]);
    };
    let dir = path.parent().unwrap_or(root);
    let mut files: Vec<PathBuf> = std::fs::read_dir(dir)
        .map_err(|e| format!("cannot read `{}` (source entry `{entry}`): {e}", dir.display()))?
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.extension().is_some_and(|x| x == ext))
        .collect();
    files.sort();
    Ok(files)
}

fn merge_c_config(merged: &mut MergedCConfig, c: &CConfig, pkg_root: &Path) -> Result<(), String> {
    for inc in &c.include_dirs {
        let p = pkg_root.join(inc);
        if !merged.include_dirs.contains(&p) {
            merged.include_dirs.push(p);
        }
    }
    for lib_dir in &c.lib_dirs {
        let p = pkg_root.join(lib_dir);
        if !merged.lib_dirs.contains(&p) {
            merged.lib_dirs.push(p);
        }
    }
    for lib in &c.libs {
        if !merged.libs.contains(lib) {
            merged.libs.push(lib.clone());
        }
    }
    for flag in &c.cflags {
        if !merged.cflags.contains(flag) {
            merged.cflags.push(flag.clone());
        }
    }
    for src in &c.c_sources {
        for p in expand_sources(pkg_root, src)? {
            if !merged.c_sources.contains(&p) {
                merged.c_sources.push(p);
            }
        }
    }
    for pc in &c.pkg_config {
        query_pkg_config(pc, merged)?;
    }
    Ok(())
}

fn merge_cpp_config(merged: &mut MergedCppConfig, cpp: &CppConfig, pkg_root: &Path) -> Result<(), String> {
    if let Some(std) = &cpp.std
        && !std.is_empty()
    {
        merged.std = std.clone();
    }
    for src in &cpp.sources {
        for p in expand_sources(pkg_root, src)? {
            if !merged.sources.contains(&p) {
                merged.sources.push(p);
            }
        }
    }
    if let Some(file) = &cpp.link_file {
        let entry = (pkg_root.join(file), pkg_root.to_path_buf());
        if !merged.link_files.contains(&entry) {
            merged.link_files.push(entry);
        }
    }
    for inc in &cpp.include_dirs {
        let p = pkg_root.join(inc);
        if !merged.include_dirs.contains(&p) {
            merged.include_dirs.push(p);
        }
    }
    for lib_dir in &cpp.lib_dirs {
        let p = pkg_root.join(lib_dir);
        if !merged.lib_dirs.contains(&p) {
            merged.lib_dirs.push(p);
        }
    }
    for lib in &cpp.libs {
        if !merged.libs.contains(lib) {
            merged.libs.push(lib.clone());
        }
    }
    for flag in &cpp.cxxflags {
        if !merged.cxxflags.contains(flag) {
            merged.cxxflags.push(flag.clone());
        }
    }
    for pc in &cpp.pkg_config {
        let mut tmp = MergedCConfig::default();
        query_pkg_config(pc, &mut tmp)?;
        for p in tmp.include_dirs {
            if !merged.include_dirs.contains(&p) {
                merged.include_dirs.push(p);
            }
        }
        for p in tmp.lib_dirs {
            if !merged.lib_dirs.contains(&p) {
                merged.lib_dirs.push(p);
            }
        }
        for l in tmp.libs {
            if !merged.libs.contains(&l) {
                merged.libs.push(l);
            }
        }
        for f in tmp.cflags {
            if !merged.cxxflags.contains(&f) {
                merged.cxxflags.push(f);
            }
        }
    }
    Ok(())
}

fn query_pkg_config(pkg: &str, merged: &mut MergedCConfig) -> Result<(), String> {
    let out = Command::new("pkg-config")
        .args(["--cflags", "--libs", pkg])
        .output()
        .map_err(|e| format!("failed to run `pkg-config` for `{pkg}`: {e}"))?;
    if !out.status.success() {
        return Err(format!(
            "`pkg-config --cflags --libs {pkg}` failed: {}",
            String::from_utf8_lossy(&out.stderr).trim()
        ));
    }
    let stdout = String::from_utf8_lossy(&out.stdout);
    for tok in stdout.split_whitespace() {
        if let Some(inc) = tok.strip_prefix("-I") {
            let p = PathBuf::from(inc);
            if !merged.include_dirs.contains(&p) {
                merged.include_dirs.push(p);
            }
        } else if let Some(lib_dir) = tok.strip_prefix("-L") {
            let p = PathBuf::from(lib_dir);
            if !merged.lib_dirs.contains(&p) {
                merged.lib_dirs.push(p);
            }
        } else if let Some(lib) = tok.strip_prefix("-l") {
            let l = lib.to_string();
            if !merged.libs.contains(&l) {
                merged.libs.push(l);
            }
        } else {
            let f = tok.to_string();
            if !merged.cflags.contains(&f) {
                merged.cflags.push(f);
            }
        }
    }
    Ok(())
}

fn discover_vx_files(dir: &Path, out: &mut Vec<PathBuf>) {
    let Ok(entries) = std::fs::read_dir(dir) else { return };
    let mut paths: Vec<PathBuf> = entries.filter_map(|e| e.ok().map(|e| e.path())).collect();
    paths.sort();
    for p in paths {
        if p.is_dir() {
            discover_vx_files(&p, out);
        } else if p.extension().and_then(|e| e.to_str()) == Some("vx") {
            out.push(p);
        }
    }
}

pub fn make_compile_config(proj: &ResolvedProject, test_mode: bool) -> CompileConfig {
    let mut extra_roots = Vec::new();
    if test_mode {
        discover_vx_files(&proj.root.join("src"), &mut extra_roots);
        discover_vx_files(&proj.root.join("tests"), &mut extra_roots);
        extra_roots.retain(|p| p != &proj.entry_file);
    }
    CompileConfig {
        include_dirs: proj.c_config.include_dirs.clone(),
        cflags: proj.c_config.cflags.clone(),
        cpp_include_dirs: proj.cpp_config.include_dirs.clone(),
        cpp_std: proj.cpp_config.std.clone(),
        cxxflags: proj.cpp_config.cxxflags.clone(),
        test_mode,
        package_name: Some(proj.manifest.package.name.clone()),
        package_roots: proj.package_roots.clone(),
        no_std: !proj.manifest.package.std,
        extra_roots,
        header_cache_dir: Some(proj.root.join("target/cache/c_headers")),
        toolchain: proj.toolchain.clone(),
        embed_paths: Default::default(),
        features: proj.features.clone(),
        known_features: Some(proj.feature_defs.keys().filter(|k| *k != "default").cloned().collect()),
        defines: proj.defines.clone(),
        module_kinds: proj.module_kinds.clone(),
        progress: proj.progress.clone(),
        ..Default::default()
    }
}

/// The project's toolchain, or the auto-selected native one (downloading zig if nothing is found).
fn project_toolchain(proj: &ResolvedProject) -> Result<Toolchain, String> {
    match &proj.toolchain {
        Some(tc) => Ok(tc.clone()),
        None => Toolchain::select(None, None, true),
    }
}

/// `target/{debug,release}` for native builds, `target/<triple>/{debug,release}` when cross-compiling.
fn profile_dir(proj: &ResolvedProject, tc: Option<&Toolchain>, release: bool) -> PathBuf {
    let mut dir = proj.root.join("target");
    if let Some(t) = tc.and_then(|tc| tc.target.as_deref()) {
        dir.push(t);
    }
    dir.join(if release { "release" } else { "debug" })
}

pub fn check_project(proj: &ResolvedProject, test_mode: bool) -> Result<Output, String> {
    check_project_with(proj, test_mode, false, EmbedPaths::Absolute)
}

/// [`check_project`] for a profile (`release` drives `@if(build.release)`) with a choice of how the emitted C
/// refers to `@embed`ded files.
fn check_project_with(proj: &ResolvedProject, test_mode: bool, release: bool, embed_paths: EmbedPaths) -> Result<Output, String> {
    let with_tc;
    let proj = if proj.toolchain.is_none() {
        with_tc = ResolvedProject { toolchain: Some(project_toolchain(proj)?), ..proj.clone() };
        &with_tc
    } else {
        proj
    };
    if !test_mode && proj.is_lib && !proj.root.join("src/main.vx").exists() {
        let mut cfg = make_compile_config(proj, false);
        cfg.embed_paths = embed_paths;
        cfg.release = release;
        discover_vx_files(&proj.root.join("src"), &mut cfg.extra_roots);
        cfg.extra_roots.retain(|p| p != &proj.entry_file);
        return run_frontend(&proj.entry_file, &|p| std::fs::read_to_string(p).ok(), &cfg);
    }
    let cfg = CompileConfig { embed_paths, release, ..make_compile_config(proj, test_mode) };
    run_frontend(&proj.entry_file, &|p| std::fs::read_to_string(p).ok(), &cfg)
}

fn run_frontend(entry: &Path, read: &dyn Fn(&Path) -> Option<String>, cfg: &CompileConfig) -> Result<Output, String> {
    let out = driver::compile_project(entry, read, cfg);
    let color = std::io::stderr().is_terminal();
    if !out.diags.list.is_empty() {
        cfg.progress.clear();
        eprint!("{}", out.render_diagnostics(color));
    }
    if out.c_code.is_none() {
        let n = out.diags.error_count();
        return Err(format!(
            "could not compile `{}` due to {n} previous error{}",
            entry.display(),
            if n == 1 { "" } else { "s" }
        ));
    }
    Ok(out)
}

fn compute_build_fingerprint(out: &Output, c_code: &str, proj: &ResolvedProject, tc: &Toolchain, release: bool, test_mode: bool) -> String {
    let mut buf = Vec::new();
    buf.extend_from_slice(c_code.as_bytes());
    buf.push(0);
    // `#embed`ed files are compiler inputs that the C code only names: include their size and mtime.
    for f in &out.embedded {
        let mtime = f.mtime.and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| d.as_nanos()).unwrap_or(0);
        buf.extend_from_slice(format!("{}:{}:{mtime}", f.path.display(), f.len).as_bytes());
        buf.push(0);
    }
    buf.extend_from_slice(tc.cache_tag().as_bytes());
    buf.push(0);
    buf.push(u8::from(release));
    buf.push(u8::from(test_mode));
    for inc in &proj.c_config.include_dirs {
        buf.extend_from_slice(inc.to_string_lossy().as_bytes());
        buf.push(0);
    }
    for lib_dir in &proj.c_config.lib_dirs {
        buf.extend_from_slice(lib_dir.to_string_lossy().as_bytes());
        buf.push(0);
    }
    for lib in &proj.c_config.libs {
        buf.extend_from_slice(lib.as_bytes());
        buf.push(0);
    }
    for flag in &proj.c_config.cflags {
        buf.extend_from_slice(flag.as_bytes());
        buf.push(0);
    }
    for src in &proj.c_config.c_sources {
        buf.extend_from_slice(src.to_string_lossy().as_bytes());
        buf.push(0);
    }
    if let Some(shim) = &out.cpp_shim {
        buf.extend_from_slice(shim.as_bytes());
        buf.push(0);
    }
    buf.extend_from_slice(proj.cpp_config.std.as_bytes());
    buf.push(0);
    for inc in &proj.cpp_config.include_dirs {
        buf.extend_from_slice(inc.to_string_lossy().as_bytes());
        buf.push(0);
    }
    for lib_dir in &proj.cpp_config.lib_dirs {
        buf.extend_from_slice(lib_dir.to_string_lossy().as_bytes());
        buf.push(0);
    }
    for lib in &proj.cpp_config.libs {
        buf.extend_from_slice(lib.as_bytes());
        buf.push(0);
    }
    for flag in &proj.cpp_config.cxxflags {
        buf.extend_from_slice(flag.as_bytes());
        buf.push(0);
    }
    format!("{:016x}", fnv1a_64(&buf))
}

/// Exclusive advisory lock on `<project>/target/.vmm-build.lock`, held while a build writes to `target/`.
///
/// Two `vmm` processes building the same project (a second terminal, an editor's save hook, the test
/// suite) would otherwise race on `target/*/build/obj/` and fail with "unable to rename temporary ...".
/// The second one waits for the first instead. The OS releases the lock when the guard is dropped or the
/// process exits, so a crashed build never leaves it stuck.
pub struct BuildLock {
    _file: std::fs::File,
}

/// Name of the lock file inside `target/` (kept by `vmm clean` while the lock is held).
const BUILD_LOCK_FILE: &str = ".vmm-build.lock";

impl BuildLock {
    /// Take the build lock for the project at `root`, waiting if another build holds it.
    pub fn acquire(root: &Path) -> Result<BuildLock, String> {
        let dir = root.join("target");
        std::fs::create_dir_all(&dir).map_err(|e| format!("cannot create `{}`: {e}", dir.display()))?;
        let path = dir.join(BUILD_LOCK_FILE);
        let file = std::fs::OpenOptions::new()
            .create(true)
            .truncate(false)
            .write(true)
            .open(&path)
            .map_err(|e| format!("cannot open `{}`: {e}", path.display()))?;
        match file.try_lock() {
            Ok(()) => {}
            Err(std::fs::TryLockError::WouldBlock) => {
                eprintln!("    Blocking waiting for another build of `{}` to finish...", root.display());
                file.lock().map_err(|e| format!("cannot lock `{}`: {e}", path.display()))?;
            }
            Err(std::fs::TryLockError::Error(e)) => return Err(format!("cannot lock `{}`: {e}", path.display())),
        }
        Ok(BuildLock { _file: file })
    }
}

/// Builds the package into `target/[<triple>/]{debug,release}`: libraries via build_library, executables and test runners
/// via build_executable, then copies applicable `[[runtime_libs]]` next to the executable (bundle_runtime_libs).
pub fn build_project(proj: &ResolvedProject, release: bool, test_mode: bool) -> Result<BuildArtifact, String> {
    let _lock = BuildLock::acquire(&proj.root)?;
    let tc = project_toolchain(proj)?;
    let proj = &ResolvedProject { toolchain: Some(tc.clone()), ..proj.clone() };
    run_pre_build_hooks(proj, &tc, release)?;
    if !test_mode && is_library(proj) {
        let artifact = build_library(proj, &tc, release)?;
        bundle_runtime_libs(proj, &tc, &artifact.exe_file)?;
        return Ok(artifact);
    }
    let artifact = build_executable(proj, &tc, release, test_mode)?;
    bundle_runtime_libs(proj, &tc, &artifact.exe_file)?;
    Ok(artifact)
}

/// Runs all applicable `[[pre_build]]` hooks in dependency-then-root order before compilation.
fn run_pre_build_hooks(proj: &ResolvedProject, tc: &Toolchain, release: bool) -> Result<(), String> {
    if proj.pre_build.is_empty() {
        return Ok(());
    }
    let host_os = std::env::consts::OS;
    let (target_arch, target_os) = tc.target_arch_os();
    let profile = if release { "release" } else { "debug" };

    for (hook, base, pkg) in &proj.pre_build {
        if let Some(os_filter) = &hook.os
            && !os_filter.matches(host_os)
        {
            continue;
        }
        if !hook.outputs.is_empty() && hook.outputs.iter().all(|o| base.join(o).exists()) {
            continue;
        }

        let label = hook
            .name
            .as_deref()
            .or(hook.script.as_deref())
            .or_else(|| hook.command.first().map(String::as_str))
            .unwrap_or("pre_build");

        let mut cmd = if let Some(script) = &hook.script {
            let script_path = if Path::new(script).is_absolute() {
                PathBuf::from(script)
            } else {
                base.join(script)
            };
            if !script_path.exists() {
                return Err(format!(
                    "pre_build script `{}` (package `{pkg}`) not found at `{}`",
                    script,
                    script_path.display()
                ));
            }
            let ext = script_path
                .extension()
                .and_then(|e| e.to_str())
                .unwrap_or("")
                .to_ascii_lowercase();
            let mut c = match ext.as_str() {
                "sh" => {
                    let mut c = Command::new("bash");
                    c.arg(&script_path);
                    c
                }
                "py" => {
                    let py = if cfg!(windows) { "python" } else { "python3" };
                    let mut c = Command::new(py);
                    c.arg(&script_path);
                    c
                }
                "ps1" => {
                    let ps = if cfg!(windows) { "powershell" } else { "pwsh" };
                    let mut c = Command::new(ps);
                    c.args(["-NoProfile", "-ExecutionPolicy", "Bypass", "-File"]);
                    c.arg(&script_path);
                    c
                }
                "bat" | "cmd" => {
                    let mut c = Command::new("cmd");
                    c.arg("/C").arg(&script_path);
                    c
                }
                _ => Command::new(&script_path),
            };
            c.args(&hook.args);
            c
        } else if !hook.command.is_empty() {
            let mut c = Command::new(&hook.command[0]);
            c.args(&hook.command[1..]);
            c.args(&hook.args);
            c
        } else {
            return Err(format!(
                "pre_build hook `{label}` (package `{pkg}`) must set either `script` or `command`"
            ));
        };

        let work_dir = match &hook.cwd {
            Some(d) => base.join(d),
            None => base.clone(),
        };
        cmd.current_dir(&work_dir)
            .env("VMM_PROJECT_ROOT", &proj.root)
            .env("VMM_MANIFEST_DIR", base)
            .env("VMM_PROFILE", profile)
            .env("VMM_TARGET_OS", target_os)
            .env("VMM_TARGET_ARCH", target_arch);
        // The full triple (with any glibc pin), for hooks that compile code the program links.
        cmd.env("VMM_TARGET", tc.target.as_deref().unwrap_or(""));

        eprintln!("    Pre-build `{label}` (package `{pkg}`)...");
        let status = cmd
            .status()
            .map_err(|e| format!("failed to start pre_build `{label}` (package `{pkg}`): {e}"))?;
        if !status.success() {
            return Err(format!(
                "pre_build `{label}` (package `{pkg}`) failed with exit status {}",
                status
            ));
        }
    }
    Ok(())
}

/// Directory named by one `[[runtime_libs]]` `search` entry, or `None` when it uses an unset env var.
fn runtime_lib_dir(entry: &str, base: &Path) -> Option<PathBuf> {
    let expanded = if let Some(rest) = entry.strip_prefix('$') {
        let (var, tail) = rest.split_once('/').unwrap_or((rest, ""));
        let val = std::env::var(var).ok().filter(|v| !v.is_empty())?;
        if tail.is_empty() { val } else { format!("{val}/{tail}") }
    } else {
        entry.to_string()
    };
    let p = PathBuf::from(expanded);
    Some(if p.is_absolute() { p } else { base.join(p) })
}

/// Whether the Mach-O file at `path` (thin or universal) contains code for `arch` (`aarch64` / `x86_64`).
/// Non-Mach-O files and unknown architectures are accepted.
fn macho_has_arch(path: &Path, arch: &str) -> bool {
    let want: u32 = match arch {
        "aarch64" => 0x0100_000C,
        "x86_64" => 0x0100_0007,
        _ => return true,
    };
    let Ok(bytes) = std::fs::read(path) else { return true };
    let be = |o: usize| bytes.get(o..o + 4).map(|b| u32::from_be_bytes([b[0], b[1], b[2], b[3]]));
    let le = |o: usize| bytes.get(o..o + 4).map(|b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]));
    match be(0) {
        Some(0xCAFE_BABE) | Some(0xCAFE_BABF) => {
            let wide = be(0) == Some(0xCAFE_BABF);
            let n = be(4).unwrap_or(0) as usize;
            let stride = if wide { 32 } else { 20 };
            (0..n.min(64)).any(|i| be(8 + i * stride) == Some(want))
        }
        _ => match le(0) {
            Some(0xFEED_FACF) | Some(0xFEED_FACE) => le(4) == Some(want),
            _ => true,
        },
    }
}

/// Copies the `[[runtime_libs]]` that apply to the build target next to `exe` (skipping up-to-date copies).
fn bundle_runtime_libs(proj: &ResolvedProject, tc: &Toolchain, exe: &Path) -> Result<(), String> {
    let (target_arch, target_os) = tc.target_arch_os();
    let Some(out_dir) = exe.parent() else { return Ok(()) };
    for (lib, base, pkg) in &proj.runtime_libs {
        if lib.os.as_deref().is_some_and(|os| os != target_os) {
            continue;
        }
        let found = lib
            .search
            .iter()
            .filter_map(|e| runtime_lib_dir(e, base))
            .map(|d| d.join(&lib.name))
            .filter_map(|p| std::fs::canonicalize(&p).ok())
            .find(|p| p.is_file() && (target_os != "macos" || macho_has_arch(p, target_arch)));
        let Some(src) = found else {
            let msg = format!(
                "runtime library `{}` (package `{pkg}`) not found for {target_arch}-{target_os} in {:?}",
                lib.name, lib.search
            );
            if lib.required {
                return Err(msg);
            }
            proj.progress.verbose(&format!("{msg}; not bundled"));
            continue;
        };
        let dest = out_dir.join(&lib.name);
        let up_to_date = match (std::fs::metadata(&src), std::fs::metadata(&dest)) {
            (Ok(s), Ok(d)) => s.len() == d.len() && s.modified().ok() <= d.modified().ok(),
            _ => false,
        };
        if up_to_date {
            continue;
        }
        // Package-manager files are often read-only; replace instead of overwriting in place.
        let _ = std::fs::remove_file(&dest);
        std::fs::copy(&src, &dest).map_err(|e| format!("cannot copy `{}` to `{}`: {e}", src.display(), dest.display()))?;
        #[cfg(unix)]
        if let Ok(meta) = std::fs::metadata(&dest) {
            use std::os::unix::fs::PermissionsExt;
            let mode = meta.permissions().mode() | 0o200; // owner-writable, so later builds can replace it
            let _ = std::fs::set_permissions(&dest, std::fs::Permissions::from_mode(mode));
        }
        proj.progress.status("Bundled", &format!("{} (package `{pkg}`) from {}", lib.name, src.display()));
    }
    Ok(())
}

/// Compiled static archives for `[c] c_sources` entries, cached per target and profile.
struct CompiledCSources {
    lib_dir: Option<PathBuf>,
    libs: Vec<String>,
    rebuilt: bool,
}

/// Discovers the vendored BearSSL directory next to `std/src/vx_tls.h` when `std.tls` is used.
fn find_std_bearssl_dir(include_dirs: &[PathBuf]) -> Option<PathBuf> {
    for dir in include_dirs {
        if dir.join("vx_tls.h").exists()
            && let Some(parent) = dir.parent()
        {
            let bearssl = parent.join("third_party/bearssl");
            if bearssl.join("inc/bearssl.h").exists() {
                return Some(bearssl);
            }
        }
    }
    None
}

/// Compiles every `.c` file listed in `proj.c_config.c_sources` (plus vendored BearSSL unity TUs
/// on demand when `std.tls` is imported) to cached per-target static archives under
/// `target/cache/c_sources/<target>-<profile>/` using `tc`.
fn compile_c_sources(
    proj: &ResolvedProject,
    tc: &Toolchain,
    release: bool,
    include_dirs: &[PathBuf],
    uses_std_tls: bool,
) -> Result<CompiledCSources, String> {
    let mut entries: Vec<(PathBuf, Vec<PathBuf>, Vec<String>)> = proj
        .c_config
        .c_sources
        .iter()
        .map(|p| (p.clone(), Vec::new(), proj.c_config.cflags.clone()))
        .collect();
    let user_count = entries.len();
    if uses_std_tls && let Some(bearssl_dir) = find_std_bearssl_dir(include_dirs) {
        let mut unity_files: Vec<PathBuf> = std::fs::read_dir(&bearssl_dir)
            .map_err(|e| format!("cannot read `{}`: {e}", bearssl_dir.display()))?
            .filter_map(|e| e.ok().map(|e| e.path()))
            .filter(|p| {
                p.file_name()
                    .and_then(|n| n.to_str())
                    .is_some_and(|n| n.starts_with("br_u") && n.ends_with(".c"))
            })
            .collect();
        unity_files.sort();
        let br_inc = vec![bearssl_dir.join("inc"), bearssl_dir.join("src")];
        let br_flags = vec![
            "-Wno-unused-parameter".to_string(),
            "-Wno-sign-compare".to_string(),
            "-Wno-missing-field-initializers".to_string(),
            "-Wno-macro-redefined".to_string(),
        ];
        for f in unity_files {
            entries.push((f, br_inc.clone(), br_flags.clone()));
        }
    }
    if entries.is_empty() {
        return Ok(CompiledCSources { lib_dir: None, libs: Vec::new(), rebuilt: false });
    }
    let obj_dir = proj.root.join("target/cache/c_sources").join(format!(
        "{}-{}",
        tc.target_name(),
        if release { "release" } else { "debug" }
    ));
    std::fs::create_dir_all(&obj_dir).map_err(|e| format!("cannot create `{}`: {e}", obj_dir.display()))?;
    let mut libs = Vec::with_capacity(entries.len());
    let mut tls_libs = Vec::new();
    let mut rebuilt = false;
    for (idx, (c_src, extra_inc, cflags)) in entries.iter().enumerate() {
        if !c_src.exists() {
            return Err(format!("C source `{}` in `[c] c_sources` does not exist", c_src.display()));
        }
        let abs_src = std::fs::canonicalize(c_src).unwrap_or_else(|_| c_src.clone());
        let mut key = Vec::new();
        for part in [
            abs_src.to_string_lossy().as_ref(),
            &tc.cache_tag(),
            if release { "release" } else { "debug" },
        ] {
            key.extend_from_slice(part.as_bytes());
            key.push(0);
        }
        for inc in extra_inc.iter().chain(include_dirs.iter()) {
            key.extend_from_slice(inc.to_string_lossy().as_bytes());
            key.push(0);
        }
        for flag in cflags {
            key.extend_from_slice(flag.as_bytes());
            key.push(0);
        }
        let stem = format!("vx_csrc_{idx}_{:016x}", fnv1a_64(&key));
        let wrapper_c = obj_dir.join(format!("{stem}.c"));
        let lib_file = obj_dir.join(format!("lib{stem}.a"));
        let dep = crate::toolchain::dep_file(&wrapper_c);
        let escaped = abs_src.to_string_lossy().replace('\\', "\\\\").replace('"', "\\\"");
        let wrapper_code = format!("#include \"{escaped}\"\n");
        if std::fs::read_to_string(&wrapper_c).ok().as_deref() != Some(wrapper_code.as_str()) {
            std::fs::write(&wrapper_c, &wrapper_code)
                .map_err(|e| format!("cannot write `{}`: {e}", wrapper_c.display()))?;
        }
        if !crate::toolchain::object_fresh(&lib_file, &dep) {
            let mut src_includes = Vec::new();
            if let Some(parent) = abs_src.parent() {
                src_includes.push(parent.to_path_buf());
            }
            for inc in extra_inc.iter().chain(include_dirs.iter()) {
                if !src_includes.contains(inc) {
                    src_includes.push(inc.clone());
                }
            }
            tc.compile_static_lib(&CcJob {
                c_file: &wrapper_c,
                exe: &lib_file,
                release,
                include_dirs: src_includes,
                lib_dirs: Vec::new(),
                libs: Vec::new(),
                cflags: cflags.clone(),
                cpp_shim: None,
                progress: proj.progress.clone(),
            })?;
            rebuilt = true;
        }
        if idx < user_count {
            libs.push(stem);
        } else {
            tls_libs.push(stem);
        }
    }
    // Repeat BearSSL unity archives twice so single-pass linkers (GNU ld / MinGW) resolve
    // cross-archive calls between SSL core and crypto primitives without --start-group.
    if !tls_libs.is_empty() {
        libs.extend(tls_libs.iter().cloned());
        libs.extend(tls_libs);
    }
    Ok(CompiledCSources { lib_dir: Some(obj_dir), libs, rebuilt })
}

/// What `[cpp] sources` and `[cpp] link_file` add to a link.
struct CppLinkInputs {
    /// Objects of the vendored C++ sources: linked before every library.
    objects: Vec<String>,
    /// Arguments read from the link files: linked after the other libraries.
    args: Vec<String>,
    rebuilt: bool,
}

impl CppLinkInputs {
    fn is_empty(&self) -> bool {
        self.objects.is_empty() && self.args.is_empty()
    }

    fn apply(&self, libs: &mut Vec<String>) {
        libs.splice(0..0, self.objects.iter().cloned());
        libs.extend(self.args.iter().cloned());
    }
}

/// Compiles `[cpp] sources` to cached objects under `target/cache/cpp_sources/<target>-<profile>/` (in
/// parallel) and reads the `[cpp] link_file`s. Object names hash the source text and the flags, so an edit
/// changes the link line; header edits are caught by the dependency files.
fn prepare_cpp_link(proj: &ResolvedProject, tc: &Toolchain, release: bool, include_dirs: &[PathBuf]) -> Result<CppLinkInputs, String> {
    let cpp = &proj.cpp_config;
    let mut args = Vec::new();
    for (file, base) in &cpp.link_files {
        let text = std::fs::read_to_string(file).map_err(|e| format!("cannot read `[cpp] link_file` `{}`: {e}", file.display()))?;
        for line in text.lines().map(str::trim).filter(|l| !l.is_empty() && !l.starts_with('#')) {
            if line.starts_with('-') {
                args.push(line.to_string());
            } else {
                args.push(base.join(line).to_string_lossy().into_owned());
            }
        }
    }
    if cpp.sources.is_empty() {
        return Ok(CppLinkInputs { objects: Vec::new(), args, rebuilt: false });
    }

    let profile = if release { "release" } else { "debug" };
    let obj_dir = proj.root.join("target/cache/cpp_sources").join(format!("{}-{profile}", tc.target_name()));
    std::fs::create_dir_all(&obj_dir).map_err(|e| format!("cannot create `{}`: {e}", obj_dir.display()))?;
    let mut includes: Vec<PathBuf> = cpp.include_dirs.clone();
    for d in include_dirs {
        if !includes.contains(d) {
            includes.push(d.clone());
        }
    }

    let mut jobs = Vec::with_capacity(cpp.sources.len());
    for src in &cpp.sources {
        let mut key = std::fs::read(src).map_err(|e| format!("C++ source `{}` in `[cpp] sources`: {e}", src.display()))?;
        for part in [src.to_string_lossy().as_ref(), &tc.cache_tag(), profile, &cpp.std] {
            key.extend_from_slice(part.as_bytes());
            key.push(0);
        }
        for part in includes.iter().map(|p| p.to_string_lossy()).chain(cpp.cxxflags.iter().map(|f| f.into())) {
            key.extend_from_slice(part.as_bytes());
            key.push(0);
        }
        let stem = src.file_stem().and_then(|n| n.to_str()).unwrap_or("source");
        let obj = obj_dir.join(format!("{stem}-{:016x}.o", fnv1a_64(&key)));
        jobs.push((src.clone(), obj));
    }
    let stale: Vec<&(PathBuf, PathBuf)> = jobs
        .iter()
        .filter(|(_, obj)| !crate::toolchain::object_fresh(obj, &crate::toolchain::dep_file(obj)))
        .collect();

    if !stale.is_empty() {
        proj.progress.status("Compiling", &format!("{} C++ source file(s) ({profile})", stale.len()));
        let workers = std::thread::available_parallelism().map(|n| n.get()).unwrap_or(4).min(stale.len());
        let next = std::sync::atomic::AtomicUsize::new(0);
        let failure = std::sync::Mutex::new(None);
        std::thread::scope(|scope| {
            for _ in 0..workers {
                scope.spawn(|| {
                    while let Some((src, obj)) = stale.get(next.fetch_add(1, std::sync::atomic::Ordering::Relaxed)) {
                        if let Err(e) = tc.compile_cpp_object(src, obj, release, &cpp.std, &includes, &cpp.cxxflags, &proj.progress) {
                            *failure.lock().unwrap() = Some(e);
                            break;
                        }
                    }
                });
            }
        });
        if let Some(e) = failure.into_inner().unwrap() {
            return Err(e);
        }
    }
    let rebuilt = !stale.is_empty();
    let objects = jobs.into_iter().map(|(_, obj)| obj.to_string_lossy().into_owned()).collect();
    Ok(CppLinkInputs { objects, args, rebuilt })
}

/// Builds the executable (or test runner) of `proj`; `build_project` adds runtime-library bundling.
fn build_executable(proj: &ResolvedProject, tc: &Toolchain, release: bool, test_mode: bool) -> Result<BuildArtifact, String> {
    let tc = tc.clone();
    if !test_mode && (!release || !proj.optimize.unity()) {
        return build_incremental(proj, &tc, release);
    }
    let out = check_project_with(proj, test_mode, release, EmbedPaths::Absolute)?;
    let c_code = out.c_code.clone().unwrap();

    let profile_dir = profile_dir(proj, Some(&tc), release);
    let cache_dir = proj.root.join("target/cache");
    std::fs::create_dir_all(&profile_dir).map_err(|e| format!("cannot create `{}`: {e}", profile_dir.display()))?;
    std::fs::create_dir_all(&cache_dir).map_err(|e| format!("cannot create `{}`: {e}", cache_dir.display()))?;

    let bin_name = if test_mode {
        format!("{}-test", proj.manifest.package.name)
    } else {
        proj.manifest.package.name.clone()
    };
    let exe_file = tc.exe_name(&profile_dir.join(&bin_name));
    let c_file = profile_dir.join(format!("{bin_name}.c"));
    let hash_file = unity_hash_file(proj, &tc, release, &bin_name);

    let mut include_dirs = vec![proj.entry_file.parent().unwrap_or(Path::new(".")).to_path_buf()];
    include_dirs.extend(out.package_roots.iter().cloned());
    include_dirs.extend(proj.c_config.include_dirs.iter().cloned());

    let uses_std_tls = c_code.contains("vx_tls.h");
    let c_sources = compile_c_sources(proj, &tc, release, &include_dirs, uses_std_tls)?;
    let cpp_link = prepare_cpp_link(proj, &tc, release, &include_dirs)?;
    let fingerprint = format!(
        "{}{}",
        compute_build_fingerprint(&out, &c_code, proj, &tc, release, test_mode),
        fnv1a_64(format!("{:?}{:?}", cpp_link.objects, cpp_link.args).as_bytes())
    );
    driver::write_kind_files(&out.kind_files, &profile_dir)?;
    // The fingerprint covers the C code; the `-MMD` dep file catches edits to the C headers it includes.
    if !c_sources.rebuilt
        && !cpp_link.rebuilt
        && exe_file.exists()
        && c_file.exists()
        && std::fs::read_to_string(&hash_file).ok().as_deref() == Some(fingerprint.as_str())
        && crate::toolchain::object_fresh(&exe_file, &crate::toolchain::dep_file(&c_file))
    {
        proj.progress.record_timing("cc compile & link", std::time::Duration::ZERO, Some("cached".into()));
        write_compile_commands(proj, &tc, std::slice::from_ref(&c_file), release, &include_dirs)?;
        return Ok(BuildArtifact {
            c_file,
            exe_file,
            cached: true,
            units: None,
        });
    }

    std::fs::write(&c_file, &c_code).map_err(|e| format!("cannot write `{}`: {e}", c_file.display()))?;
    write_compile_commands(proj, &tc, std::slice::from_ref(&c_file), release, &include_dirs)?;
    // A split build of this profile links the same executable: its link stamp no longer describes it.
    if !test_mode {
        let _ = std::fs::remove_file(profile_dir.join("build/link.stamp"));
    }

    let mut lib_dirs = proj.c_config.lib_dirs.clone();
    if let Some(dir) = c_sources.lib_dir
        && !lib_dirs.contains(&dir)
    {
        lib_dirs.push(dir);
    }
    for d in &proj.cpp_config.lib_dirs {
        if !lib_dirs.contains(d) {
            lib_dirs.push(d.clone());
        }
    }
    let mut libs = c_sources.libs;
    for l in &proj.c_config.libs {
        if !libs.contains(l) {
            libs.push(l.clone());
        }
    }
    for l in &proj.cpp_config.libs {
        if !libs.contains(l) {
            libs.push(l.clone());
        }
    }
    cpp_link.apply(&mut libs);
    // An empty shim makes the C++ driver do the link, which brings in the C++ runtime.
    let shim_code = out.cpp_shim.as_deref().or((!cpp_link.is_empty()).then_some(""));
    let cpp_shim = shim_code.map(|code| CppShimJob {
        code,
        std: &proj.cpp_config.std,
        include_dirs: &proj.cpp_config.include_dirs,
        cxxflags: &proj.cpp_config.cxxflags,
    });
    let mut cflags = if release && !test_mode { tc.release_flags(proj.optimize).0 } else { Vec::new() };
    cflags.extend(proj.c_config.cflags.iter().cloned());
    tc.compile(&CcJob {
        c_file: &c_file,
        exe: &exe_file,
        release,
        include_dirs,
        lib_dirs,
        libs,
        cflags,
        cpp_shim,
        progress: proj.progress.clone(),
    })?;
    let _ = std::fs::write(&hash_file, &fingerprint);
    Ok(BuildArtifact {
        c_file,
        exe_file,
        cached: false,
        units: None,
    })
}

/// The fingerprint file of a single-unit build of `bin_name` (`compute_build_fingerprint`).
fn unity_hash_file(proj: &ResolvedProject, tc: &Toolchain, release: bool, bin_name: &str) -> PathBuf {
    proj.root.join("target/cache").join(format!("{}-{}-{bin_name}.hash", tc.target_name(), if release { "release" } else { "debug" }))
}

/// A library package: `src/lib.vx` and no `src/main.vx` binary target.
pub fn is_library(proj: &ResolvedProject) -> bool {
    proj.is_lib && !proj.root.join("src/main.vx").exists()
}

/// Builds a library package into either a static library (`lib<name>.a`) or a shared library
/// (`lib<name>.so` / `lib<name>.dylib` / `<name>.dll`) next to the files of its custom module kinds
/// (e.g. `clib` headers or `py` SDK wrappers).
fn build_library(proj: &ResolvedProject, tc: &Toolchain, release: bool) -> Result<BuildArtifact, String> {
    if let Some(kind) = proj.manifest.package.lib_kind.as_deref()
        && kind != "static"
        && kind != "shared"
    {
        return Err(format!("invalid [package] lib_kind `{kind}` (expected \"static\" or \"shared\")"));
    }
    let out = check_project_with(proj, false, release, EmbedPaths::Absolute)?;
    let c_code = out.c_code.clone().unwrap();
    let profile_dir = profile_dir(proj, Some(tc), release);
    let cache_dir = proj.root.join("target/cache");
    std::fs::create_dir_all(&profile_dir).map_err(|e| format!("cannot create `{}`: {e}", profile_dir.display()))?;
    std::fs::create_dir_all(&cache_dir).map_err(|e| format!("cannot create `{}`: {e}", cache_dir.display()))?;
    let name = &proj.manifest.package.name;
    let has_py_sdk = out.kind_files.iter().any(|(f, _)| f.ends_with(".py"));
    let is_shared = proj.shared
        || proj.manifest.package.lib_kind.as_deref() == Some("shared")
        || (proj.manifest.package.lib_kind.is_none() && has_py_sdk);
    let lib_file = if is_shared {
        profile_dir.join(tc.shared_lib_name(name))
    } else {
        profile_dir.join(format!("lib{name}.a"))
    };
    let c_file = profile_dir.join(format!("{name}.c"));
    let kind_tag = if is_shared { "shared" } else { "static" };
    let hash_file = cache_dir.join(format!("{}-{}-{kind_tag}-{name}.hash", tc.target_name(), if release { "release" } else { "debug" }));
    let mut include_dirs = vec![proj.entry_file.parent().unwrap_or(Path::new(".")).to_path_buf()];
    include_dirs.extend(out.package_roots.iter().cloned());
    include_dirs.extend(proj.c_config.include_dirs.iter().cloned());
    driver::write_kind_files(&out.kind_files, &profile_dir)?;
    let mut fingerprint = compute_build_fingerprint(&out, &c_code, proj, tc, release, false);
    fingerprint.push_str(kind_tag);
    let cached = lib_file.exists()
        && c_file.exists()
        && std::fs::read_to_string(&hash_file).ok().as_deref() == Some(fingerprint.as_str())
        && crate::toolchain::object_fresh(&lib_file, &crate::toolchain::dep_file(&c_file));
    if !cached {
        std::fs::write(&c_file, &c_code).map_err(|e| format!("cannot write `{}`: {e}", c_file.display()))?;
        if is_shared {
            let uses_std_tls = c_code.contains("vx_tls.h");
            let c_sources = compile_c_sources(proj, tc, release, &include_dirs, uses_std_tls)?;
            let mut lib_dirs = proj.c_config.lib_dirs.clone();
            if let Some(dir) = c_sources.lib_dir
                && !lib_dirs.contains(&dir)
            {
                lib_dirs.push(dir);
            }
            for d in &proj.cpp_config.lib_dirs {
                if !lib_dirs.contains(d) {
                    lib_dirs.push(d.clone());
                }
            }
            let mut libs = c_sources.libs;
            for l in &proj.c_config.libs {
                if !libs.contains(l) {
                    libs.push(l.clone());
                }
            }
            for l in &proj.cpp_config.libs {
                if !libs.contains(l) {
                    libs.push(l.clone());
                }
            }
            let cpp_link = prepare_cpp_link(proj, tc, release, &include_dirs)?;
            cpp_link.apply(&mut libs);
            let shim_code = out.cpp_shim.as_deref().or((!cpp_link.is_empty()).then_some(""));
            let cpp_shim = shim_code.map(|code| CppShimJob {
                code,
                std: &proj.cpp_config.std,
                include_dirs: &proj.cpp_config.include_dirs,
                cxxflags: &proj.cpp_config.cxxflags,
            });
            tc.compile_shared_lib(&CcJob {
                c_file: &c_file,
                exe: &lib_file,
                release,
                include_dirs: include_dirs.clone(),
                lib_dirs,
                libs,
                cflags: proj.c_config.cflags.clone(),
                cpp_shim,
                progress: proj.progress.clone(),
            })?;
        } else {
            let cpp_shim = out.cpp_shim.as_deref().map(|code| CppShimJob {
                code,
                std: &proj.cpp_config.std,
                include_dirs: &proj.cpp_config.include_dirs,
                cxxflags: &proj.cpp_config.cxxflags,
            });
            tc.compile_static_lib(&CcJob {
                c_file: &c_file,
                exe: &lib_file,
                release,
                include_dirs: include_dirs.clone(),
                lib_dirs: Vec::new(),
                libs: Vec::new(),
                cflags: proj.c_config.cflags.clone(),
                cpp_shim,
                progress: proj.progress.clone(),
            })?;
        }
        let _ = std::fs::write(&hash_file, &fingerprint);
    } else {
        proj.progress.record_timing("cc compile & archive", std::time::Duration::ZERO, Some("cached".into()));
    }
    write_compile_commands(proj, tc, std::slice::from_ref(&c_file), release, &include_dirs)?;
    Ok(BuildArtifact { c_file, exe_file: lib_file, cached, units: None })
}

/// Updates `target/compile_commands.json` with entries for `c_files` so editors / `clangd` can
/// inspect generated C files without spurious errors.
fn write_compile_commands(
    proj: &ResolvedProject,
    tc: &Toolchain,
    c_files: &[PathBuf],
    release: bool,
    include_dirs: &[PathBuf],
) -> Result<(), String> {
    let entries: Vec<_> = c_files
        .iter()
        .map(|f| tc.compile_command(&proj.root, f, release, include_dirs, &proj.c_config.cflags))
        .collect();
    update_compile_commands(&proj.root.join("target/compile_commands.json"), &entries)
}

/// Size and mtime of every `#embed`ed file: build inputs the C code only names.
fn embed_fingerprint(out: &Output) -> String {
    let mut s = String::new();
    for f in &out.embedded {
        let mtime = f.mtime.and_then(|t| t.duration_since(std::time::UNIX_EPOCH).ok()).map(|d| d.as_nanos()).unwrap_or(0);
        s.push_str(&format!("{}:{}:{mtime}\n", f.path.display(), f.len));
    }
    s
}

/// Debug build, or release build not optimized for `speed`, of the binary: one C file per module in
/// `target/<profile>/build/`, objects cached in `build/obj/` and only stale units recompiled
/// (`Toolchain::build_incremental`).
fn build_incremental(proj: &ResolvedProject, tc: &Toolchain, release: bool) -> Result<BuildArtifact, String> {
    let profile_dir = profile_dir(proj, Some(tc), release);
    let build_dir = profile_dir.join("build");
    let header = format!("{}.h", proj.manifest.package.name);
    let mut cfg = make_compile_config(proj, false);
    cfg.release = release;
    let (out, split) = driver::compile_project_split(&proj.entry_file, &|p| std::fs::read_to_string(p).ok(), &cfg, &header);
    if !out.diags.list.is_empty() {
        proj.progress.clear();
        eprint!("{}", out.render_diagnostics(std::io::stderr().is_terminal()));
    }
    let Some(split) = split else {
        let n = out.diags.error_count();
        return Err(format!("could not compile `{}` due to {n} previous error{}", proj.entry_file.display(), if n == 1 { "" } else { "s" }));
    };
    let exe_file = tc.exe_name(&profile_dir.join(&proj.manifest.package.name));
    let mut include_dirs = vec![proj.entry_file.parent().unwrap_or(Path::new(".")).to_path_buf()];
    include_dirs.extend(out.package_roots.iter().cloned());
    include_dirs.extend(proj.c_config.include_dirs.iter().cloned());
    let uses_std_tls = split.header.contains("vx_tls.h")
        || split.units.iter().any(|(_, code)| code.contains("vx_tls.h"));
    let c_sources = compile_c_sources(proj, tc, release, &include_dirs, uses_std_tls)?;
    if c_sources.rebuilt {
        let _ = std::fs::remove_file(build_dir.join("link.stamp"));
    }
    let mut lib_dirs = proj.c_config.lib_dirs.clone();
    if let Some(dir) = c_sources.lib_dir
        && !lib_dirs.contains(&dir)
    {
        lib_dirs.push(dir);
    }
    for d in &proj.cpp_config.lib_dirs {
        if !lib_dirs.contains(d) {
            lib_dirs.push(d.clone());
        }
    }
    let mut libs = c_sources.libs;
    for l in &proj.c_config.libs {
        if !libs.contains(l) {
            libs.push(l.clone());
        }
    }
    for l in &proj.cpp_config.libs {
        if !libs.contains(l) {
            libs.push(l.clone());
        }
    }
    let cpp_link = prepare_cpp_link(proj, tc, release, &include_dirs)?;
    if cpp_link.rebuilt {
        let _ = std::fs::remove_file(build_dir.join("link.stamp"));
    }
    cpp_link.apply(&mut libs);
    // An empty shim makes the C++ driver do the link, which brings in the C++ runtime.
    let shim_code = out.cpp_shim.as_deref().or((!cpp_link.is_empty()).then_some(""));
    let cpp_shim = shim_code.map(|code| CppShimJob {
        code,
        std: &proj.cpp_config.std,
        include_dirs: &proj.cpp_config.include_dirs,
        cxxflags: &proj.cpp_config.cxxflags,
    });
    let (opt_cflags, link_flags) = if release { tc.release_flags(proj.optimize) } else { Default::default() };
    // A single-unit build of this profile wrote the same executable: its fingerprint no longer describes it.
    let _ = std::fs::remove_file(unity_hash_file(proj, tc, release, &proj.manifest.package.name));
    let stats = tc.build_incremental(&IncrementalJob {
        dir: &build_dir,
        header_name: &header,
        header: &split.header,
        units: &split.units,
        unit_keys: &[("vx_data".to_string(), embed_fingerprint(&out))],
        exe: &exe_file,
        release,
        include_dirs: include_dirs.clone(),
        lib_dirs,
        libs,
        cflags: [opt_cflags, proj.c_config.cflags.clone()].concat(),
        link_flags,
        cpp_shim,
        progress: proj.progress.clone(),
    })?;
    driver::write_kind_files(&out.kind_files, &profile_dir)?;
    let mut cc_includes = vec![build_dir.clone()];
    cc_includes.extend(include_dirs);
    let unit_files: Vec<PathBuf> = split.units.iter().map(|(name, _)| build_dir.join(format!("{name}.c"))).collect();
    write_compile_commands(proj, tc, &unit_files, release, &cc_includes)?;
    Ok(BuildArtifact {
        c_file: build_dir,
        exe_file,
        cached: stats.compiled == 0 && !stats.linked,
        units: Some((stats.compiled, stats.units)),
    })
}

/// Writes the C to `target/<profile>/<name>.c` (or stdout). `#embed` paths are relative to that
/// directory (the current directory for stdout); `standalone` inlines embedded files as bytes instead.
pub fn emit_project(proj: &ResolvedProject, release: bool, stdout: bool, standalone: bool) -> Result<Option<PathBuf>, String> {
    let _lock = if stdout { None } else { Some(BuildLock::acquire(&proj.root)?) };
    let tc = project_toolchain(proj)?;
    let proj = &ResolvedProject { toolchain: Some(tc.clone()), ..proj.clone() };
    let profile_dir = profile_dir(proj, Some(&tc), release);
    let embed_paths = match (standalone, stdout) {
        (true, _) => EmbedPaths::Inline,
        (false, true) => EmbedPaths::RelativeTo(PathBuf::from(".")),
        (false, false) => EmbedPaths::RelativeTo(profile_dir.clone()),
    };
    let out = check_project_with(proj, false, release, embed_paths)?;
    let c_code = out.c_code.unwrap();
    if stdout {
        print!("{c_code}");
        return Ok(None);
    }
    std::fs::create_dir_all(&profile_dir).map_err(|e| format!("cannot create `{}`: {e}", profile_dir.display()))?;
    let c_file = profile_dir.join(format!("{}.c", proj.manifest.package.name));
    std::fs::write(&c_file, c_code).map_err(|e| format!("cannot write `{}`: {e}", c_file.display()))?;
    let mut include_dirs = vec![proj.entry_file.parent().unwrap_or(Path::new(".")).to_path_buf()];
    include_dirs.extend(out.package_roots);
    include_dirs.extend(proj.c_config.include_dirs.iter().cloned());
    write_compile_commands(proj, &tc, std::slice::from_ref(&c_file), release, &include_dirs)?;
    Ok(Some(c_file))
}

/// Adds or updates a dependency in vmm.toml, fetches it, and updates vmm.lock.
pub fn add_dependency(project_root: &Path, name: &str, spec: DependencySpec) -> Result<ResolvedProject, String> {
    add_dependency_with_cache(project_root, name, spec, &vmm_cache_dir())
}

pub fn add_dependency_with_cache(project_root: &Path, name: &str, spec: DependencySpec, cache_base: &Path) -> Result<ResolvedProject, String> {
    validate_package_name(name)?;
    spec.validate(name)?;
    let manifest_path = project_root.join("vmm.toml");
    let mut manifest = Manifest::load(&manifest_path)?;
    if name == manifest.package.name {
        return Err(format!("package `{name}` cannot depend on itself"));
    }
    manifest.dependencies.insert(name.to_string(), spec);
    std::fs::write(&manifest_path, manifest.to_toml_string()).map_err(|e| format!("cannot write `{}`: {e}", manifest_path.display()))?;
    resolve_project_with_cache(project_root, false, cache_base)
}

pub fn clean_project(project_root: &Path) -> Result<(), String> {
    let target = project_root.join("target");
    if target.exists() {
        {
            // Wait for a running build; the lock file stays until the lock is released below.
            let _lock = BuildLock::acquire(project_root)?;
            for entry in std::fs::read_dir(&target).map_err(|e| format!("cannot read `{}`: {e}", target.display()))? {
                let path = entry.map_err(|e| format!("cannot read `{}`: {e}", target.display()))?.path();
                if path.file_name().is_some_and(|n| n == BUILD_LOCK_FILE) { continue; }
                let res = if path.is_dir() { std::fs::remove_dir_all(&path) } else { std::fs::remove_file(&path) };
                res.map_err(|e| format!("cannot remove `{}`: {e}", path.display()))?;
            }
        }
        // Lock released: drop the lock file and the now-empty directory (a build that started meanwhile recreates both).
        let _ = std::fs::remove_dir_all(&target);
    }
    Ok(())
}

/// Removes Vex's on-disk build/emitter/doctest caches (`$VEX_HOME/cache/{build,emitters,doctest}`),
/// and optionally the Git dependency cache (`~/.vmm/cache/git`) when `include_git` is true.
/// Returns the paths that existed and were removed.
pub fn clean_caches(include_git: bool) -> Result<Vec<PathBuf>, String> {
    let vex_cache = crate::toolchain::vex_home().join("cache");
    let mut candidates = vec![
        vex_cache.join("build"),
        vex_cache.join("emitters"),
        vex_cache.join("doctest"),
    ];
    if include_git {
        candidates.push(vmm_cache_dir());
    }
    let mut removed = Vec::new();
    for dir in candidates {
        if dir.exists() {
            std::fs::remove_dir_all(&dir).map_err(|e| format!("cannot remove `{}`: {e}", dir.display()))?;
            removed.push(dir);
        }
    }
    Ok(removed)
}

/// The package's module root: `src/` when it exists, else the package directory.
pub fn package_src_dir(proj: &ResolvedProject) -> PathBuf {
    let src = proj.root.join("src");
    if src.is_dir() { src } else { proj.root.clone() }
}

/// Parses every `.vx` file of the package (under [`package_src_dir`]) for `vex doc` / doc tests; parse
/// problems are printed and the affected files skipped.
pub fn load_package_docs(proj: &ResolvedProject, options: crate::doc::DocOptions) -> crate::doc::DocSet {
    let src = package_src_dir(proj);
    let files: Vec<(PathBuf, String)> = crate::doc::collect_vx_files(&src)
        .into_iter()
        .map(|p| {
            let display = p.strip_prefix(&proj.root).unwrap_or(&p).to_string_lossy().replace('\\', "/");
            (p, display)
        })
        .collect();
    let mut set = crate::doc::DocSet::load(&files, &|p| std::fs::read_to_string(p).ok(), options);
    if !set.diags.list.is_empty() {
        eprint!("{}", set.diags.render(&set.sources, std::io::stderr().is_terminal()));
    }
    let modules: Vec<String> = set.modules.iter().map(|m| m.name.clone()).collect();
    set.summaries = crate::driver::doc_summaries(&src, &modules, &|p| std::fs::read_to_string(p).ok(), &make_compile_config(proj, false));
    set
}

/// Writes the package's documentation page to `out` (default `target/doc/<name>.html`) and returns its path.
/// When documenting `std` (`vex docs` / `vex doc --std`), also includes all compiler-bundled packages under `pkgs/`
/// (such as `gpu`) so every first-party module appears under **Modules**.
pub fn doc_project(proj: &ResolvedProject, private: bool, out: Option<PathBuf>, links: Vec<crate::doc::DocLink>) -> Result<PathBuf, String> {
    let name = proj.manifest.package.name.clone();
    let version = if name == "std" { crate::version::VERSION.to_string() } else { proj.manifest.package.version.clone() };
    let options = crate::doc::DocOptions { title: name.clone(), version: Some(version), private, links };
    let set = if name == "std" {
        let mut files: Vec<(PathBuf, String)> = crate::doc::collect_vx_files(&package_src_dir(proj))
            .into_iter()
            .map(|p| {
                let display = p.strip_prefix(&proj.root).unwrap_or(&p).to_string_lossy().replace('\\', "/");
                (p, display)
            })
            .collect();
        if let Some(pkgs_root) = crate::driver::pkgs_dir()
            && let Ok(entries) = std::fs::read_dir(&pkgs_root)
        {
            let mut pkg_dirs: Vec<PathBuf> = entries.flatten().map(|e| e.path()).filter(|p| p.join("src/lib.vx").is_file()).collect();
            pkg_dirs.sort();
            for pkg_dir in pkg_dirs {
                let pkg_name = pkg_dir.file_name().and_then(|n| n.to_str()).unwrap_or("pkg");
                for p in crate::doc::collect_vx_files(&pkg_dir.join("src")) {
                    let rel = p.strip_prefix(&pkg_dir).unwrap_or(&p).to_string_lossy().replace('\\', "/");
                    files.push((p, format!("pkgs/{pkg_name}/{rel}")));
                }
            }
        }
        let mut set = crate::doc::DocSet::load(&files, &|p| std::fs::read_to_string(p).ok(), options);
        if !set.diags.list.is_empty() {
            eprint!("{}", set.diags.render(&set.sources, std::io::stderr().is_terminal()));
        }
        let mut config = make_compile_config(proj, false);
        if let Some(pkgs_root) = crate::driver::pkgs_dir()
            && let Ok(entries) = std::fs::read_dir(&pkgs_root)
        {
            for e in entries.flatten() {
                if e.path().join("src/lib.vx").is_file() {
                    config.package_roots.insert(e.file_name().to_string_lossy().into_owned(), e.path().join("src"));
                }
            }
        }
        let modules: Vec<String> = set.modules.iter().map(|m| m.name.clone()).collect();
        set.summaries = crate::driver::doc_summaries(&package_src_dir(proj), &modules, &|p| std::fs::read_to_string(p).ok(), &config);
        set
    } else {
        load_package_docs(proj, options)
    };
    let path = out.unwrap_or_else(|| proj.root.join("target/doc").join(format!("{name}.html")));
    write_doc_page(&set, &path)?;
    Ok(path)
}

/// Renders `set` and writes the page to `path`, creating its directory.
pub fn write_doc_page(set: &crate::doc::DocSet, path: &Path) -> Result<(), String> {
    if let Some(dir) = path.parent().filter(|d| !d.as_os_str().is_empty()) {
        std::fs::create_dir_all(dir).map_err(|e| format!("cannot create `{}`: {e}", dir.display()))?;
    }
    std::fs::write(path, crate::doc::html::render(set)).map_err(|e| format!("cannot write `{}`: {e}", path.display()))
}

/// Builds the doc test runner of a package into `out_dir` (default `target/doctest`): every ```` ```vex ````
/// snippet whose item path contains `filter` becomes a test (see `doctest.rs`). Returns the runner and the
/// number of snippets, or `None` when there is nothing to test. Run it with the argument
/// [`crate::doctest::DOCTEST_MODULE`] so only doc tests run.
pub fn build_doc_tests(proj: &ResolvedProject, release: bool, filter: Option<&str>, out_dir: Option<PathBuf>) -> Result<Option<(PathBuf, usize)>, String> {
    let tc = project_toolchain(proj)?;
    let set = load_package_docs(proj, crate::doc::DocOptions { title: proj.manifest.package.name.clone(), version: None, private: true, links: Vec::new() });
    let mut snippets = crate::doctest::collect(&set);
    if let Some(f) = filter {
        snippets.retain(|s| s.item.contains(f));
    }
    if snippets.is_empty() {
        return Ok(None);
    }
    let src = package_src_dir(proj);
    let program = crate::doctest::generate(&snippets, &src);
    let mut cfg = make_compile_config(&ResolvedProject { toolchain: Some(tc.clone()), ..proj.clone() }, true);
    cfg.extra_roots.clear();
    cfg.release = release;
    cfg.embed_paths = EmbedPaths::Absolute;
    let dir = out_dir.unwrap_or_else(|| proj.root.join("target/doctest"));
    // The generated modules are compiled from memory; a copy under `<out>/generated/` helps reading errors.
    let gen_dir = dir.join("generated");
    let _ = std::fs::remove_dir_all(&gen_dir);
    for (path, text) in &program.files {
        if let Ok(rel) = path.strip_prefix(&src) {
            let target = gen_dir.join(rel);
            if let Some(parent) = target.parent() {
                let _ = std::fs::create_dir_all(parent);
            }
            let _ = std::fs::write(target, text);
        }
    }
    let read = |p: &Path| program.files.get(p).cloned().or_else(|| std::fs::read_to_string(p).ok());
    let out = run_frontend(&program.entry, &|p| read(p), &cfg).map_err(|e| format!("{e}\n(the generated doc test modules are in `{}`)", gen_dir.display()))?;
    std::fs::create_dir_all(&dir).map_err(|e| format!("cannot create `{}`: {e}", dir.display()))?;
    let bin = format!("{}-doctest", proj.manifest.package.name);
    let exe = tc.exe_name(&dir.join(&bin));
    let c_file = dir.join(format!("{bin}.c"));
    std::fs::write(&c_file, out.c_code.as_deref().unwrap_or_default()).map_err(|e| format!("cannot write `{}`: {e}", c_file.display()))?;
    let mut include_dirs = vec![src];
    include_dirs.extend(out.package_roots.iter().cloned());
    include_dirs.extend(proj.c_config.include_dirs.iter().cloned());
    let uses_std_tls = out.c_code.as_deref().unwrap_or_default().contains("vx_tls.h");
    let c_sources = compile_c_sources(proj, &tc, release, &include_dirs, uses_std_tls)?;
    let mut lib_dirs = proj.c_config.lib_dirs.clone();
    if let Some(dir) = c_sources.lib_dir
        && !lib_dirs.contains(&dir)
    {
        lib_dirs.push(dir);
    }
    for d in &proj.cpp_config.lib_dirs {
        if !lib_dirs.contains(d) {
            lib_dirs.push(d.clone());
        }
    }
    let mut libs = c_sources.libs;
    for l in &proj.c_config.libs {
        if !libs.contains(l) {
            libs.push(l.clone());
        }
    }
    for l in &proj.cpp_config.libs {
        if !libs.contains(l) {
            libs.push(l.clone());
        }
    }
    let cpp_link = prepare_cpp_link(proj, &tc, release, &include_dirs)?;
    cpp_link.apply(&mut libs);
    // An empty shim makes the C++ driver do the link, which brings in the C++ runtime.
    let shim_code = out.cpp_shim.as_deref().or((!cpp_link.is_empty()).then_some(""));
    let cpp_shim = shim_code.map(|code| CppShimJob {
        code,
        std: &proj.cpp_config.std,
        include_dirs: &proj.cpp_config.include_dirs,
        cxxflags: &proj.cpp_config.cxxflags,
    });
    tc.compile(&CcJob {
        c_file: &c_file,
        exe: &exe,
        release,
        include_dirs,
        lib_dirs,
        libs,
        cflags: proj.c_config.cflags.clone(),
        cpp_shim,
        progress: proj.progress.clone(),
    })?;
    Ok(Some((exe, snippets.len())))
}

/// Builds ([`build_doc_tests`]) and runs the package's doc tests; returns the runner's exit code (0 when
/// there are no doc tests).
pub fn run_doc_tests(proj: &ResolvedProject, release: bool, filter: Option<&str>, out_dir: Option<PathBuf>) -> Result<i32, String> {
    let Some((exe, n)) = build_doc_tests(proj, release, filter, out_dir)? else {
        println!("no doc tests in package `{}`", proj.manifest.package.name);
        return Ok(0);
    };
    proj.progress.print_timings();
    let msg = format!("{n} doc test{} of `{}`", if n == 1 { "" } else { "s" }, proj.manifest.package.name);
    proj.progress.status("Running", &msg);
    proj.progress.clear();
    let status = Command::new(&exe)
        .arg(crate::doctest::DOCTEST_MODULE)
        .current_dir(&proj.root)
        .status()
        .map_err(|e| format!("could not run `{}`: {e}", exe.display()))?;
    Ok(status.code().unwrap_or(1))
}

#[cfg(test)]
mod build_lock_tests {
    use super::*;

    #[test]
    fn build_lock_excludes_a_second_builder_until_released() {
        let dir = std::env::temp_dir().join(format!("vmm-lock-test-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let first = BuildLock::acquire(&dir).unwrap();
        // A second handle on the same file must not get the lock while the first guard lives.
        let other = std::fs::OpenOptions::new().write(true).open(dir.join("target").join(BUILD_LOCK_FILE)).unwrap();
        assert!(matches!(other.try_lock(), Err(std::fs::TryLockError::WouldBlock)));
        drop(first);
        assert!(other.try_lock().is_ok());
        let _ = std::fs::remove_dir_all(&dir);
    }
}

#[cfg(test)]
mod c_sources_tests {
    use super::*;

    fn unique_temp_dir(label: &str) -> PathBuf {
        static NEXT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let id = NEXT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let dir = std::env::temp_dir().join(format!("vmm-{label}-{}-{id}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn c_sources_parses_and_roundtrips_toml() {
        let toml_text = r#"
[package]
name = "demo"
version = "0.1.0"

[c]
include_dirs = ["c_inc"]
c_sources = ["c_src/a.c", "c_src/b.c"]
"#;
        let m: Manifest = toml::from_str(toml_text).unwrap();
        assert!(!m.c.is_empty());
        assert_eq!(m.c.c_sources, vec!["c_src/a.c".to_string(), "c_src/b.c".to_string()]);
        let serialized = m.to_toml_string();
        assert!(serialized.contains("c_sources = [\"c_src/a.c\", \"c_src/b.c\"]"), "serialized:\n{serialized}");
        let reparsed: Manifest = toml::from_str(&serialized).unwrap();
        assert_eq!(reparsed.c, m.c);
    }

    #[test]
    fn c_sources_merges_across_transitive_deps() {
        let root = unique_temp_dir("csources-merge");
        let leaf = root.join("leaf");
        let mid = root.join("mid");
        let app = root.join("app");
        for d in [&leaf, &mid, &app] {
            std::fs::create_dir_all(d.join("src")).unwrap();
        }
        std::fs::write(leaf.join("vmm.toml"), "[package]\nname = \"leaf\"\nversion = \"0.1.0\"\n[c]\nc_sources = [\"c/leaf.c\"]\n").unwrap();
        std::fs::write(leaf.join("src/lib.vx"), "module leaf;\npub int x() { return 1; }\n").unwrap();
        std::fs::write(mid.join("vmm.toml"), "[package]\nname = \"mid\"\nversion = \"0.1.0\"\n[dependencies]\nleaf = { path = \"../leaf\" }\n[c]\nc_sources = [\"c/mid.c\"]\n").unwrap();
        std::fs::write(mid.join("src/lib.vx"), "module mid;\nimport leaf;\npub int y() { return leaf.x(); }\n").unwrap();
        std::fs::write(app.join("vmm.toml"), "[package]\nname = \"app\"\nversion = \"0.1.0\"\n[dependencies]\nmid = { path = \"../mid\" }\n[c]\nc_sources = [\"c/app.c\"]\n").unwrap();
        std::fs::write(app.join("src/main.vx"), "module main;\nimport mid;\nint main() { return mid.y() - 1; }\n").unwrap();

        let proj = resolve_project(&app, false).unwrap();
        assert_eq!(
            proj.c_config.c_sources,
            vec![
                app.join("../mid/../leaf/c/leaf.c"),
                app.join("../mid/c/mid.c"),
                app.join("c/app.c"),
            ]
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn c_sources_compiles_links_and_caches_helper() {
        let root = unique_temp_dir("csources-build");
        std::fs::create_dir_all(root.join("src")).unwrap();
        std::fs::create_dir_all(root.join("c")).unwrap();
        std::fs::write(
            root.join("c/helper.h"),
            "#pragma once\nint vx_test_add_mul(int a, int b);\n",
        )
        .unwrap();
        std::fs::write(
            root.join("c/helper.c"),
            "#include \"helper.h\"\nint vx_test_add_mul(int a, int b) { return (a + b) * 7; }\n",
        )
        .unwrap();
        std::fs::write(
            root.join("vmm.toml"),
            "[package]\nname = \"csrc_demo\"\nversion = \"0.1.0\"\n\n[c]\ninclude_dirs = [\"c\"]\nc_sources = [\"c/helper.c\"]\n",
        )
        .unwrap();
        std::fs::write(
            root.join("src/main.vx"),
            "module main;\nimport std.fmt;\n@c_import(\"helper.h\") as c;\nint main() {\n    int r = c.vx_test_add_mul(2, 4);\n    fmt.println(\"{}\", [fmt.i(r as i64)]);\n    return 0;\n}\n",
        )
        .unwrap();

        let proj = resolve_project(&root, false).unwrap();
        // Debug (incremental) build
        let dbg1 = build_project(&proj, false, false).unwrap();
        let out = Command::new(&dbg1.exe_file).output().unwrap();
        assert!(out.status.success(), "debug exe failed: {}", String::from_utf8_lossy(&out.stderr));
        assert_eq!(String::from_utf8_lossy(&out.stdout).trim(), "42");
        let dbg2 = build_project(&proj, false, false).unwrap();
        assert!(dbg2.cached, "second debug build should be cached");

        // Release build (split units, `balanced`)
        let rel1 = build_project(&proj, true, false).unwrap();
        let out = Command::new(&rel1.exe_file).output().unwrap();
        assert!(out.status.success(), "release exe failed: {}", String::from_utf8_lossy(&out.stderr));
        assert_eq!(String::from_utf8_lossy(&out.stdout).trim(), "42");
        let rel2 = build_project(&proj, true, false).unwrap();
        assert!(rel2.cached, "second release build should be cached");

        let _ = std::fs::remove_dir_all(&root);
    }

    /// Every `[release] optimize` mode builds a working program; `speed` is one unit, the others split; switching
    /// modes rebuilds the executable (both builds write the same file) and an unchanged mode stays cached.
    #[test]
    fn release_optimize_modes_build_split_or_unity() {
        let root = unique_temp_dir("release-optimize");
        std::fs::create_dir_all(root.join("src")).unwrap();
        std::fs::write(root.join("vmm.toml"), "[package]\nname = \"opt_demo\"\nversion = \"0.1.0\"\n\n[release]\noptimize = \"size\"\n").unwrap();
        std::fs::write(root.join("src/util.vx"), "module util;\npub int twice(int x) { return x * 2; }\nint unused() { return 7; }\n").unwrap();
        std::fs::write(root.join("src/main.vx"), "module main;\nimport std.fmt;\nimport util;\nint main() {\n    fmt.println(\"{}\", [fmt.i(util.twice(21) as i64)]);\n    return 0;\n}\n").unwrap();
        let mut proj = resolve_project(&root, false).unwrap();
        assert_eq!(proj.optimize, Optimize::Size, "`[release] optimize` is read from vmm.toml");
        let run = |art: &BuildArtifact| String::from_utf8_lossy(&Command::new(&art.exe_file).output().unwrap().stdout).trim().to_string();
        for (opt, _) in Optimize::ALL {
            proj.optimize = opt;
            let art = build_project(&proj, true, false).unwrap_or_else(|e| panic!("{opt:?}: {e}"));
            assert!(!art.cached, "{opt:?}: switching modes rebuilds");
            assert_eq!(art.units.is_none(), opt.unity(), "{opt:?}: only `speed` is one unit");
            assert_eq!(run(&art), "42", "{opt:?}");
            assert!(build_project(&proj, true, false).unwrap().cached, "{opt:?}: an unchanged build is cached");
        }
        // Release units are tree shaken like unity builds.
        let util_c = std::fs::read_to_string(root.join("target/release/build/util.c")).unwrap();
        assert!(util_c.contains("twice") && !util_c.contains("unused"), "{util_c}");
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn optimize_modes_parse() {
        for (opt, name) in Optimize::ALL {
            assert_eq!(Optimize::parse(name), Ok(opt));
            assert_eq!(opt.as_str(), name);
        }
        assert!(Optimize::parse("fast").unwrap_err().contains("`build_time`"));
    }
}

#[cfg(test)]
mod feature_config_tests {
    use super::*;

    #[test]
    fn a_dependency_feature_adds_its_native_settings_only_when_enabled() {
        let dir = std::env::temp_dir().join(format!("vmm-feature-config-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        let dep = dir.join("dep");
        let app = dir.join("app");
        std::fs::create_dir_all(dep.join("src")).unwrap();
        std::fs::create_dir_all(dep.join("cc")).unwrap();
        std::fs::create_dir_all(app.join("src")).unwrap();
        std::fs::write(dep.join("src/lib.vx"), "module dep;\n").unwrap();
        std::fs::write(dep.join("cc/b.cpp"), "").unwrap();
        std::fs::write(dep.join("cc/a.cpp"), "").unwrap();
        std::fs::write(dep.join("cc/a.h"), "").unwrap();
        std::fs::write(
            dep.join("vmm.toml"),
            "[package]\nname = \"dep\"\nversion = \"0.1.0\"\n[features]\nextra = []\n[feature.extra.cpp]\nsources = [\"cc/*.cpp\"]\nlibs = [\"z\"]\n",
        )
        .unwrap();
        std::fs::write(app.join("src/main.vx"), "module main;\nint main() { return 0; }\n").unwrap();
        let manifest = "[package]\nname = \"app\"\nversion = \"0.1.0\"\n[dependencies]\ndep = { path = \"../dep\" }\n";

        std::fs::write(app.join("vmm.toml"), manifest).unwrap();
        let off = resolve_project(&app, false).unwrap();
        assert!(off.cpp_config.sources.is_empty() && off.cpp_config.libs.is_empty());

        std::fs::write(app.join("vmm.toml"), format!("{manifest}[features]\ndefault = [\"extra\"]\n")).unwrap();
        let mut on = resolve_project(&app, false).unwrap();
        let names: Vec<_> = on.cpp_config.sources.iter().map(|p| p.file_name().unwrap().to_owned()).collect();
        assert_eq!(names, ["a.cpp", "b.cpp"]);
        assert_eq!(on.cpp_config.libs, ["z"]);
        select_features(&mut on, &[], true).unwrap();
        assert!(on.cpp_config.sources.is_empty() && on.cpp_config.libs.is_empty());

        std::fs::write(app.join("vmm.toml"), format!("{manifest}[features]\ndefault = [\"typo\"]\n")).unwrap();
        assert!(resolve_project(&app, false).unwrap_err().contains("unknown feature `typo`"));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
