//! Plain-text / Markdown CLI querying for `vex doc` / `vex docs` (`search`, `show`, `list`).
//!
//! Designed for both terminal users and AI agents: loads `std`, bundled `pkgs/*`, the current `vmm`
//! project and its dependencies via parse-only [`DocSet::load`], and queries them alongside the
//! embedded language specification ([`super::spec`]), package guides ([`super::guides`]), and
//! tutorial ([`super::tutorial`]).

use super::{DocItem, DocModule, DocOptions, DocSet, ItemKind, collapse_ws, collect_vx_files, guides, markdown, spec, tutorial};
use crate::ast::{AttrTarget, DeclId, DeclKind, GenericParam};
use std::collections::HashSet;
use std::fmt::Write as _;
use std::path::{Path, PathBuf};

/// Where a discovered package in [`QueryCorpus`] came from.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum PkgSource {
    Std,
    Project,
    Dependency,
    Bundled,
}

/// One package loaded into a [`QueryCorpus`].
#[derive(Clone, Debug)]
pub struct PackageEntry {
    pub name: String,
    pub source: PkgSource,
}

/// All parse-only module documentation available to CLI queries.
pub struct QueryCorpus {
    pub set: DocSet,
    pub packages: Vec<PackageEntry>,
}

/// Options for [`QueryCorpus::search`].
#[derive(Clone, Debug)]
pub struct SearchOptions {
    pub query: String,
    pub pkg: Option<String>,
    pub kind: Option<String>,
    pub limit: usize,
}

impl Default for SearchOptions {
    fn default() -> Self {
        Self { query: String::new(), pkg: None, kind: None, limit: 30 }
    }
}

impl QueryCorpus {
    /// Loads `std`, bundled `pkgs/*`, and (when inside a `vmm` project) the current project and
    /// its resolved `vmm.toml` dependencies.
    pub fn load(cwd: &Path, private: bool) -> Result<Self, String> {
        let mut files: Vec<(PathBuf, String)> = Vec::new();
        let mut packages: Vec<PackageEntry> = Vec::new();
        let mut seen_pkgs: HashSet<String> = HashSet::new();
        let mut seen_roots: HashSet<PathBuf> = HashSet::new();

        let mut push_pkg = |name: String, src_dir: &Path, root_dir: &Path, display_prefix: &str, source: PkgSource| {
            let canon = std::fs::canonicalize(src_dir).unwrap_or_else(|_| src_dir.to_path_buf());
            if !seen_roots.insert(canon) || !seen_pkgs.insert(name.clone()) {
                return;
            }
            for p in collect_vx_files(src_dir) {
                let rel = p.strip_prefix(root_dir).unwrap_or(&p).to_string_lossy().replace('\\', "/");
                let display = if display_prefix.is_empty() { rel } else { format!("{display_prefix}/{rel}") };
                files.push((p, display));
            }
            packages.push(PackageEntry { name, source });
        };

        // 1. Standard library.
        if let Some(std_dir) = crate::driver::std_package_dir() {
            let src = std_dir.join("src");
            if src.is_dir() {
                push_pkg("std".to_string(), &src, &std_dir, "std", PkgSource::Std);
            }
        }

        // 2. Current vmm project + its resolved dependencies (if inside one).
        if let Ok(root) = crate::vmm::find_project_root(cwd)
            && let Ok(proj) = crate::vmm::resolve_project(&root, false)
        {
            let pkg_name = proj.manifest.package.name.clone();
            let src = proj.root.join("src");
            if src.is_dir() {
                push_pkg(pkg_name.clone(), &src, &proj.root, "", PkgSource::Project);
            }
            let mut deps: Vec<(&String, &PathBuf)> = proj.package_roots.iter().collect();
            deps.sort_by(|a, b| a.0.cmp(b.0));
            for (dep_name, dep_src) in deps {
                if dep_name == "std" || dep_name == &pkg_name {
                    continue;
                }
                let dep_root = dep_src.parent().unwrap_or(dep_src);
                push_pkg(dep_name.clone(), dep_src, dep_root, dep_name, PkgSource::Dependency);
            }
        }

        // 3. Bundled opt-in packages under `pkgs/`.
        if let Some(pkgs_root) = crate::driver::pkgs_dir()
            && let Ok(entries) = std::fs::read_dir(&pkgs_root)
        {
            let mut pkg_dirs: Vec<PathBuf> = entries.flatten().map(|e| e.path()).filter(|p| p.join("src/lib.vx").is_file()).collect();
            pkg_dirs.sort();
            for pkg_dir in pkg_dirs {
                let pkg_name = pkg_dir.file_name().and_then(|n| n.to_str()).unwrap_or("pkg").to_string();
                let src = pkg_dir.join("src");
                push_pkg(pkg_name.clone(), &src, &pkg_dir, &format!("pkgs/{pkg_name}"), PkgSource::Bundled);
            }
        }

        let options = DocOptions { title: "vex".to_string(), version: Some(crate::version::VERSION.to_string()), private, links: Vec::new() };
        let set = DocSet::load(&files, &|p| std::fs::read_to_string(p).ok(), options);
        Ok(Self { set, packages })
    }

    /// Wraps an already-loaded [`DocSet`] for testing.
    pub fn from_set(set: DocSet, packages: Vec<PackageEntry>) -> Self {
        Self { set, packages }
    }

