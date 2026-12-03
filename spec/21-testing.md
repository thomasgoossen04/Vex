# Testing and assertions

Tests, assertions and compile-time checks are part of the language; `vex test` and `vmm test` build and
run them.

```vex
int checked_div(int a, int b) {
    if (b == 0) { panic("division by zero"); }
    return a / b;
}

static_assert(16 > 0 && (16 & 15) == 0, "power of two");

test "division" {
    assert(checked_div(9, 3) == 3);
    assert_eq(checked_div(10, 2), 5);
    debug_assert(checked_div(1, 1) > 0, "positive");
}

test "dividing by zero panics" should_panic("division by zero") {
    _ = checked_div(10, 0);
}
```

## Tests

- `test "name" [should_panic [("text")]] { ... }` is a top-level item. Tests live in any module (with
  access to its private items) or in files under a package's `tests/` directory.
- Tests are always type-checked and analyzed, left out of normal builds, and compiled into a test
  runner by `vex test <file>` / `vmm test`. The runner prints one line per test and a summary, and exits
  non-zero when a test fails. A filter argument (`--filter text`) runs only tests whose module or name
  contains `text`.
- A `should_panic` test passes when it terminates abnormally, and, with `("text")`, when stderr contains
  `text`. It runs in a child process (POSIX only).
- `defer`s inside a test always run, even when an assertion fails.

## Assertions

- `assert(cond [, msg])` and `assert_eq(lhs, rhs)` check at run time and print the Vex `file:line:col`,
  the source expression and the values on failure. They **stay active in release builds**. Outside a test
  they abort the program; inside a test they mark it failed and leave it (running its `defer`s).
- `debug_assert(cond [, msg])` is type-checked in every build but only runs in debug and test builds.
- `static_assert(cond [, msg])` is checked at compile time, at top level or inside blocks: `cond` must be
  a constant `bool` (E0871 when it is false or not constant).
- Assertion conditions must be free of side effects: assignments, `&mut` and `mut` method calls are
  E0870.
- `panic(msg)` prints `file:line:col` and the message to stderr and aborts. It counts as a return for the
  missing-return check and makes the statements after it unreachable.
- Bounds checks on arrays, slices and strings stay active in release builds too; a failed one panics.

## Doc tests

Every ```` ```vex ```` block in a doc comment is a test. `vmm test --doc` (or `vex test --doc [dir]`,
`vex test --doc --std`) builds and runs them:

````vex ignore
/// Splits `s` at the first `sep`.
///
/// ```vex
/// var parts = split_once("key=value", "=");
/// assert_eq(parts.0, "key");
/// ```
pub Pair split_once(string s, string sep) { ... }
````

- Each block becomes its own test module. The documented module is imported automatically, as a module
  (`import a.b;`) and with all its items (`import a.b.*;`), unless the block imports from it itself or
  declares something with the same name as one of its items. `import` lines stay imports, declarations
  (structs, functions, ...) stay top-level, and the remaining statements become the body of a
  `test` named after the documented item (`std.path.join`).
- A block whose first code line is a `module` line (optionally with a kind) is a complete module: it is
  compiled but not run.
- Lines starting with `# ` are hidden in the documentation but part of the test, for setup:

  ````vex ignore
  /// ```vex
  /// # usize count = 4;
  /// usize bytes = math.checked_mul(count, 8).expect("overflow");
  /// ```
  ````
- The fence's info string controls the test: ```` ```vex no_run ```` compiles without running,
  ```` ```vex ignore ```` skips the block, and blocks in other languages (```` ```text ````,
  ```` ```c ````) are not tested. A block without a language is Vex.
