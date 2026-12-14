---
name: writing-vex
description: Everything needed to write correct Vex (.vx) code - syntax, semantics, types, built-ins, std API, diagnostics and the vex/vmm CLI. Use whenever writing, editing or reviewing .vx files, spec/tutorial snippets or std code.
---

# Writing Vex code

Vex compiles `.vx` → C23. It looks like C but has its own rules; do NOT assume C, C++, Rust or Zig
semantics. This skill is the working summary; the language reference in `spec/` (repo root, one chapter per
topic; `vex docs` shows it with the std docs) is authoritative: read the relevant chapter when
something here is not enough.

## Workflow

- Installers and `vexup install/update` install pinned Zig by default (`--no-zig`, PowerShell `-NoZig` to skip).
  With `CI=true` or `CI=1`, builds download missing Zig automatically. Use `--cc clang` or `VEX_CC=gcc`
  for a system compiler with C23 `#embed` support (clang 19+ or gcc 15+).

- Single file: `vex check f.vx` (diagnostics only, fastest), `vex run f.vx`, `vex test f.vx [--filter s]`,
  `vex emit f.vx` (see the C). In this repo use `cargo run -- <cmd>` or `target/debug/vex`.
- Package (`vmm.toml` + `src/main.vx` or `src/lib.vx`): `vmm check | run | test [filter] | build [--shared]`.
  `vmm build` of a library package (no `src/main.vx`) produces the static library `target/<profile>/lib<name>.a`, or a shared library (`lib<name>.so` / `lib<name>.dylib` / `<name>.dll`) with `--shared`, `[package] lib_kind = "shared"`, or automatically when the library uses `py module`. `vex build --shared file.vx` also emits a shared library.
  `vmm test --no-run [--target t]` builds the test runner without running it (cross targets).
  Release builds (`--release`) optimize per `[release] optimize = "balanced" | "speed" | "size" | "build_time"`
  in `vmm.toml` or `--optimize MODE` (`vex` and `vmm`): `balanced` (default) = parallel per-module units at `-O2`
  + ThinLTO, `speed` = one translation unit at `-O3`, `size` = `-Os` + LTO + linker dead-code removal,
  `build_time` = `-O1` units without LTO.
  `[[runtime_libs]]` entries (`name`, optional `os`, `search` dirs relative to the manifest or `$VAR/...`, `required`) make `vmm build|run|test` copy a dlopen'ed shared library next to the executable; the `gpu` package uses it to ship MoltenVK on macOS when installed.
- `vmm.toml` native code: `[cpp] sources = ["native/x.cpp", "vendor/src/*.cpp"]` are compiled into the program (cached; `.c` entries as C); `[cpp] link_file = "path"` adds linker arguments (one per line, written by a `[[pre_build]]` script, which gets `VMM_TARGET`, `VMM_TARGET_OS`, `VMM_TARGET_ARCH`). `[features]` are build-wide; `default` may name a dependency's feature to switch it on, and `[feature.<name>.c]` / `[feature.<name>.cpp]` apply only while it is on. `uic`'s `html` feature (`[features] default = ["html"]`) renders HTML natively with litehtml in `uic.webview`.
- Docs (HTML): `vex docs` opens the HTML docs (std + tutorial + language reference, or the current package);
  `vex doc [dir|file.vx|--std] [--private] [--link TITLE=HREF[=TEXT]] [-o f.html]` / `vmm doc [--open]` write them.
- Docs (terminal query — use this before guessing std/package APIs or language rules):
  - `vex docs list [pkg|spec|guides|tutorial]` — list available packages (`std`, bundled `pkgs/*`, current project & its `vmm.toml` dependencies), spec chapters, guides, and tutorial lessons.
  - `vex docs search <query> [--pkg PKG] [--kind KIND] [--limit N] [--private]` — search modules, structs, enums, variants, functions, methods, spec chapters, guides, and tutorial lessons.
  - `vex docs show <path> [--private]` — print full signatures, fields/variants/methods, doc comments, and examples for a module (`std.collections.map`), item (`std.collections.map.Map`), member (`std.collections.map.Map.put`), spec (`spec:generics` or `spec:generics/bounds`), guide (`guide:web/routing-and-json`), or tutorial (`tutorial:memory-and-safety`).
- AI agent setup: `vmm ai-setup [--agent all|agents|claude] [--global] [--no-instructions] [--dir DIR]` installs this skill and `building-vex-desktop-apps` under `.agents/skills/` and/or `.claude/skills/` and adds a pointer block to `AGENTS.md` / `CLAUDE.md`.
- Doc tests: every ```vex block in a `///` comment is a test: `vmm test --doc`, `vex test --doc [dir|--std]`.
  The documented module is auto-imported (`import a.b;` + `import a.b.*;` unless the block imports from it);
  `import` lines stay imports, the rest is a test body; `# ` lines are hidden setup; ```vex no_run /
  ```vex ignore; a block starting with `module` is only compiled.
- CLI feedback flags (both `vex` and `vmm`): `-q`/`--quiet` (suppress status/progress), `-v`/`--verbose` (show build steps & underlying commands), `--timings` (per-phase timing breakdown).
- Always run `check` (or `test`) after writing code and fix every error AND warning.
- Look at `examples/*.vx`, `std/src/*.vx`, `std/tests/*_test.vx` for idiomatic real code.

## File skeleton

```vex
module game.player;              // first line of every file; must match path: game/player.vx
@c_import("stdio.h") as c;       // C header → namespace `c` (alias required)
@cpp_import("engine.hpp") as cpp;// C++ header → namespace `cpp` (alias required)
import std.fmt;                  // standard library is always available
import game.math;                // use as math.Vec2, math.add(..)
import game.math as m;           // m.Vec2
import game.math.Vec2;           // Vec2 directly (pub items only)
import game.combat.*;            // every pub item of game.combat

pub struct Player { pub int hp; int secret; }   // private by default; pub per item AND per field
int main() { return 0; }                        // entry: `int main()` in the entry module
```

- Declaration order doesn't matter (no forward declarations, no headers).
- Under vmm: `import pkg;` → `<pkg>/src/lib.vx`, `import pkg.sub;` → `<pkg>/src/sub.vx`.
- An import never referenced warns W0006. `pub import a.b;` marks it as intentional (e.g. a package root
  `lib.vx` pulling in every submodule) and is never reported; it does **not** re-export anything.
  Standard library (`std` is implicit): prefer `import std.core.*;` by default so `Option<T>`,
  `Result<T, E>`, `Status<E>`, `some`, `none`, `ok`, `err` need no `core.` prefix.
  Exception: `import std.core.*;` brings in `core.map` (Option/Result `map`), which clashes with
  `import std.collections.map;` (E0428) — in files using `std.collections.map`, use `import std.core;`
  or alias the map module (`import std.collections.map as hmap;`).
- `///` doc comments go directly before a documentable item (W0003 otherwise). `//` and `/* */` are comments.
  They are Markdown: `` `Name` `` / `[Name]` link to items, `[text](spec:<chapter>[/<section>])` links into the
  language reference.

## Types

`void bool int/i32 uint/u32 i8 i16 i64 u8/byte u16 u64 usize isize f32/float f64/double char string`
- `string` = immutable `{ptr: u8*, len: usize}`, NOT NUL-terminated in general; `==` compares contents.
- `T*` read-only pointee, `mut T*` writable pointee; both non-null. `T?` nullable pointer.
- `T[N]` / `[N]T` fixed array (value type, `.len`); `T[]` read-only slice, `mut T[]` writable slice.
- `Arena` built in. `fn(A, B) -> R` function pointer (no closures). Plain structs whose fields are all `eq` support `==` / `!=` and `assert_eq`.
- `[pub] distinct Name Base;` declares a zero-cost nominal type over a numeric type or `bool` (E0416 otherwise). Keeps the base operators and `eq`/`ord`/`num` bounds (`Map` key, `sort`), allows methods in its defining module (E0593), accepts untyped literals, and requires `as` to convert to/from `Base` or to index arrays/slices (`xs[id as usize]`).
- Built-in SIMD vectors: `f32x2/4/8`, `f64x2/4`, `i8x16`, `i16x8`, `i32x2/4/8`, `i64x2/4`, `u8x16`, `u16x8`, `u32x2/4/8`, `u64x2/4` (`f32x4(a,b,c,d)`, `.zero()`, `.splat(x)`, `.load(p)`, `.load_slice(s, off)`, `.store(p)`, `.store_slice(s, off)`, `.min/.max/.abs/.sqrt/.sum`, `mask.select(t, f)`, `.swizzle(...)`, `.shuffle(o, ...)`, `v[i]`, `.len`; comparisons return signed integer mask vectors; `std.math` uses `std.math.backend.simd` on `x86_64`/`aarch64` unless `-D VEX_MATH_BACKEND=scalar`).
- `var x = e;` infers (locals only). No `auto`, no `const` keyword, no `typedef`, no `unsigned`.
- An integer literal with no expected type is `int`: `for (_ in 0..(1 << 40))` overflows silently (the loop runs 0 times); write `(1 as u64) << 40` or use a typed bound.
- Shifts have the left operand's type: `i64 big = 1 << 40;` is a 64-bit shift (the count's type never matters).
  The count is taken modulo the width (`u32 << 33` shifts by 1; types narrower than 32 bits shift as 32-bit, so `u8 >> 8` is 0).
