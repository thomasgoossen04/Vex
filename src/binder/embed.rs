//! `@embed` / `@embed_dir` typing. Part of the binder: files were already resolved and checked by
//! `embed::resolve_all` (the driver), so this only validates `align:`, picks the result type and
//! records `Sema::embed_uses`. The C emitter lowers the uses to `#embed` arrays.

use super::*;
use crate::embed::Embedded;

/// Largest `align:` accepted by `@embed` / `@embed_dir`.
const MAX_EMBED_ALIGN: u64 = 4096;

impl Binder<'_> {
    /// The built-in `EmbedFile { string name; u8[] data; }` element type of `@embed_dir`.
    pub(super) fn embed_file_struct(&mut self, span: Span) -> DeclId {
        if let Some(d) = self.sema.embed_file_decl {
            return d;
        }
        let bytes = self.sema.types.slice(TypePool::U8, false);
        let fields = [("name", TypePool::STRING), ("data", bytes)];
        let d = self.synth_struct("EmbedFile", "EmbedFile", "vx_EmbedFile", self.module, &fields, span);
        self.sema.embed_file_decl = Some(d);
        d
    }

    /// `@embed("f")` → `string` where a `string` is expected (UTF-8 checked later), else read-only `u8[]`;
    /// `@embed_dir("d")` → `EmbedFile[]`. Unresolved paths (already reported) type as errors.
    pub(super) fn embed_expr(&mut self, e: ExprId, path: &str, align: Option<(u64, Span)>, dir: bool, expected: Option<TypeId>) -> TypeId {
        let span = self.ast.expr(e).span;
        let align = match align {
            Some((n, aspan)) if !n.is_power_of_two() || n > MAX_EMBED_ALIGN => {
                self.err(Diagnostic::error("E0853", format!("invalid embed alignment `{n}`"), aspan, format!("must be a power of two between 1 and {MAX_EMBED_ALIGN}")));
                1
            }
            Some((n, _)) => n,
            None => 1,
        };
        let res = self.sema.embeds.resolved.get(&(span.file_id, path.to_string(), dir)).cloned();
        let result = if dir {
            let d = self.embed_file_struct(span);
            let et = self.sema.types.intern(Type::Struct(d));
            self.sema.types.slice(et, false)
        } else if expected == Some(TypePool::STRING) {
            TypePool::STRING
        } else {
            self.sema.types.slice(TypePool::U8, false)
        };
        let use_ = match res {
            Some(Embedded::File(i)) => {
                let as_string = result == TypePool::STRING;
                if as_string {
                    self.sema.embeds.utf8_uses.push((i, span));
                }
                self.raise_embed_align(i, align);
                EmbedUse::File { file: i, as_string }
            }
            Some(Embedded::Dir(i)) => {
                for (_, f) in self.sema.embeds.dirs[i].clone() {
                    self.raise_embed_align(f, align);
                }
                EmbedUse::Dir(i)
            }
            None => return TypePool::ERROR,
        };
        self.sema.embed_uses.insert(e, use_);
        result
    }

    fn raise_embed_align(&mut self, file: usize, align: u64) {
        let f = &mut self.sema.embeds.files[file];
        f.align = f.align.max(align);
    }
}
