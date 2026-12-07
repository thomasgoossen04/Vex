//! Markdown in doc comments: rendering to HTML (with highlighted ```` ```vex ```` blocks and links from
//! `` `Name` `` / `[Name]` to documented items), summaries for listings, and code block extraction for
//! doc tests. Lines of a Vex block starting with `# ` are hidden setup code: compiled by doc tests, not shown.

use super::highlight::{self, escape};
use pulldown_cmark::{BrokenLink, CodeBlockKind, CowStr, Event, HeadingLevel, Options, Parser, Tag, TagEnd};

fn options() -> Options {
    Options::ENABLE_TABLES | Options::ENABLE_STRIKETHROUGH | Options::ENABLE_TASKLISTS | Options::ENABLE_FOOTNOTES
}

/// A fenced or indented code block of a doc comment.
#[derive(Clone, Debug, PartialEq)]
pub struct CodeBlock {
    /// The info string after the fence (`vex`, `vex no_run`, `text`, or empty).
    pub info: String,
    pub code: String,
}

impl CodeBlock {
    /// The language: the first word of the info string; an untagged block is Vex.
    pub fn lang(&self) -> &str {
        lang_of(&self.info)
    }

    /// Words after the language (`no_run`, `ignore`).
    pub fn flags(&self) -> Vec<&str> {
        self.info.split([' ', ',', '\t']).filter(|w| !w.is_empty()).skip(1).collect()
    }
}

fn lang_of(info: &str) -> &str {
    info.split([' ', ',', '\t']).find(|w| !w.is_empty()).unwrap_or("vex")
}

/// Every code block in `md`, in order.
pub fn code_blocks(md: &str) -> Vec<CodeBlock> {
    let mut out = Vec::new();
    let mut cur: Option<CodeBlock> = None;
    for ev in Parser::new_ext(md, options()) {
        match ev {
            Event::Start(Tag::CodeBlock(kind)) => {
                let info = match kind {
                    CodeBlockKind::Fenced(i) => i.to_string(),
                    CodeBlockKind::Indented => String::new(),
                };
                cur = Some(CodeBlock { info, code: String::new() });
            }
            Event::Text(t) if cur.is_some() => cur.as_mut().unwrap().code.push_str(&t),
            Event::End(TagEnd::CodeBlock) => out.extend(cur.take()),
            _ => {}
        }
    }
    out
}

/// A Vex snippet as shown in the docs: without hidden `# ` setup lines.
pub fn strip_hidden(code: &str) -> String {
    let mut out = String::new();
    for line in code.lines() {
        if !is_hidden(line) {
            out.push_str(line);
            out.push('\n');
        }
    }
    out
}

/// A hidden setup line (`# code` or a lone `#`) of a Vex snippet.
pub fn is_hidden(line: &str) -> bool {
    let t = line.trim_start();
    t == "#" || t.starts_with("# ")
}

/// The code of a hidden-or-not snippet line (`# x` -> `x`).
pub fn unhide(line: &str) -> &str {
    let t = line.trim_start();
    if t == "#" {
        ""
    } else {
        t.strip_prefix("# ").unwrap_or(line)
    }
}

/// Plain text of the first paragraph (for item lists and search results), at most ~200 characters.
pub fn summary(md: &str) -> String {
    let mut out = String::new();
    let mut in_para = false;
    for ev in Parser::new_ext(md, options()) {
        match ev {
            Event::Start(Tag::Paragraph) => in_para = true,
            Event::End(TagEnd::Paragraph) => break,
            Event::Text(t) | Event::Code(t) if in_para => out.push_str(&t),
            Event::SoftBreak | Event::HardBreak if in_para => out.push(' '),
            Event::Start(Tag::Heading { .. }) | Event::Start(Tag::CodeBlock(_)) | Event::Start(Tag::List(_)) => break,
            _ => {}
        }
    }
    if out.chars().count() > 200 {
        let cut: String = out.chars().take(197).collect();
        let cut = cut.rsplit_once(' ').map(|(a, _)| a.to_string()).unwrap_or(cut);
        out = format!("{cut}…");
    }
    out
}

/// Renders doc-comment Markdown to HTML. `resolve` maps a name path (`io.Writer`, `List.push`) to the
/// anchor of a documented item; it links inline code and `[Name]` references, and names in code blocks.
/// Headings start at `<h4>` (they sit inside an item), raw HTML is shown as text, and `spec:` links point
/// into the language reference.
pub fn render(md: &str, resolve: &dyn Fn(&[&str]) -> Option<String>) -> String {
    render_with(md, resolve, None).0
}

/// Renders a whole page (a spec chapter): headings keep their level, the `# ` title is left out (the page
/// header shows it), and `##` / `###` headings get the anchors `<page_anchor>/<slug>`. Returns the HTML
/// and the `(level, anchor, text)` of each anchored heading.
pub fn render_page(md: &str, resolve: &dyn Fn(&[&str]) -> Option<String>, page_anchor: &str) -> (String, Vec<(u8, String, String)>) {
    render_with(md, resolve, Some(page_anchor))
}

