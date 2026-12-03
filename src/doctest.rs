//! Doc tests (`vmm test --doc`, `vex test --doc`): every ```` ```vex ```` block in a doc comment becomes a
//! test. Each snippet is generated as its own module `__doctest__.tN` (so its imports never clash with
//! another snippet's), all imported by a virtual entry `<src>/__doctest__.vx`, and the whole set is built
//! as one test runner. See `spec/21-testing.md`.
//!
//! - A snippet whose first code line is a `module` line (optionally with a kind: `gc module app;`) is a
//!   complete module: it is renamed and only compiled.
//! - Otherwise its `import` lines stay at the top and the rest becomes the body of `test "<item>" { ... }`.
//!   The documented module is imported automatically (`import a.b;`, plus `import a.b.*;` unless the snippet
//!   imports from `a.b` itself or declares a name that `a.b` exports), so short examples can use its items directly.
//!   Top-level declarations in the snippet (structs, functions, ...) stay at module level (`split_snippet`).
//! - Fence flags: `no_run` compiles the body without running it, `ignore` skips the block; blocks in
//!   other languages (`text`, `c`, ...) are not tested. Lines starting with `# ` are hidden in the docs but
//!   part of the test.

use crate::ast::{DeclKind, TypeExprKind};
use crate::doc::DocSet;
use crate::doc::markdown::{self, CodeBlock};
use std::collections::HashMap;
use std::path::{Path, PathBuf};

/// Name of the generated entry module; its submodules hold the snippets.
pub const DOCTEST_MODULE: &str = "__doctest__";

/// How a snippet is tested.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum SnippetMode {
    /// Compiled and run as a test.
    Run,
    /// Compiled only (`no_run`).
    NoRun,
    /// A complete module (starts with a `module` line): compiled only.
    Module,
}

/// One testable code block.
#[derive(Clone, Debug, PartialEq)]
pub struct Snippet {
    /// What the doc comment documents: `std.log`, `std.log.ConsoleSink`, `std.io.BufferWriter.write`.
    pub item: String,
    /// The module the doc comment is in.
    pub module: String,
    /// `file:line` of the documented item, for messages.
    pub location: String,
    /// The code with hidden lines unhidden.
    pub code: String,
    pub mode: SnippetMode,
    /// Names the documented module's glob import brings in (its `pub` items), to avoid clashing with the
    /// snippet's own declarations.
    pub module_items: Vec<String>,
}

/// Every testable snippet in `set` (load it with `private: true` to include non-`pub` items), in module order.
pub fn collect(set: &DocSet) -> Vec<Snippet> {
    let mut out = Vec::new();
    for m in &set.modules {
        let module = set.ast.module(m.id);
        let file = &set.file_paths[m.file.0 as usize];
        let pub_items: Vec<String> =
            module.decls.iter().filter(|&&d| set.ast.decl(d).is_pub).filter_map(|&d| set.ast.decl(d).name().map(|n| n.name.clone())).collect();
        let mut add = |item: String, line: u32, doc: Option<&str>| {
            let Some(doc) = doc else { return };
            for block in markdown::code_blocks(doc) {
                if let Some(mut s) = snippet(&block, &item, &m.name, &format!("{file}:{line}")) {
                    s.module_items = pub_items.clone();
                    out.push(s);
                }
            }
        };
        let module_line = module.path.first().map(|i| set.line(i.span)).unwrap_or(1);
        add(m.name.clone(), module_line, module.doc.as_deref());
        for &d in &module.decls {
            let decl = set.ast.decl(d);
            let line = set.line(set.decl_span(d));
            let name = match &decl.kind {
                DeclKind::Func { name, params, .. } => {
                    let recv = params.first().filter(|p| p.is_self).and_then(|p| receiver(set, p.binding.ty));
                    match recv {
                        Some(r) => format!("{r}.{}", name.name),
                        None => name.name.clone(),
                    }
                }
                DeclKind::Context { .. } => "ctx".to_string(),
                _ => match decl.name() {
                    Some(n) => n.name.clone(),
                    None => continue,
                },
            };
            let item = format!("{}.{name}", m.name);
            add(item.clone(), line, decl.doc.as_deref());
            match &decl.kind {
                DeclKind::Struct { fields, .. } | DeclKind::Attribute { fields, .. } => {
                    for f in fields {
                        add(format!("{item}.{}", f.name.name), set.line(f.name.span), f.doc.as_deref());
                    }
                }
                DeclKind::Enum { variants, .. } => {
                    for v in variants {
                        add(format!("{item}.{}", v.name.name), set.line(v.name.span), v.doc.as_deref());
                    }
                }
                DeclKind::Interface { methods, .. } => {
                    for im in methods {
                        add(format!("{item}.{}", im.name.name), set.line(im.name.span), im.doc.as_deref());
                    }
                }
                DeclKind::Context { fields, .. } => {
                    for f in fields {
                        add(format!("{item}.{}", f.name.name), set.line(f.name.span), f.doc.as_deref());
                    }
                }
                _ => {}
            }
        }
    }
    out
}