    /// Lists available packages and documentation sections, or the modules/chapters within `scope`.
    pub fn list(&self, scope: Option<&str>) -> Result<String, String> {
        let mut out = String::new();
        let Some(scope) = scope.map(str::trim).filter(|s| !s.is_empty()) else {
            // Top-level overview.
            let mut groups: [(PkgSource, &str); 4] = [
                (PkgSource::Project, "Project"),
                (PkgSource::Dependency, "Dependencies"),
                (PkgSource::Std, "Standard library"),
                (PkgSource::Bundled, "Bundled packages"),
            ];
            for (src, heading) in &mut groups {
                let pkgs: Vec<&PackageEntry> = self.packages.iter().filter(|p| p.source == *src).collect();
                if pkgs.is_empty() {
                    continue;
                }
                let _ = writeln!(out, "{heading}:");
                for p in pkgs {
                    let count = self.modules_for_pkg(&p.name).len();
                    let summary = self
                        .set
                        .modules
                        .iter()
                        .find(|m| m.name == p.name)
                        .and_then(|m| self.set.ast.module(m.id).doc.as_deref())
                        .map(markdown::summary)
                        .unwrap_or_default();
                    if summary.is_empty() {
                        let _ = writeln!(out, "  {:<18} ({count} modules)", p.name);
                    } else {
                        let _ = writeln!(out, "  {:<18} ({count} modules) — {summary}", p.name);
                    }
                }
                out.push('\n');
            }
            let _ = writeln!(out, "Reference & guides:");
            let _ = writeln!(out, "  {:<18} ({} chapters) — Language specification (`vex docs list spec`)", "spec", spec::CHAPTERS.len());
            let guide_slugs: Vec<&str> = guides::GUIDES.iter().map(|g| g.slug).collect();
            let _ = writeln!(out, "  {:<18} ({} guides: {}) — Package guides (`vex docs list guides`)", "guides", guides::GUIDES.len(), guide_slugs.join(", "));
            let _ = writeln!(out, "  {:<18} ({} lessons) — Guided Vex tutorial (`vex docs list tutorial`)", "tutorial", tutorial::LESSONS.len());
            let _ = writeln!(out, "\nUse `vex docs list <pkg|spec|guides|tutorial>`, `vex docs search <query>`, or `vex docs show <path>`.");
            return Ok(out);
        };

        match scope {
            "spec" => {
                let _ = writeln!(out, "Language specification ({} chapters):\n", spec::CHAPTERS.len());
                for ch in spec::CHAPTERS {
                    let _ = writeln!(out, "  spec:{:<26} {}", ch.slug, ch.title());
                }
                return Ok(out);
            }
            "guides" | "guide" => {
                let _ = writeln!(out, "Package guides ({} guides):\n", guides::GUIDES.len());
                for g in guides::GUIDES {
                    let _ = writeln!(out, "{} (`guide:{}` — {}):", g.title, g.slug, g.summary);
                    for l in g.lessons {
                        let _ = writeln!(out, "  guide:{}/{:<34} {}", g.slug, l.slug, l.title());
                    }
                    out.push('\n');
                }
                return Ok(out);
            }
            "tutorial" | "tutorials" => {
                let _ = writeln!(out, "Tutorial ({} lessons):\n", tutorial::LESSONS.len());
                for l in tutorial::LESSONS {
                    let _ = writeln!(out, "  tutorial:{:<38} {}", l.slug, l.title());
                }
                return Ok(out);
            }
            _ => {}
        }

        let mods = self.modules_for_pkg(scope);
        if !mods.is_empty() {
            let _ = writeln!(out, "Modules in `{scope}` ({}):\n", mods.len());
            for m in mods {
                let summary = self.set.ast.module(m.id).doc.as_deref().map(markdown::summary).unwrap_or_default();
                if summary.is_empty() {
                    let _ = writeln!(out, "  {} ({} items)", m.name, m.items.len());
                } else {
                    let _ = writeln!(out, "  {} — {summary}", m.name);
                }
            }
            return Ok(out);
        }

        if let Some(g) = guides::GUIDES.iter().find(|g| g.slug == scope) {
            let _ = writeln!(out, "{} (`guide:{}`):\n", g.title, g.slug);
            for l in g.lessons {
                let _ = writeln!(out, "  guide:{}/{:<34} {}", g.slug, l.slug, l.title());
            }
            return Ok(out);
        }

        let mut avail: Vec<&str> = self.packages.iter().map(|p| p.name.as_str()).collect();
        avail.extend(["spec", "guides", "tutorial"]);
        Err(format!("unknown package or section `{scope}` (available: {})", avail.join(", ")))
    }

