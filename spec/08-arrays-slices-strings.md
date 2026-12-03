# Arrays, slices and strings

## Fixed-size arrays

`T[N]` (or `[N]T`) is an array of `N` elements stored inline, a value like a struct: assigning or
passing it copies all elements.

```vex
# void demo() {
int[4] a = [1, 2, 3, 4];
mut f32[16] buffer = [];          // all zero
buffer[0] = 1.5;
int[] view = a[1..3];             // [2, 3]
usize n = a.len;                  // 4
# }
```

- An array literal `[v0, v1, ...]` gives all `N` elements in order (another count is E0308); the empty
  literal `[]` is an all-zero array of any length.
- Indexing with a constant that is out of range, or slicing with constant bounds out of range, is a
  compile-time error (E0820). Other indexes are checked at run time.
- An array converts to a slice of all its elements where a `T[]` is expected; `&mut arr` gives a
  `mut T[]` of a mutable array.

## Slices

`T[]` is a read-only view of `len` elements starting at `ptr`; `mut T[]` allows writing them. A slice
does not own its elements.

```vex
int sum(int[] xs) {
    mut int total = 0;
    for (x in xs) { total += x; }
    return total;
}

void fill(mut int[] xs, int v) {
    for (i in 0..xs.len) { xs[i] = v; }
}

# void demo() {
mut int[8] data = [];
fill(&mut data, 7);
int s = sum(data[2..5]);          // 21
# }
```

- Fields: `.len` (`usize`) and `.ptr` (`T*` or `mut T*`). `for (i in 0..xs.len)` loops over the indexes
  (`i` is a `usize`), `for (i, x in xs)` over indexes and elements.
- `s[i]` indexes, `s[lo..hi]` takes the half-open sub-slice. Both are bounds-checked at run time, in
  debug **and** release builds; a failed check panics.
- `mut T[] → T[]` converts implicitly; slicing a `mut T[]` yields a `mut T[]`.
- `@slice(ptr, len)` builds a slice from a pointer and a length: `T* → T[]`, `mut T* → mut T[]`. The
  pointer must be typed (`void*` is E0845; cast first) and non-null (E0801), and must point at `len`
  valid elements; that last part is not checked. The slice keeps the pointer's
  [lifetime origin](spec:safety-checks/pointer-lifetimes).

```vex
# void demo(mut u8* raw, usize count) {
mut u8[] bytes = @slice(raw, count);
# }
```

## Strings

`string` is an immutable slice of UTF-8 bytes (`.len`, `.ptr`). Indexing gives a `u8`, slicing
`s[lo..hi]` a `u8[]` (`std.string` has functions returning sub-`string`s). String literals are stored with a
trailing NUL that `len` does not count, so `s.ptr` of a literal can be passed to C as a C string.

```vex
import std.string;

# void demo() {
string s = "hello, world";
u8 first = s[0];                   // 'h' (bounds-checked)
u8[] word = s[0..5];               // the bytes of "hello"
bool same = s == "hello, world";   // compares bytes
for (b in s) { _ = b; }            // iterates bytes
usize at = string.find(s, ",") ?? s.len;   // std.core.Option
# }
```

- `==` and `!=` compare contents; there are no other string operators.
- The built-in `string.format(&mut arena, "fmt", args...)` formats C `printf`-style into an
  [arena](spec:memory/arenas) and returns the `string`; the format must be a literal, and `string` or
  struct arguments are E0617 (pass `s.len as int, s.ptr` with `%.*s`). For type-safe `{}` formatting into
  any allocator, use `std.fmt`. Building, searching, splitting,
  UTF-8 decoding and number parsing are in `std.string`, formatting in `std.fmt`, and growable strings
  are `std.string.builder.StringBuilder`.
- A string **literal** passed where C expects a `char*` becomes a plain C string literal.
- Writing through a string (`s[0] = 'x'`) is E0594.