fn receiver(set: &DocSet, t: crate::ast::TypeExprId) -> Option<String> {
    match &set.ast.ty(t).kind {
        TypeExprKind::Named(path) | TypeExprKind::Generic { path, .. } => path.last().map(|i| i.name.clone()),
        TypeExprKind::Ptr { inner, .. } | TypeExprKind::Mut(inner) => receiver(set, *inner),
        _ => None,
    }
}

/// The snippet for a code block, or `None` when it is not tested (another language, or `ignore`).
fn snippet(block: &CodeBlock, item: &str, module: &str, location: &str) -> Option<Snippet> {
    if block.lang() != "vex" {
        return None;
    }
    let flags = block.flags();
    if flags.contains(&"ignore") {
        return None;
    }
    let code: String = block.code.lines().map(|l| format!("{}\n", markdown::unhide(l))).collect();
    let mode = if module_line(&code).is_some() {
        SnippetMode::Module
    } else if flags.contains(&"no_run") {
        SnippetMode::NoRun
    } else {
        SnippetMode::Run
    };
    Some(Snippet { item: item.to_string(), module: module.to_string(), location: location.to_string(), code, mode, module_items: Vec::new() })
}

/// Byte range of the module path in the first code line when it is `[kind] module a.b;`.
fn module_line(code: &str) -> Option<std::ops::Range<usize>> {
    let mut offset = 0;
    for line in code.lines() {
        let t = line.trim();
        if t.is_empty() || t.starts_with("//") {
            offset += line.len() + 1;
            continue;
        }
        let words: Vec<&str> = t.split_whitespace().collect();
        let at = match words.as_slice() {
            ["module", ..] => 1,
            [_, "module", ..] => 2,
            _ => return None,
        };
        let path = words.get(at)?.trim_end_matches(';');
        let start = offset + line.find(path)?;
        return Some(start..start + path.len());
    }
    None
}

/// The generated sources of a doc test run, all under the package source root.
#[derive(Clone, Debug, Default)]
pub struct DocTestProgram {
    /// The entry file (`<src>/__doctest__.vx`).
    pub entry: PathBuf,
    /// Every generated file (entry included), by path.
    pub files: HashMap<PathBuf, String>,
    /// Number of tests that run (`Run` snippets).
    pub runnable: usize,
}

/// Generates the doc test modules for `snippets` under `src_root`.
pub fn generate(snippets: &[Snippet], src_root: &Path) -> DocTestProgram {
    let mut files = HashMap::new();
    let mut entry = format!("// Generated by `vex test --doc`: one module per doc comment snippet.\nmodule {DOCTEST_MODULE};\n\n");
    let mut names: HashMap<String, usize> = HashMap::new();
    let mut runnable = 0;
    for (i, s) in snippets.iter().enumerate() {
        let module = format!("t{}", i + 1);
        let n = names.entry(s.item.clone()).or_insert(0);
        *n += 1;
        let test_name = if *n == 1 { s.item.clone() } else { format!("{} #{n}", s.item) };
        let text = match s.mode {
            SnippetMode::Module => {
                let range = module_line(&s.code).unwrap_or(0..0);
                format!("// doc test: {} ({})\n{}{DOCTEST_MODULE}.{module}{}", s.item, s.location, &s.code[..range.start], &s.code[range.end..])
            }
            SnippetMode::Run | SnippetMode::NoRun => {
                let (text, has_test) = test_module(s, &module, &test_name);
                runnable += usize::from(has_test && s.mode == SnippetMode::Run);
                text
            }
        };
        let _ = std::fmt::Write::write_fmt(&mut entry, format_args!("import {DOCTEST_MODULE}.{module};\n"));
        files.insert(src_root.join(DOCTEST_MODULE).join(format!("{module}.vx")), text);
    }
    let entry_path = src_root.join(format!("{DOCTEST_MODULE}.vx"));
    files.insert(entry_path.clone(), entry);
    DocTestProgram { entry: entry_path, files, runnable }
}

