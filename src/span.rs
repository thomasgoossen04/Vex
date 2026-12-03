//! Source files and byte-offset spans attached to every token, AST node and diagnostic.

/// Index of a source file in the SourceMap.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
pub struct FileId(pub u32);

/// Byte-offset range in one source file, attached to every token, AST node and diagnostic.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Default)]
pub struct Span {
    pub file_id: FileId,
    pub start: u32,
    pub end: u32,
}

impl Span {
    pub fn new(file_id: FileId, start: usize, end: usize) -> Self {
        Span { file_id, start: start as u32, end: end as u32 }
    }

    /// Smallest span covering both spans.
    pub fn to(self, other: Span) -> Span {
        Span { file_id: self.file_id, start: self.start.min(other.start), end: self.end.max(other.end) }
    }

    pub fn range(self) -> std::ops::Range<usize> {
        self.start as usize..self.end as usize
    }
}

pub struct SourceFile {
    pub name: String,
    pub text: String,
    pub line_starts: Vec<u32>,
}

impl SourceFile {
    pub fn new(name: String, text: String) -> Self {
        let mut line_starts = vec![0u32];
        for (i, b) in text.bytes().enumerate() {
            if b == b'\n' {
                line_starts.push((i + 1) as u32);
            }
        }
        SourceFile { name, text, line_starts }
    }

    /// Converts a byte offset into a 0-based line and UTF-16 code-unit column for LSP positions.
    pub fn offset_to_line_col_utf16(&self, byte_offset: u32) -> (u32, u32) {
        let clamped = (byte_offset as usize).min(self.text.len()) as u32;
        let line_idx = match self.line_starts.binary_search(&clamped) {
            Ok(i) => i,
            Err(i) => i.saturating_sub(1),
        };
        let line_start = self.line_starts[line_idx] as usize;
        let end = clamped as usize;
        let slice = self.text.get(line_start..end).unwrap_or("");
        let col_utf16: usize = slice.chars().map(char::len_utf16).sum();
        (line_idx as u32, col_utf16 as u32)
    }

    /// Converts a 0-based LSP line and UTF-16 column into a UTF-8 byte offset.
    pub fn line_col_utf16_to_offset(&self, line: u32, col_utf16: u32) -> u32 {
        let Some(&line_start) = self.line_starts.get(line as usize) else {
            return self.text.len() as u32;
        };
        let line_end = self
            .line_starts
            .get(line as usize + 1)
            .map(|&s| (s as usize).saturating_sub(1))
            .unwrap_or(self.text.len());
        let slice = self.text.get(line_start as usize..line_end).unwrap_or("");
        let mut cur_utf16 = 0u32;
        for (byte_idx, ch) in slice.char_indices() {
            if cur_utf16 >= col_utf16 {
                return line_start + byte_idx as u32;
            }
            cur_utf16 += ch.len_utf16() as u32;
        }
        line_end as u32
    }
}

/// Owns the text and display name of every loaded source file.
#[derive(Default)]
pub struct SourceMap {
    pub files: Vec<SourceFile>,
}

impl SourceMap {
    /// Registers a source file.
    pub fn add(&mut self, name: impl Into<String>, text: impl Into<String>) -> FileId {
        self.files.push(SourceFile::new(name.into(), text.into()));
        FileId(self.files.len() as u32 - 1)
    }

    pub fn get(&self, id: FileId) -> &SourceFile {
        &self.files[id.0 as usize]
    }

    pub fn find_by_name(&self, name: &str) -> Option<FileId> {
        self.files
            .iter()
            .enumerate()
            .find(|(_, f)| f.name == name)
            .map(|(i, _)| FileId(i as u32))
    }
}
