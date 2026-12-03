//! Central diagnostic engine rendering Rust-style errors (code, snippet, labels, hints) with ariadne.

use crate::span::{SourceMap, Span};
use ariadne::{Color, Config, IndexType, Label, Report, ReportKind};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Severity {
    Error,
    Warning,
}

/// One compiler error or warning with an error code, primary span/label, extra labels, notes and an optional help hint.
#[derive(Clone, Debug)]
pub struct Diagnostic {
    pub severity: Severity,
    pub code: &'static str,
    pub message: String,
    pub primary: Span,
    pub primary_label: String,
    pub secondary: Vec<(Span, String)>,
    pub notes: Vec<String>,
    pub help: Option<String>,
}

impl Diagnostic {
    /// Creates an error diagnostic; chain with_label/with_note/with_help.
    pub fn error(code: &'static str, message: impl Into<String>, span: Span, label: impl Into<String>) -> Self {
        Diagnostic {
            severity: Severity::Error,
            code,
            message: message.into(),
            primary: span,
            primary_label: label.into(),
            secondary: Vec::new(),
            notes: Vec::new(),
            help: None,
        }
    }

    /// Creates a warning diagnostic (does not stop compilation).
    pub fn warning(code: &'static str, message: impl Into<String>, span: Span, label: impl Into<String>) -> Self {
        Diagnostic { severity: Severity::Warning, ..Diagnostic::error(code, message, span, label) }
    }

    pub fn with_label(mut self, span: Span, label: impl Into<String>) -> Self {
        self.secondary.push((span, label.into()));
        self
    }

    pub fn with_note(mut self, note: impl Into<String>) -> Self {
        self.notes.push(note.into());
        self
    }

    pub fn with_help(mut self, help: impl Into<String>) -> Self {
        self.help = Some(help.into());
        self
    }
}

/// Collects diagnostics from all passes.
#[derive(Default)]
pub struct Diagnostics {
    pub list: Vec<Diagnostic>,
}

impl Diagnostics {
    pub fn push(&mut self, d: Diagnostic) {
        self.list.push(d);
    }

    pub fn has_errors(&self) -> bool {
        self.list.iter().any(|d| d.severity == Severity::Error)
    }

    pub fn error_count(&self) -> usize {
        self.list.iter().filter(|d| d.severity == Severity::Error).count()
    }

    /// Renders all diagnostics Rust-style with ariadne (snippets, underlines, labels, help).
    pub fn render(&self, sources: &SourceMap, color: bool) -> String {
        let mut out = Vec::new();
        for d in &self.list {
            render_one(d, sources, color, &mut out);
        }
        String::from_utf8_lossy(&out).into_owned()
    }
}

fn render_one(d: &Diagnostic, sources: &SourceMap, color: bool, out: &mut Vec<u8>) {
    let name = |s: Span| sources.get(s.file_id).name.clone();
    let kind = match d.severity {
        Severity::Error => ReportKind::Error,
        Severity::Warning => ReportKind::Warning,
    };
    let (primary_color, secondary_color) = if color { (Color::Red, Color::Blue) } else { (Color::Primary, Color::Primary) };
    let mut report = Report::build(kind, (name(d.primary), d.primary.range()))
        .with_config(Config::default().with_color(color).with_index_type(IndexType::Byte))
        .with_code(d.code)
        .with_message(&d.message);
    let mut labels: Vec<(Span, &str, Color)> = vec![(d.primary, &d.primary_label, primary_color)];
    labels.extend(d.secondary.iter().map(|(s, l)| (*s, l.as_str(), secondary_color)));
    labels.sort_by_key(|(s, _, _)| (s.file_id.0, s.start));
    for (span, label, color) in labels {
        report = report.with_label(Label::new((name(span), span.range())).with_message(label).with_color(color));
    }
    for note in &d.notes {
        report = report.with_note(note);
    }
    if let Some(help) = &d.help {
        report = report.with_help(help);
    }
    let cache = ariadne::sources(sources.files.iter().map(|f| (f.name.clone(), f.text.clone())));
    let _ = report.finish().write(cache, &mut *out);
}