    /// Searches modules, items, methods, enum variants, spec chapters, guides, and tutorial lessons.
    pub fn search(&self, opts: &SearchOptions) -> Result<String, String> {
        let query = opts.query.trim();
        if query.is_empty() {
            return Err("search query must not be empty".to_string());
        }
        let q_lower = query.to_ascii_lowercase();
        let terms: Vec<&str> = q_lower.split_whitespace().collect();
        let pkg_filter = opts.pkg.as_deref().map(|p| p.to_ascii_lowercase());
        let kind_filter = opts.kind.as_deref().map(normalize_kind_filter);

        let mut hits: Vec<SearchHit> = Vec::new();

        // 1. Code modules, items, methods, and enum variants.
        for (mi, m) in self.set.modules.iter().enumerate() {
            let pkg = module_pkg(&m.name);
            if let Some(ref pf) = pkg_filter
                && pkg != pf
                && !m.name.eq_ignore_ascii_case(pf)
                && !m.name.to_ascii_lowercase().starts_with(&format!("{pf}."))
            {
                continue;
            }
            let src_rank = self.pkg_source_rank(pkg);

            // Module itself.
            if kind_matches(kind_filter.as_deref(), "module") {
                let doc = self.set.ast.module(m.id).doc.as_deref().unwrap_or("");
                let summary = markdown::summary(doc);
                let short = m.name.rsplit('.').next().unwrap_or(&m.name);
                if let Some(score) = score_entry(&q_lower, &terms, short, &m.name, "", &summary, doc) {
                    hits.push(SearchHit {
                        score,
                        src_rank,
                        kind: "module",
                        path: m.name.clone(),
                        sig: String::new(),
                        summary,
                    });
                }
            }

            // Items and their methods/variants.
            for it in &m.items {
                let kind_label = it.kind.label();
                let item_path = format!("{}.{}", m.name, it.name);
                let doc = first_decl_doc(&self.set, &it.decls);
                let summary = markdown::summary(doc);
                let sig = plain_signature(&self.set, it.decls[0], false);

                if kind_matches(kind_filter.as_deref(), kind_label)
                    && let Some(score) = score_entry(&q_lower, &terms, &it.name, &item_path, &sig, &summary, doc)
                {
                    hits.push(SearchHit { score, src_rank, kind: kind_label, path: item_path.clone(), sig, summary });
                }

                // Methods.
                if kind_matches(kind_filter.as_deref(), "method") {
                    for method in &it.methods {
                        let m_short = format!("{}.{}", it.name, method.name);
                        let m_path = format!("{}.{m_short}", m.name);
                        let m_doc = first_decl_doc(&self.set, &method.decls);
                        let m_summary = markdown::summary(m_doc);
                        let m_sig = plain_signature(&self.set, method.decls[0], false);
                        let score = score_entry(&q_lower, &terms, &method.name, &m_path, &m_sig, &m_summary, m_doc)
                            .into_iter()
                            .chain(score_entry(&q_lower, &terms, &m_short, &m_path, &m_sig, &m_summary, m_doc))
                            .min();
                        if let Some(score) = score {
                            hits.push(SearchHit {
                                score,
                                src_rank,
                                kind: "method",
                                path: m_path,
                                sig: m_sig,
                                summary: m_summary,
                            });
                        }
                    }
                }

                // Enum variants.
                if it.kind == ItemKind::Enum && kind_matches(kind_filter.as_deref(), "variant") {
                    for &d in &it.decls {
                        if let DeclKind::Enum { variants, .. } = &self.set.ast.decl(d).kind {
                            for v in variants {
                                let v_short = format!("{}.{}", it.name, v.name.name);
                                let v_path = format!("{}.{v_short}", m.name);
                                let v_doc = v.doc.as_deref().unwrap_or("");
                                let v_summary = markdown::summary(v_doc);
                                let v_sig = plain_variant_sig(&self.set, v);
                                let score = score_entry(&q_lower, &terms, &v.name.name, &v_path, &v_sig, &v_summary, v_doc)
                                    .into_iter()
                                    .chain(score_entry(&q_lower, &terms, &v_short, &v_path, &v_sig, &v_summary, v_doc))
                                    .min();
                                if let Some(score) = score {
                                    hits.push(SearchHit {
                                        score,
                                        src_rank,
                                        kind: "variant",
                                        path: v_path,
                                        sig: v_sig,
                                        summary: v_summary,
                                    });
                                }
                            }
                        }
                    }
                }
            }
            let _ = mi;
        }

        // 2. Embedded spec chapters and headings.
        if (pkg_filter.is_none() || pkg_filter.as_deref() == Some("spec")) && kind_matches(kind_filter.as_deref(), "spec") {
            for ch in spec::CHAPTERS {
                let path = format!("spec:{}", ch.slug);
                let title = ch.title();
                let summary = markdown::summary(ch.markdown);
                if let Some(score) = score_entry(&q_lower, &terms, ch.slug, &path, title, &summary, ch.markdown) {
                    hits.push(SearchHit {
                        score,
                        src_rank: 4,
                        kind: "spec",
                        path,
                        sig: title.to_string(),
                        summary,
                    });
                }
                for (slug, heading) in markdown_headings(ch.markdown) {
                    let hpath = format!("spec:{}/{slug}", ch.slug);
                    if let Some(score) = score_entry(&q_lower, &terms, &heading, &hpath, title, "", "") {
                        hits.push(SearchHit {
                            score: score.max(1),
                            src_rank: 4,
                            kind: "spec",
                            path: hpath,
                            sig: format!("{title} > {heading}"),
                            summary: String::new(),
                        });
                    }
                }
            }
        }

        // 3. Embedded package guides.
        if kind_matches(kind_filter.as_deref(), "guide") {
            for g in guides::GUIDES {
                let pkg_ok = match pkg_filter.as_deref() {
                    None | Some("guides") | Some("guide") => true,
                    Some(pf) => g.slug == pf || g.packages.contains(&pf),
                };
                if !pkg_ok {
                    continue;
                }
                for l in g.lessons {
                    let path = format!("guide:{}/{}", g.slug, l.slug);
                    let title = l.title();
                    let summary = markdown::summary(l.markdown);
                    if let Some(score) = score_entry(&q_lower, &terms, l.slug, &path, title, &summary, l.markdown) {
                        hits.push(SearchHit {
                            score,
                            src_rank: 5,
                            kind: "guide",
                            path,
                            sig: format!("{} — {title}", g.title),
                            summary,
                        });
                    }
                }
            }
        }

        // 4. Embedded tutorial lessons.
        if (pkg_filter.is_none() || matches!(pkg_filter.as_deref(), Some("tutorial" | "tutorials")))
            && kind_matches(kind_filter.as_deref(), "tutorial")
        {
            for l in tutorial::LESSONS {
                let path = format!("tutorial:{}", l.slug);
                let title = l.title();
                let summary = markdown::summary(l.markdown);
                if let Some(score) = score_entry(&q_lower, &terms, l.slug, &path, title, &summary, l.markdown) {
                    hits.push(SearchHit {
                        score,
                        src_rank: 6,
                        kind: "tutorial",
                        path,
                        sig: title.to_string(),
                        summary,
                    });
                }
            }
        }

        hits.sort_by(|a, b| {
            a.score
                .cmp(&b.score)
                .then_with(|| a.src_rank.cmp(&b.src_rank))
                .then_with(|| a.path.len().cmp(&b.path.len()))
                .then_with(|| a.path.cmp(&b.path))
        });

        let total = hits.len();
        if total == 0 {
            return Ok(format!("No documentation matches for `{query}`.\n"));
        }

        let limit = if opts.limit == 0 { total } else { opts.limit.min(total) };
        let mut out = String::new();
        for h in &hits[..limit] {
            if h.sig.is_empty() {
                let _ = writeln!(out, "[{}] {}", h.kind, h.path);
            } else {
                let _ = writeln!(out, "[{}] {} — {}", h.kind, h.path, h.sig);
            }
            if !h.summary.is_empty() {
                let _ = writeln!(out, "    {}", h.summary);
            }
        }
        if total > limit {
            let _ = writeln!(out, "\nShowing {limit} of {total} matches (use `--limit`, `--pkg`, or `--kind` to narrow).");
        }
        Ok(out)
    }

