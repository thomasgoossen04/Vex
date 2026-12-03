# ECS package (pkgs/ecs, opt-in `vex_packages = ["ecs"]`)

Pure Vex, no compiler support. Design decisions:
- The user's `World` struct is the registry: one `ecs.Entities` field plus `Table<T>` fields. World-wide ops
  (`create_world`, `despawn`, `destroy_world`) walk `@schema(W, table_field, entities_field)` (private marker
  attributes; attr slot 0 = table, 1 = entities) through struct fields and fixed arrays.
- `Table<T>` is only a typed view over a non-generic `RawTable` (its sole field, offset 0), so the walk can
  remove/destroy rows without knowing `T` (generic functions cannot be function pointers, E0843). `add`
  records `stride`/`align`; rows move with `bytes.copy`.
- `EntityState` is heap allocated so tables can point at it although the world is returned by value. It supplies
  the allocator and lets `add` panic on dead entities (otherwise ghost rows that systems would iterate).
- No scheduler: a phase is a `scope` of `spawn`s; E0903 on `&mut w.table` arguments is the race check.
- Not done: archetypes, change detection, events, command buffers, saving a world with `std.pack`.
- Tests: `pkgs/ecs/tests` (run by `ecs_package_tests_pass` in src/tests.rs); example `examples/ecs` (with `gpu`).
