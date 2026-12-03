# Vex Language Reference

A short tour of every language feature, one small example each. For a guided introduction see
[`tutorial.md`](tutorial.md); for the precise rules see the language reference in [`spec/`](../spec/) (or run `vex docs`).

- [Files and modules](#files-and-modules)
- [Comments and literals](#comments-and-literals)
- [Types](#types)
- [Variables and mutability](#variables-and-mutability)
- [Functions](#functions)
- [Operators](#operators)
- [Control flow](#control-flow)
- [Structs and methods](#structs-and-methods)
- [Pointers and null safety](#pointers-and-null-safety)
- [Enums and `match`](#enums-and-match)
- [Error handling: `try`, `catch`, `??`, `errdefer`](#error-handling-try-catch--errdefer)
- [Arrays, slices and strings](#arrays-slices-and-strings)
- [Embedded files](#embedded-files)
- [Memory: `defer`, arenas and pools](#memory-defer-arenas-and-pools)
- [The context: `ctx`](#the-context-ctx)
- [Parallelism and concurrency](#parallelism-and-concurrency)
- [Interfaces](#interfaces)
- [Generics](#generics)
- [Function pointers](#function-pointers)
- [Attributes and reflection](#attributes-and-reflection)
- [C interop](#c-interop)
- [C++ interop](#c-interop-1)
- [Conditional compilation](#conditional-compilation)
- [Assertions and panic](#assertions-and-panic)
- [Tests](#tests)
- [Safety checks at a glance](#safety-checks-at-a-glance)
- [Command line](#command-line)

---

## Files and modules

Every file starts with its module name. `game/player.vx` is `module game.player;`.

```vex
module game.player;
```

Import a module, a single item, or everything public:

```vex
import game.math;              // use as math.Vec2, math.add(...)
import game.math as m;         // m.Vec2
import game.math.Vec2;         // Vec2 directly
import game.math.*;            // every pub item
```

Everything is private to its module unless marked `pub` (this includes struct fields):

```vex
pub struct Player { pub int hp; int secret; }
pub void heal(mut Player* p) { p.hp += 1; }
```

## Comments and literals

```vex
// line comment          /* block comment */
42   0xFF   0b1010   1_000_000     // integers
1.5   1e9                          // floats
'a'   '\n'   '\x41'                // characters (type u8)
"hello\tworld\n"                   // string
true   false   null
```

Escapes: `\n \t \r \0 \\ \" \' \xNN`.

## Types

| Vex | Meaning |
|-----|---------|
| `bool` | `true` / `false` |
| `int` (`i32`), `i8`, `i16`, `i64`, `isize` | signed integers |
| `uint` (`u32`), `u8` (`byte`), `u16`, `u64`, `usize` | unsigned integers |
| `f32` (`float`), `f64` (`double`) | floats |
| `char` | C `char` (for C interop) |
| `string` | immutable text: `{ ptr, len }` |
| `T*`, `mut T*`, `T?` | pointers (read-only, writable, nullable) |
| `T[N]`, `T[]`, `mut T[]` | array, slice, mutable slice |
| `Arena` | built-in bump allocator |
| `fn(A, B) -> R` | function pointer |
| `void` | no value (return type only) |

Conversions that cannot lose information happen automatically (`i32 → i64`, `f32 → f64`,
`mut T* → T*`, `T[N] → T[]`). Everything else needs `as`:

```vex
int n = 3.9 as int;      // 3
```

`distinct` declares a zero-cost nominal type over a numeric type or `bool`:

```vex
pub distinct EntityId u32;
EntityId id = 1;                  // untyped literals adapt; mixing with u32 is a type error
u32 raw = id as u32;
```

## Variables and mutability

Variables are immutable unless declared `mut`:

```vex
int x = 5;               // cannot be changed
mut int y = 5;           // can be changed
var z = 2.5;             // type inferred (f64)
mut int count;           // `mut` without a value starts at zero
```

## Functions

The return type comes first:

```vex
int add(int a, int b) { return a + b; }
void log() { }
```

`main` is `int main()` or `void main()`.

## Operators

From highest to lowest precedence:

```vex
f(x)  a.b  a[i]                     // call, field, index
-x  !b  ~x  *p  &x  &mut x  try x   // unary / propagate
x as T                              // cast
*  /  %     +  -     <<  >>          // arithmetic, shifts
<  <=  >  >=     ==  !=              // comparison
&   ^   |   &&   ||                  // bitwise, logical
maybe ?? fallback                    // null / Option / Result fallback
expr catch (e) { return ...; }       // error handler (must diverge)
=  +=  -=  *=  /=  %=  &=  |=  ^=  <<=  >>=
```

Conditions must be `bool`; there is no implicit truthiness (`if (n != 0)`, not `if (n)`).

## Control flow

```vex
if (hp <= 0) { die(); } else if (hp < 10) { warn(); } else { ok(); }
while (running) { tick(); }
```

Three kinds of `for`:

```vex
for (i in 0..10) { }                         // 0 to 9
for (x in items) { }                         // each element
for (i, x in items) { }                      // with index
for (mut p* in items) { p.hp += 1; }         // pointer to each element, writable
for (mut int i = 0; i < n; i += 1) { }       // C style
```

`break` and `continue` work in all loops.

## Structs and methods

```vex
struct Vec2 { pub f32 x; pub f32 y; }

Vec2 v = Vec2 { x: 1, y: 2 };       // fields left out are zero
```

A function whose first parameter is `self` is a method:

```vex
f32 len2(Vec2* self) { return self.x * self.x + self.y * self.y; }
void scale(mut Vec2* self, f32 k) { self.x *= k; self.y *= k; }

f32 l = v.len2();                   // same as len2(&v)
```

`Vec2 self` takes a copy, `Vec2* self` reads, `mut Vec2* self` may modify.
Fields are reached with `.` through pointers too (`p.x`).

## Pointers and null safety

```vex
Vec2* p = &v;                // read-only pointer
mut Vec2* q = &mut v;        // writable pointer (v must be `mut`)
Vec2* mut cur = &v;          // the pointer variable can be reassigned
```

Pointers are never null unless the type says so with `?`:

```vex
Player? target = find(name);
if (Player* t = target) { attack(t); }       // unwrap
Player* t = target ?? &default_player;        // or fall back
```

## Enums and `match`

```vex
enum Color { Red, Green = 10, Blue }

enum Shape {
    Circle { f32 r },
    Rect { f32 w, f32 h },
    Point,
}
```

`match` must cover every case, or have an `else`:

```vex
match (s) {
    Shape.Circle { r } => return 3.14 * r * r,
    Shape.Rect { w, h } => return w * h,
    Shape.Point => return 0.0,
}
```

`match` also works on integers, `bool` and strings. Match on `&s` to get the fields as pointers.

## Error handling: `try`, `catch`, `??`, `errdefer`

Functions that can fail return `Result<T, E>` or `Status<E>`; missing values use `Option<T>` or `T?`.

```vex
u64 port = try parse_port(text);                         // unwrap Ok/Some, or return the error
try write_header(out);                                   // propagate Status<E>
u64 n = parse_u64(s, 10) catch return err(BadNumber);    // handle/convert in place
int v = load(path) catch (e) { log_err(e); return 1; }   // block handler (must not fall through)
string home = os.env("HOME") ?? "/tmp";                  // fallback for Option / Result / T?
```

`errdefer` runs cleanup only when the enclosing function exits with an error (`try` failure or
returning `Err`/`None`), making constructors and loaders leak-free without duplicated error paths:

```vex
mut File f = try fs.open(path, Mode.Read);
errdefer f.close();
```

## Arrays, slices and strings

```vex
int[3] a = [1, 2, 3];          // fixed size array (also written [3]int)
int[] s = a[1..3];             // slice: a view of elements 1 and 2
usize n = s.len;
```

Indexing and slicing are bounds-checked in both debug and `--release` builds (out-of-bounds crashes). `mut int[]` is a writable slice.

```vex
string name = "vex";
u8 first = name[0];
bool same = name == "vex";     // compares the contents
```

## Embedded files

`@embed` puts a file into the program at compile time. Use it as a `string` for text and get a
read-only `u8[]` everywhere else:

```vex
string VERT = @embed("shaders/basic.vert");     // text (must be valid UTF-8)
u8[] model = @embed("model.bin", align: 64);    // bytes, 64-byte aligned
var logo = @embed("logo.png");                  // u8[]
```

`@embed_dir` embeds every file in a directory and its subdirectories as `EmbedFile { string name; u8[] data; }`,
sorted by name (files starting with `.` are skipped):

```vex
for (f in @embed_dir("shaders")) { load(f.name, f.data); }   // "basic.vert", "post/bloom.glsl", ...
```

Paths are relative to the `.vx` file and must stay inside the package (in a vmm project you can use
`assets/` next to `src/`). The data is read-only and lives for the whole program. A file embedded
twice is stored once.

## Memory: `defer`, arenas and pools

`defer` runs code when the block ends, in reverse order, even on `return`:

```vex
File f = open("x");
defer close(f);
```

An arena hands out memory that is all freed at once:

```vex
mut Arena frame = Arena.create(1024);
defer frame.destroy();
mut Player* p = frame.alloc<Player>();
mut int[] buf = frame.alloc_slice<int>(64);
string msg = string.format(&mut frame, "hp=%d", p.hp);
frame.reset();                                 // frees everything in the arena
```

A pool (`std.collections.pool`) stores objects behind handles that go stale safely:

```vex
import std.collections.pool;
import std.collections.pool.Pool;
import std.collections.pool.Handle;

mut Pool<Enemy> enemies = pool.with_capacity<Enemy>(ctx.allocator, 64).unwrap();
Handle<Enemy> h = enemies.spawn(Enemy { hp: 10 }).unwrap();
if (mut Enemy* e = enemies.get_mut(h)) { e.hp -= 1; }
_ = enemies.despawn(h);                        // now enemies.get(h) returns null
```

## The context: `ctx`

Every module can add fields to one implicit, program-wide context. Any function reads and writes
them through `ctx`, like the static fields of a class:

```vex
module game.log;
pub context {
    Level level = Level.Info;        // the initial value must be a constant
    Logger? sink = null;
}
```

```vex
ctx.level = Level.Debug;             // a plain assignment, it stays until changed again
if (ctx.level == Level.Debug) { ... }
ctx.log.level = Level.Warn;          // qualify with the module when two modules use the same name
```

- Each thread has its own copy. A `parallel for` or `spawn` job starts with a copy of the context
  of the code that started it; what a job assigns stays in that job.
- Fields without `pub` are only visible in their own module.
- A context field outlives every block, so it cannot keep a pointer to a local, unless the same block
  restores the old value with `with` (or `defer`):

```vex
mut Arena level_arena = Arena.create(1 << 20);
defer level_arena.destroy();
with ctx.allocator = &mut level_arena;   // saves, assigns, and restores on every block exit
```

`ctx.temp` is built in: a per-thread scratch arena (`mut Arena*`, 4 MiB). Reset it yourself, for
example once per frame; inside a `parallel for` each chunk gets a fresh one that is cleared afterwards.

```vex
string name = string.format(ctx.temp, "enemy-%d", id);
ctx.temp.reset();
```

## Parallelism and concurrency

`parallel for` splits a loop over the cores. It takes ranges, arrays, slices and strings:

```vex
parallel for (i, mut p* in particles) {
    p.pos += p.vel * dt;                 // own element: fine
}
parallel for (i, x in input) {
    out[i] = f(x);                       // out[...] indexed by the loop index: fine
}
```

Inside the body everything from outside the loop is read-only, except the element binding,
`out[i]` with the loop index, atomics, mutexes, `ctx` fields and `reduce` variables. `break` and
`return` are not allowed (`continue` is).

`reduce` combines a value over all iterations (`+ * min max & | ^ && ||`):

```vex
mut f32 total = 0;
mut f32 heaviest = 0;
parallel for (b in bodies) reduce(+: total, max: heaviest) {
    total += b.mass;
    if (b.mass > heaviest) { heaviest = b.mass; }
}
```

`spawn` runs one call as a job and gives back a `Job<T>`. Inside `scope { }`, every job finishes
before the block is left, so the jobs may use local variables:

```vex
scope {
    spawn update_physics(&mut world.bodies, dt);
    spawn update_audio(&mut world.audio);
    var left = spawn sum(data[0..mid]);
    total = left.wait() + sum(data[mid..n]);   // this thread works too
}                                              // waits for all jobs here
```

Without a `scope` the job runs on its own; it may not borrow locals. Wait for it exactly once:

```vex
Job<Texture> tex = spawn load_texture("hero.png");
if (tex.done()) { Texture t = tex.wait(); }    // e.g. polled once per frame
spawn log_stats(stats_copy);                   // result not kept: cleans up after itself
```

`Job<void>` (or plain `Job`) is the type for calls that return nothing.

`atomic<T>` (integers, `bool`, pointers) is only used through methods:

```vex
mut atomic<u64> hits;                          // starts at 0
hits.add(1);                                   // also sub, and, or, xor; returns the old value
u64 n = hits.load();
hits.store(0, MemoryOrder.release);            // optional order; the default is seq_cst
bool won = flag.compare_exchange(&mut expected, true);
```

`Mutex<T>` owns the data it protects:

```vex
struct Server { Mutex<Cache> cache; atomic<u32> requests; }

void handle(Server* s) {                       // a read-only pointer is enough
    s.requests.add(1);
    mut Cache* c = s.cache.lock();
    defer s.cache.unlock();
    c.put(key, value);
}
```

The pointer from `lock()` can only be kept in a local of that block and not used after `unlock()`.
`try_lock()` returns `mut T?`. Atomics and mutexes cannot be copied; pass them by pointer.

The pool of worker threads starts on first use (one per core, minus the calling thread).
`VEX_WORKERS=n` sets the number, and `VEX_WORKERS=0` runs everything on the calling thread, which
helps with debugging. In code: `Parallel.worker_count()` and `Parallel.set_worker_count(n)`
(before the first parallel construct).

## Interfaces

An interface lists methods. `self` methods only read; `mut self` methods may modify.

```vex
interface Shape {
    f32 area(self);
    void scale(mut self, f32 k);
}
```

A struct declares that it implements it and provides the methods:

```vex
struct Circle : Shape { f32 r; }
f32 area(Circle* self) { return 3.14 * self.r * self.r; }
void scale(mut Circle* self, f32 k) { self.r *= k; }
```

Interface values point at any implementing struct:

```vex
Shape s = &c;              // can call `self` methods
mut Shape m = &mut c;      // can also call `mut self` methods
Shape? none = null;        // nullable, unwrap like a pointer
f32 a = s.area();
```

Different types may have methods with the same name (`area` on `Circle` and on `Rect`).

## Generics

Functions, structs and enums can take type parameters:

```vex
T first<T>(T[] xs) { return xs[0]; }
struct Box<T> { T value; }
enum Maybe<T> { Just { T v }, Nothing }
```

Type arguments are usually inferred, or can be written out:

```vex
int a = first(numbers);
Box<int> b = Box { value: 1 };
i64 c = first<i64>(bigs);
```

Methods on generic structs are generic functions:

```vex
void set<T>(mut Box<T>* self, T v) { self.value = v; }
```

A bound says what a `T` can do. Interface bounds allow the interface's methods:

```vex
f32 total<T: Shape>(T[] xs) { mut f32 s = 0; for (x in xs) { s += x.area(); } return s; }
```

Built-in bounds allow operators. Both sides must be the same `T`; only `0` and `1` work as literals:

```vex
T max<T: ord>(T a, T b) { if (a > b) { return a; } return b; }     // eq: == !=   ord: < > ...
T sum<T: num>(T[] xs) { mut T t = 0; for (x in xs) { t += x; } return t; }   // num: + - * / %
```

Combine bounds with `+`: `<T: Shape + ord>`. Every type you use creates its own copy of the code,
so generics are as fast as hand-written code.

## Function pointers

```vex
int add(int a, int b) { return a + b; }
fn(int, int) -> int op = add;
int r = op(2, 3);
```

They work as fields and parameters too; `?` makes them nullable:

```vex
struct Button { fn(int) -> void on_click; }
(fn(int) -> void)? callback = null;
```

## Attributes and reflection

An attribute is compile-time data attached to functions, structs or fields:

```vex
attribute Route for fn(int) -> int { string path; }
@Route("/double") int double_it(int x) { return x * 2; }
```

`@collect` gathers every tagged function into an array, built at compile time:

```vex
for (r in @collect(Route)) { int y = r.func(7); string p = r.attr.path; }
```

`for struct` attributes collect structs (with `name`, `size`, `align`):

```vex
attribute Component for struct { string tag; }
@Component("pos") struct Pos { f32 x; f32 y; }
```

`@fields` lists a struct's fields (`name`, `offset`, `size`, `type_name`):

```vex
attribute Save { string key; }
struct Player { @Save("health") int hp; int temp; }

for (f in @fields(Player)) { }           // all fields
for (f in @fields(Player, Save)) { }     // only fields tagged @Save, with f.attr.key
```

Arguments are constants, by position or by name: `@Route(path: "/x")`.

## C interop

Import any C header; its functions, structs and constants appear under a namespace:

```vex
@c_import("raylib.h") as rl;
rl.InitWindow(800, 450, "game");
rl.Color c = rl.Color { r: 255, a: 255 };
```

String literals turn into C strings automatically. To print a Vex `string`, pass its length and
pointer: `io.printf("%.*s", s.len as int, s.ptr)`.

## C++ interop

Import a C++ header with `@cpp_import("header.hpp") as ns;` (default `-std=c++20`, configurable under
`[cpp]` in `vmm.toml`). Vex keeps its own generated code pure C23 and emits a companion `extern "C"`
C++ shim compiled with `zig c++` / `clang++` only for the symbols you use:

```vex
@cpp_import("engine.hpp") as cpp;

cpp.engine.math.Vec2 v = cpp.engine.math.Vec2 { x: 1.0, y: 2.0 }; // POD struct by value
mut cpp.engine.Counter* c = cpp.engine.Counter.new(10);           // heap-allocated C++ class
int n = c.add(5);                                                 // methods, overloads, default args
string tag = c.format_tag("ok");                                  // std::string / string_view bridge
c.delete();                                                       // calls C++ delete
```

Nested namespaces (`cpp.engine.math.Vec2`), `enum class` (`cpp.engine.Target.Spirv`), virtual and
inherited base-class methods, `T&` (`mut T*`) / `const T&` references, concrete `using`/`typedef`
template aliases, and C++ exception catching at the boundary (turned into Vex panics) are supported.
For the full rules see [`spec/19-c-interop.md`](../spec/19-c-interop.md#importing-c-headers).

## Conditional compilation

`@if` keeps code only for some builds. It can guard one item, a group of items, or statements:

```vex
@if(target.os == "windows") import platform.win32;

@if(target.arch == "x86_64") {
    @c_import("immintrin.h") as simd;
} @else @if(target.arch == "aarch64") {
    @c_import("arm_neon.h") as simd;
} @else {
    void add4(mut f32[] a, f32[] b) { }    // scalar fallback
}

void update() {
    @if(build.debug) { int checks = 3; } @else { int checks = 0; }
    run_checks(checks);                    // no new scope: `checks` is still visible
}
```

A guard right after the `module` line limits a whole module to some builds. Importing it in any
other build is an error, so guard the import too:

```vex
module platform.win32;
@if(target.os == "windows");
```

| Condition | Value |
|-----------|-------|
| `target.os` | `"linux"`, `"windows"`, `"macos"`, ... |
| `target.arch` | `"x86_64"`, `"aarch64"`, `"wasm32"`, ... |
| `target.abi` | `"gnu"`, `"musl"`, `"msvc"`, `"none"`, ... |
| `target.pointer_width` | `32`, `64`, ... |
| `build.debug`, `build.release`, `build.test` | the kind of build |
| `feature("name")` | `--feature name` (vex), `[features]` + `--features` (vmm) |
| `define("NAME")` | `-D NAME` or `-D NAME=value`; compare with `define("NAME") == "x"` or `>= 2` |

Combine them with `&&`, `||`, `!` and parentheses. Code in an inactive branch is not type-checked,
so it can use headers, files and modules that only exist on other platforms. A misspelled value
like `"windwos"` is an error.

Features are declared in `vmm.toml`. Each feature lists the other features it turns on, and
`default` lists the ones that are on unless you pass `--no-default-features`:

```toml
[features]
default = ["audio"]
audio = []
profiler = ["audio"]
```

## Assertions and panic

```vex
int CAP = 16;
static_assert(CAP > 0 && (CAP & (CAP - 1)) == 0, "CAP must be a power of two");

int checked_div(int a, int b) {
    assert(b != 0, "division by zero");      // stays active in --release; crashes on failure
    debug_assert(a >= -1000 && a <= 1000);   // stripped in --release (active in debug & test)
    return a / b;
}

int must_be_positive(int x) {
    if (x > 0) { return x; }
    panic("expected positive number");       // prints file:line:col + message and aborts
}
```

- `assert(cond [, msg])` and `assert_eq(lhs, rhs)` stay active in `--release` builds, print Vex
  `file:line:col` and the source expression, and crash via `abort()` outside `test` blocks.
- `debug_assert(cond [, msg])` is always type-checked and analyzed, active in debug and `vex test`
  builds, and stripped in `--release`.
- `static_assert(cond [, msg])` checks a compile-time constant `bool` expression at top level or
  inside a block.
- `panic(msg)` never returns (satisfies non-void return checking and makes trailing statements
  unreachable).
- Assertion conditions must be side-effect free: assignments, `&mut`, and `mut` method calls are
  rejected at compile time.
- Ignoring the return value of a non-`void` Vex call produces a warning; discard explicitly with
  `_ = expr;`.

## Tests

```vex
test "addition works" {
    assert(1 + 1 == 2);
    assert_eq(add(2, 3), 5);
}

test "division by zero crashes" should_panic("division by zero") {
    _ = checked_div(10, 0);
}
```

Tests are left out of normal builds. `should_panic` (or `should_panic("substr")`) runs the test in
an isolated child process and passes when it aborts (and stderr contains `"substr"`). Run them with
`vex test file.vx` or `vmm test`.

## Safety checks at a glance

The compiler rejects, at compile time:

- assigning to a non-`mut` variable, or writing through a read-only pointer
- returning or storing a pointer to a local variable that will no longer exist
- using a `T?` without checking it for null
- keeping arena pointers after `reset()`, or pool pointers after `spawn`/`despawn`
- a `match` that misses a case, or a function that may end without `return`
- calling a `mut self` method through a read-only `Shape`, or an operator on an unbounded `T`
- side effects (assignments, `&mut`, `mut` method calls) inside `assert` / `debug_assert` / `assert_eq`
- writes to shared state inside a `parallel for`, two spawns in one `scope` with overlapping `&mut`
  arguments, and using a value a running spawn still borrows
- a spawn outside `scope` that borrows local data, a `lock()` pointer kept after `unlock()`, and
  operators or copies on an `atomic<T>`
- a failing or non-constant `static_assert`

It also warns on unreachable code and unused return values of non-`void` Vex calls (suppress with `_ = expr;`).

## Command line

```sh
vex run game.vx            # build and run one file
vex build game.vx -o game  # build an executable
vex build game.vx --feature audio -D LEVEL=2   # set @if(feature(..)) / @if(define(..))
vex test game.vx           # run the tests
vex check game.vx          # only report errors
vex emit game.vx           # show the generated C
vex emit game.vx --standalone   # ...with @embed files written out as bytes

vmm new mygame             # new project with vmm.toml
vmm run / vmm test / vmm build --release
vmm build --target windows # cross-compile (also linux-static, macos, ...)
vmm build --features profiler [--no-default-features]
```

Debug builds are incremental: each module is compiled to its own object file, and only the
modules whose code changed are compiled again. Changing a public signature or any type recompiles
everything. `--release` compiles the whole program at once so the C compiler can optimize across
modules.
