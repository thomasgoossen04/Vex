# Testing, docs, and tooling

Vex includes a built-in test runner, doc generator, formatter, language server, cross-compiler, and
version manager out of the box.

## Writing and running tests

Declare tests directly inside any module (where they can access private items) or in separate files
under `tests/*.vx`. Test blocks are automatically stripped from normal builds.

```vex
module math_example;

int add(int a, int b) { return a + b; }

int divide(int a, int b) {
    assert(b != 0, "divisor must not be zero");
    return a / b;
}

// Checked at compile time:
static_assert(2 + 2 == 4, "basic arithmetic");

test "addition works" {
    assert_eq(add(2, 3), 5);
    debug_assert(add(0, 0) == 0, "only checked in debug/test builds");
}

test "division by zero panics" should_panic("divisor must not be zero") {
    _ = divide(10, 0);
}
```

Assertion helpers:

- `assert(cond, "msg")` and `assert_eq(a, b)` stay active in **both** debug and release builds.
- `debug_assert(cond, "msg")` is stripped in `--release` builds.
- `panic("msg")` aborts immediately and counts as a diverging return path.
- `static_assert(const_cond, "msg")` is evaluated at compile time.
- Assertion conditions must be side-effect free (`E0870`).

Run tests with:

```sh
vex test file.vx                    # single file
vmm test                            # all unit & integration tests in a package
vmm test addition                   # filter by test name substring
vmm test --doc                      # run all ```vex examples inside `///` doc comments
```

## Documentation (`vex docs` and `vmm doc`)

- `vex docs` opens the offline HTML documentation for the standard library, this tutorial, and the
  language reference (or for the current `vmm` package if run inside one).
- `vmm doc --open` builds a single self-contained HTML file for your package.
- `vex doc --private` includes non-`pub` items as well.

## Formatting and editor support

- `vex fmt file.vx` (or `vmm fmt`) formats `.vx` files in place; pass `--check` in CI.
- `vex lsp` runs the built-in Language Server Protocol server (diagnostics, hover, go-to-definition,
  completions, auto-imports, and greying out inactive `@if` branches). Editor plugins live in
  `editors/`.

## Release builds and cross-compilation

Because Vex uses `zig cc` by default, cross-compiling to another OS or architecture needs no extra
SDKs:

```sh
vmm build --release
vmm build --release --target windows
vmm build --release --target linux-static
vmm build --release --target linux-arm64-static
vmm build --release --target macos-arm64
```

## Managing toolchain versions (`vexup`)

```sh
vexup update                # download and activate the latest release
vexup list --remote         # list available releases
vexup install 0.1.38        # install a specific version side-by-side
vexup override set 0.1.38   # pin the current directory via `.vex-version`
```

You now know every core feature of Vex. Keep the [Language reference](spec:introduction) and the
standard library modules in the sidebar handy as you build!

See [Testing and assertions](spec:testing) and [Tooling](spec:tooling).