    /// Shows full documentation for a module, item, member, spec chapter/section, guide, or tutorial.
    pub fn show(&self, target: &str) -> Result<String, String> {
        let target = target.trim();
        if target.is_empty() {
            return Err("target path must not be empty".to_string());
        }

        // 1. Explicit embedded doc namespaces: `spec:...`, `guide:...`, `tutorial:...`.
        if let Some(rest) = target.strip_prefix("spec:").or_else(|| target.strip_prefix("spec/")) {
            return show_spec(rest);
        }
        if let Some(rest) = target.strip_prefix("tutorial:").or_else(|| target.strip_prefix("tutorial/")) {
            return show_tutorial(rest);
        }
        if let Some(rest) = target.strip_prefix("guide:").or_else(|| target.strip_prefix("guide/")) {
            return show_guide(rest);
        }

        // 2. Exact module match.
        if let Some(mi) = self.set.modules.iter().position(|m| m.name == target) {
            return Ok(self.render_module(mi));
        }

        // 3. Exact `module.Item` or `module.Type.member`.
        if let Some((mod_part, item_part)) = target.rsplit_once('.') {
            if let Some(mi) = self.set.modules.iter().position(|m| m.name == mod_part)
                && let Some(it) = self.set.modules[mi].items.iter().find(|it| it.name == item_part)
            {
                return Ok(self.render_item(mi, it));
            }
            if let Some((mod_part2, type_part)) = mod_part.rsplit_once('.')
                && let Some(mi) = self.set.modules.iter().position(|m| m.name == mod_part2)
                && let Some(it) = self.set.modules[mi].items.iter().find(|it| it.name == type_part)
                && let Some(rendered) = self.render_member(mi, it, item_part)
            {
                return Ok(rendered);
            }
        }

        // 4. Unqualified / suffix fallback (e.g. `Map`, `Map.insert`, `collections.map`, `generics`).
        let mut candidates: Vec<String> = Vec::new();
        for m in &self.set.modules {
            if m.name.ends_with(&format!(".{target}")) {
                candidates.push(m.name.clone());
            }
            for it in &m.items {
                if it.name == target {
                    candidates.push(format!("{}.{}", m.name, it.name));
                }
                for method in &it.methods {
                    let short = format!("{}.{}", it.name, method.name);
                    if short == target {
                        candidates.push(format!("{}.{short}", m.name));
                    }
                }
            }
        }
        if let Some(ch) = spec::CHAPTERS.iter().find(|c| c.slug == target) {
            candidates.push(format!("spec:{}", ch.slug));
        }
        if let Some(g) = guides::GUIDES.iter().find(|g| g.slug == target) {
            candidates.push(format!("guide:{}", g.slug));
        }
        if let Some(l) = tutorial::LESSONS.iter().find(|l| l.slug == target) {
            candidates.push(format!("tutorial:{}", l.slug));
        }

        candidates.sort();
        candidates.dedup();
        match candidates.len() {
            1 => self.show(&candidates[0]),
            0 => Err(format!("no documentation found for `{target}` (try `vex docs search {target}`)")),
            _ => {
                let mut msg = format!("`{target}` is ambiguous; did you mean one of:\n");
                for c in candidates.iter().take(15) {
                    let _ = writeln!(msg, "  {c}");
                }
                if candidates.len() > 15 {
                    let _ = writeln!(msg, "  ... ({} total)", candidates.len());
                }
                Err(msg.trim_end().to_string())
            }
        }
    }

    fn modules_for_pkg(&self, pkg: &str) -> Vec<&DocModule> {
        let prefix = format!("{pkg}.");
        self.set.modules.iter().filter(|m| m.name == pkg || m.name.starts_with(&prefix)).collect()
    }

    fn pkg_source_rank(&self, pkg: &str) -> u8 {
        match self.packages.iter().find(|p| p.name == pkg).map(|p| p.source) {
            Some(PkgSource::Project) => 0,
            Some(PkgSource::Std) => 1,
            Some(PkgSource::Dependency) => 2,
            Some(PkgSource::Bundled) => 3,
            None => 4,
        }
    }

    fn render_module(&self, mi: usize) -> String {
        let m = &self.set.modules[mi];
        let ast_mod = self.set.ast.module(m.id);
        let mut out = String::new();
        let kind = ast_mod.kind.as_ref().map(|k| format!("{} module", k.name)).unwrap_or_else(|| "module".to_string());
        let _ = writeln!(out, "# {kind} {}", m.name);
        let file = &self.set.file_paths[m.file.0 as usize];
        let _ = write!(out, "Source: {file}");
        if let Some(g) = self.set.module_guard_text(m.id) {
            let _ = write!(out, "  @if({g})");
        }
        out.push_str("\n\n");

        if let Some(doc) = ast_mod.doc.as_deref()
            && !doc.trim().is_empty()
        {
            out.push_str(&clean_doc_markdown(doc));
            out.push_str("\n\n");
        }

        // Direct submodules.
        let prefix = format!("{}.", m.name);
        let subs: Vec<&DocModule> = self.set.modules.iter().filter(|s| s.name.strip_prefix(&prefix).is_some_and(|r| !r.contains('.'))).collect();
        if !subs.is_empty() {
            out.push_str("## Submodules\n");
            for s in subs {
                let summary = self.set.ast.module(s.id).doc.as_deref().map(markdown::summary).unwrap_or_default();
                if summary.is_empty() {
                    let _ = writeln!(out, "- {}", s.name);
                } else {
                    let _ = writeln!(out, "- {} — {summary}", s.name);
                }
            }
            out.push('\n');
        }

        let kinds = [ItemKind::Struct, ItemKind::Enum, ItemKind::Interface, ItemKind::Attribute, ItemKind::Function, ItemKind::Constant, ItemKind::Context];
        for kind in kinds {
            let items: Vec<&DocItem> = m.items.iter().filter(|it| it.kind == kind).collect();
            if items.is_empty() {
                continue;
            }
            let _ = writeln!(out, "## {}", kind.heading());
            for it in items {
                let sig = plain_signature(&self.set, it.decls[0], false);
                let summary = markdown::summary(first_decl_doc(&self.set, &it.decls));
                let _ = writeln!(out, "- `{sig}`");
                if !summary.is_empty() {
                    let _ = writeln!(out, "  {summary}");
                }
                if !it.methods.is_empty() {
                    let mnames: Vec<&str> = it.methods.iter().map(|mm| mm.name.as_str()).collect();
                    let _ = writeln!(out, "  Methods: {}", mnames.join(", "));
                }
            }
            out.push('\n');
        }
        out
    }

