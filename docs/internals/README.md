# Vex internals

Notes on how the compiler, the standard library and the packages are built. The language itself is specified
in [`spec/`](../../spec/); these notes cover implementation choices that are not obvious from the code.

## Compiler

- [Compiler pipeline](pipeline.md): the passes and how `driver.rs` runs them
- [Compiler internals](compiler-internals.md): source-file map, analyzer checks, C output layout
- [Sema side tables](sema-side-tables.md): what the binder records, per id
- [Analyzer model](analyzer-model.md)
- [Generics, interfaces and reflection](generics.md)
- [C lowering conventions](c-lowering.md)
- [Tree shaking](tree-shaking.md)
- [Conditional compilation (`@if`)](conditional-compilation.md)
- [Embedded files (`@embed`)](embeds.md)
- [Context and concurrency](concurrency.md)
- [SIMD vector types](simd.md)
- [Custom module kinds](module-kinds.md)
- [`web` package (routing, server)](web.md)
- [Language design decisions](language/): [`mut` placement](language/mut-placement.md),
  [statements vs declarations](language/statement-vs-declaration.md),
  [`with`, `errdefer`, `distinct`](language/feature-review.md)

## Tooling

- [C toolchain and cross-compilation](toolchain.md)
- [Incremental builds](incremental-builds.md)
- [Documentation generator and doc tests](docs-generator.md)
- [Versioning, releases and `vexup`](versioning-and-vexup.md)

## Standard library and packages

- [Standard library layout](std-library.md) and [std conventions](std-conventions.md)
- [`std.kv`](kv.md)
- [`ui.store`](ui-store.md): local / session key-value storage (std.kv on native, Web Storage in the browser)
- [`uic.icons`](ui-icons.md)
- [ECS package](ecs.md)
- [Mail package](mail.md)
- [Signed documents package](signed.md): envelope and keyring formats, trust model
- [Update package](update.md): manifest format, trust model, state files
- [License package](license.md): lease & offline license tokens, HMAC state, clock rollback, `vxlicense`
- [Desktop app package](app.md): paths, layered settings, single instance IPC, rotating logs, recovery, crash reports, shell integration, `uic` screens, `vxbundle`
- GPU package: [shader emitters](gpu-shader-emitters.md), [clip space](gpu-clip-space.md),
  [renderer features](gpu-renderer-features.md), [Metal backend](gpu-metal-backend.md), [window](gpu-window.md)
