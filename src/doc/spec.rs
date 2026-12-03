//! The language specification: the Markdown chapters in `spec/` at the repository root, compiled into
//! the binary so every generated docs page carries the reference that matches its compiler. Links of the
//! form `[text](spec:<chapter>)` or `(spec:<chapter>/<section>)` point into it from any doc comment.

/// One chapter of the specification.
pub struct Chapter {
    /// URL slug (`generics`), used in `spec:<slug>` links and page anchors.
    pub slug: &'static str,
    /// Source file name in `spec/`.
    pub file: &'static str,
    /// The chapter's Markdown; its first line is `# Title`.
    pub markdown: &'static str,
}

impl Chapter {
    /// The chapter title (its `# ` heading).
    pub fn title(&self) -> &'static str {
        self.markdown.lines().next().and_then(|l| l.strip_prefix("# ")).unwrap_or(self.slug)
    }
}

macro_rules! chapters {
    ($(($slug:literal, $file:literal)),* $(,)?) => {
        &[$(Chapter { slug: $slug, file: $file, markdown: include_str!(concat!("../../spec/", $file)) }),*]
    };
}

/// Every chapter, in reading order (`spec_chapters_are_listed` checks this matches `spec/`).
pub const CHAPTERS: &[Chapter] = chapters![
    ("introduction", "01-introduction.md"),
    ("modules", "02-modules.md"),
    ("types", "03-types.md"),
    ("mutability", "04-mutability.md"),
    ("structs", "05-structs.md"),
    ("statements", "06-statements.md"),
    ("expressions", "07-expressions.md"),
    ("arrays-slices-strings", "08-arrays-slices-strings.md"),
    ("enums", "09-enums.md"),
    ("null-safety", "10-null-safety.md"),
    ("interfaces", "11-interfaces.md"),
    ("generics", "12-generics.md"),
    ("function-pointers", "13-function-pointers.md"),
    ("attributes", "14-attributes.md"),
    ("memory", "15-memory.md"),
    ("concurrency", "16-concurrency.md"),
    ("conditional-compilation", "17-conditional-compilation.md"),
    ("embedded-files", "18-embedded-files.md"),
    ("c-interop", "19-c-interop.md"),
    ("module-kinds", "20-module-kinds.md"),
    ("testing", "21-testing.md"),
    ("safety-checks", "22-safety-checks.md"),
    ("diagnostics", "23-diagnostics.md"),
    ("tooling", "24-tooling.md"),
    ("error-handling", "25-error-handling.md"),
    ("idiomatic-vex", "26-idiomatic-vex.md"),
];

/// Anchor slug of a heading: lowercase ASCII letters and digits, other runs become `-`.
pub fn heading_slug(text: &str) -> String {
    let mut out = String::new();
    for c in text.chars() {
        if c.is_ascii_alphanumeric() {
            out.push(c.to_ascii_lowercase());
        } else if !out.ends_with('-') && !out.is_empty() {
            out.push('-');
        }
    }
    out.trim_end_matches('-').to_string()
}

/// Anchor of a chapter page, or of a section in it.
pub fn spec_anchor(slug: &str) -> String {
    format!("spec:{slug}")
}
