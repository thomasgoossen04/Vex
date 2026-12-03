# Embedded files

`@embed` and `@embed_dir` put the contents of files into the program at compile time: shaders, fonts,
model weights, default configuration.

```vex ignore
string VERT = @embed("shaders/basic.vert");              // text: a string (must be valid UTF-8)
u8[] WEIGHTS = @embed("../assets/model.bin", align: 64); // bytes: a read-only u8[]
EmbedFile[] SHADERS = @embed_dir("shaders");             // every file below shaders/

void load_all() {
    var logo = @embed("logo.png");                       // no expected `string`: u8[]
    for (f in SHADERS) { compile(f.name, f.data); }      // "basic.vert", "post/bloom.glsl", ...
}
```

## `@embed`

- `@embed("path")` is the bytes of one file. Where a `string` is expected (declaration, assignment,
  argument, return value) it is a `string` and the file must be valid UTF-8 (E0852); everywhere else it is
  a read-only `u8[]`.
- The data is immutable (writing is E0594), lives for the whole program (it may be returned and stored
  anywhere), and is a constant expression (allowed in global initializers).
- String data has a trailing NUL that `len` does not count, so `s.ptr` works as a C string.

## `@embed_dir`

`@embed_dir("dir")` is an `EmbedFile[]` with every regular file below `dir`, recursively (names starting
with `.` are skipped), sorted by `name`: the path relative to `dir`, with `/` separators. The built-in
`struct EmbedFile { string name; u8[] data; }` can be named in types, unless a user item called
`EmbedFile` shadows it.

## Paths

- The path is a string literal, relative to the `.vx` file containing the expression.
- Like Zig's `@embedFile`, it may not leave the **package root** (E0851): the directory the module was
  loaded from (the entry file's directory, or a dependency's `src/`), widened to its parent when that
  holds `vmm.toml`, so a package may embed from `assets/` next to `src/`. Absolute paths are rejected
  (E0851). The check is lexical: `..` is resolved without following symlinks.
- A missing file, a directory passed to `@embed` or a file passed to `@embed_dir` is E0850.

## Alignment

`align: N` (a power of two from 1 to 4096, else E0853) aligns the data, for example for model weights
read as `f32`. If a file is embedded several times, the program holds one copy with the largest
alignment requested.

## Builds

- The data is emitted with C23 `#embed`, which needs clang ≥ 19 or gcc ≥ 15 (the bundled zig is fine).
  `vex emit --standalone` writes the bytes into the C file instead.
- `vmm build` includes each embedded file's path, size and modification time in its build fingerprint,
  so changing an asset rebuilds the program.
