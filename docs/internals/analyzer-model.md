# Analyzer model (src/analyzer.rs)

Walks each function body in order with `origins: LocalId -> Option<Origin>`.
- `Origin::Stack { local, depth, span }` from `&local` or `&StructLit{..}`; `Global`; `External` (params, call results).
- `origin_of(expr)` propagates through locals, by-value struct fields, struct literals, casts, `??`; reading through a pointer yields no origin.
- `target_depth(place)`: local → its depth; through a pointer → depth of the pointer's stack origin, else long-lived (None); globals/C values → None.
- Error E0515 when a returned value has a Stack origin; E0597 when storing a Stack origin whose depth is deeper than the target's (or target is long-lived).
- Flow-insensitive per walk order (last write wins), no branch merging. Known gap: callee storing a pointer param into another param's pointee (needs lifetime annotations).
- Mutability via `place_mutability(expr)`; nullability via `null_check` on deref, field access and method receivers.
