//! Renders a [`DocSet`] into one self-contained HTML page: Pico CSS, the Inter / JetBrains Mono fonts
//! (base64), `docs.css` and `docs.js` are inlined, so the file works offline from `file://`.
//! Layout: module tree | module page | on-page outline; source files live in `<template>`s and are
//! shown on demand (`#src:<file>:<line>`).

use super::guides::{self, guide_anchor};
use super::highlight::{self, escape};
use super::markdown;
use super::spec::{self, spec_anchor};
use super::tutorial::{self, tutorial_anchor};
use super::{DocItem, DocSet, ItemKind, collapse_ws, item_anchor, module_anchor, source_anchor};
use crate::ast::{DeclId, DeclKind, GenericParam, Ident};
use serde_json::json;
use std::collections::BTreeMap;
use std::fmt::Write;

const PICO_CSS: &str = include_str!("assets/pico.min.css");
const DOCS_CSS: &str = include_str!("assets/docs.css");
const DOCS_JS: &str = include_str!("assets/docs.js");
const INTER: &[u8] = include_bytes!("assets/inter.woff2");
const MONO: &[u8] = include_bytes!("assets/jetbrains-mono.woff2");

/// Signatures longer than this put one parameter per line.
const WRAP_AT: usize = 88;

/// The complete HTML page for `set`.
pub fn render(set: &DocSet) -> String {
    let mut r = Renderer { set, search: Vec::new() };
    let mut pages = String::new();
    pages.push_str(&r.home());
    for i in 0..tutorial::LESSONS.len() {
        pages.push_str(&r.tutorial_page(i));
    }
    for guide in guides::GUIDES {
        for i in 0..guide.lessons.len() {
            pages.push_str(&r.guide_page(guide, i));
        }
    }
    for ch in spec::CHAPTERS {
        pages.push_str(&r.spec_page(ch));
    }
    for mi in 0..set.modules.len() {
        pages.push_str(&r.module_page(mi));
    }
    let title = &set.options.title;
    let version = set.options.version.as_deref().map(|v| format!("<span class=\"ver\">{}</span>", escape(v))).unwrap_or_default();
    let mut templates = String::new();
    let mut used_files: Vec<u32> = set.modules.iter().map(|m| m.file.0).collect();
    used_files.sort();
    used_files.dedup();
    for f in used_files {
        let file = set.sources.get(crate::span::FileId(f));
        let segs = highlight::segments(&file.text, &|_| None);
        let _ = writeln!(templates, "<template data-file=\"{}\">{}</template>", escape(&set.file_paths[f as usize]), highlight::to_html_lines(&segs));
    }
    let search = serde_json::to_string(&r.search).unwrap_or_else(|_| "[]".into()).replace("</", "<\\/");
    format!(
        r##"<!doctype html>
<html lang="en">
<head>
<meta charset="utf-8">
<meta name="viewport" content="width=device-width, initial-scale=1">
<meta name="generator" content="vex doc {gen}">
<title>{t} · Vex docs</title>
<style>
@font-face {{ font-family: "Inter Variable"; font-style: normal; font-weight: 100 900; font-display: swap; src: url(data:font/woff2;base64,{inter}) format("woff2"); }}
@font-face {{ font-family: "JetBrains Mono Variable"; font-style: normal; font-weight: 100 800; font-display: swap; src: url(data:font/woff2;base64,{mono}) format("woff2"); }}
</style>
<style>{pico}</style>
<style>{css}</style>
</head>
<body>
<header class="topbar">
  <button class="icon-btn menu-btn" id="menu-btn" aria-label="Show modules" aria-controls="sidebar" aria-expanded="false"><svg viewBox="0 0 24 24" width="20" height="20" aria-hidden="true"><path d="M4 7h16M4 12h16M4 17h16" stroke="currentColor" stroke-width="1.7" stroke-linecap="round"/></svg></button>
  <a class="brand" href="#"><span class="brand-name">{t}</span>{version}</a>
  <div class="search">
    <input type="search" id="q" placeholder="Search {t}" autocomplete="off" spellcheck="false" aria-label="Search" aria-controls="results">
    <kbd class="search-key">/</kbd>
    <ul id="results" role="listbox" hidden></ul>
  </div>
  <button class="icon-btn" id="theme-btn" aria-label="Toggle dark mode"><svg viewBox="0 0 24 24" width="18" height="18" aria-hidden="true"><path d="M20 14.5A8 8 0 0 1 9.5 4a8 8 0 1 0 10.5 10.5Z" fill="none" stroke="currentColor" stroke-width="1.7" stroke-linejoin="round"/></svg></button>
</header>
<div class="layout">
<div class="sidebar" id="sidebar" role="navigation" aria-label="Modules">
{links_nav}<p class="nav-label">Modules</p>
{tree}
<p class="nav-label">Language</p>
{spec_tree}
</div>
<div class="sidebar-resizer" id="sidebar-resizer" role="separator" aria-orientation="vertical" aria-label="Resize sidebar" aria-valuemin="180" aria-valuemax="640" aria-valuenow="248" tabindex="0"></div>
<main id="main">
{pages}
<section class="page source-page" id="source" data-page hidden>
  <header class="page-head"><p class="eyebrow">Source</p><h1 id="src-title"></h1></header>
  <pre class="source"><code id="src-code"></code></pre>
</section>
</main>
<aside class="toc" id="toc" aria-label="On this page"><p class="nav-label">On this page</p><ul></ul></aside>
</div>
{templates}<script type="application/json" id="search-data">{search}</script>
<script>{js}</script>
</body>
</html>
"##,
        gen = crate::version::VERSION,
        t = escape(title),
        inter = base64(INTER),
        mono = base64(MONO),
        pico = PICO_CSS,
        css = DOCS_CSS,
        links_nav = r.links_nav(),
        tree = r.tree(),
        spec_tree = spec_tree(),
        js = DOCS_JS,
    )
}

