//! The guided Vex tutorial: the Markdown lessons in `tutorial/` at the repository root, compiled
//! into the binary so every generated docs page includes a complete walkthrough of the language.
//! Links of the form `[text](tutorial:<lesson>)` or `(tutorial:<lesson>/<section>)` point into it.

/// One lesson of the tutorial.
pub struct Lesson {
    /// URL slug (`getting-started`), used in `tutorial:<slug>` links and page anchors.
    pub slug: &'static str,
    /// Source file name in `tutorial/`.
    pub file: &'static str,
    /// The lesson's Markdown; its first line is `# Title`.
    pub markdown: &'static str,
}

impl Lesson {
    /// The lesson title (its `# ` heading).
    pub fn title(&self) -> &'static str {
        self.markdown.lines().next().and_then(|l| l.strip_prefix("# ")).unwrap_or(self.slug)
    }
}

macro_rules! lessons {
    ($(($slug:literal, $file:literal)),* $(,)?) => {
        &[$(Lesson { slug: $slug, file: $file, markdown: include_str!(concat!("../../tutorial/", $file)) }),*]
    };
}

/// Every tutorial lesson, in reading order (`tutorial_lessons_are_listed` checks this matches `tutorial/`).
pub const LESSONS: &[Lesson] = lessons![
    ("getting-started", "01-getting-started.md"),
    ("variables-and-types", "02-variables-and-types.md"),
    ("functions-and-control-flow", "03-functions-and-control-flow.md"),
    ("structs-and-methods", "04-structs-and-methods.md"),
    ("pointers-and-null-safety", "05-pointers-and-null-safety.md"),
    ("enums-and-match", "06-enums-and-match.md"),
    ("arrays-slices-and-strings", "07-arrays-slices-and-strings.md"),
    ("modules-and-packages", "08-modules-and-packages.md"),
    ("memory-and-safety", "09-memory-and-safety.md"),
    ("interfaces-and-generics", "10-interfaces-and-generics.md"),
    ("function-pointers", "11-function-pointers.md"),
    ("attributes-and-reflection", "12-attributes-and-reflection.md"),
    ("context-and-concurrency", "13-context-and-concurrency.md"),
    ("conditional-compilation-and-embedding", "14-conditional-compilation-and-embedding.md"),
    ("c-interop", "15-c-interop.md"),
    ("module-kinds", "16-module-kinds.md"),
    ("gpu-compute", "17-gpu-compute.md"),
    ("testing-and-tooling", "18-testing-and-tooling.md"),
    ("error-handling", "19-error-handling.md"),
    ("memory-bugs", "20-memory-bugs.md"),
];

/// Anchor of a tutorial lesson page.
pub fn tutorial_anchor(slug: &str) -> String {
    format!("tutorial:{slug}")
}
