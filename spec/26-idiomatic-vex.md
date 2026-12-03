# Idiomatic Vex

The other chapters say what the compiler accepts. This one says what Vex is *for*: the ideas behind the
language, the trade-offs it makes on purpose, and how code written in its spirit looks. It is a vision,
not a rulebook. The language is still moving, and where this chapter and a rule elsewhere disagree, the
rule wins.

## Why Vex exists

Vex grew out of annoyances with other languages, and most of its design is an answer to one of them.

| Annoyance | Vex's answer |
|-----------|--------------|
| C makes you write headers, forward declarations and `typedef`s, and keep them in sync | No headers; declarations can come in any order; a type is named by its declaration |
| In C any pointer may be null and nothing checks it | Pointers are non-null unless the type says `T?`, and a `T?` must be checked before use |
| C strings and `printf` are error prone and verbose | A `string` type with a length, `std.fmt` with `{}` placeholders |
| Rust is safe but demanding, most of all with lifetimes and `async` | A cheap escape analysis instead of a borrow checker; parallelism as `parallel for` and `scope`, no `async` |
| Very abstract languages hide what the machine does | Plain structs and functions, and generated C you can read |
| Cross-platform code means a code path per operating system | One source tree for Linux, macOS and Windows, cross-compiled from any of them |
| Even in Zig, an interface is a hand-built vtable | `interface` + `struct S : I`: the compiler writes the vtable |

Vex keeps C's model of a program (plain data, functions, memory you control, a native binary) and
removes the friction around it. It sits close to Zig and Jai, a little higher level than both: interfaces
are one declaration, collections and formatting come with the standard library, and the same program
builds for every platform.

Two words sum it up: **simplicity** and **convenience**. When they pull in different directions, Vex picks
the convenience that keeps the output simple: sugar in the source is welcome, magic in the generated
program is not.

## What Vex is not

Being clear about what Vex does not try to be keeps its design (and code written in it) honest.

- **Not safe at any price.** The compiler catches the mistakes that are cheap to catch: null pointers,
  writes through read-only pointers, pointers that outlive their memory, out-of-bounds indexing, data
  races in `parallel for`. It does not try to prove a whole program correct, and it does not make you
  restructure working code to satisfy a checker.
- **Not object-oriented.** There are no classes, inheritance, constructors or destructors. Polymorphism
  exists (interfaces, generics), but it is a tool you pick, not the shape every program has.
- **Not functional.** There are no closures or lambdas, and functions do not capture state. Function
  pointers are plain C function pointers.
- **Not minimal for its own sake.** The standard library is large, and convenience features are welcome
  when they lower to code you could have written by hand.
- **Not a new ecosystem.** Vex compiles to C and talks to C directly: existing C libraries are part of the
  toolbox, not something to replace.

## How to judge a feature (or your own API)

The same questions decide whether something belongs in the language and whether a piece of Vex code is
idiomatic:

1. **Can a reader tell what it does** without looking anything up?
2. **Does it lower to code you could have written yourself?** If the generated C would surprise you,
   the feature is doing too much.
3. **Does it behave the same on every platform?**
4. **Does it remove something people write all the time?** Convenience earns its place by being used
   constantly, not by being clever once.
5. **Is there already a way to do it?** A second way to say the same thing makes every reader learn both.

## Simple to read beats clever to write

There should be one obvious way to do a thing, and reading code should never require knowing a trick.
Vex has no operator overloading, no inheritance, no implicit conversions that lose information and no
hidden control flow: a call is a call, a function is only left through `return`, `try` or `panic`, and
every allocation names its allocator.

The same goes for code written in Vex. Prefer the plain loop over the helper that hides it, the explicit
`as` over an inference puzzle, and the early `return` over nested conditions:

```vex
struct Item { string name; int qty; }

// Instead of nesting the happy path...
int price_nested(Item* it, int unit) {
    mut int total = 0;
    if (it.qty > 0) {
        if (unit > 0) {
            total = it.qty * unit;
        }
    }
    return total;
}

// ...handle the special cases first and let the rest read straight down.
int price(Item* it, int unit) {
    if (it.qty <= 0) return 0;
    if (unit <= 0) return 0;
    return it.qty * unit;
}
```

