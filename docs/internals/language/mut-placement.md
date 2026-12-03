# Where `mut` goes

- `mut T x` — mutable binding. For pointer types, a leading `mut` also makes the first-level pointee mutable: `mut Player* p` = C `Player* p`.
- `T* mut name` / `N? mut cur` — mutable binding only, read-only pointee (C `const T* p`). Added in Milestone 1 because otherwise a reassignable cursor over read-only data (`cur = cur.next`) could not be written.
- In type positions without a binding (fields, return types) `mut T*` is pointer-to-mutable; struct fields themselves are never `mut`.
- Parser: `parse_type` returns `(TypeExprId, leading_mut)`; `binding()` sets `mutable = leading_mut || eat(mut)` after the type; `looks_like_decl` accepts `Type [*?]* [mut] Ident`.