    fn render_item(&self, mi: usize, it: &DocItem) -> String {
        let m = &self.set.modules[mi];
        let mut out = String::new();
        let _ = writeln!(out, "# {} {}.{}", it.kind.label(), m.name, it.name);
        let span = self.set.decl_span(it.decls[0]);
        let file = &self.set.file_paths[span.file_id.0 as usize];
        let line = self.set.line(span);
        let _ = writeln!(out, "Source: {file}:{line}\n");

        self.write_signatures(&mut out, it);
        self.write_docs(&mut out, it);

        // Fields / variants / required methods / context fields.
        let type_text = |t| collapse_ws(self.set.text(self.set.ast.ty(t).span));
        let mut fields_out = String::new();
        let mut member_heading = "";
        for &d in &it.decls {
            match &self.set.ast.decl(d).kind {
                DeclKind::Struct { fields, .. } | DeclKind::Attribute { fields, .. } => {
                    member_heading = "Fields";
                    for f in fields.iter().filter(|f| f.is_pub || self.set.options.private) {
                        let vis = if f.is_pub { "pub " } else { "" };
                        let _ = writeln!(fields_out, "- `{vis}{} {}`", type_text(f.ty), f.name.name);
                        if let Some(doc) = f.doc.as_deref()
                            && !doc.trim().is_empty()
                        {
                            let _ = writeln!(fields_out, "  {}", markdown::summary(doc));
                        }
                    }
                }
                DeclKind::Enum { variants, .. } => {
                    member_heading = "Variants";
                    for v in variants {
                        let _ = writeln!(fields_out, "- `{}`", plain_variant_sig(&self.set, v));
                        if let Some(doc) = v.doc.as_deref()
                            && !doc.trim().is_empty()
                        {
                            let _ = writeln!(fields_out, "  {}", markdown::summary(doc));
                        }
                    }
                }
                DeclKind::Interface { methods, .. } => {
                    member_heading = "Required methods";
                    for rm in methods {
                        let params: Vec<String> = rm.params.iter().map(|p| collapse_ws(self.set.text(p.span))).collect();
                        let _ = writeln!(fields_out, "- `{} {}({})`", type_text(rm.ret), rm.name.name, params.join(", "));
                        if let Some(doc) = rm.doc.as_deref()
                            && !doc.trim().is_empty()
                        {
                            let _ = writeln!(fields_out, "  {}", markdown::summary(doc));
                        }
                    }
                }
                DeclKind::Context { fields, .. } => {
                    member_heading = "Context fields";
                    for f in fields {
                        let _ = writeln!(fields_out, "- `{} {}`", type_text(f.ty), f.name.name);
                        if let Some(doc) = f.doc.as_deref()
                            && !doc.trim().is_empty()
                        {
                            let _ = writeln!(fields_out, "  {}", markdown::summary(doc));
                        }
                    }
                }
                _ => {}
            }
        }
        if !fields_out.is_empty() {
            let _ = writeln!(out, "## {member_heading}\n{fields_out}");
        }

        if !it.methods.is_empty() {
            out.push_str("## Methods\n");
            for method in &it.methods {
                let sig = plain_signature(&self.set, method.decls[0], false);
                let summary = markdown::summary(first_decl_doc(&self.set, &method.decls));
                let _ = writeln!(out, "- `{sig}`");
                if !summary.is_empty() {
                    let _ = writeln!(out, "  {summary}");
                }
            }
            out.push('\n');
        }
        out
    }

    fn render_member(&self, mi: usize, it: &DocItem, member: &str) -> Option<String> {
        let m = &self.set.modules[mi];
        if let Some(method) = it.methods.iter().find(|mm| mm.name == member) {
            let mut out = String::new();
            let _ = writeln!(out, "# method {}.{}.{}", m.name, it.name, method.name);
            let span = self.set.decl_span(method.decls[0]);
            let file = &self.set.file_paths[span.file_id.0 as usize];
            let line = self.set.line(span);
            let _ = writeln!(out, "Source: {file}:{line}\n");
            self.write_signatures(&mut out, method);
            self.write_docs(&mut out, method);
            return Some(out);
        }

        let type_text = |t| collapse_ws(self.set.text(self.set.ast.ty(t).span));
        for &d in &it.decls {
            match &self.set.ast.decl(d).kind {
                DeclKind::Enum { variants, .. } => {
                    if let Some(v) = variants.iter().find(|v| v.name.name == member) {
                        let mut out = String::new();
                        let _ = writeln!(out, "# variant {}.{}.{}", m.name, it.name, v.name.name);
                        let _ = writeln!(out, "\n```vex\n{}\n```\n", plain_variant_sig(&self.set, v));
                        if let Some(doc) = v.doc.as_deref() {
                            out.push_str(&clean_doc_markdown(doc));
                            out.push('\n');
                        }
                        return Some(out);
                    }
                }
                DeclKind::Struct { fields, .. } | DeclKind::Attribute { fields, .. } => {
                    if let Some(f) = fields.iter().find(|f| f.name.name == member && (f.is_pub || self.set.options.private)) {
                        let mut out = String::new();
                        let _ = writeln!(out, "# field {}.{}.{}", m.name, it.name, f.name.name);
                        let vis = if f.is_pub { "pub " } else { "" };
                        let _ = writeln!(out, "\n```vex\n{vis}{} {}\n```\n", type_text(f.ty), f.name.name);
                        if let Some(doc) = f.doc.as_deref() {
                            out.push_str(&clean_doc_markdown(doc));
                            out.push('\n');
                        }
                        return Some(out);
                    }
                }
                DeclKind::Interface { methods, .. } => {
                    if let Some(rm) = methods.iter().find(|rm| rm.name.name == member) {
                        let params: Vec<String> = rm.params.iter().map(|p| collapse_ws(self.set.text(p.span))).collect();
                        let mut out = String::new();
                        let _ = writeln!(out, "# interface method {}.{}.{}", m.name, it.name, rm.name.name);
                        let _ = writeln!(out, "\n```vex\n{} {}({})\n```\n", type_text(rm.ret), rm.name.name, params.join(", "));
                        if let Some(doc) = rm.doc.as_deref() {
                            out.push_str(&clean_doc_markdown(doc));
                            out.push('\n');
                        }
                        return Some(out);
                    }
                }
                _ => {}
            }
        }
        None
    }

