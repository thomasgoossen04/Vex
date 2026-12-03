//! Embedded files (`@embed`, `@embed_dir`): resolves embed paths against their source file, enforces
//! that they stay inside the package root, lists embedded directories and reads file metadata.
//! This module owns all file IO for embeds; the binder only types the expressions, the C emitter
//! lowers them to C23 `#embed` (or inline bytes for standalone output).

use crate::ast::{AstPool, ExprKind};
use crate::diagnostics::{Diagnostic, Diagnostics};
use crate::span::{FileId, SourceMap, Span};
use std::collections::HashMap;
use std::path::{Component, Path, PathBuf};
use std::time::SystemTime;

/// One embedded file, shared by every `@embed` / `@embed_dir` that names it.
#[derive(Clone, Debug)]
pub struct EmbedFile {
    /// Absolute, lexically normalized path.
    pub path: PathBuf,
    pub len: u64,
    pub mtime: Option<SystemTime>,
    /// Largest `align:` requested for this file (1 when none); set by the binder.
    pub align: u64,
    /// File contents, loaded only for [`EmbedPaths::Inline`] output.
    pub data: Option<Vec<u8>>,
}

/// What an `@embed` / `@embed_dir` expression resolved to.
#[derive(Clone, Debug)]
pub enum Embedded {
    /// Index into [`Embeds::files`].
    File(usize),
    /// Index into [`Embeds::dirs`].
    Dir(usize),
}

/// All embeds of a program, keyed by (source file, path literal, is_dir) so generic clones of an
/// expression resolve to the same entry.
#[derive(Clone, Debug, Default)]
pub struct Embeds {
    pub files: Vec<EmbedFile>,
    /// Per `@embed_dir`: (name relative to the directory with `/` separators, file index), sorted by name.
    pub dirs: Vec<Vec<(String, usize)>>,
    pub resolved: HashMap<(FileId, String, bool), Embedded>,
    /// Files used as `string` (must be valid UTF-8): (file index, span of the first such use).
    pub utf8_uses: Vec<(usize, Span)>,
}

/// How the C emitter refers to embedded files.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub enum EmbedPaths {
    /// `#embed "/abs/path"` (builds).
    #[default]
    Absolute,
    /// `#embed "rel/path"` relative to the directory the `.c` file is written to (`vex emit`).
    RelativeTo(PathBuf),
    /// The bytes themselves as an initializer list (`vex emit --standalone`).
    Inline,
}

/// Makes `p` absolute (against the current directory) and removes `.` / `..` components lexically.
pub fn normalize(p: &Path) -> PathBuf {
    let abs = std::path::absolute(p).unwrap_or_else(|_| p.to_path_buf());
    let mut out = PathBuf::new();
    for c in abs.components() {
        match c {
            Component::CurDir => {}
            Component::ParentDir => {
                out.pop();
            }
            other => out.push(other.as_os_str()),
        }
    }
    out
}

/// `path` relative to directory `base` (both absolute and normalized), using `..` where needed.
pub fn relative_to(path: &Path, base: &Path) -> PathBuf {
    let p: Vec<_> = path.components().collect();
    let b: Vec<_> = base.components().collect();
    let common = p.iter().zip(&b).take_while(|(x, y)| x == y).count();
    if common == 0 {
        return path.to_path_buf();
    }
    let mut out = PathBuf::new();
    for _ in common..b.len() {
        out.push("..");
    }
    for c in &p[common..] {
        out.push(c.as_os_str());
    }
    out
}

/// The package root that embeds of `source` may not leave: the longest `roots` entry containing the
/// file, widened to its parent when that parent holds the package's `vmm.toml` (so a package's
/// `assets/` next to `src/` is reachable).
fn package_root(source: &Path, roots: &[PathBuf]) -> PathBuf {
    let root = roots
        .iter()
        .map(|r| normalize(r))
        .filter(|r| source.starts_with(r))
        .max_by_key(|r| r.components().count())
        .unwrap_or_else(|| source.parent().map(Path::to_path_buf).unwrap_or_default());
    if !root.join("vmm.toml").is_file()
        && let Some(parent) = root.parent()
        && parent.join("vmm.toml").is_file()
    {
        return parent.to_path_buf();
    }
    root
}

struct Resolver<'a> {
    embeds: Embeds,
    by_path: HashMap<PathBuf, usize>,
    diags: &'a mut Diagnostics,
}

