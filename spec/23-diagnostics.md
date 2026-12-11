# Diagnostics

Errors and warnings are reported Rust-style: a code, a message, the source snippet with the relevant
spans underlined, labels on related places (the declaration, the previous definition), and often a
`help:` line with the usual fix.

```text
[E0384] Error: cannot assign to immutable variable `x`
   ╭─[ main.vx:4:5 ]
   │
 3 │     int x = 1;
   │         ┬
   │         ╰── `x` is declared immutable here
 4 │     x = 2;
   │     ──┬──
   │       ╰──── cannot assign to an immutable variable
   │
   │ Help: make it mutable: `mut int x`
───╯
```

Compilation stops after the first phase that reports errors (parsing, binding, analysis), so fixing the
first errors may reveal later ones. Warnings never stop a build. Every code is listed below, grouped by
topic.

## Syntax and modules

| Code | Meaning |
|------|---------|
| E0001 | cannot read source file |
| E0101–E0106 | lexer: bad character, unterminated string/comment/char, bad number, bad escape |
| E0201 | unexpected token |
| E0202 | missing `module` declaration |
| E0203/E0204 | unknown attribute or `@` builtin / `@c_import` or `@cpp_import` without alias |
| E0205/E0206 | `mut` on a non-pointer, non-interface field / `mut` function (only `mut T*`, `mut T[]` and `mut I` return types) |
| E0428 | duplicate top-level name |
| E0432 | unresolved import |
| E0460/E0461 | C / C++ header import failed |
| E0580 | invalid `main` signature |
| E0583/E0584 | module file not found / module name mismatch |

## Names and visibility

| Code | Meaning |
|------|---------|
| E0412/E0425/E0433 | unknown type / value / namespace |
| E0415 | duplicate parameter |
| E0423 | non-value used as value |
| E0424 | `self` not first parameter |
| E0451/E0616 | private field |
| E0560/E0609 | unknown field |
| E0573/E0574 | not a type / not a struct |
| E0599 | unknown method / enum variant |
| E0603/E0624 | private item / private method |
| E0618 | not callable |

## Types and expressions

| Code | Meaning |
|------|---------|
| E0015 | non-constant global initializer |
| E0061 | wrong number of arguments |
| E0062 | duplicate field in struct literal |
| E0063 | payload enum variant constructed without `{ ... }` |
| E0069 | `return` value mismatch with `void` |
| E0070 | invalid assignment target |
| E0072 | recursive struct without indirection |
| E0080 | integer literal out of range |
| E0107 | wrong number of / missing generic type arguments; type arguments on a non-generic item |
| E0124 | duplicate struct field |
| E0128 | variable redeclared in the same scope |
| E0268 | `break`/`continue` outside a loop |
| E0277 | `void` used as a value type |
| E0282 | cannot infer type (`var`) |
| E0307 | invalid `self` type |
| E0308 | mismatched types |
| E0318 | function may end without returning |
| E0368/E0369/E0600 | invalid operator operands |
| E0381 | missing initializer, or a zero-initialized value (`mut` local or global, omitted literal field) that would hold a null non-null pointer |
| E0416 | invalid or cyclic base type for `distinct` |
| E0605 | invalid cast |
| E0608 | not indexable |
| E0614 | invalid dereference |
| E0617 | non-C value passed to C varargs |
| E0745 | address of a temporary, or a method on a temporary whose result could point into it |
| E0820 | compile-time array index or slice range out of bounds |

## Mutability and pointer lifetimes

| Code | Meaning |
|------|---------|
| E0384 | assignment to immutable variable/global |
| E0515 | returning a pointer to stack memory |
| E0589 | local used (or freed again) after a `@consumes` call such as `mem.destroy` freed it |
| E0590 | a `@noescape` parameter is stored somewhere long-lived |
| E0591 | use of arena-allocated value after `arena.reset()` / `destroy()` |
| E0594 | mutation through a read-only pointer / immutable string / read-only slice |
| E0595 | `@borrow` / `@view` result stored, returned, or used after mutating its owner; `match` payload binding used after its union was overwritten |
| E0596 | mutable borrow / mutating call on an immutable place |
| E0597 | stack pointer stored into a longer-lived place, also by a callee it is passed to |
| E0598 | local `Arena` allocation returned or stored into a longer-lived place |
| E0801 | use of a nullable pointer without unwrapping |
| E0805 | `return`, `try`, `with`, or `errdefer` inside `defer` / `errdefer` |
| E0806 | invalid target for `with` (not an assignable place, or `atomic<T>`) |

## Enums, interfaces, generics and attributes