## Data is structs, behaviour is functions

Types are plain structs and enums. Behaviour is free functions; a function whose first parameter is
`self` can also be called as a method, which is only notation. There are no `impl` blocks.

A type's methods live in the module that declares the type (E0593), so they are the same everywhere:
which other modules a program happens to load never changes what `value.name()` means, and two
libraries can never clash over a method name on a type neither of them owns. To add behaviour to
someone else's type, write a plain function in your own module. At the call site its module prefix
then says where it comes from:

```vex
struct Player { int hp; }

int health(Player* self) { return self.hp; }          // a method: lives with `Player`

// In a module `render` that does not own `Player`, the same idea is a plain function, called as
// `render.draw_health(&player)` from other modules:
void draw_health(Player* p) { _ = p.health(); }
```

To make another module's type satisfy one of your interfaces, wrap it in a small struct you own and
implement the interface on the wrapper.

### Make the zero value useful

Omitted fields are zero, and `mut T x;` is zero-initialized. Design structs so that the zero value is a
valid, empty state; then `T {}` needs no constructor and a forgotten field is harmless:

```vex
struct Stats { int count; f32 total; f32 max; }

void add(mut Stats* self, f32 v) {
    self.count += 1;
    self.total += v;
    if (v > self.max) self.max = v;
}

f32 mean(Stats* self) {
    if (self.count == 0) return 0;
    return self.total / (self.count as f32);
}

void demo() {
    mut Stats s = Stats {};            // already a valid empty Stats
    s.add(2);
    s.add(4);
    _ = s.mean();
}
```

Write a `create` function only when a value needs resources (memory, a file, a device) or has invariants
that zero does not satisfy. Prefer an associated function (`Type.create(...)`, `Type.from(...)`) in the
type's module so importing the type brings its constructors along without colliding across types in the
same module.

### Say what a value can be with tagged unions

When a value is one of several kinds, use a tagged union rather than a kind field next to fields that
only sometimes mean something. `match` then forces every kind to be handled:

```vex
// Instead of a kind field and fields that only sometimes apply...
enum ShapeKind { Circle, Rect }
struct LooseShape { ShapeKind kind; f32 r; f32 w; f32 h; }   // what is `r` for a Rect?

// ...let the type say it.
enum Shape { Circle { f32 r }, Rect { f32 w, f32 h } }

f32 area(Shape s) {
    match (s) {
        Shape.Circle { r } => return 3.14159 * r * r,
        Shape.Rect { w, h } => return w * h,
    }
}
```

Leave out `else =>` when you match over your own enum: adding a variant later then becomes a compile
error at every `match` that has to handle it, instead of a silent fallthrough.

### Choose the kind of polymorphism deliberately

Vex has four ways to let one piece of code work with different things. They are not interchangeable:

| You have | Use | Because |
|----------|-----|---------|
| A closed set of kinds, all known in one place | A tagged union + `match` | Exhaustive, no indirection, values stay plain data |
| An open set of types, implemented elsewhere (plugins, renderers, sinks) | An `interface` | Dynamic dispatch through a fat pointer; new types add no edits to old code |
| One algorithm over types known at compile time (containers, math) | Generics with bounds | Monomorphized: as fast as hand-written code for each type |
| One callback (a button action, a comparator) | A function pointer | No type to declare; pass the state it needs as a parameter |

```vex
interface Sink { void write(mut self, string line); }

struct Counter : Sink { int lines; }
void write(mut Counter* self, string line) { self.lines += 1; }

void log_all(mut Sink out, string[] lines) {
    for (l in lines) { out.write(l); }
}

T largest<T: ord>(T[] xs) {
    mut T best = xs[0];
    for (x in xs) { if (x > best) best = x; }
    return best;
}

struct App { int clicks; }
struct Button { string label; fn(mut App*) on_click; }
void count_click(mut App* app) { app.clicks += 1; }

void press(Button* b, mut App* app) { b.on_click(app); }
```

Reach for the simplest one that fits; a tagged union is often enough where other languages would build a
class hierarchy.