- Integer overflow wraps (two's complement, every build; use `math.checked_add` etc. to detect it). Integer
  `/` and `%` by zero panic, as does `MIN / -1`; float → integer `as` saturates (NaN → 0); never C undefined behaviour.
- Implicit conversions only: same-sign widening, unsigned→wider signed, `f32→f64`, `mut T*→T*`,
  `T*→T?`, `null→T?`, `T[N]→T[]`, `mut T[]→T[]`, `T*→void*`. Literals adapt to the expected type.
  EVERYTHING else needs `as`: `n as int` (usize→int), `x as f64`, `i as usize`.
  Pointer casts: `p as mut T*` (pointer→pointer), `p as usize` (address, e.g. for alignment math).
  There is no integer→pointer cast (E0605).

## Mutability (most common source of errors)

```vex
int x = 5;                 // immutable; must be initialized
mut int y;                 // mutable; zero-initialized if no initializer (not for types holding a
                           // non-null pointer/interface/fn pointer, e.g. `mut List<int> xs;` is E0381)
mut Player* q = &mut pl;   // reassignable AND writes through (pl must be `mut`)
Player* p = &pl;           // fixed binding, read-only pointee
Player* mut cur = &pl;     // reassignable cursor, read-only pointee (mut AFTER the type)
```
- `&x` → `T*`; `&mut x` → `mut T*`. Call sites must write `&mut` explicitly for `mut T*` params.
- Struct fields are never declared `mut`; a field is writable when the containing value is.
- Globals: `mut int counter = 0;` / `f32 SPEED = 2.5;` (initializers must be constant).

## Functions, methods, structs

```vex
struct Vec2 { pub f32 x; pub f32 y; }
Vec2 add(Vec2 self, Vec2 o) { return Vec2 { x: self.x + o.x, y: self.y + o.y }; }
void scale(mut Vec2* self, f32 k) { self.x *= k; self.y *= k; }   // first param named `self` = method

mut Vec2 v = Vec2 { x: 1 };    // literal: Name { field: value }; omitted fields are zero
v.scale(2);                    // receiver auto-referenced; v must be mut for a `mut Vec2*` receiver
v = v.add(Vec2 { y: 1 });
```
- Empty structs may end with `;` instead of `{}` (`struct Impl : I;`, still built with `Impl {}`).
- Methods are free functions; there are no `impl` blocks, classes, constructors or overloading
  (different types may share a method name, provided both declarations are methods with `self` first).
  A method must be declared in the SAME MODULE as its type (E0593): to add behaviour to another module's
  type (incl. std's `List`), write a plain function without `self` and call it `f(&x)` / `mod.f(&x)`.
  Field access auto-derefs: `p.x` on a pointer.
- Associated functions (`Ret Type.name(params)`) attach static-style functions to a struct, enum or
  `distinct` type in the same module (E0593; no `self`, E0424), called as `Type.name(args)` (or
  `Box<T>.create(x)` / `Box.create<T>(x)` for generics). Importing the type brings its `pub` associated
  functions with it without importing the module separately.
- No default arguments, no varargs in Vex functions (C varargs only via `@c_import`).
- Non-void results must be used or discarded: `_ = f();` (W0002). Every path of a non-void fn must return (E0318).

## Statements and expressions

- `if (c) {..} else if (c) {..} else {..}` — parentheses REQUIRED; braces optional for a single statement.
- Conditions must be `bool`: write `p != 0`, `n > 0`; no int/pointer truthiness.
- `while (c) {..}`, `break;`, `continue;`, `return e;`, `defer stmt;` (runs at block exit, reverse order), `errdefer stmt;` (runs only when the enclosing `Option`/`Result`/`Status` function exits with a failure; E0884 otherwise), `with place = expr;` (scoped assignment: saves `place`, assigns — `+=` etc. allowed — and restores on block exit; E0806 on non-place/`atomic<T>`, E0805 inside `defer`).
- `for (i in 0..n)` (half-open; a literal bound takes the other's type: `0..xs.len` is usize), `for (x in items)`, `for (i, x in items)` (i is usize),
  `for (mut p* in items)` / `for (i, mut p* in items)` (pointer to element, write `*p = ..`),
  `for (mut int i = 0; i < n; i += 1)`.
- `try` and `catch` are keywords (see Error handling below).
- NO `++`/`--` (use `+= 1`), no ternary `?:`, no `switch`, no `goto`, no `do/while`, no comma operator.
- Operators: C set plus `as` (cast) and `??` (null fallback). Assignment is a statement.
- Literals: `42 0xFF 0b1010 1_000 1.5 1e9 'a'`(u8) `"text\n"` `true false null`.

## Enums and match

```vex
enum Color { Red, Green = 10, Blue }
enum Shape { Circle { f32 r }, Rect { f32 w, f32 h }, Point }   // tagged union

Shape s = Shape.Circle { r: 1 };   // payload variants need { .. } (E0063)
match (s) {
    Shape.Circle { r } => return r * r,      // bind any subset of fields by name (no `field: alias` renaming!)
    Shape.Rect => return 0,                  // or no bindings
    else => return 1,                        // required unless exhaustive (E0810)
}
```
- Arms end with `,` or `;`; an arm body is one statement/expression or a `{ block }`.
- `match (&s)` / `match (&mut s)` (or a pointer value) binds fields as `T*` / `mut T*` (no copy).
  Don't use such a binding after assigning `s` (or `*p`), taking `&mut s` or calling a mutating method on
  it in the same arm: the variant may have changed (E0595).
- **Important (`break` inside `match`):** `match` lowers to a C `switch`. A `break;` inside a `match` arm
  only breaks out of the `switch`, NOT an enclosing `while`/`for` loop! To exit a loop from a `match`,
  set a `mut bool done = true;` flag or check `if (opt.is_none()) break;` before the `match`.
- Use `match` for enums; for `bool` and integers use `if`/`else if`.

## C++ interop (`@cpp_import`)

- `@cpp_import("header.hpp") as cpp;` parses a C++ header (default `-std=c++20`, configurable under `[cpp]` in `vmm.toml`: `std`, `include_dirs`, `lib_dirs`, `libs`, `cxxflags`, `pkg_config`) and auto-generates an `extern "C"` shim compiled with `zig c++` / `clang++`.
- Nested namespaces use dotted paths (`cpp.engine.math.Vec2`, `cpp.engine.Mode.Fast`).
- POD structs work by value (struct literals + field access). Opaque/non-trivial classes use `T.new(...) -> mut T*` and `obj.delete()` (or factory functions returning `T?` / `mut T?`).
- Instance methods (including `virtual` and inherited base-class methods), `static` methods, overloads, default arguments, `T&` (`mut T*`), `const T&`, `enum class`, concrete `using`/`typedef` template aliases, and `std::string` / `std::string_view` ↔ Vex `string` are bridged automatically.
- C++ exceptions are caught at the shim boundary and turned into Vex panics. Forbidden in `gc` modules (E0952).

## Error handling: `try`, `catch`, `??` (spec/25-error-handling.md)

Failures are `Option<T>` / `Result<T, E>` / `Status<E>` values from `std.core` (no exceptions). Prefer these
over hand-written `if (r.is_err()) return err(r.unwrap_err()); T v = r.unwrap();`:

```vex
u64 p = try parse_port(text);                          // Ok/Some payload, else RETURN the failure
try out.append(b);                                     // Status: statement form
u64 n = string.parse_u64(s, 10) catch return err(MyError.BadNumber);   // handle/convert in place
int v = load(path) catch (e) { log.err(io.error_name(e)); return 1; }   // block handler, `;` optional
u64 x = string.parse_u64(s, 10) catch continue;        // skip in a loop (also inside `parallel for`)
string home = os.env("HOME") ?? "/tmp";                // default value (rhs lazy); `opt ?? other_opt` stays Option
```
- `try` on `Option` needs a function returning some `Option<U>`; on `Result<T, E>`/`Status<E>` a function
  returning `Result<U, E>` or `Status<E>` with the SAME `E` (E0881; no implicit conversion: use
  `catch (e) return err(convert(e));`). Not in `void` functions or tests (E0881: use `.unwrap()`/`.expect()`).
- `try` is a prefix operator binding like unary `-` (`try f() + 1` = `(try f()) + 1`); `catch` binds loosest
  (below `??`), so `x = f() catch return 0;` works.
- `catch` handler: `{ block }`, `return [v]`, `break`, `continue`, `panic(msg)`; it must never fall through
  (E0883; a `break` inside a `match` doesn't count). `catch (e)` binds the error; not on `Option` (E0880).
- Not allowed (E0882): `while` condition, C-style `for` header, right side of `&&`/`||`/`??`, assertions,
  global initializers. `try` in `defer` is E0805, in a `parallel for` body E0906. Pull it into its own statement.
- `??` on a `Status` is E0880. `try`/`catch` operands that are not Option/Result/Status are E0880.
- `errdefer stmt;` cleans up resources only on failure exits (`try` failure or returning `Err`/`None`), interleaved with `defer`/`with` in reverse order; normal block exit, `break`, `continue` discard it. Only valid in functions returning `Option`/`Result`/`Status` (E0884); not inside `defer`/`errdefer` (E0805) or `parallel for` (E0906).

## Null safety

```vex
Player? t = find();                      // C pointers from @c_import are nullable too
if (Player* p = t) { use(p); }           // unwrap; `if (var p = t)`, `if (mut Player* p = mt)`
Player* q = t ?? &fallback;
```
`T?` cannot be dereferenced, field-accessed or used as receiver (E0801). Return `null` for "none".

## Strings, arrays, slices

```vex
int[4] a = [1, 2, 3, 4];     // fixed array; [N]T also works
int[] s = a[1..3];           // range slice; arrays coerce to slices
                             // a range slice is always read-only `T[]`, even of a `mut T[]`:
                             // for a writable sub-slice use `@slice(&mut buf[lo], hi - lo)`
mut u8[64] raw;
mut u8[] whole = &mut raw;   // `&mut arr` → `mut T[]` of the whole array (also works for generic `mut T[]` params)
string name = "vex";         // s[i] is u8, bounds-checked; for (ch in name) {}
```
- Note: `s[i]` on a `string` lowers to `vx_string_at(s, i)` (an rvalue `u8`), so you cannot take `&s[i]`;
  convert via `u8[] b = string.as_bytes(s);` first and take `&b[i]`.
- No `+` string concatenation operator. Format strings with `std.fmt` (`fmt.format`, `fmt.bufprint`, `fmt.println`),
  `std.string.builder.StringBuilder`, or `string.format(&mut arena, "fmt %d", x)`.
- Print with `fmt.println("x = {}", [fmt.i(x as i64)])` or `io.println("plain string")`.
- When calling C varargs (`printf`): a Vex `string` / struct cannot go through C varargs (E0617);
  pass `"%.*s", s.len as int, s.ptr`. Only string LITERALS convert to `char*`.

## Memory

- No GC (except in `gc module` files, see below), no `malloc` wrappers, no destructors. Pair every create with `defer`:
  ```vex
  mut Arena a = Arena.create(4096);  defer a.destroy();
  mut Foo* f = a.alloc<Foo>();  mut int[] buf = a.alloc_slice<int>(64);  a.reset();
  mut Pool<Enemy> enemies = pool.with_capacity<Enemy>(ctx.allocator, 16).unwrap();  defer enemies.destroy();
  Handle<Enemy> h = enemies.spawn(Enemy { hp: 3 }).unwrap();
  if (mut Enemy* e = enemies.get_mut(h)) { e.hp -= 1; } // @borrow: T? / mut T?
  _ = enemies.despawn(h);                               // returns bool
  ```
- Escape analysis rejects: returning/storing pointers to locals (E0515/E0597), returning or storing
  allocations from a LOCAL arena (E0598; take `mut Arena*` as a parameter instead), using arena data
  after `reset`/`destroy` (E0591), storing/returning `@borrow` pointers or using them after mutating their owner (E0595).
  Loop bodies count as running twice: a pointer used at the top is stale if the end of the body resets/mutates its owner.
  After `if`/`match`/loops a pointer may hold what any branch assigned (branches are merged).
- Calls are checked against inferred per-function summaries (no annotations): passing `&local` (or an
  arena/`@view`/`@borrow` pointer) to a function that stores that parameter in a global/heap/`ctx` is
  E0597/E0598/E0595 (the error shows the chain); one that stores it behind another argument
  (`list.push(&x)`, `*out = p`) requires it to live as long as that argument's target; a function that
  returns its argument passes the argument's origin through (`return ok(list.items())` is E0595 like
  `return list.items()`; use `take_items()`). A `@view`/`@borrow` function may return a borrow of its own
  first parameter (`@view Result<string, E> join(mut StringBuilder* out, ..) { ..; return ok(out.view()); }`).
  Hover / `vex docs` show each function's summary ("`p` escapes (stored into `G`)").
- Collection views (`list.items()`/`items_mut()`, `map.entries()`, `set.items()`, `sparse_set.keys()`, `sb.view()`) are
  `@view`: keep them in a LOCAL (`int[] mut v = xs.items();`), never return them or store them in a field/global, and
  re-fetch after any mutation of the owner (`v = xs.items();`; E0595). Element pointers (`get`, `first`, `pool.get_mut`)
  are stricter `@borrow`: inline or `if (var p = ...)` only. To return a list's elements, move them out:
  `return xs.take_items().unwrap();` (owned `mut T[]`, free with `mem.free_slice(alloc, s)`); for a builder, `sb.finish()`.
- **AI agents MUST annotate with `@borrow` / `@view`.** Whenever you write or change a function that returns a
  pointer or slice into its first parameter (the receiver, e.g. `return &mut self.field;` or a slice of its
  buffer), put `@view` or `@borrow` on it. Without the annotation the compiler lets callers keep using the result
  after the owner is mutated; a doc comment saying "borrowed" enforces nothing.
  - `@view`: callers may keep the result in a local until the owner is mutated (whole buffers, long-lived
    sub-objects such as a backend's device).
  - `@borrow`: stricter, inline or `if (var p = ...)` only (element pointers such as `get`, `first`).
  ```vex
  @view
  pub mut gpu.Device* device(mut Backend* self) { return &mut self.dev; }
  ```
  After adding or reviewing such code, check every new function returning a pointer or slice for a missing annotation.
- Return structs by value freely; return pointers only to globals, params' data, or caller arenas.
- Raw memory / generic allocators: `@sizeof(T)` / `@alignof(T)` give `usize` (work on type params in
  generic bodies; not usable as array lengths or in `static_assert`). `@slice(p, n)` turns `mut T*` →
  `mut T[]` (`T*` → `T[]`); cast `void*` first (`@slice(m as mut u8*, n)`), unwrap `T?` first. The
  slice keeps the pointer's arena/stack origin. Functions may return `mut T[]`, `mut T*` or `mut I`.

## Context (`ctx`) and parallelism

- `pub context { int level = 1; Logger? sink = null; }` at module level adds fields to the implicit
  per-thread context; any function uses `ctx.level` (read/assign, permanent). Qualify `ctx.log.level`
  when two modules declare the name (E0909). Initializers are constants (`&global` allowed);
  non-null pointer/interface fields need one (E0900). `temp` is reserved: `ctx.temp` is a built-in
  per-thread `mut Arena*` scratch arena (`string.format(ctx.temp, ..)`, reset it yourself).
- Pointing a context field at a local needs a restore in the same block, else E0597/E0598 — use `with`:
  `with ctx.allocator = &mut arena;` (restores automatically on every block exit).
- Jobs copy the context of the code that starts them; writes inside a job stay in the job.
  ```vex
  parallel for (i, mut p* in ps) { p.pos += p.vel * dt; }    // ranges, arrays, slices, strings
  parallel for (i, x in xs) { out[i] = f(x); }               // out[i] with the loop index only
  mut int total = 0;                                         // reduce: + * min max & | ^ && ||
  parallel for (x in xs) reduce(+: total) { total += x; }
  scope {                                                    // joins every spawn at `}`
      spawn update(&mut world.a);
      var j = spawn sum(data[0..50]);                        // Job<T>; Job (= Job<void>) for void calls
      u64 r = j.wait() + sum(data[50..100]);
  }
  Job<Tex> t = spawn load("x.png");  if (t.done()) { Tex x = t.wait(); }   // detached: wait once
  mut atomic<u64> hits;  hits.add(1);  u64 n = hits.load(MemoryOrder.acquire);
  struct Srv { Mutex<Cache> cache; }
  void h(Srv* s) { mut Cache* c = s.cache.lock(); defer s.cache.unlock(); c.n += 1; }
  ```
- Inside a `parallel for` body only write the element binding, `out[i]` (loop index), `reduce`
  variables, `ctx`, atomics and mutexes; everything else from outside is read-only (E0902). No
  `break`/`return` (E0906). Pass shared state as a read-only pointer (`&world`): atomic and mutex
  methods work through read-only pointers (the variable itself must be `mut`).
- Atomics: integers/`bool`/pointers only; methods only, no operators or plain reads (E0907), never
  copied, not by-value params (E0908). Initialize with `atomic<int> a = 5;` or zero via `mut`.
- `scope` spawns may borrow locals; give each a disjoint place (E0903), don't touch a `&mut`-borrowed
  place until the scope ends or `.wait()` (E0904). Detached spawns (no `scope`) must not borrow locals
  (E0911); a statement-level detached `spawn f(x);` frees itself.
- `lock()` pointers live in a local of the locking block, not after `unlock()` (E0912).
- `VEX_WORKERS=0` runs everything inline (debugging); `Parallel.worker_count()` /
  `Parallel.set_worker_count(n)`.

## Interfaces, generics, function pointers

```vex
interface Shape { f32 area(self); void scale(mut self, f32 k); }
struct Circle : Shape { f32 r; }               // conformance is explicit (generic structs cannot implement interfaces: E0833)
f32 area(Circle* self) { return 3.14 * self.r * self.r; }
void scale(mut Circle* self, f32 k) { self.r *= k; }
Shape sh = &c;  mut Shape ms = &mut c;  Shape? none = null;

T max<T: ord>(T a, T b) { if (a > b) { return a; } return b; }  // bounds: eq | ord | num | plain | interfaces (+)
// `plain`: ints, floats, char, SIMD, arrays/non-empty structs of those (no bool/enum/pointer); for byte reinterpretation
struct Stack<T> { T[8] items; usize len; }
void push<T>(mut Stack<T>* self, T v) { self.items[self.len] = v; self.len += 1; }
Option<int> x = none();                          // type args inferred from the expected type too (with `import std.core.*;`)
var y = none<int>();                             // explicit type args only when nothing gives the type (E0282)

fn(int, int) -> int op = add;                    // only named non-generic functions (E0843 on generics); no lambdas
```
- Generic bodies are checked once: methods on `T` need an interface bound (E0599), operators need
  `eq`/`ord`/`num` (E0369); only literals `0`/`1` adapt to `T`; plain structs whose fields are all `eq` satisfy `eq`.
- Generic call inference order: explicit args, receiver, non-literal arguments, expected type (return
  type in `return f(..)`, declared variable/parameter type), literal arguments.

## Attributes, reflection, embedding, conditional compilation

- Built-in `@borrow` on a function marks its return value as borrowed from its receiver (E0595 if stored, returned, or used after mutating the receiver).
  `@view` is the relaxed form for whole-buffer views: the result may also live in a local of the owner's block (owner must be a local/param/field of one).
- Built-in `@consumes` / `@consumes("param")` on a function marks it as freeing that parameter (first by default);
  `mem.destroy` and `mem.free_slice` have it: using (or freeing) the local again later in the same block is
  E0589. Free with `defer` after the last use.
- Built-in `@noescape` / `@noescape("p", ...)` pins that parameters (all, or the named ones) are never
  stored long-lived (body that stores one: E0590); `@escapes("p", ...)` makes callers treat them as
  stored (E0597 for stack args) even if the body does not yet. Use them on `pub` APIs so body edits
  cannot break callers. std pins the data params of `fs`, `path`, `json`/`toml` parse+decode, `pack`
  encode/decode and `regex.compile` (`@noescape`) and `gc.new` (`@escapes`); not params that reach an
  interface call (an implementation's store would surface as E0590 inside the pinned function).
- Built-in `@auto_pad` on a `struct` aligns `Vec2` to 8 bytes, `Vec3`/`Vec4`/`Mat3`/`Mat4` and the struct itself to 16 bytes (`alignas`), matching GPU `std140`/`std430` without manual `_pad` fields.
- `attribute Cmd for fn(int) -> int { string name; }` + `@Cmd("x") int g(int a) {..}` +
  `for (e in @collect(Cmd)) { e.attr.name; e.func(1); }`; `@fields(S)` lists struct fields. See spec/14-attributes.md.
- `@schema(T)` / `@schema(T, A, B)` → built-in `Schema { SchemaType[] types; SchemaField[] fields; SchemaVariant[] variants; }`:
  the whole type tree of `T` (row 0) with C sizes/offsets, `kind` codes (17 struct, 16 slice, 19 tagged union, ...), `pod`,
  `elem`/`len`, `first`/`count`, and per struct/field `attrs[i]` = pointer to the value of the i-th listed attribute or `null`
  (`if (void* p = f.attrs[0]) { Skip* s = p as Skip*; }`). Works on type parameters inside generic bodies (`@schema(T)` in
  `encode<T>`). `for fn` attributes are E0842. Prefer `std.pack` over hand-written walkers. spec/14-attributes.md "Schemas".
- `string src = @embed("file.txt");` / `u8[] bin = @embed("m.bin", align: 64);` / `@embed_dir("dir")`
  (paths relative to the .vx file, may not leave the package). spec/18-embedded-files.md.
- `@if(target.os == "windows") item`, `@if(build.debug) { stmts } @else { .. }` (no new scope),
  module guard `@if(cond);` right after `module`. Keys: `target.os/arch/abi/pointer_width`,
  `build.debug/release/test`, `vex.version`, `vex.major/minor/patch`, `feature("x")`, `define("X")`. spec/17-conditional-compilation.md.

## Tests and assertions

```vex
test "adds" { assert_eq(add(1, 2), 3); assert(x > 0, "msg"); }
test "crashes" should_panic("div by zero") { _ = div(1, 0); }
static_assert(SIZE % 16 == 0, "aligned");
```
- Tests sit in the same module (can see private items) or under `tests/*.vx`; stripped from normal builds.
- `assert`/`assert_eq` stay on in release; `debug_assert` is stripped in release; `panic("msg")`
  aborts and counts as a return. Assertion conditions must be side-effect free (E0870).

## Module kinds: `clib`, `safe`, `gc` and `compute` modules

A word before `module` picks a module kind (`clib module mylib;`, `safe module app;`, `gc module app;`, `compute module gpu_k;`);
unknown kinds are E0950. Kinds restrict what the module may use (E0952) and may emit extra files. spec/20-module-kinds.md.

```vex
/// Exported to C: `vmm build` of a library package writes lib<name>.a + <c_prefix>.h (vex build: header next to the exe).
clib module geom;

pub struct Point { pub f64 x; pub f64 y; }           // all fields pub -> full layout in geom.h
pub struct Polygon { Point[64] points; usize len; }  // private fields -> opaque `geom_Polygon*` in C
pub enum Metric { Euclidean, Manhattan }             // simple enums only (int32_t + constants)
pub f64 distance(Point a, Point b, Metric m) { .. }  // C name: geom_distance
@c_name("geom_area") pub f64 area(Polygon* self) { .. }  // rename (attribute from the implicit std.clib prelude)
```
- Exported (`pub`) signatures must be C-compatible (E0953): primitives, `string` (`vx_string`), simple
  pub enums and all-pub-field structs of the module by value, pointers to those or to any struct. No
  slices (take `T*` + `usize`), no fixed arrays by value, no tagged unions, interfaces or fn pointers.
- Release/test builds of a program drop functions unreachable from `main` (tree shaking). A Vex function that
  C code calls by name (not via a passed fn pointer) must live in a `clib module`, which is always kept.

```vex
safe module parser;                              // manual memory + threads, but no forged pointers

import std.mem;
@c_import("math.h") as cm;                       // allowed; only plain-data C calls are (cm.sqrt yes, strlen no)

u32 first_word(u8[] data) {
    u32[] words = mem.cast_slice<u8, u32>(data[0..4]);   // instead of @slice / pointer casts; panics on bad len/align
    return words[0];
}
void scratch() {
    mut Arena a = Arena.create(4096);            // arenas only as locals, used via a.alloc/reset/destroy
    defer a.destroy();
    mut int* p = a.alloc<int>();
}
```
- Forbidden in `safe` modules (E0952): `@slice`, pointer -> pointer casts (`p as usize` is fine), C
  functions/values whose types are not all plain data (numbers, bool, enums, structs of them; not variadic),
  `Arena` fields/params/globals/returns, copying a local arena or `&arena`, `ctx.temp`, assigning `ctx`
  fields / `context` blocks, `ArenaAllocator`, `FixedBufferAllocator`, `std.thread.*` (use `scope`/`spawn`). Threads, pointers and heap
  allocation are allowed; calls into normal modules are trusted. Byte views: `mem.bytes_of(&x)`,
  `mem.bytes_of_mut(&mut x)` (T: plain), `mem.cast_slice<T, U>(xs)` / `cast_slice_mut` (both plain).

```vex
gc module app;                                   // `std.gc` is imported implicitly as `gc`

struct Node { int value; Node? next; }
Node? push(Node? head, int v) { return gc.new(Node { value: v, next: head }); }   // never freed
mut u64[] xs = gc.new_slice<u64>(16);            // zeroed
mut List<Node*> l = list.create<Node*>(ctx.allocator);   // ctx.allocator is GC-backed in gc programs
```
- In a program with a `gc module`, every `HeapAllocator` allocation (the default `ctx.allocator`) is
  garbage collected and `free` is a no-op. `gc.collect()`, `gc.set_enabled(b)`, `gc.stats()`.
- Forbidden in `gc` modules (E0952): `@c_import`/C calls, pointer casts (`p as usize`, `p as mut T*`),
  `@slice`, `Arena` and `ctx.temp`, assigning `ctx` fields / `context` blocks,
  `parallel for`/`scope`/`spawn`/`atomic`/`Mutex`, `ArenaAllocator`, `FixedBufferAllocator`. The program
  may not use threads anywhere (E0955). Escape analysis still applies (no pointers to locals escaping):
  allocate with `gc.new` instead. Calling functions of normal modules is allowed.
- Reassignable nullable pointer locals are written `Node? mut cur = head;` (not `mut Node?`, which is a
  mutable pointee).

```vex
compute module vadd;                              // `std.compute` is imported implicitly as `compute`

pub struct Pair { pub i64 a; pub i64 b; }         // shared layout with CPU

@compute.kernel
pub void sum_pairs(Pair[] pairs, mut i64[] out) {
    usize i = compute.global_id(0);
    if (i < pairs.len) out[i] = pairs[i].a + pairs[i].b;
}
```
- `compute` modules compile `@compute.kernel` functions to **OpenCL C** (`.cl`, default) or **CUDA C**
  (`.cu`, via `[compute] backend = "cuda"` in `vmm.toml` or `-D COMPUTE_BACKEND=cuda`) and embed the
  source in the binary. Both runtimes load dynamically (`libOpenCL` / `libcuda` + `libnvrtc`).
- Intrinsics inside `compute` modules: `compute.global_id/global_size/local_id/local_size/group_id/num_groups(dim)`,
  `compute.barrier()`, `compute.atomic_add_{i32,u32,i64,u64}`, `compute.atomic_min_{i32,i64}`,
  `compute.atomic_max_{i32,i64}`, `compute.atomic_cas_{i32,u32,i64,u64}`.
- Forbidden in `compute` modules (E0952): `@c_import`, pointer casts, `@slice`, recursion, `Arena`, `ctx`,
  CPU threads, tagged unions, interfaces. Kernels must be `pub`, return `void`, and take only slices,
  primitives, simple enums or module structs (E0953); calling them directly from CPU is E0954.
- Custom kinds: an emitter program built on `std.emit` (`ModuleEmitter` with `info`, `check`, `emit`;
  `main` returns `emit.run(&mut k)`), mapped in `vmm.toml` `[module_kinds] name = { path = "../kind" }`.

## Standard library (`std.*`)

`std` is always importable in single files and vmm projects; never add it to `vmm.toml`. Opt out with
`[package] std = false` or `vex --no-std`. Optional `[package] vex = ">=0.1.38"` enforces a minimum compiler
version; `[package] toolchain = "0.1.38"` (or `.vex-version`) pins the `vexup` toolchain for a project.

### `std.core`
Default practice: `import std.core.*;` so `Option`, `Result`, `Status`, `some`, `none`, `ok`, `err` are directly in scope without a `core.` prefix (fall back to `import std.core;` or alias `std.collections.map` if both are imported).
`Option<T>` (`None`, `Some { T value }`: `None` is declared first, so zeroed memory such as an omitted struct field or `mut Option<T> x;` is `None`; `some(v)`, `none()`, `.is_some() .is_none()
.unwrap() .expect(msg) .unwrap_or(v) .unwrap_or_else(f) .as_ptr() .as_mut_ptr() .take() .replace(v)
.map(f) .eq(&o) .ok_or(e)`), `Result<T, E>` (`Ok { T value }`, `Err { E error }`; `ok(v)`,
`err(e)`, `.is_ok() .is_err() .unwrap() .expect() .unwrap_err() .unwrap_or() .map() .map_err()
.to_option() .as_ptr() .err_ptr()`), `Status<E>` (`Ok`, `Err { E error }`; no constructor functions:
write `return Status.Ok;` / `return Status.Err { error: e };`; `.is_ok() .is_err() .unwrap() .expect()
.unwrap_err()`), `Ordering`, `cmp min max clamp abs swap exchange`, `I8_MIN … U64_MAX`, `USIZE_MAX`.
- When using `import std.core;` (without `.*`), qualify types and constructors (`core.Status<E>`, `core.Result<T, E>`, `core.Status.Ok`, `core.ok(v)`).
- Methods taking `self` by read-only pointer work on temporaries: `os.env("HOME").is_some()`,
  `make().len2()`. Not when the result could point into the temporary (returns a pointer, slice, string
  or interface, e.g. `builder.create(a).view()`), not in `spawn`, not for `mut self`: E0745, store it first.

### `std.mem` and allocators
- `ctx.allocator` (`mut Allocator`, default global `HeapAllocator`).
- `mem.create<T>(alloc)` / `mem.destroy(alloc, ptr)`, `mem.alloc_slice<T>(alloc, n)` /
  `mem.realloc_slice(alloc, slice, new_n)` / `mem.free_slice(alloc, slice)`. The allocator argument is
  REQUIRED (pass `ctx.allocator` for the default heap): `mem.alloc_slice<u8>(ctx.allocator, n).expect("oom")`.
- `std.mem` has NO byte-copy/fill/compare helpers; use `std.bytes` (`bytes.copy`, `bytes.fill`, `bytes.equal`, `bytes.compare`, `bytes.index_of`, `bytes.index_of_slice`) instead. Compare strings with `==`.
- Alignment: `is_aligned`, `align_down`, `align_up`, `checked_align_up`.
- Byte views (no copy, keep the origin of the argument): `bytes_of<T>(T*) -> u8[]`,
  `bytes_of_mut<T: plain>(mut T*) -> mut u8[]`, `cast_slice<T: plain, U: plain>(T[]) -> U[]`,
  `cast_slice_mut` (panic if the byte length is not a multiple of `@sizeof(U)` or the start is misaligned).
- Allocator implementations (each in its own submodule):
  - `std.mem.heap_allocator.HeapAllocator` (`HeapAllocator {}`); `-D VEX_CHECKED_HEAP` (e.g. `vmm test -D VEX_CHECKED_HEAP`)
    makes it a debugging heap: double free / wrong-size free panic, freed memory poisoned with 0xDE and never reused
  - `std.mem.fixed_buffer_allocator.FixedBufferAllocator` (`FixedBufferAllocator { buffer: &mut storage }`)
  - `std.mem.arena_allocator.ArenaAllocator` (`ArenaAllocator { child: &mut heap }` + `defer a.destroy();`)

### `std.bytes`
- Byte slice helpers: `copy(mut u8[], u8[]) -> usize` (overlap-safe), `fill(mut u8[], u8)`, `equal(u8[], u8[]) -> bool`, `compare(u8[], u8[]) -> Ordering`, `index_of(u8[], u8) -> Option<usize>`, `index_of_slice(u8[], u8[]) -> Option<usize>`.
- Stateless endian primitives: `get_{u16,u32,u64,i16,i32,i64,f32,f64}_{le,be}(u8[])` and `put_*_{le,be}(mut u8[], val)`.
- ZigZag: `zigzag_encode(i64) -> u64`, `zigzag_decode(u64) -> i64`.
- Binary cursors (`BytesError`: `UnexpectedEof`, `BufferTooSmall`, `VarintOverflow`):
  - `Reader { data: slice }` (`.remaining() .is_empty() .skip(n) .read_bytes(n) .read_u8() .read_i8() .read_*_{le,be}() .read_varint_u64() .read_varint_i64()`)
  - `Writer { buf: &mut storage }` (`.remaining() .written() .reset() .write_bytes(src) .write_u8(v) .write_i8(v) .write_*_{le,be}(v) .write_varint_u64(v) .write_varint_i64(v)`).

### `std.string` and `std.string.builder`
- Views & queries: `from_bytes`, `as_bytes`, `is_empty`, `eq`, `compare`, `eq_ignore_ascii_case`,
  `slice(s, lo, hi)`, `find_byte`, `rfind_byte`, `find`, `rfind`, `contains`, `starts_with`,
  `ends_with`, `strip_prefix`, `strip_suffix`, `trim`, `trim_start`, `trim_end`, `count`, `is_ascii`,
  `to_ascii_lower(s, out)`, `to_ascii_upper(s, out)`.
- Splitting: `split_once(s, sep) -> Option<Pair>`, `split(s, sep) -> SplitIter` (`it.next()`), `lines(s) -> SplitIter`.
- Parsing: `parse_u64(s, base)`, `parse_i64(s, base)`, `parse_f64(s)`, `parse_bool(s)` → `Result<T, ParseError>`.
- UTF-8: `utf8_valid`, `utf8_len`, `utf8_chars(s) -> Utf8Iter` (`it.next() -> Option<u32>`), `encode_utf8(cp, &mut buf)`.
- `std.string.builder.StringBuilder` (implements `io.Writer`): `builder.create(alloc)`, `with_capacity(alloc, cap)`,
  `destroy()`, `append(s)`, `append_byte(b)`, `append_bytes(bs)`, `append_codepoint(cp)`, `clear()`,
  `view() -> string`, `to_owned() -> Result<string, AllocError>`, `finish() -> string` (shrunk to an exact allocation: free with `mem.free_slice(alloc, @slice(s.ptr as mut u8*, s.len))`).

### `std.io`
- `IoError` (`NotFound`, `PermissionDenied`, `AlreadyExists`, `IsDirectory`, `NotDirectory`, `NotEmpty`, `InvalidInput`, `UnexpectedEof`, `NoSpace`, `PathTooLong`, `Interrupted`, `Unsupported`, network: `ConnectionRefused`, `ConnectionReset`, `ConnectionAborted`, `NotConnected`, `AddrInUse`, `AddrNotAvailable`, `BrokenPipe`, `WouldBlock`, `TimedOut`, `HostUnreachable`; `Other`), `error_name(e)`, `from_errno(err)`, `last_os_error()`.
- Interfaces: `Writer` (`write(mut self, u8[]) -> Result<usize, IoError>`, `flush(mut self) -> Status<IoError>`)
  and `Reader` (`read(mut self, mut u8[]) -> Result<usize, IoError>`).
- Stream helpers: `write_all`, `write_str`, `write_byte`, `read_exact`, `read_all(reader, alloc) -> Result<mut u8[], IoError>`, `copy(reader, writer, scratch)`.
- Types: `CFile` (`stdout()`, `stderr()`, `stdin()`), `BufferWriter { buf: &mut storage }` (`.written()`, `.text()`),
  `BufferReader { data: bytes }`, `BufferedWriter`, `BufferedReader` (`read_line_buffered(line_buf)`),
  `LineReader` (`read_line(line_buf)`), `NullWriter`, `CountingWriter`.
- Console: `print(s)`, `println(s)`, `eprint(s)`, `eprintln(s)`, `flush_stdout()`, `flush_stderr()`, `read_stdin_line(line_buf)`.

### `std.fmt`
```vex
import std.fmt;

fmt.println("hp {} / {:>5.1} at {:x}", [fmt.i(hp as i64), fmt.f(ratio as f64), fmt.u(addr as u64)]);
string s = fmt.format(ctx.allocator, "{}: {}", [fmt.s(name), fmt.b(ok)]).expect("oom");
string t = fmt.bufprint(&mut storage, "{:08}", [fmt.i(n as i64)]);
```
- `Arg` constructors: `fmt.i(i64)`, `fmt.u(u64)`, `fmt.f(f64)`, `fmt.s(string)`, `fmt.b(bool)`,
  `fmt.c(u32)`, `fmt.p(usize)`, `fmt.any(Formattable)`. (Note: an empty array literal `[]` cannot infer its type; for a string with no placeholders use `io.println(s)`).
- Placeholders: `{}`, `{0}`, or `{:[fill][<|^|>][+][0][width][.prec][type]}` (`type` in `x X b o e f`). Escape braces with `{{` and `}}`.
- Custom types: implement `interface Formattable { Status<IoError> format(self, mut io.Writer w, Spec spec); }`
  and pass `fmt.any(&val)`.
- Functions: `write(mut io.Writer, pattern, Arg[])`, `format(mut Allocator, pattern, Arg[]) -> Result<string, AllocError>`,
  `bufprint(mut u8[], pattern, Arg[]) -> string`, `print`, `println`, `eprint`, `eprintln`.

### `std.log`
- Built on `std.io` and `std.fs`. `Level` (`Debug`, `Info`, `Warn`, `Error`, `Off`),
  `interface Sink { void write(mut self, Level level, string tag, string msg); }`.
- Context: `ctx.level` (default `Level.Info`), `ctx.log_sink` (`mut Sink`, default stderr `ConsoleSink`), `ctx.tag` (default `""`).
- Functions: `debug(msg)`, `info(msg)`, `warn(msg)`, `err(msg)` (`err`, not `error`), `write_at(level, msg)`, `level_enabled(l)`, `level_name(l)`.
- Sinks: `ConsoleSink`, `FileSink` (`log.open_file(path, append) -> Result<FileSink, io.IoError>`, `.close()`), `BufferSink`, `TeeSink`, `FilterSink`, `CallbackSink`.

### `std.hash` and `std.sort`
- `std.hash`: `fnv1a_32`, `fnv1a_64`, `wyhash(bytes, seed)`, `crc32(bytes)`, `crc32c(bytes)` / `crc32c_update(crc, bytes)` (hardware-accelerated), `mix64(x)`, `combine(h1, h2)`,
  `hash_string(s)`, `hash_u64(x)`, `hash_i64(x)`, `bytes_of<T>(&val)`, streaming `Hasher` (`Hasher.create(seed)`, `.update(bytes)`, `.update_u64(v)`, `.finish()`).
- `std.sort`: `sort<T: ord>(mut T[])` (introsort), `sort_by<T>(mut T[], fn(T*, T*) -> bool)`,
  `sort_by_ctx<T>(mut T[], void* ctx, fn(void*, T*, T*) -> bool)`, `stable_sort_by<T>(mut T[], less, mut Allocator)`,
  `is_sorted<T: ord>`, `is_sorted_by`, `binary_search<T: ord>`, `lower_bound<T: ord>`, `upper_bound<T: ord>`,
  `reverse<T>`, `rotate<T>`, plus concrete comparators `less_i8 .. less_u64`, `less_f32`, `less_f64`, `less_string`.

### `std.collections.*`
- `std.collections.list`: `List<T>` (`list.create<T>(alloc)`, `with_capacity<T>(alloc, cap)`, `destroy`, `push`, `pop`, `get`, `get_mut`, `set`, `items`, `items_mut`, `take_items`, `first`, `last`, `insert`, `remove`, `swap_remove`, `extend`, `clear`, `truncate`, `index_of<T: eq>`, `contains<T: eq>`).
- `std.collections.fixed_list`: `FixedList<T> { storage: &mut arr }` (no heap allocation, `push` returns `Status<CapacityError>`).
- `std.collections.map`: `Map<K, V>` (`map.create<K, V>(alloc)` for POD/integer keys, `map.create_string<V>(alloc)` for `string` keys, `map.with_hasher`, `map.with_seed`): `put`, `get`, `get_mut`, `get_or_put`, `contains`, `remove`, `clear`, `destroy`, dense `.entries()` / `.entries_mut()`.
- `std.collections.set`: `Set<T>` (`set.create<T>(alloc)`, `set.create_string(alloc)`): `put`, `contains`, `remove`, `clear`, `destroy`, dense `.items()`.
- `std.collections.deque`: `Deque<T>` (`deque.create<T>(alloc)`, `push_front`, `push_back`, `pop_front`, `pop_back`, `front`, `back`, `get`, `get_mut`, `as_slices`).
- `std.collections.ring`: `RingBuffer<T> { storage: &mut arr }` (`push`, `push_overwrite`, `pop`, `peek`).
- `std.collections.priority_queue`: `PriorityQueue<T>` binary heap (`priority_queue.create<T>(alloc, less_fn)`, `push`, `pop`, `peek`).
- `std.collections.bit_set`: `BitSet` (`bit_set.create(alloc)`, `set`, `unset`, `toggle`, `test`, `count`, `clear`, `union_with`, `intersect_with`) and `FixedBitSet { words: &mut arr }`.
- `std.collections.pool`: `Pool<T>` & `Handle<T>` (`pool.create<T>(alloc)`, `with_capacity<T>(alloc, cap)`, `destroy`, `spawn`, `despawn`, `@borrow get`, `@borrow get_mut`, `is_alive`, `len`, `is_empty`, `capacity`, `clear`).
- `std.collections.sparse_set`: `SparseSet<T>` (`sparse_set.create<T>(alloc)`, O(1) `put(u32, T)`, `get`, `get_mut`, `contains`, `remove`, dense `.keys()` / `.items()` / `.items_mut()`).

### `std.math` and submodules
- `std.math`: constants (`PI`, `TAU`, `E`, `INF`, `NAN`, `EPSILON`, plus `*_F64`), bit casts (`f32_to_bits`, `f32_from_bits`, `f64_to_bits`, `f64_from_bits`), `is_nan`, `is_inf`, `is_finite`, checked arithmetic (`checked_add`, `checked_sub`, `checked_mul`), power-of-two (`is_power_of_two`, `next_power_of_two`), `f32` functions (`sqrt`, `sin`, `cos`, `tan`, `asin`, `acos`, `atan`, `atan2`, `exp`, `log`, `log2`, `pow`, `floor`, `ceil`, `round`, `trunc`, `fmod`, `abs_f`, `min_f`, `max_f`, `clamp_f`, `lerp`, `inv_lerp`, `remap`, `smoothstep`, `approx_eq`, `deg_to_rad`, `rad_to_deg`, `wrap_angle`) with `*_f64` twins.
- `std.math.vec`: `Vec2`, `Vec3`, `Vec4` (`vec2(x, y)`, `vec3(x, y, z)`, `vec4(x, y, z, w)`, `.add .sub .mul .scale .neg .dot .cross .length_sq .length .normalize .distance .lerp .min .max .abs .reflect .project`, plus batch `add_slices`, `scale_slice`).
- `std.math.mat`: column-major `Mat3`, `Mat4` (`identity`, `translate`, `scale`, `rotate`, `rotate_x/y/z`, `perspective`, `orthographic` (OpenGL `[-1, 1]` depth), `perspective_zo`, `orthographic_zo`, `perspective_infinite_zo`, reversed-Z `perspective_reverse_zo` / `perspective_infinite_reverse_zo` (`[0, 1]` depth, what `gpu` expects), `look_at`, `.mul .mul_vec4 .transform_point .transform_vector .transpose .determinant .inverse`, plus batch `transform_points`, `transform_points4`).
- `std.math.quat`: `Quat` (`identity`, `from_axis_angle`, `from_euler`, `.mul .normalize .conjugate .inverse .rotate_vec3 .slerp .to_mat4`).
- `std.math.geom`: `Rect`, `AABB`, `Circle`, `Sphere`, `Plane`, `Ray` (`ray_aabb`, `ray_sphere`, `ray_plane`, `contains`, `intersects`, `overlap`).
- `std.math.ease`: `linear`, `quad_in/out/in_out`, `cubic_*`, `quart_*`, `sine_*`, `expo_*`, `back_*`, `elastic_*`, `bounce_*`.
- `std.math.noise`: `PermTable` (`noise.seeded(u64)`), `value2d`, `perlin2d`, `perlin3d`, `simplex2d`, `fbm2d`.

### `std.rand`
- `interface Rng { u64 next_u64(mut self); }`; generators `SplitMix64`, `Pcg32`, and `Xoshiro256pp` (`rand.seeded(u64)`, `rand.os_seed()`, `.jump()`).
- Helpers over `mut Rng`: `u32_below(&mut rng, n)`, `range_i64(&mut rng, lo, hi_inclusive)`, `f32_unit(&mut rng)`, `f64_unit(&mut rng)`, `range_f32(&mut rng, lo, hi)`, `chance(&mut rng, p)`, `bool_(&mut rng)`, `normal(&mut rng, mean, sd)`, `unit_vec2`, `unit_vec3`, `in_unit_circle`, `shuffle<T>(&mut rng, mut T[])`, `pick<T>(&mut rng, T[])`, `weighted_index(&mut rng, f32[])`.

### `web` opt-in package (`vex_packages = ["web"]`)
- Attribute-routed fullstack HTTP services (`web module service;` auto-imports `web` and enforces no threads, no `@c_import`, no direct `std.fs`/`std.net`/`std.process`/`std.thread`, no mutable globals, compile-time `:param` checking, and `@web.Table` `@web.Key` validation).
- Routes (`web.Resp (mut web.Ctx*)`): `@web.Get("/users/:id")`, `@web.Post`, `@web.Put`, `@web.Delete`, `@web.Page`, `@web.Static`, `@web.Rpc("name")` (`POST /_rpc/<name>`), with optional `use: ["mw_name"]`. `c.param("id")`, `c.query_param("k")`, `c.header("name")`, `c.cookie("name")`, `c.json_body<T>()`, `c.json_resp<T>(&v)`, `c.tx` (`mut table.Tx?`, auto-committed with conflict retries via `web.handle_with_store`).
- Middleware, auth & secrets: `@web.Middleware("name", weight: N, global: true|false, after: true|false)` on `web.Flow (mut web.Ctx*)`; `@web.Require(scope: "...", role: "...")`; `@web.OnError`. Built-ins in `web.mw` (incl. `compress`), `web.auth` (Bearer, Basic, JWT HS256 & EdDSA/Ed25519, HMAC, HOTP/TOTP, signed cookies, API keys, PBKDF2 passwords, Table sessions, magic links), `web.jwks` (RFC 7517 JWK/JWKS cache), `web.oidc` (PKCE S256, OIDC discovery, presets, auth server, WebAuthn), and `web.secrets` (encrypted `std.kv` secrets store).
- Data, fullstack & cluster (`vex_packages = ["web"]`, `web module name;`): `web.table` (`Store`, `Tx`, `Table<V>`) over `std.kv` + `std.pack`; `web.page` (SSR + `std.pack` hydration); `web.rpc` (typed `std.pack` RPC, wasm32 calls go through host import `env.vex_fetch`); `web.migrate` (`@web.Migrate`); `web.obs` + `web.scatter` + `web.admin_ui` (`/_admin` dashboard, `/_admin/api/runtime`, Prometheus); `web.server` (ingress, `serve_tls`/`serve_tls_one`, separate admin listener).
  - Cluster: `web.node` (`Node` in one value: `mut node.Node* n = try node.Node.create(alloc, opts);`, `defer n.destroy();`; never move it; `pump`, `background`), `web.peer` (`PeerNet`, `set_cluster_key` seals peer frames, `submit_tx`/`submit_op`/`commit_tx`, `attach_store` routes `c.tx` commits through the Raft leader via `Store.remote_commit`), `web.raft` + `web.kv_store.PersistentRaftKv` (+ change feed, split/merge, 2PC ops), `web.cluster`, `web.shard` (multi-Raft `ShardMap`/`ShardedStore`, `split`/`merge`, `commit_cross` two-phase commit), `web.runtime`.
  - Handler APIs: `c.tx`, `c.after("topic", payload)` (transactional outbox) with `@web.Queue("topic")` consumers and `@web.Cron("every 30s" | "*/15 * * * *")` (`web.jobs`), `c.subscribe(TABLE)` live queries (SSE, `web.livequery`), `@web.Ws("/path")` + `ws.upgrade_response(c, room)` + `@web.Live`, `web.entity` (single-owner actors), `web.eventual` (gossip CRDTs, `allow` rate limit).
  - Identity: `web.auth` (HS256, EdDSA, RS256 `jwt_verify_rs256`, ES256 `jwt_verify_es256`), `web.jwks` (`RSA`/`EC`/`OKP`/`oct`, `verify_jwt`), `web.fetch` (`get` over `std.http.client`, `jwks_cached`, `discover`), `web.auth.mtls` (client-cert identity, RFC 8705 binding), `web.oidc`, `web.webauthn` (`verify_registration`, `verify_assertion`); `std.crypto.pki` (`rsa_sha256_verify`, `ecdsa_p256_sha256_verify`), `std.tls` client certs and mTLS servers (`peer_certificate`, `peer_common_name`).
  - Daemon: `pkgs/web/vexd` (`--workers` supervisor with proxy, rolling swap, canary, rollback; `--peer-listen/--peers/--cluster-key`; `--tls-cert/--tls-key/--tls-client-ca`; `--sandbox-exec` Landlock+seccomp; releases uploaded to `POST /_admin/api/artifacts/<sha256>` and started as `<bin> --listen 127.0.0.1:<port> --node-id N --data-dir D`, `--migrate` runs migrations once cluster-wide; `--update-feed URL --update-keys FILE --update-product NAME [--update-channel C] [--update-canary PCT] [--update-interval SECS]` pulls releases from a signed `update` feed); `vex web build|deploy|status|logs|top|rollback`.
- Also in `std` & `vmm`: `vmm.toml` `[c] c_sources = [...]` compiles & caches vendored `.c` files per target; `std.os.stats` provides cross-platform CPU/mem/disk/process stats; `std.crypto.{sha512,hkdf,pbkdf2,argon2,aead,ed25519}` (vendored Monocypher 4.0.2) and `std.tls` (vendored BearSSL 0.6, compiled on demand when imported).
- In a file that uses the `string.format(..)` built-in, do not `import std.string` unqualified (it shadows the built-in): `import std.string as str;`. See `examples/web_hello` and `examples/todo`.

### `gpu` opt-in package (`vex_packages = ["gpu"]` / `--pkg gpu`)
- First-party opt-in package (`pkgs/gpu`) for cross-platform GPU graphics, compute, hardware raytracing, and windowing. Enable in `vmm.toml` with `vex_packages = ["gpu"]` under `[package]`, or pass `--pkg gpu` to `vex check|run|build|test`.
- **Host API (`import gpu;`, `import gpu.backend.*;`)**: bindless-first + push-constants resource model with sensible zero-initialized defaults (`gpu.open()`, `gpu.open_with(BackendKind.DirectX12|DirectX11|Metal|Vulkan|OpenGL|Null)`; `Auto` tries DirectX 12, Metal, Vulkan, DirectX 11, OpenGL, then Null; on macOS `Vulkan` runs through MoltenVK when installed (no ray queries there), and the triangle / raytracing examples take `VEX_GPU_BACKEND=dx12|dx11|metal|vulkan|gl`, `gpu.create_device(DeviceDesc { power: PowerPreference.LowPower, .. })`).
  - Buffers: `dev.create_buffer<T>(len, USAGE_VERTEX|USAGE_STORAGE|..., MemoryLocation.CpuToGpu)` / `dev.create_buffer_from<T>(slice, ...)`, `.write(slice)`, `.read_into(&mut dst)`, `.handle() -> BufferHandle`.
  - Textures & samplers: `dev.create_texture(TextureDesc { ... })`, `dev.create_texture_rgba8(w, h, pixels)`, `dev.create_sampler(SamplerDesc {})`.
  - Pipelines: `dev.create_raster_pipeline(RasterPipelineDesc { vertex: gpu.shader("mod", "vs"), fragment: gpu.shader("mod", "fs"), color_formats: [...] })`, `dev.create_compute_pipeline(gpu.shader("mod", "cs"))`, `dev.create_rt_pipeline(RtPipelineDesc { ... })`.
  - Hardware raytracing: `dev.create_blas(BlasDesc { ... })`, `dev.create_tlas(TlasDesc { ... })`, `cmd.build_blas`, `cmd.build_tlas`, `cmd.trace_rays`.
  - Commands: `mut gpu.CommandList cmd = dev.begin_commands();` -> `begin_render_pass`, `bind_raster_pipeline`/`bind_compute_pipeline`, `push_constants(&uniforms)` / `push_data(uniforms)`, `bind_vertex_buffer`, `bind_index_buffer`, `draw`/`draw_indexed`/`dispatch`, `barrier`, `end_render_pass`; several lists may be open at once, `cmd.discard()` drops one.
  - Submission returns a `gpu.Fence` (submission timeline value): `gpu.Fence f = try dev.submit(&mut cmd);` / `dev.submit_and_wait(&mut cmd)` / `dev.submit_all(&mut lists)` (one batch); `dev.is_complete(f)` (non-blocking), `dev.wait(f)`, `dev.wait_timeout(f, ns)` (`GpuError.Timeout`), `dev.completed()`. Fire-and-forget needs `_ = dev.submit(&mut cmd).expect("submit");` (W0002). Frames in flight: keep each frame's fence and wait on it before reusing that frame's buffers.
  - Threading: a Device and everything from it may be used from any ONE thread at a time (create it on the render thread). OpenGL binds the context per thread: call `dev.release_thread()` on the old thread before using the device on another. When `caps.parallel_recording` (Vulkan), lists begun on the device thread may be recorded on workers concurrently (`scope { spawn record(&mut la); spawn record(&mut lb); }`), then `submit_all`.
  - Per-resource transitions: `cmd.texture_barrier(tex, ResourceState.ColorAttachment, ResourceState.ShaderRead)`, `cmd.buffer_barrier(buf, ResourceState.ShaderWrite, ResourceState.IndirectArgument)`, `cmd.barriers(TextureBarrier[], BufferBarrier[])` (mip/layer and byte ranges); `Barrier` is the coarse global variant.
  - Indirect: `DrawIndirectArgs` / `DrawIndexedIndirectArgs` / `DispatchIndirectArgs` in a `USAGE_INDIRECT` buffer; `cmd.draw_indirect(args, offset, draw_count, stride)` (stride 0 = packed), `draw_indexed_indirect`, `draw_indirect_count(args, off, count_buf, count_off, max_draws, stride)` (needs `caps.indirect_count`), `dispatch_indirect(args, off)`.
  - Textures: `TextureDesc { mip_levels, depth_or_layers, dimension: TextureDimension.D2Array|Cube|D3, sample_count }`; `tex.write_mip(mip, layer, data)` / `read_mip`; `cmd.copy_buffer_to_texture(BufferTextureLayout { buffer, offset, bytes_per_row }, tex, TextureRegion { mip, x, y, width, .. })` (0 = rest of the mip), `copy_texture_to_buffer`, `copy_texture`, `blit_texture(.., Filter.Linear)`, `generate_mipmaps(&tex)`. Formats include R8/RG8/R16F/R32_Uint/RG32F/R11G11B10_Float/RGB10A2/BGRA8_sRGB/Depth16/Depth32_Float_Stencil8 and BC1/3/4/5/6H/7 + ASTC4x4 (check `caps.texture_compression_bc`/`_astc`); `format_info(fmt)`, `texture_data_size(fmt, w, h, d)`, `full_mip_count(w, h)`. Unsupported format/usage combos fail with `GpuError.Unsupported` (AMD has no Depth24_Stencil8: fall back to Depth32_Float_Stencil8).
  - MSAA: `TextureDesc.sample_count` + `RasterPipelineDesc.sample_count` (<= `caps.max_sample_count`), resolve with `ColorAttachment { texture: msaa, resolve_target: single_sample, store: StoreOp.DontCare }`. Stencil: `RasterPipelineDesc.stencil: StencilState { enabled, front: StencilFace { fail, depth_fail, pass, compare }, back, read_mask, write_mask }` (set `compare`: zero is Less), `cmd.set_stencil_reference(r)`, `DepthAttachment { stencil_load, stencil_store, clear_stencil }`.
  - Profiling: `dev.create_query_set(QueryKind.Timestamp, n)` (`caps.timestamp_queries`), `cmd.reset_queries(&qs, 0, n)`, `cmd.write_timestamp(&qs, i)`, after the fence `qs.read_results(0, &mut u64s)` (ns). Debug labels: `cmd.push_debug_group("pass")` / `pop_debug_group()` / `insert_debug_marker("x")` (RenderDoc/PIX/Xcode).
  - Backend support: Vulkan, OpenGL, Null, DirectX 12 and DirectX 11 implement the renderer features above; Metal still stubs them (`Unsupported`, caps false, fences wait idle). D3D has no ASTC. DirectX 12 and 11 report `parallel_recording: false`. DirectX 11 executes commands as they are recorded (`discard` does not undo them), has `indirect_count: false`, cannot `write_texture` depth formats, and stalls the CPU in `copy_buffer_to_texture` / `copy_texture_to_buffer` (avoid them per frame).
  - Adapters: `gpu.enumerate_adapters(&mut arena, BackendKind.Vulkan|OpenGL|Auto|Null) -> Result<mut AdapterInfo[], GpuError>` (`index name kind backend vram_bytes`; D3D/Metal are `Unsupported`); `DeviceDesc.adapter_index: some(i)` picks one (Vulkan; an index past the end is `NoAdapter`).
  - Swapchain pipelines declare `color_formats: [surface.format()]` (BGRA8 on most Vulkan drivers, RGBA8 on OpenGL/D3D).
  - Shader hot reload: each `gpu module` build writes `<module>.vxshaders`; `vex artifacts shaders.vx --pkg gpu -o dir` regenerates it without building; `import gpu.bundle;` -> `mut bundle.ShaderBundle b = try bundle.load_shader_bundle_file(path);`, `b.shader("cs_main")` -> `Option<ShaderEntry>` for `create_*_pipeline`; keep `b` alive while its pipelines exist, `b.destroy()`.
- **Windowing (`import gpu.window;`)**: zero-dep dynamic Wayland / X11 / Win32 / Cocoa (macOS) + headless mode (on macOS `.size()` and mouse coordinates are Retina pixels, `scale_factor()` is 1.0): `window.open("Title", 1280, 720)` / `window.open_headless(w, h)` / `window.create(window.WindowDesc { title, width, height, fixed_size, borderless, fullscreen, high_dpi, transparent, headless })` (all flags default to the usual window; `fixed_size/borderless/high_dpi/transparent` are Linux only; with `high_dpi` size the swapchain with `.framebuffer_size()`; `transparent` also needs `SurfaceConfig.transparent` and premultiplied colors). `.is_open()`, `.poll_events() -> Event[]`, `.wait_events() -> Event[]` / `.wait_events_timeout(time.from_ms(500))` (sleep until input; headless returns at once), `.key_down(Key)`, `.mouse_down(MouseButton)`, `.mouse_pos() -> Vec2`, `.size()`, `.framebuffer_size()`, `.scale_factor()`, `.native_surface()`. `.set_cursor_locked(b)` (mouse look: `MouseMove.dx/dy` are then raw motion; does not hide), `.set_cursor_visible(b)`, `.set_cursor_icon(window.CursorIcon.Crosshair)`, `.set_fullscreen(b)` all return `Status<window.WindowError>` (`Unsupported` on macOS for now, and on Linux when the compositor/XInput2 lacks the feature; headless always succeeds); getters `is_cursor_locked/is_cursor_visible/is_fullscreen`. There is no `vsync` field (use `SurfaceConfig.present_mode`). `KeyDown.repeat` marks auto-repeats (always false on macOS). Typed text arrives as `CharInput { codepoint }` (layout, Shift/AltGr, dead keys, repeat; none for control keys or Ctrl/Super shortcuts; no IME on Linux).
- **Shaders (`gpu module shaders;`)**: implicitly imports `gpu.shader as gpu`; uses `std.math` (`Vec2/3/4`, `Mat3/4`, `Ray`, scalar math) directly; attributes `@gpu.vertex`, `@gpu.fragment`, `@gpu.compute(local_x: 64, local_y: 1, local_z: 1)`, `@gpu.ray_gen`, `@gpu.miss`, `@gpu.closest_hit`, `@gpu.any_hit`, `@gpu.push` (validates C23 vs std140/std430 alignment; fields are 32-bit scalars, vectors, `Mat4`, handles), `@gpu.payload`, `@gpu.hit_attrib`, `@gpu.location(u32)`, `@gpu.builtin("position")`. Compiles to SPIR-V 1.6 (Vulkan), HLSL (DirectX 12/11), MSL (Metal) and GLSL 450 (OpenGL) with no external tools.
  - Language subset: `bool i32 u32 usize isize f32`, simple enums, fixed arrays, module structs, `std.math` vectors/matrices/`Ray`; all control flow including `match` on ints/enums; helper functions and methods of the same module (no recursion, no pointer params); constants, also imported ones. No other int widths, `f64`, slices, strings, `defer`. Unsupported code is E0953 (E0952 for recursion).
  - Intrinsics: `sample`, `sample_lod`, `sample_cube`, `texel_fetch`, `image_load`/`image_store` (texture with `TEX_STORAGE`), `buffer_load<T>`/`buffer_store<T>`/`buffer_len<T>` (`T` of 32-bit fields, CPU layout: `Vec3` is 12 bytes), `atomic_{add_u32,add_i32,min_u32,max_u32,exch_u32,cas_u32}(buf, index, ..)` (return the old value), `ddx*`/`ddy*`/`discard` (fragment), `global_id`/`local_id`/`group_id`/`num_groups`/`barrier` (compute), `vertex_index`/`instance_index` (vertex), ray queries `trace_ray_closest`/`trace_ray_any`.
  - Raytracing pipelines (Vulkan only, check `caps.raytracing_pipeline`): ray_gen calls `gpu.trace_ray<Payload>(tlas, flags, mask, sbt_offset, sbt_stride, miss_index, ray, t_min, t_max, &mut payload)`; miss/hit entries take `mut Payload* p` (`@gpu.payload` struct) and hit entries optionally a `@gpu.hit_attrib` struct; `launch_id`/`launch_size`, `world_ray_origin/direction`, `ray_t_min/max`, `instance_id`, `instance_custom_index`, `primitive_id`, `hit_kind`, `ignore_intersection`/`terminate_ray` (any_hit, non-opaque geometry), `RAY_*` flags. CPU: `RtPipelineDesc { ray_gen, miss: [..], hit_groups: [RtHitGroup { closest_hit: some(..), any_hit: some(..) }], max_recursion_depth }` (up to 16 of each), `cmd.bind_rt_pipeline`, `cmd.trace_rays(w, h, 1)`.
  - Target limits (build warning W0004, pipeline creation fails on that backend): OpenGL needs handles written as push fields (`u.tex`) where used; HLSL/MSL do not yet support `match`, array literals, three-clause `for`, `buffer_len`, `sample_cube` and several other intrinsics.
  - Clip space is identical on every backend: depth `[0, 1]` and +Y up in NDC, so use the `mat.*_zo` projections (reversed-Z: `CompareOp.Greater`, `clear_depth: 0.0`), not `mat.perspective`. Render targets are top row first on every backend.

### `ecs` opt-in package (`vex_packages = ["ecs"]` / `--pkg ecs`)
```vex
module game.main;
import ecs;
import ecs.Entity;
import ecs.Table;

struct Position { f32 x; }
struct Velocity { f32 x; }
struct World { ecs.Entities entities; Table<Position> positions; Table<Velocity> velocities; }

void movement(mut Table<Position>* positions, Table<Velocity>* velocities, f32 dt) {
    Entity[] ids = positions.ids();
    mut Position[] mut rows = positions.rows_mut();
    parallel for (i, mut p* in rows) {
        if (Velocity* v = velocities.get(ids[i])) { p.x += v.x * dt; }
    }
}

int main() {
    mut World world = ecs.create_world<World>(ctx.allocator);   // never build a World with a literal
    defer ecs.destroy_world(&mut world);
    Entity e = world.entities.create();
    world.positions.add(e, Position {});
    world.velocities.add(e, Velocity { x: 1 });
    scope {                                                    // a phase: its systems run in parallel
        spawn movement(&mut world.positions, &world.velocities, 0.1);
    }
    _ = ecs.despawn(&mut world, e);                            // removes all components
    return 0;
}
```
- A component is any struct (empty = tag). The world is your struct with exactly one `ecs.Entities` plus `Table<T>` fields
  (also found in nested structs / fixed arrays, not behind pointers, slices or enums). No registration.
- `Entities`: `create() -> Entity`, `is_alive(e)`, `len()`. `Entity { index, generation }`; `Entity {}` is never alive.
- `Table<T>`: `add(e, v)` (replaces; panics if `e` is dead), `remove(e) -> bool`, `has(e)`, `@borrow get/get_mut(e) -> T?`,
  `len()`, `@view ids()/rows()/rows_mut()` (`ids()[i]` owns `rows()[i]`; order changes on removal). Keep views in locals.
- `ecs.create_world<W>(alloc) -> W`, `ecs.destroy_world(&mut w)`, `ecs.despawn(&mut w, e) -> bool`.
- Systems are plain functions taking only the tables they use (`Table<T>*` read, `mut Table<T>*` write); a phase is a
  `scope` of `spawn`s, and conflicting systems in one phase are E0903. Join by looping over one table and `get`ting from
  others. Create/despawn/add/remove serially between phases; from a system, push requests onto a `mut List<..>*`
  parameter. Example: `examples/ecs` (with `gpu`).

### `ui` opt-in package (`vex_packages = ["ui"]` / `--pkg ui`)
- First-party opt-in cross-platform frontend UI framework (`pkgs/ui`, transitively pulls in `gpu`).
- **View & App loop**: implement `ui.View` (`mut Element* render(mut self, mut Cx* cx); void on_action(mut self, Action act, mut Cx* cx);`) and call `ui.run_app(app, AppConfig.default("Title"))` (or `ui.run(&mut app, cfg)` on desktop). `Renderer.Auto` tries `DesktopGpuBackend` [prefers iGPU via `PowerPreference.LowPower` unless `high_performance_gpu = true`] then falls back to `SoftwareBackend`; `Renderer.Gpu` / `Renderer.Software` force one; `Renderer.WebStatic` compiles the app to WebAssembly (web runtimes render each control's final state: `cx.animate` returns its target at once and the browser tweens it with CSS transitions while a small JS morph updates the DOM in place, so animations cost no server round trips; `--web-ssr` sends gzipped chunk patches instead of the whole page, and keeps the page alive with a "Network error" banner plus background reconnect and re-sync if the server goes away) (`vmm build --target wasm --release`) and exports a zero-server interactive static web bundle (`index.html` + `<pkg>.wasm` with instant first-paint HTML and WebGL2 shaders) to `web_out_path`; `Renderer.WebSsr` serves an interactive SSR app over HTTP on `web_port`; `ui.render_static_html` / `ui.serve_ssr` / `ui.run_with_backend` / `ui.step_frame` are also callable directly. Run `vmm dev` (or set `AppConfig.hot_reload = true`) for live hot reload on `.vx` save with an in-window compile error overlay.
- **Implicit `ctx` builders** (allocated in `cx`'s per-frame `Arena`): `ui.div()`, `ui.row()`, `ui.column()`, `ui.label(text)`, `ui.spacer()`, `ui.button(text)`, `ui.primary_button(text)`, `ui.checkbox(text, &mut b)`, `ui.switch_control(text, &mut b)`, `ui.slider(id, &mut v, min, max)`, `ui.progress(some(f)|none())`, `ui.tabs(id, labels, active)`, `ui.segmented(id, labels, active)`, `ui.text_input(&mut field)` (`TextField.create/with_text`, `.placeholder`, `.selectable(bool)`, `.copyable(bool)`, `.has_selection`, `.select_all`, `.clear_selection`, `.len`, `.copy_text`, `.equals`, `.destroy`).
- **Text & images**: native text is UTF-8 with system fallback fonts; `.bold()`, `.italic()`, `.mono()`; `ui.image(key, width, height, rgba)` draws RGBA8 pixels (native backends; `key` identifies them across frames).
- **Fluent layout & visuals** on `mut Element*`: `.width/.height/.size/.full_width/.full_height/.full_size/.min_*/.max_*`, `.padding/.padding_xy/.margin/.gap/.grow/.shrink/.align/.justify/.absolute/.clip`, `.background/.border/.rounded/.shadow/.opacity/.text_size/.text_color/.truncate`, `.hover/.active/.focused_style/.disabled_style(Visual)`, `.id/.cursor/.focusable/.disabled/.selectable(bool)/.copyable(bool)/.selection_style(bg, radius)/.on_click_action(Action)/.shortcut("Ctrl+S", Action)`, `.child/.children([...])`. On desktop, as in browsers, a double click selects a word and a triple click the line (in labels, text fields and `uic.text_area`); `cx.click_count` is 1/2/3 for the current press.
- **Pre-styled component library (`pkgs/uic`, `vex_packages = ["uic"]`)**: Linear / Geist dark-first component library built on `pkgs/ui`, with 10 theme presets (`vex_docs_dark`/`vex_docs_light` match the docs website, `geist_dark`, `geist_light`, `catppuccin_mocha`, `tokyo_night`, `nord`, `dracula`, `rose_pine`, `gruvbox_dark`), `Theme` helpers (`Theme.from_palette`, `.with_accent`, `.with_radius`, `.with_density`, `.with_surfaces`, `.with_semantics`, `.with_syntax`, `.with_fonts`; the `vex_docs_*` themes use the docs site Inter / JetBrains Mono, which the web export embeds as base64 `@font-face`, and `.mono()` on text selects `Theme.mono_font_family` on the web), custom TTF font loading (`ui.load_font_bytes`, `ui.load_font_file`, `ui.reset_font`), the full Lucide 1.89.0 vector catalog (import `uic.icons.LucideIcon` and call `uic.icon(LucideIcon.Rocket, 16.0)`, `uic.icon_muted`, or `uic.icon_styled`; SVG names become PascalCase with underscores between adjacent number groups, as in `ArrowDown0_1`), and typography primitives (`heading`, `lead`, `body_text`, `muted`, `overline`, `inline_code`, `blockquote`, `link_text`). Also provides buttons, badges/avatars, surfaces, rich text (`code_block`, `markdown`, `diff_viewer`, `log_viewer`), inputs (`select`, `radio_group`, `number_stepper`, `search_input`, `tag_chip`, `toggle_group`, etc.), navigation & overlays (`command_palette`, `popover_menu`, `drawer`, `tooltip`, `pagination`, `stepper`, `alert_dialog`, etc.), data & feeds (`tree_item`, `kv_row`, `skeleton_card`, `timeline_item`, `color_picker`, `sparkline`, `filter_bar`, `notification_item`), and high-level layouts (`app_shell`, `split_pane`, `settings_section`, `status_bar`, `master_detail`). See `examples/ui_docs` for the self-hosted shadcn-style docs (one page per component: live preview, Preview/Code toggle with sources from `src/snippets.txt`, API table via `doc.vx`).
- **Embedded HTML** (`uic.webview`, `uic.html`): `uic.webview("id", html, WebviewOptions { height, remote_content, link_action, text_size })` (import `uic.webview.WebviewOptions`) shows an untrusted document. Web backends emit a sandboxed `<iframe>` (no scripts, no same-origin, CSP blocking remote content unless `remote_content`), `height` px tall; native backends render HTML and CSS with litehtml when the `html` feature is on (no JavaScript; `data:` images; remote images only with `remote_content`), else simplified text, and dispatch `Action { kind: link_action, data: link_index }`; resolve it with `webview.link_url(alloc, source, index)`. `uic.html.parse(arena, html) -> Document { blocks, links }`, `uic.html.decode_entities(s, &mut sb)`, `uic.webview.standalone_page(alloc, title, html, remote)` (a file to open in the browser). `el.download_href(url)` makes any element a download link on web (ignored natively).
- **Multiline text input**: import uic.text_area.TextArea, keep TextArea.create(ctx.allocator, "id") or TextArea.with_text(ctx.allocator, "id", initial) in the view, and render uic.text_area(&mut state, 140.0). The height sets the scrolling viewport in logical pixels. Use .placeholder(hint), .text() (borrowed until the next edit), .set_text(value), and .destroy() on the state, and .changed() on the rendered element to detect user edits. Enter inserts a line break. The browser uses its native textarea.
- **Storage (`ui.store`)**: key-value storage with the browser's two scopes on every backend. `store.local()` persists (a `std.kv` file in the user data dir `<XDG_DATA_HOME|~/.local/share|~/Library/Application Support|%APPDATA%>/<id>/ui-local.kv` on native, `localStorage` on `WebStatic`), `store.session()` lasts until the app / tab closes (in-memory `std.kv`, `sessionStorage`). Both return `mut Store*`: `get(key, cx) -> Option<string>` (frame arena; `get_in(key, alloc)` copies with your allocator), `get_or(key, fallback, cx)`, `set(key, value) -> bool`, `remove`, `clear`, `has`, `len`, `key_at(i, cx)`, typed `get_i64/get_f64/get_bool(key, fallback)` + `set_i64/set_f64/set_bool`. Data is namespaced by `AppConfig.storage_id` (default: the title); keys are 1..512 bytes; failures (quota, unwritable file) return `false`/`none`, and a file that cannot be opened (e.g. a second copy of the app holds it) falls back to memory (`persistent == false`). `Renderer.WebSsr` stores on the server. `store.open_file(path)` / `store.open_memory()` make explicit stores.
- **Portable custom shaders (`ui_shader module`)**: implicitly imports `ui.shader as ui_shader`. Annotate `pub Vec4 fn(UiFragment inp, UiShaderParams* u)` with `@ui_shader.fragment` (`UiFragment { Vec2 uv }`, `UiShaderParams { Vec2 viewport, Vec2 size, f32 time, f32 corner_radius, f32 opacity, Vec4 p0, Vec4 p1 }`). Compiles directly to native GPU binaries (SPIR-V 1.6, GLSL 450, HLSL, MSL) for zero-CPU hardware execution on `DesktopGpuBackend`, WebGL2 GLSL ES 3.00 (`ui.shader.find_glsl_es`, executed on `<canvas>` in `WebStatic`/WASM and `WebSsr`) and WGSL metadata (`ui.shader.find_wgsl`), AND C23 for `SoftwareBackend` (with built-in `ShaderAA.Rgss4`/`Msaa2`/`None`). Use `ui.shader("mod", "entry", mod.fn).shader_params([...]).shader_animated(true)`.
- **Queries & `Cx`**: `.clicked() .right_clicked() .hovered() .pressed() .is_focused_now() .changed() .submitted() .selected()`, `cx.theme() / set_theme()`, `cx.fmt(pat, args)` (arena-formatted string), `cx.animate(name, target, Motion.spring()|Motion.ease(s))`, `cx.dispatch(Action)`, `cx.focus(id) / blur()`. Example: `examples/ui_demo`.

### `mail` opt-in package (`vex_packages = ["mail"]` / `--pkg mail`)
- Pure-Vex mail protocols and message formats (`pkgs/mail`, zero external system libraries; cross-compiles to Linux, macOS and Windows). Functions returning parsed data take a `mut Allocator` (pass an `ArenaAllocator` and reset/destroy it to free a whole message or response at once).
- `mail`: shared types `MailError` (`error_name`, `from_io`), `Security` (`Tls` (zero default) | `StartTls` | `Plain`), `TlsOptions` (empty `ca_pem` = OS roots via `std.tls.system_roots_pem`), `Endpoint` (`host`, `port`, `security`, `tls`, `timeout`), `Auth` (`Password` | `OAuth2`), `Address` (`.domain()`, `.local_part()`).
- `mail.encoding`: quoted-printable (`qp_encode`/`qp_decode`), lenient base64 (`base64_decode`/`base64_encode_76`), `decode_transfer`, legacy charsets (UTF-8 lossy, ISO-8859-1, Windows-1252, ISO-8859-15), RFC 2047 `decode_header`/`encode_words`/`encode_header_text`, RFC 2231 `decode_ext_value`/`encode_ext_value`, IMAP modified UTF-7 (`utf7_imap_encode`/`utf7_imap_decode`).
- `mail.address`: lenient RFC 5322 `parse_list` / `parse` (groups, comments, routes, encoded names), `format` / `format_list`, `is_valid_addr`.
- `mail.mime`: zero-copy `parse(alloc, raw) -> Result<Message, MailError>` into a flat depth-first `Part[]` tree (`parts[i].end` = subtree end, IMAP section numbers, `MAX_DEPTH`/`MAX_PARTS`), header/subject/from/to/date queries, `text_part`/`html_part`/`find_content_id`, `Part.is_attachment()`, `decode_body`/`decode_text`, `parse_date`/`format_date`, `Draft` + `render`, `guess_content_type`.
- `mail.smtp`: `Client.connect(alloc, &ep, ehlo_domain)` (EHLO/HELO fallback, STARTTLS), `Capabilities`, `login` (PLAIN/LOGIN/XOAUTH2), `mail_from`/`rcpt_to`/`data` (dot-stuffing), `send_raw`, `send(&draft)`, `rset`/`noop`/`quit`, `reply_code`/`reply_text`.
- `mail.imap` (+ `mail.imap.wire`): `Client.connect` (implicit TLS/STARTTLS, PREAUTH), `login` (PLAIN/XOAUTH2 with SASL-IR, LOGIN fallback), `enable`, `list`, `select`/`examine`/`select_qresync`, `status`, create/delete/rename/subscribe, `close_mailbox`/`unselect`, `search`/`uid_search` (+ESEARCH), `fetch`/`uid_fetch`/`uid_fetch_changes` (CHANGEDSINCE/VANISHED), `uid_fetch_to` (streams to `io.Writer`), `store`/`uid_store`, `uid_copy`/`uid_move`, `append`, `expunge`/`uid_expunge`, `idle_start`/`idle_wait(timeout)`/`idle_done`, `take_events`, `parse_fetch` (ENVELOPE, BODYSTRUCTURE, MODSEQ, EMAILID/THREADID).
- `mail.jmap`: RFC 8620/8621 over keep-alive HTTP/1.1 + TLS + `std.json`: `Client.connect` (session discovery), `Batch` + `send` + `response_args`, `mailboxes`, `query_emails`, `get_emails`, `query_and_get`, `changes`, `update_emails`/`set_keyword`/`move_emails`/`destroy_emails`, `threads`, `identities`, `upload`/`download`, `import_email`, `submit(&draft)`, `parse_utc_date`, `error_text`.

### `signed` opt-in package (`vex_packages = ["signed"]` / `--pkg signed`)
- JSON documents signed with Ed25519 and checked offline against public keys compiled into the program (`pkgs/signed`).
- `signed.Envelope { string payload; Signature[] signatures; }` (`Signature { key_id, sig }`, all base64), JSON `{"payload":..,"signatures":[{"key_id":..,"sig":..}]}`. `signed.Keyring { Key[] keys; u32 threshold; }` (0 = 1; distinct keys), `signed.Key { string id; string public_key; i64 not_after; }` (base64 key; Unix seconds, 0 = never).
- Allocator is the LAST argument (use an arena; results view it): `signed.parse(text, alloc)`, `signed.parse_keyring(@embed("keys.json"), alloc)`, `signed.verify(&env, &ring, alloc) -> Result<u8[], signed.Error>`, `signed.decode<T>(&env, &ring, alloc) -> Result<T, signed.Error>` (JSON payload into any `json.decode` type), `verify_at` / `decode_at` take the Unix time, `signed.check_keyring(&ring)`.
- Vendor tools only: `signed.sign(payload, secret_key, key_id, alloc)`, `signed.add_signature(&env, secret_key, key_id, alloc)`, `signed.to_json(&env, alloc)`. Never ship a secret key.
- `signed.Error` (`signed.error_name(e)`): `Malformed BadKeyring UnknownKey BadSignature ExpiredKey TooFewSignatures BadPayload OutOfMemory`.

### `update` opt-in package (`vex_packages = ["update"]` / `--pkg update`, pulls in `signed`)
- Self-updating from a signed static feed (`pkgs/update`): check, download (resumable), verify, unpack into a staging dir, then apply with one of three strategies. No UI, no threads; calls block. Example: `examples/self_updating_cli`.
- `import update.client;` `mut client.Client c = client.create(client.Config { product, version, feed_url: "https://host/{channel}.json", keys: signed.Keyring {..}, data_dir, policy, http }, ctx.allocator);` (pass an arena to every call, allocator last):
  `c.is_due(alloc)`, `c.check(alloc) -> Result<client.Check, update.Error>` (`Check.UpToDate` | `Check.Available { release }`; `Release { version, notes_url, critical, asset }`), `c.download(&release, null, alloc) -> path`, `c.stage(&release, progress, alloc) -> client.Staged { version, dir }` (`progress`: `mut std.http.client.Progress?`), `c.staged(alloc) -> Option<Staged>`, `c.mark_failed(version)`.
- `update.policy`: `Policy { Mode mode (Notify (zero) | Auto | Manual | Off); string channel ("" = stable), pin; u32 check_interval_hours (0 = 24); string off_because; }`, `policy.resolve(defaults, "my-app", config_path, alloc)` (TOML `[update]` table, then CI / package-manager detection → `Off`, then `MY_APP_UPDATE` / `MY_APP_UPDATE_CHANNEL`), `policy.in_ci()`, `policy.package_manager(exe_path)`.
- Vendor side: fill `update.manifest.Manifest { kind: manifest.KIND, product, channel, version, not_after, min_supported, rollout: Option<u32>, notes_url, revoked, assets: Asset[] { os, arch, url, sha256, size, format: "tar.gz"|"zip" } }`, `m.to_json(alloc)`, sign with `signed.sign` and serve `signed.to_json`.
- Also `update.verify` (`feed`, `data`, `file`), `update.state` (`load`, `save`, `change`), `update.version` (`parse`, `compare`, `is_newer`).
- CLI tools, `update.apply.inplace`: `inplace.Tool { name, binary (path in the archive; "" = exe's file name), exe ("" = running) }`, `inplace.add_command(&mut parser)` (`self-update` subcommand + `--check` flag), `inplace.self_update(&mut c, &tool, check_only, alloc) -> int`, `inplace.on_start(&mut c, &tool, alloc)` (daily notice on a terminal; installs in `Auto` mode), `inplace.apply(&tool, &staged, alloc)`.
- Desktop apps, `update.apply.launcher` (versions side by side, started by `pkgs/update/tools/vxlauncher`): in the app call `launcher.report_started(alloc)` once it is up, and `launcher.apply(&staged, alloc)` to use a staged release next start; a version that fails 3 starts is rolled back and blocked. Also `launcher.install/activate/confirm/rollback/run/uninstall(root, ..)`.
- Servers, `update.apply.handoff`: first thing in `main`, `Option<net.TcpListener> l = handoff.inherited().unwrap();` (else listen yourself), `handoff.ready()` once serving; `handoff.upgrade(&mut c, &staged, &listener, &handoff.Options { binary, args, ready_timeout }, alloc)`: on `Ok` stop accepting and exit. Not for systemd/container deployments (use `Notify`).
- Publishing: `vxrelease keygen --id ID --key v.key --keyring keys.json` | `pack PATH --out x.tar.gz|.zip` | `sign release.toml --key v.key --out stable.json` | `verify stable.json --keyring keys.json [--files DIR]` | `promote m.json --key v.key [--channel C] [--rollout P] [--expires-days N]` | `revoke m.json VERSION --key v.key` (build it from `pkgs/update/tools/vxrelease`; `release.toml`: `product channel version expires_days rollout min_supported notes_url revoked`, `[[asset]] os arch file url`).
- `update.Error` (`update.error_name(e)`, `update.describe(e)`): `Disabled Fetch{error} Signature{error} BadManifest WrongProduct WrongChannel Expired Downgrade NoAsset SizeMismatch HashMismatch Archive{error} Io{error} BadConfig Busy Managed NotWritable MissingFile Unhealthy NotInstalled OutOfMemory`.

### `license` opt-in package (`vex_packages = ["license"]` / `--pkg license`, pulls in `signed`)
- Offline-checkable lease-based licensing (`pkgs/license`, no UI dependency). Vendor server signs short-lived `Lease`s (`kind: "vex.lease"`); offline perpetual/site licenses are signed `License`s (`kind: "vex.license"`).
- `license.token`: `Kind` (`Trial Subscription Perpetual Site Floating`), `License`, `Lease`, `to_json(alloc)`, `verify_license`, `verify_lease`, `has_entitlement(ents, feat)` (`"*"` wildcard supported).
- `license.fingerprint`: `compute(app_salt, alloc)` (SHA-256 of `"vex.license.fp.v1\n" + salt + "\n" + os.machine_id`), `from_raw`, `device_label`.
- `license.state`: `State` persisted atomically to `<data_dir>/license-state.json` with an HMAC-SHA256 tag derived from the machine fingerprint (`load`, `save`, `clear`).
- `license.check`: `LicenseStatus` (`Valid RenewSoon Grace{days_left} Expired Invalid{reason} Unlicensed`), `Reason` (`BadSignature WrongProduct WrongMachine ClockRollback Tampered Malformed`), `CheckResult` (`.is_usable()`, `.has(feature)`), `evaluate(&st, &keys, &pol, now, alloc)`.
- `license.client`: `create(Config { product, server_url, keys, data_dir, app_salt, grace_days, clock_tolerance_secs, fingerprint_override, http }, alloc)`; `check(alloc)`, `check_at(now, alloc)`, `has(feat, alloc)`, `activate(key, alloc)`, `renew(alloc)`, `deactivate(alloc)`, `start_trial(alloc)`, `maybe_renew(alloc)`, air-gapped `export_request(key, out_path, alloc)` & `import_lease(in_path, alloc)` / `import_lease_bytes`.
- Tooling & server: `pkgs/license/tools/vxlicense` (`keygen | issue | inspect | verify`) and `examples/license_server` (`web` service with `POST /activate /renew /deactivate /trial`, floating seats, `/admin`).

### `app` opt-in package (`vex_packages = ["app"]` / `--pkg app`, pulls in `update`, `license`, `uic`)
- Native desktop application stack (`pkgs/app`, see `examples/office_app` and `guides/desktop/01-shipping-a-desktop-app.md`).
- `app.paths`: `resolve(app_id, alloc)` (XDG on Linux, `~/Library/...` on macOS, `%APPDATA%`/`%LOCALAPPDATA%` on Windows, automatic portable mode when `portable`/`.portable` sits next to `os.current_exe()`), `resolve_portable`, `ensure_all`. `ui.store.set_data_dir(paths.data)` wires `ui.store` onto the same directory.
- `app.settings`: `Store<T>` over `@schema` + `std.toml`: `load<T>(user_path, policy_path, defaults, schema_version, migrate_fn, alloc)`, `save(alloc)` (atomic), `reload_if_changed(alloc)` (hot reload + `on_change` callback); read-only machine `policy_path` overlays user settings.
- `app.instance`: single-instance per user (`acquire(data_dir, app_id, forward_args, alloc) -> Role.Primary{guard} | Role.Secondary`, `guard.poll(alloc) -> string[]`, `guard.close()`; Unix domain socket / Windows named pipe).
- `app.log`: `RotatingFileSink : std.log.Sink` (`open(logs_dir, base, max_bytes, max_files, alloc)`, `recent_count`, `recent_text`, `close`).
- `app.recovery`: `save_safe(path, bytes, keep_backup, alloc)`, `autosave(data_dir, doc_id, title, orig_path, content, alloc)`, `list_recoverable`, `clear_journal`.
- `app.crash`: `install(logs_dir, app_name, version, alloc)` (Unix signals + backtrace / Win32 unhandled exception filter), `write_report`, `pending_reports`, `dismiss_report`, `upload_report`.
- `app.recent`: MRU persisted list (`record`, `load`, `remove`, `clear`).
- `app.shell`: `open_url`, `reveal_in_file_manager`, `render_desktop_entry`, `render_info_plist`, `render_windows_registry`, `register_desktop_entry`, `unregister_desktop_entry`, `set_start_at_login`, `install_per_user`, `uninstall_per_user`.
- `app.lifecycle`: `start(&cfg, alloc) -> StartResult.Ready{runtime} | Secondary`, `shutdown(&mut rt)`, `run<V: ui.View>(&cfg, &mut view, ui_cfg, alloc)`.
- `app.ui`: `uic` components `update_banner`, `critical_update_dialog`, `license_banner`, `license_activation_dialog`, `license_details_panel`, `crash_report_prompt`, `recovery_panel`, schema-driven `settings_panel<T>`.
- Packaging: `pkgs/app/tools/vxbundle` (`macos | linux | windows` bundle/AppDir/registry staging).

### `py` opt-in package (`vex_packages = ["py"]` / `--pkg py`)
- Bidirectional Python 3 interoperability with zero compile-time Python headers or `libpython` dependencies (`pkgs/py`, example: `examples/py_sdk`).
- **Python calls Vex (`py module name;`)**: implicitly imports `py` (`@py.name("...")`, `@py.doc("...")`, `@py.skip`). Emits a `VX_PY_EXPORT` C23 FFI shim plus a self-contained, type-annotated `<name>.py` SDK backed by `ctypes`, and `vmm build` automatically compiles a shared library (`lib<pkg>.so` / `.dylib` / `.dll`). Supports primitives, `string`, `u8[]`, numeric slices, transparent `pub struct` (`@dataclass`), simple `pub enum` (`IntEnum`), opaque `pub struct` handles (class with `@classmethod` constructors, methods, `close()`, `__enter__`/`__exit__`, `__del__` via `destroy`), `Option<T>` (`T | None`), and `Result<T, E>` / `Status<E>` (raises `VexError`).
- **Vex calls Python (`import py.embed;`)**: dynamically loads `libpython3` at runtime via `dlopen`/`LoadLibrary` (`embed.open(alloc, embed.Options { library_path, add_sys_paths })` → `Runtime`, `rt.close()`, `rt.version(alloc)`, `rt.add_sys_path(dir)`, `rt.exec(code)`, `rt.exec_file(path)`, `rt.eval_{i64,f64,bool}(expr)`, `rt.eval_string(expr, alloc)`, `rt.set_{i64,f64,bool,string}(name, val)`). Python exceptions are captured into `embed.PyError`.

### `llm` opt-in package (`vex_packages = ["llm"]` / `--pkg llm`)
- Generic AI / LLM interface (`pkgs/llm`, example: `examples/llm_demo`) abstracting HTTP(S) APIs, CLI agent subprocesses, and future embedded runtimes behind `interface llm.Provider` (`complete(mut self, Request*, mut Allocator)`, `stream(mut self, Request*, mut StreamSink, mut Allocator)`).
- Core (`import llm;`): `Role`, `Message` (`Message.system/user/assistant/tool_result`), `ToolDef`, `ToolCall`, `ResponseFormat` (`Text | JsonObject | JsonSchema`), `Request`, `Response`, `Usage`, `FinishReason`, `StreamEvent` (`TextDelta | ToolCallDelta | Done`), `interface StreamSink { bool on_event(mut self, StreamEvent* ev); }` (return `false` to cancel), `LlmError` (`error_name`), `llm.prompt(p, model, text, alloc)`, `llm.complete_structured<T>(p, &req, &mut out, alloc)`.
- Schemas (`import llm.schema;`): `@schema.Desc("...")`, `schema.json_schema<T>(alloc)` (Draft 2020-12 JSON Schema from `@schema(T)`), `schema.tool_def<T>(name, desc, alloc)`.
- OpenAI-compatible HTTP(S) (`import llm.openai;`): `OpenAiProvider : Provider` (`openai.create(alloc, api_key, model)`, `openai.ollama(alloc, model)`, `openai.local_server(alloc, base_url, model)`, `openai.openrouter(alloc, api_key, model)`, `openai.with_config(alloc, cfg)`, `.destroy()`). Full SSE streaming, tool calling, and structured outputs.
- CLI agents (`import llm.cli;`): `CliProvider : Provider` (`cli.claude(model)`, `cli.agy(model)`, `cli.custom(cli.Config { program, args_prefix, args_suffix, stream_args_suffix, model_flag, default_model, cwd, prompt_mode: PromptMode.Arg|Stdin, output_mode: OutputMode.PlainText|ClaudeJson|ClaudeStreamJson|JsonField, stream_output_mode })`).

### `std.gc`, `std.compute`, `std.emit`, `std.clib`
- `std.gc`: `new<T>(T value) -> mut T*`, `new_slice<T>(usize n) -> mut T[]`, `alloc_bytes(size, align) -> mut u8?`,
  `collect()`, `set_enabled(bool)`, `stats() -> Stats { live_bytes, heap_bytes, blocks, collections, total_allocated }`.
- `std.compute`: `attribute kernel;`, GPU intrinsics (`global_id`, `barrier`, `atomic_*`), and host runtime
  `open()` / `create_device(Backend.Auto|OpenCL|Cuda)`, `dev.load("mod")`, `dev.alloc<T>(n)`, `dev.alloc_from<T>(slice)`,
  `buf.write(slice)`, `buf.read_into(mut slice)`, `prog.get_kernel("name")`, `k.reset_args()`, `k.push_buf(&buf)`,
  `k.push_{i32,u32,i64,u64,usize,f32,f64}(v)`, `k.dispatch(global_x, local_x)`, `dev.name()`, `dev.backend_name()`,
  `dev.supports_f64()`.
- `std.emit` (writing module kinds, protocol v4): `EmitMode`, `SubsetPolicy` + `permissive()`, `Define`, `KindInfo`,
  `ModuleIR` (`defines`, `types`, `exprs`, `stmts`, `structs`, `enums`, `funcs` with `body`, `globals` with `init`;
  `m.type_at(i)`, `m.expr_at(i)`, `m.stmt_at(i)`, `m.define_value(k)`), `TypeKind`, `ExprKindIR`, `StmtKindIR`,
  `attr_value(attrs, attr, field)`, `EmitCtx` (`error`, `warn`, `add_file`, `add_c`, `link_name`, `has_errors`),
  `interface ModuleEmitter`, `run(mut ModuleEmitter) -> int`.
- `std.clib`: `attribute c_name { string name; }` (prelude of `clib` modules).

### `std.time`, `std.path`, `std.fs`, `std.os`
- `std.time`: `Duration` (`from_ns/us/ms/secs/secs_f64`, `.as_ns() .as_us() .as_ms() .as_secs() .as_secs_f64() .add() .sub()`), monotonic `Instant` (`time.now()`, `.elapsed() .since(earlier)`; e.g. `time.Instant t0 = time.now(); ... fmt.eprintln("{:.3} s", [fmt.f(t0.elapsed().as_secs_f64())]);`), `Stopwatch` (`time.start_new()` starts it; `.elapsed() .start() .stop() .reset() .lap()`, `lap` restarts the timer), `sleep(dur)`, wall-clock `unix_time()`, `DateTime` (`time.utc_now()`, `time.utc_from_unix(dur) -> Option<DateTime>`, implements `fmt.Formattable` for ISO 8601).
- `std.path`: `SEP`, `SEP_STR`, `is_sep`, `file_name`, `stem`, `extension`, `parent`, `is_absolute`, `components(p) -> PathIter`, `join(mut StringBuilder*, a, b) -> Result<string, AllocError>`, `normalize(mut StringBuilder*, p) -> Result<string, AllocError>`.
- `std.fs`: `File` (`fs.open(path, Mode.Read|Write|Append|ReadWrite|CreateReadWrite)`, `.close() .read() .write() .flush() .seek() .tell() .size()`, durable `.sync()` (fsync), `.truncate(len)`, advisory whole-file locks `.lock_exclusive() .lock_shared() .try_lock_exclusive() .try_lock_shared()` (→ `Result<bool, IoError>`, `false` = held elsewhere) `.unlock()`, implements `io.Reader` & `io.Writer`), `read_all(path, alloc)`, `read_string(path, alloc)`, `write_file(path, bytes)`, crash-safe `write_file_atomic(path, bytes)` (temp file + fsync + rename; keeps the old file's mode), `append_file(path, bytes)`, `metadata(path) -> Result<Metadata, IoError>`, `exists`, `is_file`, `is_dir`, `make_dir`, `make_dir_all`, `remove_dir`, `remove`, `rename` (replaces an existing target on every OS, atomic on one volume), `permissions(path) -> Result<u32, IoError>` / `set_permissions(path, mode)` / `set_executable(path, bool)` (Unix bits; no octal literals, so `0x1ED` = `rwxr-xr-x`, `0x1A4` = `rw-r--r--`; no-ops on Windows), `open_dir(path) -> Result<DirIter, IoError>`, `list_dir(path, alloc)`, `cwd(alloc)`, `set_cwd`, `temp_dir()`.
- `std.os`: `args() -> string[]`, `env(key) -> Option<string>`, `set_env(k, v)`, `unset_env(k)`, `exit(code)`, `OS`, `ARCH`, `cpu_count()`, `home_dir()`, `current_exe(alloc) -> Result<string, IoError>` (absolute path of the running binary; `IoError.Unsupported` off Linux/macOS/Windows), `is_terminal(os.StdStream.Stdin|Stdout|Stderr) -> bool`, `machine_id(alloc) -> Result<string, IoError>` (OS machine id; hash with an app salt before sending), `hostname(alloc) -> Result<string, IoError>`, `user_name(alloc) -> Result<string, IoError>`.

### `std.thread` and `std.sync` (OS threads, blocking primitives)
- Prefer `parallel for` / `scope`+`spawn` for data-parallel work; use these for long-lived threads and waiting.
- `std.thread`: `thread.spawn(alloc, entry, arg) -> Result<Thread, ThreadError>` where `entry` is
  `void f(mut void* arg)` (`mut` so it can write through the state); pass `&mut state`
  and cast back inside (`mut S* s = arg as mut S*;`). Every `Thread` is finished once: `t.join()` or
  `t.detach()` (panics on a second call). `thread.yield_now()`, `thread.current_id()`, `thread.sleep(d)`.
  A new thread starts with the DEFAULT context (not the spawner's).
- `std.sync` (each `create_*(alloc)` → `Result<_, SyncError>`, release with `.destroy()`; methods take
  read-only `self`, so share them via `S*` / fields of a shared struct):
  `Lock` (`create_lock`; `lock try_lock unlock`), `CondVar` (`create_cond_var`; `wait(&lock)`,
  `wait_timeout(&lock, dur) -> bool`, `notify_one`, `notify_all`; always wait in a `while` loop),
  `RwLock<T>` (`create_rw_lock<T>(alloc, init)`; `@view` `read() -> T*` + `read_unlock()`, `write() -> mut T*`
  + `write_unlock()`, `try_read`/`try_write` → `T?`/`mut T?`), `WaitGroup` (`create_wait_group`; `add(n) done() wait() count()`),
  bounded MPMC `Channel<T>` (`create_channel<T>(alloc, cap)`; `send(v) -> Status<ChannelError>`, `recv() -> Option<T>`
  (`none` once closed and drained), `try_send`, `try_recv -> Result<T, ChannelError>`, `send_timeout`, `recv_timeout`,
  `close() is_closed() len() capacity()`; `ChannelError` = `Closed Full Empty Timeout`).

### `std.encoding` (`hex`, `base64`, `url`) and `std.crypto`
- Shared `encoding.EncodingError` (`InvalidLength InvalidChar BufferTooSmall OutOfMemory`). Encoders come in three
  forms: into a buffer (`encode(src, &mut out) -> string` view, panics if too small), `append(&mut sb, ..)` to a
  `StringBuilder`, `encode_alloc(alloc, ..)`; decoders: `decode(text, &mut out) -> Result<usize, EncodingError>`, `decode_alloc`.
- `hex`: `encode`, `encode_upper`, `encoded_len`, `decoded_len`, `digit_value(c)` (255 = not hex).
- `base64`: `Variant.Standard | StandardNoPad | UrlSafe | UrlSafeNoPad` passed to every call; `encoded_len(n, v)`,
  `decoded_len_max(n)`; decode accepts optional padding, rejects non-canonical bits.
- `url`: `parse(text) -> Result<Url, EncodingError>` (`scheme user_info host port: Option<u16> path query fragment`,
  all undecoded views; IPv6 hosts without brackets), `append_encoded` / `append_form_encoded(&mut sb, s)`,
  `decode` / `decode_form(s, &mut out)` (`+` → space), `query_iter(q)` (`it.next() -> Option<QueryParam{key, value}>`),
  `query_get(q, key) -> Option<string>` (raw), `append_query_param(&mut sb, k, v)`.
- `std.crypto`: `fill_random(&mut buf) -> Status<IoError>` (OS CSPRNG), `random_u64()`, `constant_time_eq(a, b)`,
  `secure_zero(&mut buf)`. `std.crypto.sha256` / `sha1`: `hash(bytes) -> Digest { u8[32|20] bytes }`, streaming
  `create()` + `.update(bytes)` / `.update_str(s)` + `.finish()` (non-consuming); compare digests with `d.eq(other)`
  (arrays have no `==`). `std.crypto.hmac`: `hmac.sha256(key, msg) -> sha256.Digest`, `verify_sha256(key, msg, tag)`
  (constant time, tag ≥ 16 bytes), streaming `create_sha256(key)`. Inside a module that has a function named like an
  imported module (`sha256`), alias the import (`import std.crypto.sha256 as sha;`).

### `std.json`
- `json.parse(alloc, text) -> Result<Value, json.Error { kind: ErrorKind, offset }>`; pass an arena
  (`ArenaAllocator`) and free it all at once; unescaped strings are views of `text` (keep it alive).
  Iterative parser, depth ≤ `json.MAX_DEPTH` (256), input must be UTF-8. `json.position_of(text, offset)` → line/column.
- `Value` = `Null | Bool{value} | Int{i64 value} | Float{f64 value} | String{value} | Array{Value[] items} | Object{Member[] members}`.
  Accessors: `is_null as_bool as_i64 as_f64 as_str` (→ `Option`), `len items members`, chaining
  `v.get("k").at(0).get("x")` (missing → a shared JSON null, so test with `.is_null()`), `find(key) -> Value?`
  when presence matters.
- Writing: `mut json.Writer w = json.writer(&mut sink, indent);` (`indent` 0 = compact) then `begin_object/end_object`,
  `begin_array/end_array`, `key(name)`, `write_string write_int write_uint write_float write_bool write_null
  write_value(&v)`; I/O errors are sticky → check `w.status()` at the end; misuse (value without key, unbalanced
  end, NaN) panics.
- Structs: `w.write_struct(&val, @fields(T))`, `json.decode_struct(&value, &mut val, @fields(T)) -> Status<json.Error>`
  (fields: bool, integers, f32/f64, string; missing members keep the field; range/type → `TypeMismatch`).
- Nested/typed (any data type via `@schema`): `w.encode(&val)` and `json.decode(&value, &mut val, alloc)` (see `std.pack`).

### `std.pack` (fast serialization: binary, text, wire)
```vex
import std.pack;
import std.pack.Skip;                 // or `import std.pack.*;` (Pack, Skip, Was, Quant, ...)
import std.pack.Was;
import std.pack.text;
import std.pack.wire;

@pack.Pack(version: 2) struct Save { @Was("hp") int health; Vec3 pos; Item[] items; @Skip u64 gpu; }
mut pack.Buffer buf = pack.buffer(ctx.allocator);  defer buf.destroy();   // growable bytes, `.view()`, `.as_str()`, `.clear()`
pack.encode(&mut buf, &save).unwrap();                // binary + embedded schema (`encode_raw`: no schema, exact layout only)
mut Save s = Save {};  pack.decode(buf.view(), &mut s, &mut arena).unwrap();   // strings/aligned ro slices VIEW the input
text.write(&mut buf, &save).unwrap();  text.read(src, &mut s, &mut arena).unwrap();   // `Save { health = 3 ... }`
text.dump(bytes, &mut buf, &mut arena).unwrap();      // binary -> text without knowing the type
mut wire.BitWriter w = wire.bit_writer(&mut buf);  wire.write_delta(&mut w, &prev, &now).unwrap();  w.flush().unwrap();
mut wire.BitReader r = wire.bit_reader(bytes);  wire.read_delta(&mut r, &prev, &mut out, &mut arena).unwrap();
```
- Binary values are memory images: plain-data structs/arrays/slices are one `memcpy`; data from another version of the type
  still decodes (fields matched by name or `@Was`, added/removed/reordered fields, numeric type changes, `T` <-> `Option<T>`,
  enum/union variants by name). Missing fields and `@Skip` fields KEEP their value on decode. Pointers/interfaces must be `@Skip`.
- `@pack.Pack(name, version)` (optional, on structs): display name + `pack.info(bytes).version`. `@Quant(bits, min, max)`: wire only.
- `pack.Error { ErrorKind kind; usize offset; }` (`UnexpectedEof BadMagic BadVersion Incompatible BadSchema BadData Unsupported
  Syntax TypeMismatch TooDeep OutOfMemory`), `pack.error_name(k)`. `pack.decode_dynamic(bytes, alloc)` -> `Dynamic { schema, value }`.
  `pack.schema_of<T>()` + `encode_value`/`decode_value`/`text.write_value`/`wire.write_value` for run-time typed values.
- Typed JSON/TOML via the same schemas (nested structs, slices, enums, `Option`, `@pack.Skip`/`@pack.Was`):
  `w.encode(&v)` (json.Writer), `json.decode(&value, &mut out, alloc)`, `toml.decode(&value, &mut out, alloc)`.

### `std.net`
- Addresses: `IpAddr { family: Family.V4|V6, bytes: u8[16], scope_id }`, `SocketAddr { ip, port }` (both `fmt.Formattable`);
  `net.ipv4(a, b, c, d)`, `net.ipv6([u16; 8])`, `localhost_v4/_v6()`, `any_v4/_v6()`, `socket_addr(ip, port)`,
  `parse_ip(s)`, `parse_socket_addr("1.2.3.4:80" | "[::1]:80")` (→ `AddrParseError`), `ip.eq(o)`, `sa.same(o)`,
  `is_loopback`, `is_unspecified`, `ip.to_text(&mut buf64)`. DNS: `net.resolve(host, port, &mut out[]) -> Result<usize, IoError>`.
- TCP: `net.connect(addr)`, `connect_timeout(addr, dur)`, `connect_host(host, port)` → `TcpStream : io.Reader, io.Writer`
  (`read write flush close shutdown(Shutdown.Read|Write|Both) wait_readable(dur) set_read_timeout(some(d)|none()) set_write_timeout
  set_nonblocking set_nodelay local_addr peer_addr`); `net.listen(addr)` (port 0 = any; check `.local_addr()`) →
  `TcpListener` (`accept() -> Result<TcpStream, IoError>`, `set_nonblocking`, `close`, `raw_handle() -> i64`, `net.TcpListener.from_raw_handle(h)`).
- TLS (`std.tls`): `tls.connect_host`, `tls.wrap_client` (STARTTLS), `tls.system_roots_pem(alloc) -> Result<string, IoError>` (`SSL_CERT_FILE`, Unix CA bundles, Windows `ROOT` cert store), `TlsStream.wait_readable(dur) -> Result<bool, IoError>` (checks buffered plaintext before polling the socket).
- UDP: `net.bind_udp(addr)` → `UdpSocket` (`send_to(bytes, addr)`, `recv_from(&mut buf) -> Result<Datagram{len, from}, IoError>`,
  `connect_peer(addr)` + `send`/`recv`, `set_read_timeout`, `set_broadcast`, `set_nonblocking`, `local_addr`, `close`).
- Errors are `IoError`: expired socket timeouts → `TimedOut`, non-blocking would-wait → `WouldBlock`.

### `std.kv` (embedded transactional database)
```vex ignore
import std.kv;
import std.kv.Db;
import std.kv.TableDef;

mut Db db = kv.open(ctx.allocator, "save.db", kv.default_options()).unwrap();   // kv.open_memory(alloc, opts) for tests
defer db.close();
TableDef<u64, string> names = kv.define("names", kv.u64_codec(), kv.string_codec());

mut kv.WriteTxn tx = db.begin_write().unwrap();     // one writer at a time (try_begin_write -> KvError.Locked)
defer tx.abort();                                   // no-op after commit
var t = tx.open_table(names).unwrap();              // creates it; tx.table(def) requires it to exist
tx.put(t, 7, "ada").unwrap();
bool gone = tx.delete(t, 3).unwrap();
tx.commit().unwrap();                               // one fsync (Durability.Immediate)

mut kv.ReadTxn r = db.begin_read().unwrap();        // snapshot; many readers, any thread (share `Db*`)
defer r.end();
var rt = r.table(names).unwrap();                   // KvError.TableNotFound
Option<string> v = r.get(rt, 7).unwrap();           // view valid until r.end(); r.get_copy(rt, k, alloc) to keep it
mut kv.Cursor<u64, string> c = r.range(rt, kv.included<u64>(1), kv.excluded<u64>(10));  // scan(t), prefix(t, p)
while (c.next()) { u64 k = c.key(); string s = c.value().unwrap(); }   // prev(), seek(k); views valid until next move
c.status().unwrap();
```
- Transaction-centric calls: `tx.put(table, k, v)`, never `table.put`. `Table<K, V>` belongs to the transaction that
  opened it. Codecs: `bytes_codec string_codec u64_codec i64_codec u32_codec i32_codec` (integers big-endian, signed with
  flipped sign bit, so byte order == numeric order); custom: `kv.Codec<T> { encode: fn(T*, mut kv.Scratch*) -> u8[],
  decode: fn(u8[]) -> Result<T, KvError> }` (allocate encode output with `scratch.buffer(n)`). `kv.bytes_table(name)`.
- Write txn extras: `delete_range(t, lo, hi) -> Result<u64>`, `delete_table(name) -> Result<bool>`, `count(t)`; its cursors
  see its own changes and survive put/delete (they re-seek after the last key).
- Errors: `KvError` (`Io { error }`, `Corrupted { page }`, `TableNotFound`, `Locked`, `KeyTooLarge`, `BadValue`,
  `OutOfMemory`, `Incompatible`, `TooManyReaders`) has payloads, so compare with `kv.error_name(e) == "Locked"` or
  `kv.corrupted_page(e)`. Keys ≤ `kv.max_key_len(page_size)` (999 for 4 KiB pages).
- Options (`kv.default_options()`): `page_size`, `durability` (`Immediate` | `Eventual`), `max_readers`, `create`,
  `keep_commits` (2-8), `cache_pages`. Integrity: every page is CRC-32C checked against its parent; a torn last commit
  is rolled back on `open`; `db.check()` scrubs the file; `kv.open_rollback(alloc, path, opts)` restores the newest
  intact retained commit. `db.stats()`. One process per file (`KvError.Locked`).

### `std.uuid`, `std.signal`, `std.process`, `std.cli`, `std.http`
- `std.uuid`: `Uuid : fmt.Formattable` (`{:X}` uppercase), `uuid.nil()`, `max()`, `from_bytes`, `from_slice`, `v4()`,
  `v4_with_rng`, `v7()`, `v7_at(unix_ms, rng)`, `parse(s)` (canonical 36, compact 32, `{...}`, `urn:uuid:...`),
  `.to_string(&mut buf36)`, `.to_string_upper`, `.version()`, `.variant()`, `.is_nil()`, `.timestamp_ms()`, `.eq()`, `.cmp()`.
- `std.signal`: `Signal` (`Interrupt Terminate Hangup User1 User2`), `install`, `install_shutdown`, `restore`, `ignore`,
  `is_set`, `take` (atomic check & clear), `clear`, `any_shutdown`, `raise`, `wait_timeout(sig, dur)`.
- `std.process`: `Command` (`process.command(alloc, prog)`, `.arg`, `.args`, `.env`, `.clear_env`, `.cwd`,
  `.stdin_mode/.stdout_mode/.stderr_mode(Stdio.Inherit|Pipe|Null)`, `.spawn()`, `.status()`, `.output(alloc)`, `.destroy()`),
  `Child` (`.pid()`, `.take_stdin() -> Option<PipeWriter>`, `.take_stdout()/take_stderr() -> Option<PipeReader>`,
  `.wait()`, `.try_wait()`, `.kill()`, `.destroy()`), `ExitStatus` (`.code`, `.signal`, `.exited`, `.success()`),
  `Output` (`.status`, `.out`, `.err`, `.stdout_str()`, `.stderr_str()`, `.destroy(alloc)`), `current_pid()`.
- `std.cli`: `Parser` (`cli.create(alloc, name, desc)`, `.flag(short, long, help)`, `.option(short, long, vname, def, help)`,
  `.positional(name, req, help)`, `.subcommand(name, help)`, `.parse(args) -> Result<Matches, CliError>`,
  `.write_help(w)`, `.format_help(alloc)`, `.destroy()`); `Matches` (`.has`, `.count`, `.get`, `.get_all`,
  `.get_i64/u64/f64`, `.positional`, `.positional_count`, `.subcommand`, `.help_requested`, `.destroy()`).
- `std.http`: `Method` (`Get Head Post Put Delete Connect Options Trace Patch`, `.as_str()`, `parse_method`),
  `StatusCode` (`STATUS_OK`, `STATUS_NOT_FOUND`, ..., `.reason()`, `.is_success/redirect/client_error/server_error`),
  `Version` (`HTTP_1_0`, `HTTP_1_1`), `Headers` (`headers_create`, `.append`, `.set`, `.remove`, `.get`, `.contains`,
  `.len`, `.at`, `.destroy`), `Request` / `Response` (`.destroy(alloc)`), `read_request`, `read_response`,
  `write_request`, `write_response`, `ChunkedReader : io.Reader`, `ChunkedWriter : io.Writer` (`.finish()`), `default_limits()`.
  Streaming bodies: `read_response_head(alloc, r, lim)` (status + headers only) then `mut http.BodyDecoder d = http.body_decoder(&resp, method).unwrap();`
  and `d.read(conn, &mut buf)` (pass the connection on every call; `content_length() -> Option<u64>`, `is_done()`).
- `std.http.client` (HTTP/1.1 + HTTPS client; imports `std.tls`): `mut client.Client c = client.create(alloc, client.Options {});` +
  `defer c.destroy();` (`Options`: `ca_pem` (empty = OS trust store), `insecure_skip_verify`, `timeout`, `connect_timeout`,
  `max_redirects` (0 = 5), `no_redirects`, `limits`, `user_agent`; zero fields = defaults). `c.get(url) -> Result<client.Response, ClientError>`
  (`.status()`, `.header(name)`, `.body()`, `.text()`, `.url` final URL, `.destroy()`), `c.send(&client.Request { method, url, headers: &hs, body })`,
  streaming `c.open(&req) -> Result<client.Stream, ClientError>` (`Stream : io.Reader`; `.status()`, `.header()`, `.content_length()`, `.close()`),
  `c.download(url, dest_path, &client.DownloadOptions { resume, max_bytes, progress: &mut p, headers })` -> `client.Download { size, resumed, status }`
  (resumes with `Range`; `progress` implements `client.Progress { bool progress(mut self, u64 done, Option<u64> total); }`, return `false` to cancel).
  `ClientError` has payload variants (`HttpStatus { code }`, `File { error }`): compare with `client.error_name(e) == "TimedOut"` or
  `client.status_code(e) -> Option<u16>`. Redirects `https` -> `http` are refused (`InsecureRedirect`); one connection per request.

### `std.csv`, `std.toml`, `std.glob`, `std.regex`, `std.compress`, `std.archive`, `std.testing`, `std.bench`
- `std.csv`: `Reader` (`csv.reader(s)` / `reader_with(s, opts)`, `.next_record(alloc) -> Result<Option<Record>, CsvError>`,
  `Record.fields`, `.destroy(alloc)`), `Writer` (`csv.writer(w)` / `writer_with`, `.write_field`, `.end_record`, `.write_record`, `.set_crlf`).
- `std.toml`: arena-friendly TOML v1.0 `toml.parse(alloc, text) -> Result<Value, Error>`, `position_of(text, offset)`;
  `Value` (`Null Bool Int Float String DateTime Array Table`) with chaining `.get(k)`, `.at(i)`, `.find(k)`, `.as_bool/i64/f64/str/datetime`, `.len`, `.items`, `.entries`.
  Typed: `toml.decode(&value, &mut config, alloc)` fills structs/arrays/enums/`Option` (keys by field or `@pack.Was` name).
- `std.glob`: `match_pattern(pat, path)` (path-aware `*`, `**`, `?`, `[a-z]`, `[!a-z]`), `match_str(pat, s)`, `validate`,
  `expand(alloc, pat) -> Result<List<string>, GlobError>` + `free_matches(alloc, &mut list)`.
- `std.regex`: linear-time Pike VM `regex.compile(alloc, pat) -> Result<Regex, RegexError>`, `.destroy()`, `.is_match`,
  `.find`, `.find_at`, `.captures`, `.captures_at` (`Captures.group(i) -> Option<Match>`), `.find_all`, `.replace`, `.replace_all`.
- `std.compress`: pure-Vex RFC 1951/1950/1952 `adler32`/`adler32_update`, `deflate_{compress,decompress}`,
  `zlib_{compress,decompress}`, `gzip_{compress,decompress}` (plus `*_with_level`, `*_limited`, and `*_stream` over `io.Reader`/`io.Writer`).
- `std.archive`: shared `ArchiveError` (`Corrupt Unsupported UnsafePath TooLarge TooManyEntries ChecksumMismatch OutOfMemory Io { error }`;
  `archive.error_name(e)`), `EntryKind` (`File Dir Symlink Other`), `Limits { max_entry_bytes, max_total_bytes, max_entries }` (zero = defaults),
  `is_safe_path(name)`.
  - `std.archive.tar` (streaming ustar + PAX): `mut tar.Writer w = tar.writer(&mut out);` `add_file(name, bytes, mode, mtime)`, `add_dir`,
    `add_symlink(name, target, mtime)`, `begin_file(name, size, mode, mtime)` + `io.write_all(&mut w, ..)`, `add_tree(alloc, src_dir, prefix)`, `finish()`;
    `mut tar.Reader r = tar.reader(&mut src);` `r.next(alloc) -> Result<Option<tar.Entry>, ArchiveError>` (`mut tar.Entry e`, `.name .kind .size .mode .mtime .link_target`,
    `e.destroy(alloc)`), entry data via `r.read(&mut buf)` (`Reader : io.Reader`); `tar.extract(alloc, &mut src, dest_dir, archive.Limits {})`.
    `.tar.gz`: `compress.gzip_compress` / `gzip_decompress_limited` around it.
  - `std.archive.zip` (in memory): `mut zip.Writer w = zip.writer(alloc, &mut out);` + `defer w.destroy();`, `add_file(name, bytes, zip.FileOptions { method: zip.Method.Deflate|Store, mode, mtime })`,
    `add_dir(name, mode, mtime)`, `add_tree(src_dir, prefix)`, `finish()`; `mut zip.Archive a = zip.open(alloc, bytes).unwrap();` + `defer a.destroy();`,
    `a.len()`, `a.entries()` (`@view`), `a.find(name) -> Option<zip.Entry>`, `a.read(alloc, &entry, max_bytes) -> Result<mut u8[], ArchiveError>` (CRC checked);
    `zip.extract(alloc, bytes, dest_dir, archive.Limits {})`. Both `extract`s refuse unsafe names and links and restore permission bits.
- `std.testing`: `TempDir` (`testing.temp_dir(alloc, prefix)`, `.path()`, `.join`, `.write_file`, `.read_string`, `.free_str`, `.cleanup()`),
  assertions `expect`, `expect_eq`, `expect_ne`, `expect_approx_f32/f64`, `expect_contains/starts_with/ends_with`,
  `expect_slice_eq`, `expect_ok/err/some/none`, `run_cases(cases, fn)`.
- `std.bench`: `Bench` (`.iter()`, `.pause_timer()`, `.resume_timer()`, `.set_bytes(n)`), `BenchResult : fmt.Formattable`,
  `bench.run(name, f)`, `bench.run_with(name, opts, f)`, `bench.black_box(v)`, `bench.report(w, results)`, `bench.print_report(results)`.

## Error quick-reference

| Code | Usual fix |
|------|-----------|
| E0201 | syntax: `++`, missing parens around `if`/`while` condition, C-only construct, or `<`/`>` before `\|\|` (parenthesize `(a < b) \|\| (c > d)`); `x as u64 * 2` reads `u64*` as a type (write `(x as u64) * 2`); `if (a.b * c >= d)` parses as a declaration (write `if (d <= a.b * c)`) |
| E0308 | add `as T`; or `string` passed where `char*` expected (use a literal or `s.ptr`) |
| E0384 / E0594 / E0596 | add `mut` to the binding / pointer type, or pass `&mut` |
| E0381 | immutable local without initializer: initialize or make it `mut`. Also a `mut` local/global or an omitted literal field whose zero value holds a null non-null pointer/interface/fn pointer (e.g. a struct with a `mut Allocator` field): initialize it, build it in its constructor, or wrap the field in `Option<T>` / make it `T?` |
| E0801 | unwrap `T?` with `if (T* x = maybe)` or `??` |
| E0810 | add missing arms or `else =>` |
| E0515 / E0597 / E0598 | don't let stack/arena pointers escape; return by value or take `mut Arena*`. Through a call (label "passed to `f`"): the callee keeps the pointer; pass longer-lived data or make the callee copy it |
| E0593 | method on a type from another module: drop `self` (plain function, call `f(&x)`) or move it into the type's module |
| E0616 / E0603 | add `pub` to the field / item |
| E0617 | printf a string with `"%.*s", s.len as int, s.ptr` |
| E0282 | give explicit type args `f<int>(..)` or a typed declaration instead of `var` |
| E0605 | invalid cast: no integer→pointer, no pointer→non-`usize`/`isize` integer |
| E0833 | generic struct cannot declare `: Interface`; use a non-generic wrapper or concrete functions |
| E0843 | generic function cannot be used as a function pointer value; write a concrete wrapper (`sort.less_i32`) |
| E0844 / E0845 | `@sizeof(void)` / `@slice` of a `void*` or non-pointer: cast to a typed pointer first |
| E0589 | local used or freed again after `mem.destroy`/`free_slice` in the same block: move the free after the last use (`defer`) |
| E0590 | a `@noescape` parameter is stored in a global/heap/ctx (directly or via a callee): copy the data, or drop the pin |
| E0745 | `&` of a temporary (or `&s[i]` on a `string`), or a method on a temporary whose result could point into it: store in a local first |
| E0870 | side effect (`&mut`, mutating call) inside `assert`: compute into a local first |
| E0880 | `try`/`catch`/`??` operand is not `Option`/`Result`/`Status` (or `catch (e)` on an `Option`, `??` on a `Status`) |
| E0881 | `try`'s failure doesn't fit the return type: same `E` needed, `Option` only into `Option`; convert with `catch (e) return err(..)` |
| E0882 | `try`/`catch` in a `while` condition, `for(;;)` header, `&&`/`\|\|`/`??` right side or assertion: move into its own statement |
| E0883 | `catch` handler falls through: end it with `return`/`break`/`continue`/`panic` (use `??` for a default) |
| E0902 | parallel body writes shared state: use the element binding, `out[i]`, `reduce`, an atomic or `Mutex` |
| E0903 / E0904 | spawns in a `scope` borrow overlapping places / place used while borrowed: split the data, `.wait()` first |
| E0906 | `break`/`return` in `parallel for`: use `continue`, compute results per element |
| E0907 / E0908 | atomic used with operators or copied: use `.load()` / `.store()` / `.add()`, pass by pointer |
| E0909 / E0901 | ambiguous / unknown `ctx.name`: write `ctx.module.name`, or declare it in `pub context { }` |
| E0911 | detached spawn borrows a local: wrap it in `scope { }` |
| E0912 | lock pointer stored or used after `unlock()`: keep it local, `defer m.unlock()` |
| E0950 | unknown module kind: use `clib`/`safe`/`gc`/`compute` or map it under `[module_kinds]` |
| E0952 | feature not allowed in this module kind (e.g. pointer cast in a `gc`/`safe` module): use `mem.cast_slice`/`bytes_of`, a local `Arena`, or move that code to a normal module |
| E0953 | `clib` export not C-compatible: pass slices as `T*` + `usize`, make structs/enums `pub` (all fields `pub` for by-value use) |
| E0461 | C++ header import failed: check header path, `-I` / `[cpp] include_dirs`, and `[cpp] std` |
| E0955 | `gc` program uses threads: remove `parallel for`/`spawn`/`Mutex` |
| W0002 | `_ = call();` |
| W0003 | stray `///`: use `//` |
| W0005 | `break` inside `match` exits the `match`, not the loop: use a `mut bool` flag or `return` |

Full table: spec/23-diagnostics.md.
