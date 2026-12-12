<p align="center"><img src="docs/logo.svg" alt="Vex logo" width="128"></p>

# Vex

**A small systems language I made for fun, aimed at games and data-heavy programs. It compiles to readable C.**

Vex is my take on what C could feel like with fewer sharp edges. You write plain structs and functions, manage
your own memory, and get a native binary at the end. Along the way the compiler checks a few things that are easy
to get wrong in C: writing to something you meant to keep constant, using a pointer that might be null, holding
on to memory that's already been freed, or two threads writing the same data.

There's no garbage collector, no classes, no exceptions and no borrow checker. It's mostly data and functions,
with a compiler that points out mistakes before they turn into crashes.

[**Docs**](https://thomasgoossen04.github.io/Vex/) ·
[**Tutorial**](https://thomasgoossen04.github.io/Vex/#tutorial:getting-started) ·
[**Language reference**](https://thomasgoossen04.github.io/Vex/#spec:introduction) ·
[**Examples**](examples/) ·
[**Releases**](https://github.com/thomasgoossen04/Vex/releases)

> **Heads up:** Vex is young and still changing quickly. Whether it's ready for your own programs is for you to
> judge, but do expect breaking changes before 1.0.

## A taste

```vex
module main;

import std.fmt;
import std.io;
import std.collections.pool;
import std.collections.pool.Pool;
import std.collections.pool.Handle;

struct Enemy {
    f32 x;
    f32 speed;
    int hp;
}

void update(mut Enemy* self, f32 dt) {
    self.x += self.speed * dt;
}

int main() {
    mut Pool<Enemy> enemies = pool.with_capacity<Enemy>(ctx.allocator, 16).unwrap();
    defer enemies.destroy();

    Handle<Enemy> goblin = enemies.spawn(Enemy { x: 0.0, speed: 3.5, hp: 3 }).unwrap();

    if (mut Enemy* e = enemies.get_mut(goblin)) {
        e.update(2.0);
        e.hp -= 1;
        fmt.println("goblin at x = {:.1} with {} hp", [fmt.f(e.x as f64), fmt.i(e.hp as i64)]);
    }

    _ = enemies.despawn(goblin);
    if (!enemies.is_alive(goblin)) {
        io.println("goblin is gone, and its old handle can't reach freed memory");
    }
    return 0;
}
```

```console
$ vex run main.vx
goblin at x = 7.0 with 2 hp
goblin is gone, and its old handle can't reach freed memory
```

A few things are going on in there:

- Everything is immutable unless you mark it `mut`.
- `defer` runs the cleanup when the scope ends, so an early return can't skip it.
- `get_mut` returns a pointer that might be null, and Vex won't let you use it until you've checked.
- Handles are generational, so an old handle fails safely instead of pointing at whatever took over its slot.

### When something's wrong, the compiler tries to explain it

I wanted error messages that tell you what happened and, where it can, how to fix it:

```console
$ vex check score.vx
[E0384] Error: cannot assign to immutable variable `score`
   ╭─[ score.vx:5:5 ]
   │
 4 │     int score = 10;
   │         ──┬──
   │           ╰──── `score` is declared immutable here
 5 │     score += 5;
   │     ─────┬────
   │          ╰────── cannot assign to an immutable variable
   │
   │ Help: make it mutable: `mut int score`
───╯
```

### And the output is plain C23

`vex emit main.vx` shows the C your program turns into. Here's the `update` function and the `if` from above:

```c
struct main_Enemy {
    float x;
    float speed;
    int32_t hp;
};

static void main_update(main_Enemy* self, const float dt) {
    self->x += self->speed * dt;
}

int main(int argc, char** argv) {
    // ... creating the pool and spawning the goblin ...

    main_Enemy* e = std_collections_pool_get_mut__main_Enemy(&enemies, goblin);
    if (e != nullptr) {
        main_update(e, 2.0f);
        e->hp -= 1;
        // ... the println call ...
    }

    // ... despawning, and destroying the pool on the way out ...
}
```

There's no hidden runtime doing things behind your back. If you can read C, you can see what your Vex code does,
step through it in any C debugger, and call it from C (or call C from it).

## What Vex is like

- **Familiar if you know C.** Braces, structs, functions and pointers. If you've written C, Vex should be
  readable straight away.
- **Checks at compile time, not at runtime.** Values are immutable by default, pointers can't be null unless you
  write `T?`, `match` on a tagged union has to handle every case, and escape analysis catches pointers to memory
  that's gone.
- **Memory tools that suit games.** `defer`, arenas and a per-thread scratch allocator (`ctx.temp`) are part of
  the language, and `std` adds generational `Pool<T>` / `Handle<T>` and pluggable allocators.
- **Parallelism built in.** `parallel for` with reductions, `scope { spawn ... }`, `atomic<T>` and `Mutex<T>`.
  The compiler rejects the data races it can see.
- **Works with C in both directions.** `@c_import("header.h") as c;` imports a C header directly, and a
  `clib module` gives C a header to call your Vex code.
- **Cross-compiling without extra setup.** `vex build --target windows` works from Linux or macOS with no SDKs
  to install. The installer sets up `zig cc` by default.
- **One install, everything included.** The compiler, a package manager, a formatter, a language server, a
  standard library and a toolchain manager.

## On the development of Vex, and AI

Vex is a personal project, and I'd rather be upfront about what it is and what it isn't.

**It was never meant to be a fully serious language.** I built Vex to make programming fun for me: pretty much
every feature exists because something in another language annoyed me, and Vex is my attempt to get rid of
those pet peeves. That's also why it compiles to C. Instead of building my own backend and optimizer, Vex stands
on decades of work that went into C compilers, so I could spend my time on the part I actually cared about: the
language itself. It was also my way of learning how programming languages are made, from parsing and type
checking all the way to code generation and tooling.

**The code was mostly written with AI, but the language was designed by me.** If you've looked around the repo,
you might have guessed that most of the code was written with AI coding agents, and that might make you wary.
The prompt was never "build me a programming language, no mistakes". Development was iterative: I designed each
feature, decided how it should look and behave, and then worked with coding agents to make it actually work,
testing and adjusting until it felt right. The design decisions are mine; the agents did most of the typing.

So take Vex for what it is: a hobby language made with care, one that's fun to write and handles the things it
was built for (see the examples), but without a team or a stability promise behind it. If that sounds like fun
to you too, welcome!

## Install

**Linux and macOS**

```sh
curl -fsSL https://raw.githubusercontent.com/thomasgoossen04/Vex/main/install.sh | sh
```

**Windows (PowerShell)**

```powershell
irm https://raw.githubusercontent.com/thomasgoossen04/Vex/main/install.ps1 | iex
```

This puts `vex`, `vmm`, `vexup` and the standard library in `~/.vex`. There are prebuilt toolchains for Linux
(x86_64, arm64), macOS (Apple Silicon, Intel) and Windows (x86_64).

The installers and `vexup install` / `vexup update` also install the pinned Zig release. To skip it,
pass `--no-zig` (use `sh -s -- --no-zig` in the pipeline above) or run `.\install.ps1 -NoZig`.

CI jobs that unpack a Vex release directly can run `vmm build` without a separate Zig setup step.
With `CI=true` or `CI=1`, builds download Zig if missing, even when clang or gcc is on PATH.
Cache `~/.vex/toolchain` between runs. To use a system compiler instead, set `VEX_CC=clang` or
`VEX_CC=gcc` and make sure it supports C23 `#embed`.

<details>
<summary>Building from source</summary>

You'll need Rust (edition 2024). Then run:

```sh
git clone https://github.com/thomasgoossen04/Vex.git
cd Vex
./install.sh               # builds and installs into ~/.vex
./install.sh --link-dev    # or: use this checkout as the `dev` toolchain while hacking on Vex
```

</details>

## Your first project

Making a new project takes three commands:

```sh
vmm new my_game
cd my_game
vmm run                # → Hello from Vex!
```

From there:

```sh
vmm test               # run every `test "..."` block
vmm build --release    # optimized build
vex docs --open        # the std docs, tutorial and language reference, offline in your browser
```

For a single file you don't need a project at all: `vex run hello.vx` is enough.

After that, the [tutorial](https://thomasgoossen04.github.io/Vex/#tutorial:getting-started) is the best next step. It's 19 short lessons, from "hello world"
to parallelism and error handling. Every snippet in it is compiled by the test suite, so the examples should
always work.

## What's included

| | |
|---|---|
| `vex` | The compiler: `run`, `build`, `check`, `test`, `emit` (show the C), `fmt`, `docs`, and `lsp` |
| `vmm` | The package manager: projects, path and git dependencies, C libraries, tests, docs |
| `vexup` | The toolchain manager: install and switch between Vex versions, `rustup`-style |
| [`std`](https://thomasgoossen04.github.io/Vex/#m:std) | A standard library that's always there: collections, strings, formatting, files, math (vectors, matrices, quaternions), time, random, JSON, TOML, HTTP, a key-value store, compression and more |
| [`gpu`](https://thomasgoossen04.github.io/Vex/#m:gpu) | An opt-in graphics package: windows and input, shaders written in Vex, Vulkan, DirectX 12/11, Metal and OpenGL backends, and hardware raytracing |
| [`ecs`](https://thomasgoossen04.github.io/Vex/#m:ecs) | An opt-in entity component system |
| Editors | A VS Code extension and a Neovim setup in [`editors/`](editors/), on top of the built-in language server |

You don't need a second language for GPU work either: a `gpu module` holds shaders written in Vex, and a
`compute module` compiles Vex kernels to OpenCL or CUDA.

## Examples

Every folder in [`examples/`](examples/) is a small `vmm` project. These are the ones I'd look at first:

- [**billion_rows**](examples/billion_rows/): the One Billion Row Challenge. It reads 1 billion rows (13.8 GB)
  in about 3 seconds on an 8-core desktop, using `parallel for`.
- [**triangle**](examples/triangle/) and [**ecs**](examples/ecs/): your first GPU triangle, and a fountain of
  spinning cubes built on the `ecs` and `gpu` packages.
- [**raytracing**](examples/raytracing/): real-time hardware raytracing on DirectX 12 and Vulkan.
- [**fractal**](examples/fractal/): an 8K Mandelbrot render on the GPU with a `compute` module.
- [**savegame**](examples/savegame/): saving and loading game state, including saves from older versions of the game.
- [**gc**](examples/gc/): a garbage-collected, memory-safe module, for code where you'd rather not think about
  memory at all.
- [**clib**](examples/clib/): a Vex library that C code calls.

## Learning more

- **[Docs site](https://thomasgoossen04.github.io/Vex/)**: the standard library, tutorial, GPU guide and language
  reference in one place. `vex docs --open` shows the same pages offline.
- **[Tutorial](https://thomasgoossen04.github.io/Vex/#tutorial:getting-started)**: where I'd start.
- **[Language reference](https://thomasgoossen04.github.io/Vex/#spec:introduction)**: the full rules, one chapter per topic.
- **[GPU guide](https://thomasgoossen04.github.io/Vex/#guide:gpu/getting-started)**: from opening a window to hardware raytracing.

## Contributing

Vex is a hobby project, but I'd be glad to get bug reports, ideas or pull requests. I can't promise quick
replies, though. [CONTRIBUTING.md](CONTRIBUTING.md) explains how to build and test the compiler, and
[docs/internals](docs/internals/) describes how it works inside. There's no CI yet, so please run `./test.sh`
before opening a pull request.

## License

Licensed under either of the [Apache License, Version 2.0](LICENSE-APACHE) or the [MIT license](LICENSE-MIT),
at your option.

Unless you explicitly state otherwise, any contribution intentionally submitted for inclusion in Vex by you, as
defined in the Apache-2.0 license, shall be dual licensed as above, without any additional terms or conditions.