    fn write_signatures(&self, out: &mut String, it: &DocItem) {
        let mut groups: Vec<(String, Vec<DeclId>)> = Vec::new();
        for &d in &it.decls {
            let sig = plain_signature(&self.set, d, true);
            if let Some((_, decls)) = groups.iter_mut().find(|(s, _)| *s == sig) {
                decls.push(d);
            } else {
                groups.push((sig, vec![d]));
            }
        }
        let exhaustive = self.set.guards_exhaustive(&it.decls);
        out.push_str("```vex\n");
        for (sig, group_decls) in &groups {
            let show_guard = !(groups.len() == 1 && exhaustive);
            if show_guard && let Some(badge) = guard_badge(&self.set, group_decls, it.decls.len() > 1) {
                let _ = writeln!(out, "{badge}");
            }
            let _ = writeln!(out, "{sig}");
        }
        out.push_str("```\n\n");
    }

    fn write_docs(&self, out: &mut String, it: &DocItem) {
        let mut docs: Vec<(&str, Vec<DeclId>)> = Vec::new();
        for &d in &it.decls {
            if let Some(doc) = self.set.ast.decl(d).doc.as_deref()
                && !doc.trim().is_empty()
            {
                if let Some((_, decls)) = docs.iter_mut().find(|(text, _)| *text == doc) {
                    decls.push(d);
                } else {
                    docs.push((doc, vec![d]));
                }
            }
        }
        for (doc, decls) in &docs {
            if docs.len() > 1
                && let Some(badge) = guard_badge(&self.set, decls, true)
            {
                let _ = writeln!(out, "**{badge}:**\n");
            }
            out.push_str(&clean_doc_markdown(doc));
            out.push_str("\n\n");
        }
    }
}

struct SearchHit {
    score: u8,
    src_rank: u8,
    kind: &'static str,
    path: String,
    sig: String,
    summary: String,
}

fn module_pkg(dotted: &str) -> &str {
    dotted.split('.').next().unwrap_or(dotted)
}

fn normalize_kind_filter(k: &str) -> String {
    match k.to_ascii_lowercase().as_str() {
        "func" | "function" | "functions" => "fn".to_string(),
        "methods" => "method".to_string(),
        "structs" => "struct".to_string(),
        "enums" => "enum".to_string(),
        "variants" => "variant".to_string(),
        "interfaces" => "interface".to_string(),
        "modules" | "mod" => "module".to_string(),
        "globals" | "const" | "constant" => "global".to_string(),
        "attributes" | "attr" => "attribute".to_string(),
        "guides" => "guide".to_string(),
        "tutorials" => "tutorial".to_string(),
        other => other.to_string(),
    }
}

fn kind_matches(filter: Option<&str>, kind: &str) -> bool {
    match filter {
        None => true,
        Some(f) => f == kind || (f == "fn" && kind == "method"),
    }
}

/// Scores how well an entry matches `q_lower` / `terms` (lower is better; `None` = no match).
fn score_entry(q_lower: &str, terms: &[&str], name: &str, path: &str, sig: &str, summary: &str, body: &str) -> Option<u8> {
    let name_l = name.to_ascii_lowercase();
    let path_l = path.to_ascii_lowercase();
    if name_l == q_lower || path_l == q_lower {
        return Some(0);
    }
    if name_l.starts_with(q_lower) {
        return Some(1);
    }
    if terms.iter().all(|t| name_l.contains(t)) {
        return Some(2);
    }
    let sig_l = sig.to_ascii_lowercase();
    if terms.iter().all(|t| path_l.contains(t) || sig_l.contains(t)) {
        return Some(3);
    }
    let sum_l = summary.to_ascii_lowercase();
    if terms.iter().all(|t| path_l.contains(t) || sig_l.contains(t) || sum_l.contains(t)) {
        return Some(4);
    }
    if !body.is_empty() {
        let body_l = body.to_ascii_lowercase();
        if terms.iter().all(|t| path_l.contains(t) || sig_l.contains(t) || body_l.contains(t)) {
            return Some(5);
        }
    }
    None
}

fn first_decl_doc<'a>(set: &'a DocSet, decls: &[DeclId]) -> &'a str {
    decls.iter().find_map(|&d| set.ast.decl(d).doc.as_deref()).unwrap_or("")
}

fn format_generics(params: &[GenericParam]) -> String {
    if params.is_empty() {
        return String::new();
    }
    let parts: Vec<String> = params
        .iter()
        .map(|g| {
            let mut s = g.name.name.clone();
            if !g.bounds.is_empty() {
                let bs: Vec<String> = g.bounds.iter().map(|b| b.iter().map(|i| i.name.as_str()).collect::<Vec<_>>().join(".")).collect();
                let _ = write!(s, ": {}", bs.join(" + "));
            }
            s
        })
        .collect();
    format!("<{}>", parts.join(", "))
}

/// Plain-text declaration signature (counterpart to `html.rs::signature_inner`).
pub fn plain_signature(set: &DocSet, d: DeclId, include_init: bool) -> String {
    let decl = set.ast.decl(d);
    let type_text = |t| collapse_ws(set.text(set.ast.ty(t).span));
    let mut out = String::new();
    match &decl.kind {
        DeclKind::Func { owner, name, generics, params, ret, .. } => {
            let params: Vec<String> = params.iter().map(|p| collapse_ws(set.text(p.span))).collect();
            let full_name = match owner {
                Some(o) => format!("{}.{}", o.name, name.name),
                None => name.name.clone(),
            };
            let _ = write!(out, "{} {full_name}{}({})", type_text(*ret), format_generics(generics), params.join(", "));
        }
        DeclKind::Struct { name, generics, impls, .. } => {
            let _ = write!(out, "struct {}{}", name.name, format_generics(generics));
            if !impls.is_empty() {
                let list: Vec<String> = impls.iter().map(|p| p.iter().map(|i| i.name.as_str()).collect::<Vec<_>>().join(".")).collect();
                let _ = write!(out, " : {}", list.join(", "));
            }
        }
        DeclKind::Enum { name, generics, .. } => {
            let _ = write!(out, "enum {}{}", name.name, format_generics(generics));
        }
        DeclKind::Distinct { name, base } => {
            let _ = write!(out, "distinct {} {};", name.name, type_text(*base));
        }
        DeclKind::Interface { name, .. } => {
            let _ = write!(out, "interface {}", name.name);
        }
        DeclKind::Attribute { name, target, .. } => {
            let _ = write!(out, "attribute {}", name.name);
            match target {
                AttrTarget::Any => {}
                AttrTarget::Struct => out.push_str(" for struct"),
                AttrTarget::Fn(t) => {
                    let _ = write!(out, " for {}", type_text(*t));
                }
            }
        }
        DeclKind::Global { binding, init } => {
            let mut ty = type_text(binding.ty);
            if binding.mutable && !ty.starts_with("mut ") {
                ty = format!("mut {ty}");
            }
            let _ = write!(out, "{ty} {}", binding.name.name);
            if include_init && let Some(e) = init {
                let text = collapse_ws(set.text(set.ast.expr(*e).span));
                let shown = if text.chars().count() > 72 {
                    let cut: String = text.chars().take(71).collect();
                    format!("{cut}…")
                } else {
                    text
                };
                let _ = write!(out, " = {shown}");
            }
        }
        DeclKind::Context { .. } => out.push_str("context ctx"),
        _ => {}
    }
    out
}