fn render_with(md: &str, resolve: &dyn Fn(&[&str]) -> Option<String>, page: Option<&str>) -> (String, Vec<(u8, String, String)>) {
    let link_ref = |text: &str| -> Option<String> {
        let t = text.trim().trim_matches('`').trim_end_matches("()");
        is_path(t).then(|| resolve(&t.split('.').collect::<Vec<_>>())).flatten()
    };
    let mut callback = |l: BrokenLink<'_>| link_ref(&l.reference).map(|a| (CowStr::from(format!("#{a}")), CowStr::from("")));
    let parser = Parser::new_with_broken_link_callback(md, options(), Some(&mut callback));
    let mut events: Vec<Event> = Vec::new();
    let mut code: Option<(String, String)> = None;
    let mut in_link = 0usize;
    // Index in `events` of the open heading, and its text so far (spec pages).
    let mut heading: Option<(usize, String)> = None;
    let mut skipping_title = false;
    let mut headings = Vec::new();
    for ev in parser {
        if skipping_title {
            if matches!(ev, Event::End(TagEnd::Heading(_))) {
                skipping_title = false;
            }
            continue;
        }
        if let Some((_, text)) = heading.as_mut()
            && let Event::Text(t) | Event::Code(t) = &ev {
                text.push_str(t);
            }
        match ev {
            Event::Start(Tag::CodeBlock(kind)) => {
                let info = match kind {
                    CodeBlockKind::Fenced(i) => i.to_string(),
                    CodeBlockKind::Indented => String::new(),
                };
                code = Some((info, String::new()));
            }
            Event::Text(t) if code.is_some() => code.as_mut().unwrap().1.push_str(&t),
            Event::End(TagEnd::CodeBlock) => {
                let (info, text) = code.take().unwrap_or_default();
                events.push(Event::Html(CowStr::from(code_block_html(&info, &text, resolve))));
            }
            Event::Start(Tag::Heading { level, id, classes, attrs }) => match page {
                Some(_) if level == HeadingLevel::H1 => skipping_title = true,
                Some(_) => {
                    heading = Some((events.len(), String::new()));
                    events.push(Event::Start(Tag::Heading { level, id, classes, attrs }));
                }
                None => events.push(Event::Start(Tag::Heading { level: shift(level), id, classes, attrs })),
            },
            Event::End(TagEnd::Heading(level)) => match (page, heading.take()) {
                (Some(p), Some((at, text))) => {
                    let anchor = format!("{p}/{}", super::spec::heading_slug(&text));
                    if let Event::Start(Tag::Heading { id, .. }) = &mut events[at] {
                        *id = Some(CowStr::from(anchor.clone()));
                    }
                    headings.push((level as u8, anchor, text));
                    events.push(Event::End(TagEnd::Heading(level)));
                }
                _ => events.push(Event::End(TagEnd::Heading(if page.is_some() { level } else { shift(level) }))),
            },
            Event::Start(Tag::Link { link_type, dest_url, title, id }) => {
                in_link += 1;
                let dest_url = if let Some(rest) = dest_url.strip_prefix("spec:") {
                    CowStr::from(format!("#spec:{rest}"))
                } else if let Some(rest) = dest_url.strip_prefix("tutorial:") {
                    CowStr::from(format!("#tutorial:{rest}"))
                } else if let Some(rest) = dest_url.strip_prefix("guide:") {
                    CowStr::from(format!("#guide:{rest}"))
                } else {
                    dest_url
                };
                events.push(Event::Start(Tag::Link { link_type, dest_url, title, id }));
            }
            Event::End(TagEnd::Link) => {
                in_link = in_link.saturating_sub(1);
                events.push(ev);
            }
            Event::Code(t) if in_link == 0 => {
                let html = match link_ref(&t) {
                    Some(a) => format!("<a class=\"code-link\" href=\"#{}\"><code>{}</code></a>", escape(&a), escape(&t)),
                    None => format!("<code>{}</code>", escape(&t)),
                };
                events.push(Event::InlineHtml(CowStr::from(html)));
            }
            Event::Html(t) | Event::InlineHtml(t) => events.push(Event::Text(t)),
            ev => events.push(ev),
        }
    }
    let mut out = String::new();
    pulldown_cmark::html::push_html(&mut out, events.into_iter());
    (out, headings)
}

fn shift(level: HeadingLevel) -> HeadingLevel {
    match level {
        HeadingLevel::H1 => HeadingLevel::H4,
        HeadingLevel::H2 => HeadingLevel::H5,
        _ => HeadingLevel::H6,
    }
}

/// `Name` or `a.b.Name`: something that may name an item.
fn is_path(s: &str) -> bool {
    !s.is_empty()
        && s.split('.').all(|p| p.chars().next().is_some_and(|c| c.is_ascii_alphabetic() || c == '_') && p.chars().all(|c| c.is_ascii_alphanumeric() || c == '_'))
}

/// A highlighted `<pre>` for a code block; Vex blocks drop hidden lines and link capitalized or
/// qualified names.
fn code_block_html(info: &str, text: &str, resolve: &dyn Fn(&[&str]) -> Option<String>) -> String {
    let lang = lang_of(info);
    if lang == "mermaid" {
        return format!("<pre class=\"mermaid\">{}</pre>\n", escape(text.trim_end_matches('\n')));
    }
    if lang != "vex" {
        return format!("<pre class=\"code\" data-lang=\"{}\"><code>{}</code></pre>\n", escape(lang), escape(text.trim_end_matches('\n')));
    }
    let shown = strip_hidden(text);
    let link = |path: &[&str]| -> Option<String> {
        let qualified = path.len() > 1 || path[0].starts_with(|c: char| c.is_ascii_uppercase());
        if qualified { resolve(path) } else { None }
    };
    let segs = highlight::segments(shown.trim_end_matches('\n'), &link);
    format!("<pre class=\"code\" data-lang=\"vex\"><code>{}</code></pre>\n", highlight::to_html(&segs))
}