/// The parts of a statement snippet: `import` lines, top-level declarations (structs, functions, ...) and
/// the statements that form the test body, each as source text.
#[derive(Debug, Default, PartialEq)]
pub struct SnippetParts {
    pub imports: Vec<String>,
    pub items: String,
    pub body: String,
}

/// Splits a snippet into imports, declarations and statements with the real lexer: a chunk at nesting
/// depth 0 is a declaration when it starts with `struct`, `enum`, `interface`, `attribute`, `context`,
/// `pub`, `test` or `@`, or looks like a function definition (`Type name(...) {`); `import ...;` is an
/// import; everything else is a statement.
pub fn split_snippet(code: &str) -> SnippetParts {
    use crate::token::TokenKind as T;
    let mut diags = crate::diagnostics::Diagnostics::default();
    let tokens: Vec<crate::token::Token> = crate::lexer::lex(crate::span::FileId(0), code, &mut diags).into_iter().filter(|t| !matches!(t.kind, T::DocComment(_))).collect();
    let n = tokens.iter().position(|t| t.kind == T::Eof).unwrap_or(tokens.len());
    let is_ident = |i: usize, s: &str| matches!(&tokens[i].kind, T::Ident(x) if x == s);
    // Index of the token closing the bracket opened at `open` (or the last token).
    let close = |open: usize| -> usize {
        let mut depth = 0i32;
        for (j, t) in tokens.iter().enumerate().take(n).skip(open) {
            match t.kind {
                T::LParen | T::LBracket | T::LBrace => depth += 1,
                T::RParen | T::RBracket | T::RBrace => {
                    depth -= 1;
                    if depth == 0 {
                        return j;
                    }
                }
                _ => {}
            }
        }
        n.saturating_sub(1)
    };
    // A function definition starting at `i`: `Type [<..>] name [<..>] ( .. ) {`.
    let func_def = |i: usize| -> Option<usize> {
        let stmt_start = matches!(tokens[i].kind, T::KwReturn | T::KwIf | T::KwWhile | T::KwFor | T::KwMatch | T::KwDefer | T::KwErrdefer | T::KwWith | T::KwAssert | T::KwAssertEq | T::KwDebugAssert | T::KwStaticAssert | T::KwPanic | T::KwVar | T::KwBreak | T::KwContinue)
            || ["parallel", "scope", "spawn", "ctx"].iter().any(|k| is_ident(i, k));
        if stmt_start {
            return None;
        }
        let mut j = i;
        while j < n {
            match tokens[j].kind {
                T::LParen => break,
                T::Semi | T::LBrace | T::Eq | T::RBrace => return None,
                _ => j += 1,
            }
        }
        if j >= n || j < i + 2 {
            return None;
        }
        let mut name = j - 1;
        if tokens[name].kind == T::Gt {
            // `name<T: ord>(`: walk back to the `<`.
            while name > i && tokens[name].kind != T::Lt {
                name -= 1;
            }
            name = name.checked_sub(1)?;
        }
        if !matches!(tokens[name].kind, T::Ident(_)) || name == i && !matches!(tokens[i].kind, T::Ident(_)) || name <= i {
            return None;
        }
        let rp = close(j);
        (rp + 1 < n && tokens[rp + 1].kind == T::LBrace).then(|| close(rp + 1))
    };
    let mut parts = SnippetParts::default();
    let mut i = 0;
    let mut prev_end = 0usize;
    while i < n {
        let item_kw = matches!(tokens[i].kind, T::KwStruct | T::KwEnum | T::KwDistinct | T::KwPub | T::KwTest | T::At)
            || ["interface", "attribute", "context"].iter().any(|k| is_ident(i, k)) && matches!(tokens.get(i + 1).map(|t| &t.kind), Some(T::Ident(_) | T::LBrace));
        let (end, kind) = if tokens[i].kind == T::KwImport {
            let mut j = i;
            while j + 1 < n && tokens[j].kind != T::Semi {
                j += 1;
            }
            (j, 0)
        } else if let Some(e) = func_def(i) {
            (e, 1)
        } else {
            // Up to `;` at depth 0, or a `}` back to depth 0 after a block-statement start or a declaration.
            let block_start = item_kw
                || matches!(tokens[i].kind, T::KwIf | T::KwWhile | T::KwFor | T::KwMatch | T::LBrace)
                || ["parallel", "scope"].iter().any(|k| is_ident(i, k))
                || matches!(tokens[i].kind, T::KwDefer | T::KwErrdefer) && tokens.get(i + 1).is_some_and(|t| t.kind == T::LBrace);
            let mut depth = 0i32;
            let mut j = i;
            loop {
                match tokens[j].kind {
                    T::LParen | T::LBracket | T::LBrace => depth += 1,
                    T::RParen | T::RBracket => depth -= 1,
                    T::RBrace => {
                        depth -= 1;
                        if depth == 0 && block_start && !tokens.get(j + 1).is_some_and(|t| t.kind == T::KwElse) {
                            break;
                        }
                    }
                    T::Semi if depth == 0 && !tokens.get(j + 1).is_some_and(|t| t.kind == T::KwElse) => break,
                    _ => {}
                }
                if j + 1 >= n {
                    break;
                }
                j += 1;
            }
            (j, if item_kw { 1 } else { 2 })
        };
        let text_end = tokens[end].span.end as usize;
        let text = &code[prev_end..text_end];
        match kind {
            0 => parts.imports.push(text.trim().to_string()),
            1 => parts.items.push_str(text),
            _ => parts.body.push_str(text),
        }
        prev_end = text_end;
        i = end + 1;
    }
    parts
}

