# Generics, interfaces and reflection in the binder

Code: `src/binder/generics.rs`, `src/binder/reflect.rs` (child modules of `binder`, same `Binder`).

## Monomorphization model: check once, clone per instance
- A generic definition is type-checked once with each type parameter as `Type::Param(i)` (`Sema::type_params[i]` = name, owner decl, interface bounds). `Binder::type_env` maps parameter names to types while resolving `TypeExpr`s.
- Only bound-interface methods may be called on `T` (`bound_calls`), so instances cannot fail in new ways. Operators on `T` need a built-in operator bound (`TypeParamInfo::ops`: `eq` < `ord` < `num`, checked in `param_binary`; only literals 0/1 adapt to `T: num`; only primitives satisfy them).
- Generic **structs/enums**: `instantiate_type(origin, args)` creates an instance decl (`inst_of`, `insts`) with its own StructInfo/EnumInfo (fields resolved with the substitution). Args with params = "abstract" instance (`generic: true`, never emitted). Types stay `Type::Struct(inst_decl)`, so the emitter/field access need no substitution logic.
- Generic **functions**: `generic_call` infers type args (explicit, receiver, non-literal args, then literals; `unify` binds only the callee's own params) and, when concrete, `instantiate_func` creates a FuncInfo (`inst: Some((origin, args))`, c_name `mod_f__int`) plus a reserved decl. `bind()` then runs rounds: `materialize` deep-clones the body into the AST (`AstPool::clone_func_decl`), `check_instance` checks it with concrete types (methods via bounds may be private: `in_instance`). Stops after 64 rounds (E0834).
- Methods are keyed by the generic origin (`Sema::origin`) so `List<int>.push` finds `push<T>(mut List<T>* self, ...)`.

## Reserved decl ids (gotcha)
Instances and synthesized structs (`Attr.Entry`, `Attr.Field`, `FieldInfo`) get DeclIds beyond `ast.decls.len()` during a round and are appended by `materialize` afterwards. Inside the binder never call `ast.decl(d)` on a possibly-synthetic id: use `Binder::decl_span(d)` (maps to origin). They are in `Sema::synthetic_decls`; the analyzer skips them (it analyzes the generic definition), LSP only walks module decl lists.

## Coercions (gotcha)
Whenever an already-typed expression flows into a typed slot, call `check_coerce(e, actual, expected)` instead of bare `compat()`: it records `Coercion::ToIface` / `ArrayToSlice`, which the emitter needs (missing it produced invalid C for `??` and array literals of interfaces).

## Interfaces
`Type::Iface { decl, mutable, nullable }`; `mut Iface` comes from `TypeExprKind::Mut` (parser wraps a leading `mut` on a non-pointer type). `struct S : I` is checked in `check_impls` → `Sema::impls[S] = [ImplInfo { iface, methods }]` (vtable order). Calls on interface values → `iface_calls`. Same-named methods of different types are allowed in one module (`register_func` gives them `mod_Type_method` C names).

## Attributes
Attributes are also structs (`Sema::structs`) plus `AttrInfo`. Uses are checked in `check_decl_attrs` (start of `check_bodies`) → `decl_attrs` / `field_attrs`; `finish_reflection` fills `collected` (module + source order). `@collect`/`@fields` expressions → `Sema::reflects`.

## Schemas (`@schema(T, A..)`, `src/binder/schema.rs`, `src/c_emitter/schema.rs`)
- `ExprKind::Schema { ty, attrs }` → `Binder::schema_expr`: builds a `SchemaTable` (`Sema::schemas`, deduplicated by root type + attribute list) depth-first from `T` with memoization (recursive types point back to earlier rows); a struct's field block / an enum's variant block is reserved before recursing so it stays contiguous. `Reflect::Schema(idx)` marks the expression.
- In a generic definition `T` is `Type::Param` → only the `Schema` type is returned; each instance (cloned body checked with concrete types) records its own table. This is what makes `pack.schema_of<T>()` work.
- Layout is NOT computed in Rust: the emitter writes `sizeof` / `alignof` / `offsetof(Container, data.Variant.field)` into the rows. Consequently layout hashes are computed at run time by std (`pack.layout_hash`).
- Attribute values: one static `const A vx_schema_<i>_a<k>[1]` per use plus `const void* vx_schema_<i>_p[]` (types first, then fields, `n_attrs` slots each); `SchemaType.attrs` / `SchemaField.attrs` are `void?[]` slices into it. The built-in structs come from `schema_structs` (like `FieldInfo`, nameable as `Schema`, `SchemaType`, ... when not shadowed).
