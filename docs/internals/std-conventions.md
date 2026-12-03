# std conventions (apply to all std modules)

How `std` is laid out: [`docs/internals/std-library.md`](std-library.md).

Goal: a **fat** std (batteries included) so that there is one obvious way to do common things, instead of
an ecosystem of competing small packages.

Original note (2026-11-20): The human writes std modules themselves to learn Vex and find pain points in the
language. Agents should help with compiler-side wiring, review, and requested modules rather than adding std
modules unprompted.

## Out of scope for std (opt-in packages, `vmm` packages or `@c_import`)
- Windowing, graphics, audio: `pkgs/` or C libraries.
- Full TLS implementation: wrap BearSSL/mbedTLS/OpenSSL in a package.
- Full web frameworks, ORMs and external DB drivers (Postgres/SQLite/Redis): separate packages built on
  `std.net`, `std.http`, `std.bytes`, `std.json`.
- HTTP framework concerns (routing, middleware, DI): `std.http` is only protocol types and the wire codec.

## Conventions (apply to all new std modules)

| Concern | Rule |
|---|---|
| Allocation | One `Allocator` interface (heap, arena, fixed buffer). Every allocating API takes one; no hidden allocation (`ctx.allocator` is passed explicitly by callers, never read implicitly inside std). |
| Errors | Generic `Result<T, E>` / `Status<E>` + per-module error enums (shared `io.IoError` for io/fs/os). No sentinel codes, no errno. |
| Optional values | `Option<T>` for values (`T?` only covers pointers). |
| Strings | `string` is a view; `StringBuilder` is the only way to build one; one `fmt` system. |
| Iteration | Collections expose `.items()` returning a slice so the built-in `for` works. |
| Naming | `create`/`destroy`, `get` (nullable) / `get_mut`, `len`, `push`/`pop` everywhere. |

## Safety & NASA Power of 10 Guidelines

The stdlib follows NASA/JPL's **Power of 10** rules as closely as practical for a general-purpose systems/game standard library (compiler support in `spec/22-safety-checks.md`):

1. **Simple control flow (no recursion):** Avoid recursion in stdlib algorithms (use explicit stacks or iterative loops for sorting, parsing, JSON, tree/path traversal). Vex already omits `goto` and `setjmp`/`longjmp`.
2. **Bounded loops:** Every loop should have a clear, statically obvious upper bound (slice/array length, `max_iters`, or capacity). Avoid unbounded `while (true)` loops without an explicit guard.
3. **No hidden/post-init dynamic allocation:** Every allocating API takes an explicit `Allocator` (supporting `FixedBufferAllocator` and `Arena` so callers can run allocation-free after init). Provide fixed-capacity collections (`FixedList<T, N>`, fixed ring buffers) alongside growable ones.
4. **Short, focused functions:** Target ≤ 60 lines per function; split complex logic into small private helpers.
5. **High assertion density (fail-loud, never hide bugs):**
   - Aim for ≥ 2 assertions per non-trivial function (preconditions on inputs/invariants, postconditions on outputs).
   - `assert` **always crashes (`abort()`)** in both debug and `--release` builds — never silently swallows invariant violations.
   - Use `debug_assert` only for expensive `O(n)` invariant checks in hot paths, and `static_assert` for compile-time layout/constant invariants.
   - Assertions must be side-effect free (enforced by compiler, E0870).
   - Distinguish **programmer bugs / broken invariants** (`assert` → crash) from **expected runtime failures** like missing files, bad input, OOM (`Result<T, E>`).
6. **Minimal data scope:** Declare variables in the tightest scope possible; default immutable, use `mut` only where required.
7. **Check all return values & validate parameters:** Handle every non-void return value explicitly (W0002 warns on ignored return values; discard with `_ = ...` only when intentional). Validate pointer/slice/range preconditions at function entry.
8. **No preprocessor tricks:** Vex has no C macros; use typed `@if` only for platform/build guards.
9. **Restricted pointers:** Prefer slices (`T[]`) and handles (`Handle<T>`) over raw pointers; avoid multi-level pointer indirection; use interfaces instead of raw function pointers where practical.
10. **Zero warnings & static analysis:** Every stdlib module must compile cleanly with zero Vex warnings and zero C23 warnings (`-Wall -Wextra -pedantic -Werror`), with unit tests covering both normal paths and `should_panic` assertion paths.