impl Resolver<'_> {
    fn file(&mut self, path: PathBuf, len: u64, mtime: Option<SystemTime>) -> usize {
        if let Some(&i) = self.by_path.get(&path) {
            return i;
        }
        let i = self.embeds.files.len();
        self.by_path.insert(path.clone(), i);
        self.embeds.files.push(EmbedFile { path, len, mtime, align: 1, data: None });
        i
    }

    fn resolve(&mut self, sources: &SourceMap, roots: &[PathBuf], file: FileId, path: &str, dir: bool, span: Span) -> Option<Embedded> {
        let what = if dir { "directory" } else { "file" };
        if path.contains(['"', '\n', '\r']) {
            self.diags.push(Diagnostic::error("E0850", format!("embed path `{path}` contains a quote or line break"), span, "unsupported path"));
            return None;
        }
        if Path::new(path).has_root() {
            self.diags.push(
                Diagnostic::error("E0851", format!("embed path `{path}` is absolute"), span, "absolute path")
                    .with_help("embed paths are relative to the source file that contains them"),
            );
            return None;
        }
        let source = normalize(Path::new(&sources.get(file).name));
        let root = package_root(&source, roots);
        let target = normalize(&source.parent().unwrap_or(Path::new("")).join(path));
        if !target.starts_with(&root) {
            self.diags.push(
                Diagnostic::error("E0851", format!("embedded {what} `{path}` is outside the package root"), span, "leaves the package")
                    .with_note(format!("the package root is `{}`", root.display()))
                    .with_help("move the file into the package, e.g. into an `assets/` directory next to `src/`"),
            );
            return None;
        }
        let meta = match std::fs::metadata(&target) {
            Ok(m) => m,
            Err(e) => {
                self.diags.push(Diagnostic::error("E0850", format!("cannot read embedded {what} `{}`: {e}", target.display()), span, format!("{what} not found")));
                return None;
            }
        };
        if !dir {
            if !meta.is_file() {
                self.diags.push(
                    Diagnostic::error("E0850", format!("`{}` is not a regular file", target.display()), span, "not a file").with_help("use `@embed_dir` to embed a directory"),
                );
                return None;
            }
            return Some(Embedded::File(self.file(target, meta.len(), meta.modified().ok())));
        }
        if !meta.is_dir() {
            self.diags.push(Diagnostic::error("E0850", format!("`{}` is not a directory", target.display()), span, "not a directory").with_help("use `@embed` to embed one file"));
            return None;
        }
        let mut entries = Vec::new();
        if let Err(e) = walk(&target, "", &mut entries) {
            self.diags.push(Diagnostic::error("E0850", format!("cannot read embedded directory `{}`: {e}", target.display()), span, "unreadable directory"));
            return None;
        }
        entries.sort_by(|a, b| a.0.cmp(&b.0));
        let files = entries.into_iter().map(|(name, p, len, mtime)| (name, self.file(p, len, mtime))).collect();
        self.embeds.dirs.push(files);
        Some(Embedded::Dir(self.embeds.dirs.len() - 1))
    }
}

type DirEntry = (String, PathBuf, u64, Option<SystemTime>);

/// Recursively lists the regular files below `dir`, skipping names that start with `.`.
fn walk(dir: &Path, prefix: &str, out: &mut Vec<DirEntry>) -> std::io::Result<()> {
    for entry in std::fs::read_dir(dir)? {
        let entry = entry?;
        let name = entry.file_name().to_string_lossy().into_owned();
        if name.starts_with('.') {
            continue;
        }
        let path = entry.path();
        let meta = std::fs::metadata(&path)?;
        let rel = if prefix.is_empty() { name } else { format!("{prefix}/{name}") };
        if meta.is_dir() {
            walk(&path, &rel, out)?;
        } else if meta.is_file() {
            out.push((rel, path, meta.len(), meta.modified().ok()));
        }
    }
    Ok(())
}

/// Resolves every `@embed` / `@embed_dir` in the AST. `roots` are the directories modules are loaded
/// from (entry directory and package roots). Errors (missing file, path outside the package) become
/// diagnostics; such expressions are left out of `resolved` and type as errors in the binder.
pub fn resolve_all(ast: &AstPool, sources: &SourceMap, roots: &[PathBuf], inactive: &[Span], diags: &mut Diagnostics) -> Embeds {
    let mut r = Resolver { embeds: Embeds::default(), by_path: HashMap::new(), diags };
    for ex in &ast.exprs {
        let ExprKind::Embed { path, dir, .. } = &ex.kind else { continue };
        // Code excluded by `@if` may embed files that only exist for other targets.
        if inactive.iter().any(|r| r.file_id == ex.span.file_id && r.start <= ex.span.start && ex.span.end <= r.end) {
            continue;
        }
        let key = (ex.span.file_id, path.clone(), *dir);
        if r.embeds.resolved.contains_key(&key) {
            continue;
        }
        if let Some(res) = r.resolve(sources, roots, ex.span.file_id, path, *dir, ex.span) {
            r.embeds.resolved.insert(key, res);
        }
    }
    r.embeds
}

/// Reports (E0852) every file used as a `string` that is not valid UTF-8.
pub fn check_utf8(embeds: &Embeds, diags: &mut Diagnostics) {
    let mut seen = std::collections::HashSet::new();
    for &(i, span) in &embeds.utf8_uses {
        if !seen.insert(i) {
            continue;
        }
        let f = &embeds.files[i];
        match std::fs::read(&f.path) {
            Ok(bytes) => {
                if let Err(e) = std::str::from_utf8(&bytes) {
                    diags.push(
                        Diagnostic::error("E0852", format!("embedded file `{}` is not valid UTF-8", f.path.display()), span, "used as a `string` here")
                            .with_note(format!("invalid byte at offset {}", e.valid_up_to()))
                            .with_help("embed it as `u8[]` instead"),
                    );
                }
            }
            Err(e) => diags.push(Diagnostic::error("E0850", format!("cannot read embedded file `{}`: {e}", f.path.display()), span, "unreadable file")),
        }
    }
}

/// Reads every embedded file's contents into [`EmbedFile::data`] (for [`EmbedPaths::Inline`]).
pub fn load_data(embeds: &mut Embeds, diags: &mut Diagnostics, entry: FileId) {
    for f in &mut embeds.files {
        match std::fs::read(&f.path) {
            Ok(bytes) => f.data = Some(bytes),
            Err(e) => diags.push(Diagnostic::error("E0850", format!("cannot read embedded file `{}`: {e}", f.path.display()), Span::new(entry, 0, 0), "unreadable file")),
        }
    }
}