## Effects are visible where they happen

A reader should see what a line can change without opening other files.

- Bindings are immutable unless marked `mut`. Make something `mut` because it changes, not by habit.
- A function that writes through a pointer takes `mut T*`, and the caller writes `&mut` to hand one
  over, so `scale(&mut mesh, 2)` announces the write at the call site.
- A pointer that may be null says so in its type (`T?`) and must be checked before use. Make a pointer
  nullable only when "nothing" is a real, expected case.

How to pass a parameter follows from what the function does with it:

```vex
struct Vec2 { f32 x; f32 y; }
struct Mesh { Vec2[1024] points; usize len; }

// Small values: by value.
Vec2 midpoint(Vec2 a, Vec2 b) {
    return Vec2 { x: (a.x + b.x) / 2, y: (a.y + b.y) / 2 };
}

// Large values the function only reads: a read-only pointer.
Vec2 centroid(Mesh* m) {
    mut Vec2 sum = Vec2 {};
    for (i in 0..m.len) {
        sum.x += m.points[i].x;
        sum.y += m.points[i].y;
    }
    f32 n = m.len as f32;
    return Vec2 { x: sum.x / n, y: sum.y / n };
}

// Values the function changes: a mutable pointer.
void translate(mut Mesh* m, Vec2 d) {
    for (i in 0..m.len) {
        m.points[i].x += d.x;
        m.points[i].y += d.y;
    }
}
```

Return results by value too, even structs: it is cheap, and it never creates a lifetime question.

## Errors are values, bugs are panics

A failure the program should handle (a missing file, a full buffer, bad input) is a value: `Option`,
`Result` or `Status` from `std.core`. `try` passes a failure up to the caller, `catch` handles it in place,
`??` replaces it with a default ([Error handling](spec:error-handling)). There are no exceptions, so every
place a function can fail is visible in its signature and every place a failure leaves a function is
spelled `try` or `return`.

A broken invariant is a bug, not an error: check it with `assert` (or `debug_assert` for checks too slow
for release builds) and stop with `panic`. Do not return an error for something only a bug can cause; the
caller cannot handle it meaningfully.

```vex
f32 average(f32[] xs) {
    assert(xs.len > 0, "average of an empty slice");   // a caller bug, not an error
    mut f32 sum = 0;
    for (x in xs) { sum += x; }
    return sum / (xs.len as f32);
}
```

### Give each module its own error type

Make the error type a small `enum` that names what went wrong in that module's terms, and convert at the
boundary between modules with `catch`. `try` never converts on its own, so every conversion is a line you
can read:

```vex
import std.core.*;
import std.string;

enum ParseError { Empty, NotANumber }
enum LoadError { Missing, BadConfig, TooLarge }

Result<u32, ParseError> parse_size(string s) {
    if (s.len == 0) return err(ParseError.Empty);
    u64 n = string.parse_u64(s, 10) catch return err(ParseError.NotANumber);
    return ok(n as u32);
}

LoadError from_parse(ParseError e) {
    match (e) {
        ParseError.Empty => return LoadError.Missing,
        ParseError.NotANumber => return LoadError.BadConfig,
    }
}

Result<u32, LoadError> load_size(string s) {
    u32 n = parse_size(s) catch (e) return err(from_parse(e));
    if (n > 4096) return err(LoadError.TooLarge);
    return ok(n);
}
```

Use `.unwrap()` and `.expect("why")` where a failure is impossible by construction, in tests, and in small
tools where crashing with a message is the right response. In library code, prefer passing the failure up.

## Memory has a shape

Vex has no garbage collector by default and no destructors, so lifetimes are arranged rather than
inferred. Most programs need only four patterns, and choosing the right one for each piece of data is
most of the work.

### Ownership is in the names

Whoever calls `create` (or `open`, `with_capacity`) owns the result and calls `destroy` (or `close`).
Write the `defer` on the line right after the creation, so the pair is visible at a glance and every exit
path releases it:

```vex
import std.collections.list;
import std.collections.list.List;

int sum_squares(int n) {
    mut List<int> xs = list.create<int>(ctx.allocator);
    defer xs.destroy();
    for (i in 0..n) { xs.push(i * i).unwrap(); }
    mut int sum = 0;
    for (x in xs.items()) { sum += x; }
    return sum;
}
```

A function that hands ownership to its caller says so in its documentation and usually in its name
(`take_items`, `finish`, `to_owned`); everything else returns values or views the caller does not free.
When a fallible constructor acquires a resource that it returns on success, pair the creation with
`errdefer destroy();` so failure paths clean it up automatically without duplicating `catch` blocks.

### Arenas for everything that dies together

Data that lives for one frame, one request or one phase belongs in an arena, reset as a whole when the
phase ends. There is nothing to free one by one, so there is nothing to forget. `ctx.temp` is a built-in
per-thread scratch arena for exactly this:

```vex
struct Frame { int number; }

void draw_hud(Frame* f) {
    string label = string.format(ctx.temp, "frame %d", f.number);
    _ = label.len;                      // ... hand `label` to the renderer
}

void run_frames() {
    for (i in 0..3) {
        Frame f = Frame { number: i };
        draw_hud(&f);
        ctx.temp.reset();               // everything this frame allocated is gone at once
    }
}
```

The compiler rejects using arena memory after a `reset` or `destroy` and returning memory from a local
arena ([Memory](spec:memory/arenas)).

### Handles for relationships

When objects refer to each other (a unit targeting another unit, a node and its parent), store a `Pool`
handle, not a pointer. A handle is plain data that can be copied, stored and compared, and using one
after its object is gone returns `null` instead of reading freed memory:

```vex
import std.collections.pool;
import std.collections.pool.Pool;
import std.collections.pool.Handle;

struct Unit { int hp; Handle<Unit> target; }

void attack(mut Pool<Unit>* units, Handle<Unit> attacker) {
    mut Handle<Unit> target = attacker;
    if (Unit* a = units.get(attacker)) { target = a.target; }
    if (mut Unit* t = units.get_mut(target)) { t.hp -= 1; }   // nothing happens if the target is gone
}
```

Pointers from `get` / `get_mut` and views like `items()` are short-lived by design: use them right away
and fetch them again after the collection changes.

### Return values, take the caller's memory

Return structs by value. When a function must return memory, let the caller choose where it comes from:
library functions take an `Allocator` (or an arena) as a parameter, and applications pass
`ctx.allocator` or an arena of their own. That keeps libraries usable from any allocation strategy:

```vex
import std.core.*;
import std.mem;
import std.mem.Allocator;
import std.mem.AllocError;

/// Byte counts of `data`; the caller frees the result with `mem.free_slice(alloc, counts)`.
pub Result<mut u32[], AllocError> histogram(mut Allocator alloc, u8[] data) {
    mut u32[] counts = try mem.alloc_slice<u32>(alloc, 256);
    for (mut c* in counts) { *c = 0; }
    for (b in data) { counts[b as usize] += 1; }
    return ok(counts);
}

void demo(u8[] data) {
    mut u32[] counts = histogram(ctx.allocator, data).expect("out of memory");
    defer mem.free_slice(ctx.allocator, counts);
}
```