fn plain_variant_sig(set: &DocSet, v: &crate::ast::EnumVariant) -> String {
    let type_text = |t| collapse_ws(set.text(set.ast.ty(t).span));
    let mut sig = v.name.name.clone();
    if !v.fields.is_empty() {
        let fs: Vec<String> = v.fields.iter().map(|f| format!("{} {};", type_text(f.ty), f.name.name)).collect();
        let _ = write!(sig, " {{ {} }}", fs.join(" "));
    }
    if let Some(e) = v.discr {
        let _ = write!(sig, " = {}", collapse_ws(set.text(set.ast.expr(e).span)));
    }
    sig
}

fn guard_badge(set: &DocSet, decls: &[DeclId], short: bool) -> Option<String> {
    let mut parts: Vec<String> = Vec::new();
    for &d in decls {
        let g = if short { set.short_guard_text(d) } else { set.guard_text(d) }?;
        if !parts.contains(&g) {
            parts.push(g);
        }
    }
    if parts.is_empty() {
        return None;
    }
    if parts.len() == 1 && parts[0] == "else" {
        return Some("@else".to_string());
    }
    Some(format!("@if({})", parts.join(" || ")))
}

/// Strips hidden `# ` doc-test setup lines from ```` ```vex ```` fences in Markdown.
fn clean_doc_markdown(md: &str) -> String {
    let mut out = String::with_capacity(md.len());
    let mut in_vex_fence = false;
    let mut fence_len = 0usize;
    for line in md.lines() {
        let trimmed = line.trim_start();
        if !in_vex_fence {
            if let Some(rest) = trimmed.strip_prefix("```") {
                let ticks = 3 + rest.bytes().take_while(|&b| b == b'`').count();
                let info = trimmed[ticks..].trim();
                let lang = info.split([' ', ',', '\t']).next().unwrap_or("");
                if lang.is_empty() || lang == "vex" {
                    in_vex_fence = true;
                    fence_len = ticks;
                }
            }
            out.push_str(line);
            out.push('\n');
        } else {
            let ticks = trimmed.bytes().take_while(|&b| b == b'`').count();
            if ticks >= fence_len && trimmed[ticks..].trim().is_empty() {
                in_vex_fence = false;
                out.push_str(line);
                out.push('\n');
            } else if !markdown::is_hidden(line) {
                out.push_str(line);
                out.push('\n');
            }
        }
    }
    out.trim_end().to_string()
}

/// Extracts `(slug, title)` for `##` and `###` headings outside fenced code blocks.
fn markdown_headings(md: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let mut in_fence = false;
    for line in md.lines() {
        let trimmed = line.trim_start();
        if trimmed.starts_with("```") {
            in_fence = !in_fence;
            continue;
        }
        if in_fence {
            continue;
        }
        if let Some(rest) = trimmed.strip_prefix("## ").or_else(|| trimmed.strip_prefix("### ")) {
            let title = rest.trim().trim_end_matches('#').trim();
            if !title.is_empty() {
                out.push((spec::heading_slug(title), title.to_string()));
            }
        }
    }
    out
}

/// Extracts a single section by heading slug from Markdown (`##` / `###` up to next heading of equal or higher level).
fn extract_markdown_section(md: &str, section_slug: &str) -> Option<String> {
    let mut in_fence = false;
    let mut capturing: Option<usize> = None;
    let mut out = String::new();
    for line in md.lines() {
        let trimmed = line.trim_start();
        if trimmed.starts_with("```") {
            in_fence = !in_fence;
            if capturing.is_some() {
                out.push_str(line);
                out.push('\n');
            }
            continue;
        }
        if !in_fence && trimmed.starts_with('#') {
            let level = trimmed.bytes().take_while(|&b| b == b'#').count();
            if trimmed.as_bytes().get(level) == Some(&b' ') {
                let heading = trimmed[level + 1..].trim().trim_end_matches('#').trim();
                if let Some(cap_level) = capturing {
                    if level <= cap_level {
                        break;
                    }
                } else if spec::heading_slug(heading) == section_slug {
                    capturing = Some(level);
                }
            }
        }
        if capturing.is_some() {
            out.push_str(line);
            out.push('\n');
        }
    }
    capturing.map(|_| clean_doc_markdown(&out))
}

fn show_spec(rest: &str) -> Result<String, String> {
    let (slug, section) = match rest.split_once('/') {
        Some((s, sec)) => (s, Some(sec)),
        None => (rest, None),
    };
    let Some(ch) = spec::CHAPTERS.iter().find(|c| c.slug == slug) else {
        let slugs: Vec<&str> = spec::CHAPTERS.iter().map(|c| c.slug).collect();
        return Err(format!("unknown spec chapter `{slug}` (available: {})", slugs.join(", ")));
    };
    if let Some(sec) = section {
        extract_markdown_section(ch.markdown, sec)
            .ok_or_else(|| format!("section `{sec}` not found in `spec:{slug}`"))
    } else {
        Ok(format!("{}\n", clean_doc_markdown(ch.markdown)))
    }
}