struct Renderer<'a> {
    set: &'a DocSet,
    /// Search index rows: `[name, kind, module, anchor, summary]`.
    search: Vec<serde_json::Value>,
}

impl Renderer<'_> {
    /// Highlighted code written in module `mi`; capitalized and qualified names link to their docs.
    fn code(&self, mi: usize, text: &str) -> String {
        let link = |path: &[&str]| -> Option<String> {
            let typeish = path.len() > 1 || path[0].starts_with(|c: char| c.is_ascii_uppercase());
            if typeish { self.set.resolve(mi, path) } else { None }
        };
        highlight::to_html(&highlight::segments(text, &link))
    }

    fn markdown(&self, mi: usize, md: &str) -> String {
        markdown::render(md, &|path| self.set.resolve(mi, path))
    }

    fn src_link(&self, span: crate::span::Span) -> String {
        let file = &self.set.file_paths[span.file_id.0 as usize];
        let line = self.set.line(span);
        format!("<a class=\"src-link\" href=\"#{}\" title=\"{}:{line}\">source</a>", escape(&source_anchor(file, line)), escape(file))
    }

    /// The sidebar module tree, nested by dotted name.
    /// Sidebar block for `DocOptions::links` (empty when there are none).
    fn links_nav(&self) -> String {
        if self.set.options.links.is_empty() {
            return String::new();
        }
        let mut out = String::from("<p class=\"nav-label\">Related</p><div class=\"tree\"><ul>");
        for l in &self.set.options.links {
            let _ = write!(out, "<li class=\"leaf\"><a class=\"chapter\" href=\"{}\" title=\"{}\">{} &#8599;</a></li>", escape(&l.href), escape(&l.summary), escape(&l.title));
        }
        out.push_str("</ul></div>");
        out
    }

    fn tree(&self) -> String {
        #[derive(Default)]
        struct Node {
            module: Option<String>,
            children: BTreeMap<String, Node>,
        }
        let mut root = Node::default();
        for m in &self.set.modules {
            let mut node = &mut root;
            for seg in m.name.split('.') {
                node = node.children.entry(seg.to_string()).or_default();
            }
            node.module = Some(m.name.clone());
        }
        // When documenting `std` alongside bundled packages, group non-`std` roots under one
        // collapsible `packages` entry so the sidebar stays compact by default.
        if root.children.contains_key("std") && root.children.len() > 1 {
            let std_node = root.children.remove("std").unwrap();
            let pkgs_node = Node { module: None, children: root.children };
            root.children = BTreeMap::new();
            root.children.insert("std".to_string(), std_node);
            root.children.insert("packages".to_string(), pkgs_node);
        }
        // Nodes with children are `<details>`: collapsed by default (the script opens the ancestors
        // of the current module when navigated to).
        fn walk(node: &Node, depth: usize, out: &mut String) {
            out.push_str("<ul>");
            let mut entries: Vec<(&String, &Node)> = node.children.iter().collect();
            if depth == 0 {
                entries.sort_by(|(a, _), (b, _)| (b.as_str() == "std").cmp(&(a.as_str() == "std")).then_with(|| a.cmp(b)));
            }
            for (seg, child) in entries {
                let label = match &child.module {
                    Some(m) => format!("<a href=\"#{}\" data-m=\"{}\" title=\"{}\">{}</a>", escape(&module_anchor(m)), escape(m), escape(m), escape(seg)),
                    None => format!("<span class=\"tree-label\">{}</span>", escape(seg)),
                };
                if child.children.is_empty() {
                    let _ = write!(out, "<li class=\"leaf\">{label}</li>");
                } else {
                    let _ = write!(out, "<li><details><summary><span class=\"caret\" aria-hidden=\"true\"></span>{label}</summary>");
                    walk(child, depth + 1, out);
                    out.push_str("</details></li>");
                }
            }
            out.push_str("</ul>");
        }
        let mut out = String::from("<div class=\"tree\">");
        walk(&root, 0, &mut out);
        out.push_str("</div>");
        out
    }

    fn home(&mut self) -> String {
        let set = self.set;
        let title = &set.options.title;
        let mut out = String::new();
        let _ = write!(out, "<section class=\"page home\" id=\"home\" data-page data-title=\"\">\n<header class=\"page-head\"><p class=\"eyebrow\">Package</p><h1>{}</h1>", escape(title));
        if let Some(v) = &set.options.version {
            let _ = write!(out, "<p class=\"meta\">version {}</p>", escape(v));
        }
        out.push_str("</header>\n");
        // The package root module's doc (`std` for the standard library) introduces the package.
        if let Some(mi) = set.modules.iter().position(|m| &m.name == title)
            && let Some(doc) = &set.ast.module(set.modules[mi].id).doc
        {
            let _ = writeln!(out, "<div class=\"doc lead\">{}</div>", self.markdown(mi, doc));
        }
        if !set.options.links.is_empty() {
            out.push_str("<section class=\"group\"><h2 class=\"group-title\" id=\"home/related\">Related</h2>\n<table class=\"index\"><tbody>\n");
            for l in &set.options.links {
                let _ = writeln!(out, "<tr><td><a href=\"{}\">{} &#8599;</a></td><td>{}</td></tr>", escape(&l.href), escape(&l.title), escape(&l.summary));
            }
            out.push_str("</tbody></table></section>\n");
        }
        out.push_str("<section class=\"group\"><h2 class=\"group-title\" id=\"home/modules\">Modules</h2>\n<table class=\"index\"><tbody>\n");
        for m in &set.modules {
            let summary = set.ast.module(m.id).doc.as_deref().map(markdown::summary).unwrap_or_default();
            let _ = writeln!(
                out,
                "<tr><td><a href=\"#{}\"><code>{}</code></a></td><td>{}</td></tr>",
                escape(&module_anchor(&m.name)),
                escape(&m.name),
                escape(&summary)
            );
        }
        out.push_str("</tbody></table></section>\n");
        out.push_str("<section class=\"group\"><h2 class=\"group-title\" id=\"home/tutorial\">Tutorial</h2>\n<table class=\"index\"><tbody>\n");
        for (i, lesson) in tutorial::LESSONS.iter().enumerate() {
            let _ = writeln!(
                out,
                "<tr><td><a href=\"#{}\">{}. {}</a></td><td>{}</td></tr>",
                escape(&tutorial_anchor(lesson.slug)),
                i + 1,
                escape(lesson.title()),
                escape(&markdown::summary(lesson.markdown))
            );
        }
        out.push_str("</tbody></table></section>\n");
        for guide in guides::GUIDES {
            let _ = writeln!(
                out,
                "<section class=\"group\"><h2 class=\"group-title\" id=\"home/guide-{}\">Guide: {}</h2>\n<table class=\"index\"><tbody>",
                escape(guide.slug),
                escape(guide.title),
            );
            for (i, lesson) in guide.lessons.iter().enumerate() {
                let _ = writeln!(
                    out,
                    "<tr><td><a href=\"#{}\">{}. {}</a></td><td>{}</td></tr>",
                    escape(&guide_anchor(guide.slug, lesson.slug)),
                    i + 1,
                    escape(lesson.title()),
                    escape(&markdown::summary(lesson.markdown))
                );
            }
            out.push_str("</tbody></table></section>\n");
        }
        out.push_str("<section class=\"group\"><h2 class=\"group-title\" id=\"home/language\">Language reference</h2>\n<table class=\"index\"><tbody>\n");
        for ch in spec::CHAPTERS {
            let _ = writeln!(
                out,
                "<tr><td><a href=\"#{}\">{}</a></td><td>{}</td></tr>",
                escape(&spec_anchor(ch.slug)),
                escape(ch.title()),
                escape(&markdown::summary(ch.markdown))
            );
        }
        let _ = write!(out, "</tbody></table></section>\n<p class=\"generated\">Generated by <code>vex doc</code> {}.</p>\n</section>\n", escape(crate::version::VERSION));
        out
    }

    /// A lesson of the guided tutorial, with Previous / Next navigation at the bottom.
    fn tutorial_page(&mut self, index: usize) -> String {
        let lesson = &tutorial::LESSONS[index];
        let anchor = tutorial_anchor(lesson.slug);
        let (body, headings) = markdown::render_page(lesson.markdown, &|_| None, &anchor);
        self.search.push(json!([lesson.title(), "tutorial", "", anchor, markdown::summary(lesson.markdown)]));
        for (_, a, text) in &headings {
            self.search.push(json!([text, "tutorial", lesson.title(), a, ""]));
        }
        let mut nav = String::new();
        if index > 0 || index + 1 < tutorial::LESSONS.len() {
            nav.push_str("\n<nav class=\"lesson-nav\" aria-label=\"Lesson navigation\">");
            if let Some(prev) = index.checked_sub(1).map(|i| &tutorial::LESSONS[i]) {
                let _ = write!(
                    nav,
                    "<a class=\"prev\" href=\"#{}\"><span class=\"ln-dir\">← Previous</span><span class=\"ln-title\">{}</span></a>",
                    escape(&tutorial_anchor(prev.slug)),
                    escape(prev.title())
                );
            }
            if let Some(next) = tutorial::LESSONS.get(index + 1) {
                let _ = write!(
                    nav,
                    "<a class=\"next\" href=\"#{}\"><span class=\"ln-dir\">Next →</span><span class=\"ln-title\">{}</span></a>",
                    escape(&tutorial_anchor(next.slug)),
                    escape(next.title())
                );
            }
            nav.push_str("</nav>");
        }
        format!(
            "<section class=\"page tutorial\" id=\"{a}\" data-page data-module=\"{a}\" data-title=\"{t}\" hidden>\n<header class=\"page-head\"><p class=\"eyebrow\">Tutorial · Lesson {n} of {total}</p><h1>{t}</h1></header>\n<div class=\"doc prose\">{body}</div>{nav}\n</section>\n",
            a = escape(&anchor),
            t = escape(lesson.title()),
            n = index + 1,
            total = tutorial::LESSONS.len(),
        )
    }

    /// A lesson of a package guide (e.g. GPU & 3D Graphics), with Previous / Next navigation.
    fn guide_page(&mut self, guide: &guides::Guide, index: usize) -> String {
        let lesson = &guide.lessons[index];
        let anchor = guide_anchor(guide.slug, lesson.slug);
        let (body, headings) = markdown::render_page(lesson.markdown, &|_| None, &anchor);
        self.search.push(json!([lesson.title(), "guide", guide.title, anchor, markdown::summary(lesson.markdown)]));
        for (_, a, text) in &headings {
            self.search.push(json!([text, "guide", lesson.title(), a, ""]));
        }
        let mut nav = String::new();
        if index > 0 || index + 1 < guide.lessons.len() {
            nav.push_str("\n<nav class=\"lesson-nav\" aria-label=\"Guide navigation\">");
            if let Some(prev) = index.checked_sub(1).map(|i| &guide.lessons[i]) {
                let _ = write!(
                    nav,
                    "<a class=\"prev\" href=\"#{}\"><span class=\"ln-dir\">← Previous</span><span class=\"ln-title\">{}</span></a>",
                    escape(&guide_anchor(guide.slug, prev.slug)),
                    escape(prev.title())
                );
            }
            if let Some(next) = guide.lessons.get(index + 1) {
                let _ = write!(
                    nav,
                    "<a class=\"next\" href=\"#{}\"><span class=\"ln-dir\">Next →</span><span class=\"ln-title\">{}</span></a>",
                    escape(&guide_anchor(guide.slug, next.slug)),
                    escape(next.title())
                );
            }
            nav.push_str("</nav>");
        }
        format!(
            "<section class=\"page guide\" id=\"{a}\" data-page data-module=\"{a}\" data-title=\"{t}\" hidden>\n<header class=\"page-head\"><p class=\"eyebrow\">{g} Guide · Lesson {n} of {total}</p><h1>{t}</h1></header>\n<div class=\"doc prose\">{body}</div>{nav}\n</section>\n",
            a = escape(&anchor),
            g = escape(guide.title),
            t = escape(lesson.title()),
            n = index + 1,
            total = guide.lessons.len(),
        )
    }

    /// A chapter of the language reference. Names in it are not linked to the package's items (its
    /// examples declare their own), only explicit `spec:` links are.
    fn spec_page(&mut self, ch: &spec::Chapter) -> String {
        let anchor = spec_anchor(ch.slug);
        let (body, headings) = markdown::render_page(ch.markdown, &|_| None, &anchor);
        self.search.push(json!([ch.title(), "spec", "", anchor, markdown::summary(ch.markdown)]));
        for (_, a, text) in &headings {
            self.search.push(json!([text, "spec", ch.title(), a, ""]));
        }
        format!(
            "<section class=\"page spec\" id=\"{a}\" data-page data-module=\"{a}\" data-title=\"{t}\" hidden>\n<header class=\"page-head\"><p class=\"eyebrow\">Language reference</p><h1>{t}</h1></header>\n<div class=\"doc prose\">{body}</div>\n</section>\n",
            a = escape(&anchor),
            t = escape(ch.title()),
        )
    }

    fn module_page(&mut self, mi: usize) -> String {
        let set = self.set;
        let m = &set.modules[mi];
        let module = set.ast.module(m.id);
        let doc = module.doc.as_deref().unwrap_or("");
        self.search.push(json!([m.name, "module", "", module_anchor(&m.name), markdown::summary(doc)]));
        let mut out = String::new();
        let _ = writeln!(out, "<section class=\"page module\" id=\"{}\" data-page data-module=\"{}\" data-title=\"{}\" hidden>", escape(&module_anchor(&m.name)), escape(&m.name), escape(&m.name));
        let kind = module.kind.as_ref().map(|k| format!("{} module", k.name)).unwrap_or_else(|| "Module".to_string());
        let (ns, last) = match m.name.rsplit_once('.') {
            Some((ns, last)) => (format!("{ns}."), last),
            None => (String::new(), m.name.as_str()),
        };
        let _ = write!(out, "<header class=\"page-head\"><p class=\"eyebrow\">{}</p><h1><span class=\"ns\">{}</span>{}</h1><p class=\"meta\">", escape(&kind), escape(&ns), escape(last));
        let file = &set.file_paths[m.file.0 as usize];
        let _ = write!(out, "<a class=\"src-link\" href=\"#{}\">{}</a>", escape(&source_anchor(file, 1)), escape(file));
        if let Some(g) = set.module_guard_text(m.id) {
            let _ = write!(out, "<span class=\"cfg\" title=\"module guard: only built when the condition holds\">@if({})</span>", escape(&g));
        }
        out.push_str("</p></header>\n");
        if !doc.is_empty() {
            let _ = writeln!(out, "<div class=\"doc\">{}</div>", self.markdown(mi, doc));
        }
        // Direct submodules.
        let prefix = format!("{}.", m.name);
        let subs: Vec<&super::DocModule> = set.modules.iter().filter(|s| s.name.strip_prefix(&prefix).is_some_and(|r| !r.contains('.'))).collect();
        if !subs.is_empty() {
            out.push_str("<section class=\"group\"><h2 class=\"group-title\" id=\"");
            out.push_str(&escape(&format!("{}/modules", module_anchor(&m.name))));
            out.push_str("\">Modules</h2><table class=\"index\"><tbody>\n");
            for s in subs {
                let summary = set.ast.module(s.id).doc.as_deref().map(markdown::summary).unwrap_or_default();
                let _ = writeln!(out, "<tr><td><a href=\"#{}\"><code>{}</code></a></td><td>{}</td></tr>", escape(&module_anchor(&s.name)), escape(&s.name[prefix.len()..]), escape(&summary));
            }
            out.push_str("</tbody></table></section>\n");
        }
        let kinds = [ItemKind::Struct, ItemKind::Enum, ItemKind::Interface, ItemKind::Attribute, ItemKind::Function, ItemKind::Constant, ItemKind::Context];
        for kind in kinds {
            let items: Vec<&DocItem> = m.items.iter().filter(|it| it.kind == kind).collect();
            if items.is_empty() {
                continue;
            }
            let _ = writeln!(out, "<section class=\"group\"><h2 class=\"group-title\" id=\"{}\">{}</h2>", escape(&format!("{}/{}", module_anchor(&m.name), kind.label())), kind.heading());
            for it in items {
                out.push_str(&self.item(mi, it, None));
            }
            out.push_str("</section>\n");
        }
        if m.items.is_empty() && doc.is_empty() {
            out.push_str("<p class=\"empty\">This module has no documented public items.</p>\n");
        }
        out.push_str("</section>\n");
        out
    }

    /// One item (or a method, when `owner` is its type's name) with all its `@if` variants.
    fn item(&mut self, mi: usize, it: &DocItem, owner: Option<&str>) -> String {
        let set = self.set;
        let mname = &set.modules[mi].name;
        let path = match owner {
            Some(o) => format!("{o}.{}", it.name),
            None => it.name.clone(),
        };
        let anchor = item_anchor(mname, &path);
        let first_doc = it.decls.iter().find_map(|&d| set.ast.decl(d).doc.as_deref()).unwrap_or("");
        let kind = if owner.is_some() { "method" } else { it.kind.label() };
        self.search.push(json!([path, kind, mname, anchor, markdown::summary(first_doc)]));
        let mut out = String::new();
        let class = if owner.is_some() { "item method" } else { "item" };
        let _ = writeln!(out, "<article class=\"{class}\" id=\"{}\" data-name=\"{}\">", escape(&anchor), escape(&it.name));
        let omit_global_init = it.decls.len() > 1
            && it.decls.iter().all(|&d| matches!(set.ast.decl(d).kind, DeclKind::Global { .. }))
            && {
                let first_base = self.signature_inner(mi, it.decls[0], false);
                let first_full = self.signature_inner(mi, it.decls[0], true);
                it.decls[1..].iter().all(|&d| self.signature_inner(mi, d, false) == first_base)
                    && it.decls[1..].iter().any(|&d| self.signature_inner(mi, d, true) != first_full)
            };
        let mut groups: Vec<(String, Vec<DeclId>)> = Vec::new();
        for &d in &it.decls {
            let sig = self.signature_inner(mi, d, !omit_global_init);
            if let Some((_, decls)) = groups.iter_mut().find(|(s, _)| *s == sig) {
                decls.push(d);
            } else {
                groups.push((sig, vec![d]));
            }
        }
        let exhaustive = set.guards_exhaustive(&it.decls);
        for (sig, group_decls) in &groups {
            out.push_str("<div class=\"item-head\">");
            let show_guard = !(groups.len() == 1 && exhaustive);
            if show_guard && let Some(badge) = self.guard_badge(group_decls, it.decls.len() > 1) {
                let _ = write!(out, "<span class=\"cfg\" title=\"only built when the condition holds\">{}</span>", escape(&badge));
            }
            if set.options.private && group_decls.iter().all(|&d| !set.ast.decl(d).is_pub) {
                out.push_str("<span class=\"badge\">private</span>");
            }
            let _ = writeln!(out, "<div class=\"sig-wrap\"><pre class=\"sig\"><code>{sig}</code></pre>{}</div></div>", self.src_link(set.decl_span(group_decls[0])));
        }
        let mut docs: Vec<(&str, Vec<DeclId>)> = Vec::new();
        for &d in &it.decls {
            if let Some(doc) = set.ast.decl(d).doc.as_deref() {
                if let Some((_, decls)) = docs.iter_mut().find(|(text, _)| *text == doc) {
                    decls.push(d);
                } else {
                    docs.push((doc, vec![d]));
                }
            }
        }
        if docs.len() == 1 {
            let _ = writeln!(out, "<div class=\"doc\">{}</div>", self.markdown(mi, docs[0].0));
        } else {
            for (doc, doc_decls) in docs {
                if let Some(badge) = self.guard_badge(&doc_decls, true) {
                    let _ = writeln!(
                        out,
                        "<div class=\"doc variant-doc\"><p class=\"variant-cfg\"><span class=\"cfg\" title=\"only built when the condition holds\">{}</span></p>{}</div>",
                        escape(&badge),
                        self.markdown(mi, doc)
                    );
                } else {
                    let _ = writeln!(out, "<div class=\"doc\">{}</div>", self.markdown(mi, doc));
                }
            }
        }
        if let Some(lines) = set.summaries.get(&format!("{mname}:{path}")) {
            let mut md = String::from("**Pointer parameters** (inferred, see [pointer lifetimes](spec:safety-checks/pointer-lifetimes)):\n\n");
            for l in lines {
                md.push_str(&format!("- {l}\n"));
            }
            let _ = writeln!(out, "<div class=\"doc escapes\">{}</div>", self.markdown(mi, &md));
        }
        out.push_str(&self.members(mi, it, &path));
        if !it.methods.is_empty() {
            out.push_str("<div class=\"methods\"><h3 class=\"sub-title\">Methods</h3>\n");
            for method in &it.methods {
                out.push_str(&self.item(mi, method, Some(&it.name)));
            }
            out.push_str("</div>\n");
        }
        out.push_str("</article>\n");
        out
    }

    fn generics(&self, generics: &[GenericParam]) -> String {
        if generics.is_empty() {
            return String::new();
        }
        let parts: Vec<String> = generics
            .iter()
            .map(|g| {
                let mut s = format!("<span class=\"t\">{}</span>", escape(&g.name.name));
                if !g.bounds.is_empty() {
                    let bounds: Vec<String> = g.bounds.iter().map(|b| escape(&path_text(b))).collect();
                    let _ = write!(s, ": {}", bounds.join(" + "));
                }
                s
            })
            .collect();
        format!("&lt;{}&gt;", parts.join(", "))
    }

    /// `ret name<T>(params)`, wrapping one parameter per line when long.
    fn func_like(&self, mi: usize, ret: &str, name: &str, generics: &str, params: &[String]) -> String {
        let plain_len = ret.len() + name.len() + params.iter().map(|p| p.len() + 2).sum::<usize>() + 3;
        let params_html: Vec<String> = params.iter().map(|p| self.code(mi, p)).collect();
        let args = if plain_len > WRAP_AT && params.len() > 1 {
            format!("(\n    {}\n)", params_html.join(",\n    "))
        } else {
            format!("({})", params_html.join(", "))
        };
        format!("{} <span class=\"name\">{}</span>{generics}{args}", self.code(mi, ret), escape(name))
    }

    /// Formats the `@if(...)` / `@else` badge for a group of declarations (`None` if any is unguarded).
    fn guard_badge(&self, decls: &[DeclId], short: bool) -> Option<String> {
        let mut parts: Vec<String> = Vec::new();
        for &d in decls {
            let g = if short { self.set.short_guard_text(d) } else { self.set.guard_text(d) }?;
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

    fn signature_inner(&self, mi: usize, d: DeclId, include_init: bool) -> String {
        let set = self.set;
        let decl = set.ast.decl(d);
        let mut out = String::new();
        for a in &decl.attrs {
            let _ = writeln!(out, "{}", self.code(mi, &collapse_ws(set.text(a.span))));
        }
        let type_text = |t| collapse_ws(set.text(set.ast.ty(t).span));
        match &decl.kind {
            DeclKind::Func { owner, name, generics, params, ret, .. } => {
                let params: Vec<String> = params.iter().map(|p| collapse_ws(set.text(p.span))).collect();
                let full_name = match owner {
                    Some(o) => format!("{}.{}", o.name, name.name),
                    None => name.name.clone(),
                };
                out.push_str(&self.func_like(mi, &type_text(*ret), &full_name, &self.generics(generics), &params));
            }
            DeclKind::Struct { name, generics, impls, .. } => {
                let _ = write!(out, "<span class=\"k\">struct</span> <span class=\"name\">{}</span>{}", escape(&name.name), self.generics(generics));
                if !impls.is_empty() {
                    let list: Vec<String> = impls.iter().map(|p| self.code(mi, &path_text(p))).collect();
                    let _ = write!(out, " : {}", list.join(", "));
                }
            }
            DeclKind::Enum { name, generics, .. } => {
                let _ = write!(out, "<span class=\"k\">enum</span> <span class=\"name\">{}</span>{}", escape(&name.name), self.generics(generics));
            }
            DeclKind::Distinct { name, base } => {
                let _ = write!(out, "<span class=\"k\">distinct</span> <span class=\"name\">{}</span> {};", escape(&name.name), self.code(mi, &type_text(*base)));
            }
            DeclKind::Interface { name, .. } => {
                let _ = write!(out, "<span class=\"k\">interface</span> <span class=\"name\">{}</span>", escape(&name.name));
            }
            DeclKind::Attribute { name, target, .. } => {
                let _ = write!(out, "<span class=\"k\">attribute</span> <span class=\"name\">{}</span>", escape(&name.name));
                match target {
                    crate::ast::AttrTarget::Any => {}
                    crate::ast::AttrTarget::Struct => out.push_str(" <span class=\"k\">for struct</span>"),
                    crate::ast::AttrTarget::Fn(t) => {
                        let _ = write!(out, " <span class=\"k\">for</span> {}", self.code(mi, &type_text(*t)));
                    }
                }
            }
            DeclKind::Global { binding, init } => {
                let mut ty = type_text(binding.ty);
                if binding.mutable && !ty.starts_with("mut ") {
                    ty = format!("mut {ty}");
                }
                let _ = write!(out, "{} <span class=\"name\">{}</span>", self.code(mi, &ty), escape(&binding.name.name));
                if include_init && let Some(e) = init {
                    let _ = write!(out, " = {}", self.code(mi, &truncate(&collapse_ws(set.text(set.ast.expr(*e).span)), 72)));
                }
            }
            DeclKind::Context { .. } => out.push_str("<span class=\"k\">context</span> <span class=\"name\">ctx</span>"),
            _ => {}
        }
        out
    }

    /// Fields, variants, interface methods and context fields of an item.
    fn members(&mut self, mi: usize, it: &DocItem, path: &str) -> String {
        let set = self.set;
        let mname = set.modules[mi].name.clone();
        let mut rows: Vec<(String, String, Option<String>)> = Vec::new(); // (name, signature html, doc)
        let mut title = "Fields";
        let type_text = |t| collapse_ws(set.text(set.ast.ty(t).span));
        for &d in &it.decls {
            match &set.ast.decl(d).kind {
                DeclKind::Struct { fields, .. } | DeclKind::Attribute { fields, .. } => {
                    for f in fields.iter().filter(|f| set.visible(f.is_pub)) {
                        let mut sig = String::new();
                        for a in &f.attrs {
                            let _ = write!(sig, "{} ", self.code(mi, &collapse_ws(set.text(a.span))));
                        }
                        let _ = write!(sig, "{} <span class=\"name\">{}</span>", self.code(mi, &type_text(f.ty)), escape(&f.name.name));
                        rows.push((f.name.name.clone(), sig, f.doc.clone()));
                    }
                }
                DeclKind::Enum { variants, .. } => {
                    title = "Variants";
                    for v in variants {
                        let mut sig = format!("<span class=\"name\">{}</span>", escape(&v.name.name));
                        if !v.fields.is_empty() {
                            let fs: Vec<String> = v.fields.iter().map(|f| format!("{} {};", self.code(mi, &type_text(f.ty)), escape(&f.name.name))).collect();
                            let _ = write!(sig, " {{ {} }}", fs.join(" "));
                        }
                        if let Some(e) = v.discr {
                            let _ = write!(sig, " = {}", self.code(mi, &collapse_ws(set.text(set.ast.expr(e).span))));
                        }
                        rows.push((v.name.name.clone(), sig, v.doc.clone()));
                    }
                }
                DeclKind::Interface { methods, .. } => {
                    title = "Required methods";
                    for m in methods {
                        let mut params = vec![if m.mut_self { "mut self".to_string() } else { "self".to_string() }];
                        params.extend(m.params.iter().map(|p| collapse_ws(set.text(p.span))));
                        let sig = self.func_like(mi, &type_text(m.ret), &m.name.name, "", &params);
                        rows.push((m.name.name.clone(), sig, m.doc.clone()));
                    }
                }
                DeclKind::Context { fields, .. } => {
                    title = "Fields";
                    for f in fields {
                        let mut sig = format!("{} <span class=\"name\">{}</span>", self.code(mi, &type_text(f.ty)), escape(&f.name.name));
                        if let Some(e) = f.init {
                            let _ = write!(sig, " = {}", self.code(mi, &truncate(&collapse_ws(set.text(set.ast.expr(e).span)), 72)));
                        }
                        rows.push((f.name.name.clone(), sig, f.doc.clone()));
                    }
                }
                _ => {}
            }
        }
        let mut seen = std::collections::HashSet::new();
        rows.retain(|(n, _, _)| seen.insert(n.clone()));
        if rows.is_empty() {
            return String::new();
        }
        let mut out = format!("<div class=\"members\"><h3 class=\"sub-title\">{title}</h3><dl>\n");
        for (name, sig, doc) in rows {
            let anchor = item_anchor(&mname, &format!("{path}.{name}"));
            let doc_html = doc.as_deref().map(|d| self.markdown(mi, d)).unwrap_or_default();
            let _ = writeln!(out, "<div class=\"member\" id=\"{}\"><dt><code>{sig}</code></dt><dd>{doc_html}</dd></div>", escape(&anchor));
        }
        out.push_str("</dl></div>\n");
        out
    }
}

/// The "Language" part of the sidebar: collapsible Tutorial and Reference lists.
fn spec_tree() -> String {
    let mut out = String::from("<div class=\"tree\"><ul><li><details><summary><span class=\"caret\" aria-hidden=\"true\"></span><span class=\"tree-label\">Tutorial</span></summary><ul>");
    for (i, lesson) in tutorial::LESSONS.iter().enumerate() {
        let anchor = tutorial_anchor(lesson.slug);
        let _ = write!(
            out,
            "<li class=\"leaf\"><a class=\"chapter\" href=\"#{}\" data-m=\"{}\" title=\"{}. {}\">{}. {}</a></li>",
            escape(&anchor),
            escape(&anchor),
            i + 1,
            escape(lesson.title()),
            i + 1,
            escape(lesson.title())
        );
    }
    out.push_str("</ul></details></li><li><details><summary><span class=\"caret\" aria-hidden=\"true\"></span><span class=\"tree-label\">Guides</span></summary><ul>");
    for guide in guides::GUIDES {
        let _ = write!(
            out,
            "<li><details><summary><span class=\"caret\" aria-hidden=\"true\"></span><span class=\"tree-label\">{}</span></summary><ul>",
            escape(guide.title),
        );
        for (i, lesson) in guide.lessons.iter().enumerate() {
            let anchor = guide_anchor(guide.slug, lesson.slug);
            let _ = write!(
                out,
                "<li class=\"leaf\"><a class=\"chapter\" href=\"#{}\" data-m=\"{}\" title=\"{}. {}\">{}. {}</a></li>",
                escape(&anchor),
                escape(&anchor),
                i + 1,
                escape(lesson.title()),
                i + 1,
                escape(lesson.title())
            );
        }
        out.push_str("</ul></details></li>");
    }
    out.push_str("</ul></details></li><li><details><summary><span class=\"caret\" aria-hidden=\"true\"></span><span class=\"tree-label\">Reference</span></summary><ul>");
    for ch in spec::CHAPTERS {
        let anchor = spec_anchor(ch.slug);
        let _ = write!(out, "<li class=\"leaf\"><a class=\"chapter\" href=\"#{}\" data-m=\"{}\" title=\"{}\">{}</a></li>", escape(&anchor), escape(&anchor), escape(ch.title()), escape(ch.title()));
    }
    out.push_str("</ul></details></li></ul></div>");
    out
}

fn path_text(p: &[Ident]) -> String {
    p.iter().map(|i| i.name.as_str()).collect::<Vec<_>>().join(".")
}

fn truncate(s: &str, max: usize) -> String {
    if s.chars().count() <= max { s.to_string() } else { format!("{}…", s.chars().take(max - 1).collect::<String>()) }
}

/// Standard base64 (with padding), for inlining fonts as data URLs.
pub fn base64(data: &[u8]) -> String {
    const ALPHABET: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut out = String::with_capacity(data.len().div_ceil(3) * 4);
    for chunk in data.chunks(3) {
        let b = [chunk[0], *chunk.get(1).unwrap_or(&0), *chunk.get(2).unwrap_or(&0)];
        let n = (u32::from(b[0]) << 16) | (u32::from(b[1]) << 8) | u32::from(b[2]);
        for i in 0..4 {
            if i <= chunk.len() {
                out.push(ALPHABET[((n >> (18 - 6 * i)) & 63) as usize] as char);
            } else {
                out.push('=');
            }
        }
    }
    out
}