| Code | Meaning |
|------|---------|
| E0403 | type parameter declared twice |
| E0404 | interface expected (bound or `struct S : I`) |
| E0592 | duplicate method |
| E0593 | method (`self` function) declared outside the module of its type |
| E0810 | non-exhaustive `match` |
| E0811 | unreachable or duplicate `match` arm |
| E0830 | type argument does not implement a bound interface or satisfy `eq`/`ord`/`num` |
| E0831 | struct does not implement (or mismatches) a method of a declared interface |
| E0833 | generic struct declares an interface conformance |
| E0834 | generic instantiation does not terminate |
| E0840 | attribute attached to the wrong kind of item |
| E0841 | function signature does not match a `for fn(..)` attribute |
| E0842 | invalid `@collect` / `@fields` / `@schema` argument |
| E0843 | generic function used as a value |
| E0844 | `@sizeof` / `@alignof` / `@schema` of a type without a size (`void`) |
| E0845 | `@slice` argument is not a typed pointer (`void*` or a non-pointer) |

## Embedded files and conditional compilation

| Code | Meaning |
|------|---------|
| E0850 | embedded file or directory not found, unreadable, or of the wrong kind; invalid embed path |
| E0851 | embed path is absolute or leaves the package root |
| E0852 | file embedded as `string` is not valid UTF-8 |
| E0853 | invalid `@embed` alignment (not a power of two in 1–4096) |
| E0860 | invalid `@if` condition (unsupported expression, not a `bool`, mismatched comparison) |
| E0861 | unknown `@if` key |
| E0862 | `@if` compares `target.os/arch/abi` with an unknown value |
| E0863 | module guard `@if(...);` not directly after the `module` declaration |
| E0864 | module excluded by its module guard is imported (or built as the entry) |
| E0865 | `feature("x")` names a feature not declared in `vmm.toml` |

## Assertions

| Code | Meaning |
|------|---------|
| E0870 | side effect (assignment, `&mut`, or `mut` method call) inside an assertion condition |
| E0871 | `static_assert` failed or condition/message is not a compile-time constant |
| E0880 | `try` / `catch` operand is not an `Option`, `Result` or `Status`; `catch (e)` on an `Option`; `??` on a `Status` |
| E0881 | the failure `try` passes up does not fit the function's return type (`void`, a test, another error type, `Option` vs `Result`) |
| E0882 | `try` / `catch` where it would not run exactly once (a `while` condition, a C-style `for` header, the right side of `&&` / `\|\|` / `??`, an assertion, outside a function) |
| E0883 | a `catch` handler can fall through (it must end in `return`, `break`, `continue` or `panic`) |
| E0884 | `errdefer` in a function that does not return `Option`, `Result` or `Status` |

## Context and concurrency

| Code | Meaning |
|------|---------|
| E0900 | invalid `context` field: reserved name `temp`, declared twice in a module, missing or non-constant initializer |
| E0901 | unknown or private context field (`ctx.name`, `ctx.module.name`) |
| E0902 | write to shared state inside a `parallel for` body |
| E0903 | two spawns in one `scope` borrow overlapping places (one `&mut`), or a loop repeats a `&mut` spawn argument |
| E0904 | use (or write) of a place that a running spawn in the same `scope` borrows `&mut` (or read-only) |
| E0905 | `spawn` of something that is not a direct call of a (non-variadic) function or method |
| E0906 | `break` / `return` / `try` / `errdefer` inside a `parallel for` body |
| E0907 | operator, assignment or plain read on an `atomic<T>` |
| E0908 | copy of an `atomic<T>` / `Mutex<T>` (also as parameter, return type or context field) |
| E0909 | ambiguous `ctx.name` (declared by several modules) |
| E0910 | invalid `reduce` clause (operator, type, or variable) |
| E0911 | detached `spawn` borrows stack, arena, lock or pool data |
| E0912 | pointer from `Mutex.lock()` stored, returned, or used after `unlock()` |
| E0913 | unsupported `atomic<T>` element type, C-style `parallel for`, or invalid memory order |
| E0914 | `Job` of a scoped spawn stored outside or returned from its `scope` |

## Module kinds

| Code | Meaning |
|------|---------|
| E0950 | unknown module kind (`<kind> module x;`) |
| E0951 | a module kind's emitter does not build, cannot describe itself or fails on a module |
| E0952 | language feature or item not allowed by the module kind's subset policy |
| E0953 | error reported by a module kind's emitter (e.g. a non-C-compatible `clib` signature), or an impossible `link_name` |
| E0954 | function of a `ReplaceC` module used from C-emitted code |
| E0955 | program with a `single_threaded_program` kind (e.g. `gc`) uses threads |

## Warnings

| Code | Meaning |
|------|---------|
| W0001 | unreachable statement |
| W0002 | unused return value of a non-`void` call |
| W0003 | unused/dangling `///` doc comment not attached to a documentable item |
| W0004 | warning reported by a module kind's emitter |
| W0005 | `break` inside `match` exits the `match`, not the enclosing loop |
| W0006 | unused `import` |