fn show_tutorial(rest: &str) -> Result<String, String> {
    let (slug, section) = match rest.split_once('/') {
        Some((s, sec)) => (s, Some(sec)),
        None => (rest, None),
    };
    let Some(l) = tutorial::LESSONS.iter().find(|l| l.slug == slug) else {
        let slugs: Vec<&str> = tutorial::LESSONS.iter().map(|l| l.slug).collect();
        return Err(format!("unknown tutorial lesson `{slug}` (available: {})", slugs.join(", ")));
    };
    if let Some(sec) = section {
        extract_markdown_section(l.markdown, sec)
            .ok_or_else(|| format!("section `{sec}` not found in `tutorial:{slug}`"))
    } else {
        Ok(format!("{}\n", clean_doc_markdown(l.markdown)))
    }
}

fn show_guide(rest: &str) -> Result<String, String> {
    let parts: Vec<&str> = rest.splitn(3, '/').collect();
    let pkg = parts[0];
    let Some(g) = guides::GUIDES.iter().find(|g| g.slug == pkg) else {
        let slugs: Vec<&str> = guides::GUIDES.iter().map(|g| g.slug).collect();
        return Err(format!("unknown guide `{pkg}` (available: {})", slugs.join(", ")));
    };
    if parts.len() == 1 || parts[1].is_empty() {
        let mut out = format!("# {} (`guide:{}`)\n\n{}\n\nLessons:\n", g.title, g.slug, g.summary);
        for l in g.lessons {
            let _ = writeln!(out, "- `guide:{}/{}` — {}", g.slug, l.slug, l.title());
        }
        return Ok(out);
    }
    let lesson_slug = parts[1];
    let Some(l) = g.lessons.iter().find(|l| l.slug == lesson_slug) else {
        let slugs: Vec<&str> = g.lessons.iter().map(|l| l.slug).collect();
        return Err(format!("unknown lesson `{lesson_slug}` in guide `{pkg}` (available: {})", slugs.join(", ")));
    };
    if let Some(&sec) = parts.get(2)
        && !sec.is_empty()
    {
        extract_markdown_section(l.markdown, sec)
            .ok_or_else(|| format!("section `{sec}` not found in `guide:{pkg}/{lesson_slug}`"))
    } else {
        Ok(format!("{}\n", clean_doc_markdown(l.markdown)))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sample_corpus() -> QueryCorpus {
        let src = r#"
/// Geometry utilities.
module demo.geom;

/// A 2D point in space.
pub struct Point {
    /// Horizontal coordinate.
    pub f32 x;
    /// Vertical coordinate.
    pub f32 y;
    int secret;
}

/// Computes the Euclidean distance from the origin.
///
/// ```vex
/// # import demo.geom.*;
/// Point p = Point { x: 3.0, y: 4.0 };
/// f32 d = p.length();
/// ```
pub f32 length(Point self) { return 0.0; }

/// Cardinal directions.
pub enum Dir {
    /// Facing north.
    North,
    /// Facing south.
    South,
}

/// Adds two integers.
pub int add(int a, int b) { return a + b; }
"#;
        let files = vec![(PathBuf::from("demo/src/geom.vx"), "src/geom.vx".to_string())];
        let set = DocSet::load(&files, &|_| Some(src.to_string()), DocOptions { title: "demo".into(), ..Default::default() });
        QueryCorpus::from_set(set, vec![PackageEntry { name: "demo".into(), source: PkgSource::Project }])
    }

    #[test]
    fn list_overview_and_scopes() {
        let c = sample_corpus();
        let top = c.list(None).unwrap();
        assert!(top.contains("demo"));
        assert!(top.contains("spec"));
        assert!(top.contains("guides"));
        assert!(top.contains("tutorial"));

        let mods = c.list(Some("demo")).unwrap();
        assert!(mods.contains("demo.geom — Geometry utilities."));

        let spec_list = c.list(Some("spec")).unwrap();
        assert!(spec_list.contains("spec:generics"));
        assert!(c.list(Some("guides")).unwrap().contains("guide:gpu/"));
        assert!(c.list(Some("tutorial")).unwrap().contains("tutorial:getting-started"));
        assert!(c.list(Some("nonexistent_pkg")).is_err());
    }

    #[test]
    fn search_items_methods_variants_and_spec() {
        let c = sample_corpus();
        let res = c.search(&SearchOptions { query: "Point.length".into(), ..Default::default() }).unwrap();
        assert!(res.contains("[method] demo.geom.Point.length"), "got:\n{res}");

        let res = c.search(&SearchOptions { query: "North".into(), kind: Some("variant".into()), ..Default::default() }).unwrap();
        assert!(res.contains("[variant] demo.geom.Dir.North"), "got:\n{res}");

        let res = c.search(&SearchOptions { query: "generics".into(), pkg: Some("spec".into()), ..Default::default() }).unwrap();
        assert!(res.contains("[spec] spec:generics"), "got:\n{res}");
    }

    #[test]
    fn show_module_item_member_and_embedded() {
        let c = sample_corpus();
        let m = c.show("demo.geom").unwrap();
        assert!(m.contains("# module demo.geom"));
        assert!(m.contains("Geometry utilities."));
        assert!(m.contains("Methods: length"));

        let item = c.show("demo.geom.Point").unwrap();
        assert!(item.contains("# struct demo.geom.Point"));
        assert!(item.contains("pub f32 x"));
        assert!(!item.contains("secret"));

        // Hidden `# ` line is stripped from Vex fences in rendered docs.
        let method = c.show("demo.geom.Point.length").unwrap();
        assert!(method.contains("# method demo.geom.Point.length"));
        assert!(method.contains("Point p = Point { x: 3.0, y: 4.0 };"));
        assert!(!method.contains("# import demo.geom.*;"));

        // Unqualified fallback resolves unique item/method.
        assert!(c.show("Point.length").unwrap().contains("# method demo.geom.Point.length"));

        // Embedded spec chapter & section.
        let sp = c.show("spec:tooling").unwrap();
        assert!(sp.contains("# Tooling"));
        let sec = c.show("spec:tooling/documentation").unwrap();
        assert!(sec.contains("## Documentation"));
    }
}
