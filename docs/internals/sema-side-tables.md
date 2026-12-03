# Sema side tables (binder output)

The binder never mutates existing AST nodes (it only appends cloned generic instances and synthesized decls). It produces `Sema`:
- `types: TypePool` (interned `Type`; fixed ids ERROR, VOID, BOOL, INT, STRING, NULL, C_UNKNOWN, F64, U8, USIZE, ARENA).
- `funcs: Vec<FuncInfo>` (Vex and imported C functions; C ones created lazily, `decl: None`; `generic` definitions, `inst` instances), `structs`/`enums` (incl. generic instances, attributes and synthesized entry structs), `struct_order` (by-value dependency order for C), `globals`, `locals` (with scope `depth`, used by escape analysis).
- `module_items[ModuleId]: name -> Item {Func, Struct, Enum, Global, Module, CNs, Iface, Attr}`; imports are items too.
- Per-expression: `expr_ty[ExprId]`, `expr_res[ExprId]` (`Res::Local/Global/Func/CValue/Namespace/EnumVariant`).
- `method_calls[call ExprId] -> MethodCall { func, adjust: RecvAdjust }` for `recv.m()` sugar; `iface_calls` (dynamic dispatch), `bound_calls` (methods on type parameters in generic bodies), `reflects` (`@collect` / `@fields`).
- `coercions[ExprId]` (string literal → C `char*`, array → slice, struct pointer → interface), `stmt_local[StmtId]` (var decls and `if` unwraps), `param_locals[DeclId]`.
- Generics: `type_params`, `generic_params[decl]`, `ifaces`, `impls[struct]`, `attributes`, `decl_attrs`, `field_attrs`, `collected[attr]`, `inst_of`/`insts`/`func_insts`, `synthetic_decls`.

Scope depth convention (must match between binder and analyzer): params are depth 1; every `{}` block, every non-block if/while/defer body, and an `if (T* x = ...)` unwrap scope add 1.

Type leniency: `Type::Error` and `Type::CUnknown` are compatible with everything to avoid cascades and to allow untyped C macros.
