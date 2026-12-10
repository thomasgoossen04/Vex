# Vex Tutorial

The guided Vex tutorial lives in [`tutorial/`](../tutorial/) (one lesson per topic) and is compiled
directly into the offline HTML documentation shown by `vex docs`.

Run `vex docs` to read the tutorial alongside the language reference and standard library docs, or
browse the lessons directly:

1. [Getting started](../tutorial/01-getting-started.md)
2. [Variables, types, and mutability](../tutorial/02-variables-and-types.md)
3. [Functions and control flow](../tutorial/03-functions-and-control-flow.md)
4. [Structs and methods](../tutorial/04-structs-and-methods.md)
5. [Pointers and null safety](../tutorial/05-pointers-and-null-safety.md)
6. [Enums and `match`](../tutorial/06-enums-and-match.md)
7. [Arrays, slices, and strings](../tutorial/07-arrays-slices-and-strings.md)
8. [Modules and packages](../tutorial/08-modules-and-packages.md)
9. [Memory management and safety checks](../tutorial/09-memory-and-safety.md)
10. [Interfaces and generics](../tutorial/10-interfaces-and-generics.md)
11. [Function pointers](../tutorial/11-function-pointers.md)
12. [Attributes and reflection](../tutorial/12-attributes-and-reflection.md)
13. [Context and concurrency](../tutorial/13-context-and-concurrency.md)
14. [Conditional compilation and embedded files](../tutorial/14-conditional-compilation-and-embedding.md)
15. [C interop](../tutorial/15-c-interop.md)
16. [Module kinds (`clib`, `gc`, `compute`, and custom kinds)](../tutorial/16-module-kinds.md)
17. [GPU compute (`compute module`)](../tutorial/17-gpu-compute.md)
18. [Testing, docs, and tooling](../tutorial/18-testing-and-tooling.md)
19. [Error handling (`try`, `catch`, `??`, `errdefer`)](../tutorial/19-error-handling.md)
20. [Memory bugs the compiler catches](../tutorial/20-memory-bugs.md) (draft)

## Package guides

Opt-in packages have their own multi-lesson guides under [`guides/`](../guides/), also compiled into
`vex docs`:

- **Fullstack Web (WishBox)** ([`guides/web/`](../guides/web/)): routing, tables, auth (passwords, JWT, mTLS,
  passkeys), middleware, SSR, clustering and deploying with `vexd`, realtime and sharding.
- **GPU & 3D Graphics** ([`guides/gpu/`](../guides/gpu/)): windows, shaders, compute and raytracing.