/// `module __doctest__.tN;` + imports + declarations + `test "<item>" { statements }` for a snippet; the
/// flag says whether it has a test (a snippet of declarations only is just compiled).
fn test_module(s: &Snippet, module: &str, test_name: &str) -> (String, bool) {
    let parts = split_snippet(&s.code);
    let bound = |imp: &str| -> Option<String> {
        let path = imp.trim_start_matches("import ").trim_end_matches(';').trim();
        if path.ends_with(".*") {
            return None;
        }
        Some(match path.split_once(" as ") {
            Some((_, alias)) => alias.trim().to_string(),
            None => path.rsplit('.').next().unwrap_or(path).to_string(),
        })
    };
    let own = s.module.rsplit('.').next().unwrap_or(&s.module).to_string();
    let mut out = format!("// doc test: {} ({})\nmodule {DOCTEST_MODULE}.{module};\n\n", s.item, s.location);
    if !parts.imports.iter().any(|i| bound(i).as_deref() == Some(own.as_str())) {
        out.push_str(&format!("import {};\n", s.module));
    }
    // The glob would collide with a snippet declaration of the same name (a `format` method next to `fmt.*`).
    let prefix = format!("import {}.", s.module);
    let clash = declared_names(&parts.items).iter().any(|n| s.module_items.contains(n));
    if !parts.imports.iter().any(|i| i.starts_with(&prefix)) && !clash {
        out.push_str(&format!("import {}.*;\n", s.module));
    }
    for i in &parts.imports {
        out.push_str(i);
        out.push('\n');
    }
    if !parts.items.trim().is_empty() {
        out.push_str(&dedent(&parts.items));
        out.push('\n');
    }
    let body = dedent(&parts.body);
    if body.trim().is_empty() {
        return (out, false);
    }
    out.push_str(&format!("\ntest {} {{\n", vex_string(test_name)));
    let indent = if s.mode == SnippetMode::NoRun {
        out.push_str("    if (false) {\n");
        "        "
    } else {
        "    "
    };
    for line in body.lines() {
        if line.trim().is_empty() {
            out.push('\n');
        } else {
            out.push_str(indent);
            out.push_str(line);
            out.push('\n');
        }
    }
    if s.mode == SnippetMode::NoRun {
        out.push_str("    }\n");
    }
    out.push_str("}\n");
    (out, true)
}

/// Names declared by top-level Vex source `items` (structs, functions, globals, ...).
fn declared_names(items: &str) -> Vec<String> {
    let mut diags = crate::diagnostics::Diagnostics::default();
    let mut ast = crate::ast::AstPool::default();
    let src = format!("module m;\n{items}");
    let tokens = crate::lexer::lex(crate::span::FileId(0), &src, &mut diags);
    let Some(m) = crate::parser::parse_module(tokens, &mut ast, &mut diags) else { return Vec::new() };
    ast.module(m).decls.iter().filter_map(|&d| ast.decl(d).name().map(|n| n.name.clone())).collect()
}

/// `text` without leading and trailing blank lines.
fn dedent(text: &str) -> String {
    let lines: Vec<&str> = text.lines().collect();
    let first = lines.iter().position(|l| !l.trim().is_empty()).unwrap_or(lines.len());
    let last = lines.iter().rposition(|l| !l.trim().is_empty()).map(|p| p + 1).unwrap_or(first);
    lines[first..last].join("\n") + "\n"
}

/// A Vex string literal for `s`.
fn vex_string(s: &str) -> String {
    let mut out = String::from("\"");
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            _ => out.push(c),
        }
    }
    out.push('"');
    out
}