When the escape analysis rejects a pointer, the idiomatic answer is to change the shape (return by
value, take the caller's arena, use a handle), not to work around the check. A module that would rather
not think about memory at all can be a `gc module` ([Module kinds](spec:module-kinds)).

## Data-oriented by default

Vex is built for programs that process a lot of data quickly. Most of that speed comes from the shape of
the data, not from clever code:

- Keep things of the same kind together in arrays and slices of plain structs, and process them in
  loops. Walking a contiguous array beats chasing pointers through a graph of objects.
- Separate hot data from cold: fields touched every frame belong together; rarely used ones can move to
  a parallel array or a side table indexed by the same handle.
- Give plain integer indices and units their own `distinct` type (`pub distinct EntityId u32;`,
  `distinct Meters f32;`) so the compiler catches mix-ups at zero runtime cost.
- Write the loop over the whole batch (`update_all(particles)`) rather than a method called once per
  object from somewhere else; it is easier to optimize and to parallelize.

Data in that shape is one keyword away from using every core:

```vex
struct Particle { f32 x; f32 y; f32 vx; f32 vy; }

void integrate(mut Particle[] ps, f32 dt) {
    parallel for (mut p* in ps) {
        p.x += p.vx * dt;
        p.y += p.vy * dt;
    }
}
```

When a loop is still the bottleneck, the built-in SIMD vector types (`f32x4`, ...) and `std.math` give the
next step without leaving the language.

## One code path for every platform

A Vex program should build and run on Linux, macOS and Windows from the same source, and cross-compile
from any of them (`vex build --target windows`, `--target macos`, ...). Platform differences belong in the
standard library and packages, not in application code:

- files and directories through `std.fs` and `std.path` (never hard-coded `/` or `\`), processes through
  `std.process`, the environment through `std.os`, sockets through `std.net`;
- graphics and windows through the `gpu` package, which picks DirectX, Metal, Vulkan or OpenGL itself.

When something truly differs per platform, isolate it in one small library module and give the rest of
the program one interface to it:

```vex
@if(target.os == "windows") pub string LINE_END = "\r\n";
@if(target.os != "windows") pub string LINE_END = "\n";
```

An application that needs `@if(target.os == ...)` in its own logic usually points at something a library
should provide.

## Concurrency is structure, not machinery

Parallel work is written as the shape of the work, and the compiler checks that shape:

- `parallel for` over data, with `reduce` for totals (shown above);
- `scope { spawn ... }` for a handful of tasks that must all finish before you continue;
- `Mutex<T>` and `atomic<T>` for the little state that is truly shared.

```vex
u64 sum(u64[] xs) {
    mut u64 t = 0;
    for (x in xs) { t += x; }
    return t;
}

u64 sum_halves(u64[] xs) {
    usize mid = xs.len / 2;
    mut u64 total = 0;
    scope {
        var left = spawn sum(xs[0..mid]);      // runs on the job pool
        u64 right = sum(xs[mid..xs.len]);      // meanwhile, on this thread
        total = left.wait() + right;
    }                                          // every spawn has joined here
    return total;
}

struct Hits { Mutex<int> n; }

void record(Hits* h) {
    mut int* n = h.n.lock();
    defer h.n.unlock();
    *n += 1;
}
```

There is no `async`/`await`, no colored functions and no runtime to configure. Waiting on I/O is done by
threads (`std.thread`) and channels (`std.sync`), which are the right tool for long-lived background work.
Share as little mutable state as possible: give each job its own part of the data and combine the results
at the end.

The implicit `ctx` is per thread. Use it for cross-cutting settings (the allocator, the log level, a
scratch arena), not to smuggle application state into functions that should take it as a parameter.
When overriding a context field for a scope, prefer `with ctx.field = value;` over manual save/restore
with `defer`.

## Compile-time features instead of macros

Vex has no macro system. The jobs macros do in other languages have dedicated, readable tools:

| Job | Tool |
|-----|------|
| Registries of commands, routes, systems or tests | `attribute` + `@collect` |
| Serialization, editors, debug printing | `@fields` |
| Shipping assets inside the binary | `@embed` / `@embed_dir` |
| Platform, build-mode and feature configuration | `@if` / `@else` |
| Layout and constant checks | `static_assert`, `@sizeof`, `@alignof` |

```vex
attribute Command for fn(string[]) -> int { string name; string help; }

@Command(name: "count", help: "count the arguments")
int count(string[] args) { return args.len as int; }

int run_command(string name, string[] args) {
    for (c in @collect(Command)) {
        if (c.attr.name == name) return c.func(args);
    }
    return -1;
}
```

Adding a command is writing a function: there is no list to keep in sync.

## The standard library first, C at the edges

Reach for `std` before C: `fmt.println` rather than `printf`, `std.fs` rather than `fopen`, `std.rand` rather
than `rand()`. The std versions take Vex strings and slices, report failures as `Result`s and work the same
on every platform.

`@c_import` is for real C libraries. The idiomatic way to use one is to wrap it behind a small Vex module,
so the rest of the program never sees `char*`, nullable C pointers or C error codes:

```vex
@c_import("math.h") as c;

/// The only place that knows this comes from C.
f64 distance(f64 dx, f64 dy) {
    return c.hypot(dx, dy);
}
```

## Modules and APIs

- One module per file, named after its path (`game/player.vx` is `module game.player;`). Group by what the
  code is about, not by what kind of item it is: no `types.vx` next to `functions.vx`.
- `pub` is the API. Keep it small: make items and fields `pub` when callers need them, not by default.
  A struct with private fields can still be passed around by value; only its module can look inside.
- Import modules and qualify their items (`fmt.println`, `list.create`) so every call says where it comes
  from. Import individual items for types used constantly (`List`, `Handle`), and `import std.core.*;`
  for `Option` / `Result` / `Status`.
- Document every `pub` item with `///`. The first sentence is the summary in `vex docs`; ```vex blocks in
  doc comments are tests (`vmm test --doc`).

### Naming

| Kind | Style | Examples |
|------|-------|----------|
| functions, fields, locals, modules | `snake_case` | `parse_port`, `max_depth`, `game.player` |
| structs, enums, variants, interfaces, attributes | `PascalCase` | `Player`, `Shape.Circle`, `Sink` |
| constants | `SCREAMING_SNAKE_CASE` | `MAX_DEPTH`, `LINE_END` |

Std's verbs are the vocabulary to reuse:

| Name | Means |
|------|-------|
| `create` / `with_capacity` / `open` | makes a resource the caller owns |
| `destroy` / `close` | releases it |
| `get` / `get_mut`, `items` / `items_mut` | read-only / writable access; `_mut` marks the writable twin |
| `is_*`, `has_*` | a `bool` query without side effects (`is_empty`, `is_alive`) |
| `try_*` | an attempt that may not succeed right now, without blocking (`try_lock`) |
| `as_*` | a cheap view of the same data (`as_bytes`) |
| `to_*` | a conversion that may allocate (`to_owned`) |
| `take_*` | moves ownership out to the caller (`take_items`) |

## Writing functions

- Short functions that each do one thing. If a function needs a comment for each section, the sections
  are functions.
- Handle errors and special cases first and return early; the main path then reads straight down.
- Use `var` when the type is obvious from the right side (`var r = parse(s);`), and an explicit type when
  it is not or when the type is the point (`u64 total = 0;`).
- Iterate with `for (x in xs)` and `for (i in 0..n)`; use `for (mut p* in xs)` to update elements in place.
- Fix every warning: `vex check` should print nothing.

## Tests

Tests sit next to the code they test, in the same module, so they can reach private items. They are
stripped from normal builds and run with `vex test` / `vmm test`:

```vex
int clamp_hp(int hp, int max) {
    if (hp < 0) return 0;
    if (hp > max) return max;
    return hp;
}

test "clamp_hp keeps values in range" {
    assert_eq(clamp_hp(-5, 10), 0);
    assert_eq(clamp_hp(15, 10), 10);
    assert_eq(clamp_hp(7, 10), 7);
}

test "a negative max is a bug" should_panic("max must not be negative") {
    panic("max must not be negative");
}
```

Test behaviour through the public functions, keep each test about one thing, and give it a name that
says what should hold. For examples in documentation, a ```vex block in a `///` comment is both the
example and its test. `std.testing` adds temporary directories and richer assertions for larger suites.

## Checklist

Code that follows this chapter usually looks like this:

- Plain structs with useful zero values; tagged unions where a value has kinds; `distinct` types for indices and units.
- Free functions; parameters by value, `T*` or `mut T*` according to what the function does.
- `mut` only on what changes; `T?` only where "nothing" is expected.
- Failures as `Option` / `Result` / `Status`, passed up with `try`, converted with `catch`; `assert` for bugs.
- Every `create` followed by its `defer destroy()` (or `errdefer destroy()` when returning ownership on success); arenas for phases; handles between objects.
- Batches of data in arrays, processed in loops, `parallel for` where it pays.
- No platform `@if` in application logic; std and packages first, C wrapped at the edges.
- A small `pub` surface, `///` on every `pub` item, tests next to the code.
