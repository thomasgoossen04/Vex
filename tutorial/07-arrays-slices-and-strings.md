# Arrays, slices, and strings

Vex provides fixed-size value arrays, fat-pointer slices (`{ ptr, len }`), and built-in UTF-8
strings. All indexing and slicing is bounds-checked at runtime.

## Fixed-size arrays

A fixed array `T[N]` (or `[N]T`) lives inline by value and knows its length via `.len` (`usize`).

```vex
module main;

import std.fmt;

int main() {
    int[4] scores = [10, 20, 30, 40];
    mut int[4] zeros;                   // zero-initialized: [0, 0, 0, 0]
    zeros[1] = 99;

    fmt.println("len = {}, scores[2] = {}, zeros[1] = {}", [
        fmt.u(scores.len as u64),
        fmt.i(scores[2] as i64),
        fmt.i(zeros[1] as i64),
    ]);
    return 0;
}
```

## Slices

A slice `T[]` is a read-only view (`{ ptr, len }`) into contiguous elements; `mut T[]` is a
writable view. Arrays coerce implicitly to read-only slices, and `&mut arr` produces a `mut T[]`
covering the whole array.

```vex
module main;

import std.fmt;

int sum(int[] xs) {
    mut int total = 0;
    for (x in xs) {
        total += x;
    }
    return total;
}

void double_all(mut int[] xs) {
    // `mut p*` yields a writable pointer to each element.
    for (mut p* in xs) {
        *p *= 2;
    }
}

int main() {
    mut int[5] data = [1, 2, 3, 4, 5];

    // Range slicing produces a read-only slice: elements 1, 2, 3.
    int[] middle = data[1..4];
    assert_eq(sum(middle), 9);

    // Pass `&mut data` where `mut int[]` is expected.
    double_all(&mut data);
    assert_eq(sum(data), 30);

    // Index + value iteration (`i` is `usize`).
    for (i, v in data) {
        fmt.println("data[{}] = {}", [fmt.u(i as u64), fmt.i(v as i64)]);
    }
    return 0;
}
```

A range slice `a[lo..hi]` is always read-only (`T[]`), even when slicing a `mut T[]`. To create a
writable sub-slice, use `@slice(&mut buf[lo], hi - lo)` ([Lesson 9](tutorial:memory-and-safety)).

## Strings

A `string` is an immutable UTF-8 `{ ptr: u8*, len: usize }` view. Unlike C strings, Vex strings
are **not** guaranteed to be NUL-terminated, and `==` compares their contents rather than addresses.

```vex
module main;

import std.fmt;
import std.string;
import std.string.builder;

int main() {
    string greeting = "hello, vex";
    assert(greeting == "hello, vex", "content equality");
    assert(string.starts_with(greeting, "hello"), "prefix check");
    assert_eq(greeting[0], 'h');            // indexing yields a `u8` byte

    // Build dynamic strings with `StringBuilder` (no `+` operator on strings).
    mut builder.StringBuilder sb = builder.create(ctx.allocator);
    defer sb.destroy();

    _ = sb.append("items: ");
    for (i in 0..3) {
        if (i > 0) { _ = sb.append(", "); }
        mut u8[16] tmp;
        _ = sb.append(fmt.bufprint(&mut tmp, "#{}", [fmt.i(i as i64)]));
    }
    fmt.println("{}", [fmt.s(sb.view())]);
    return 0;
}
```

`std.string` provides searching, trimming, splitting (`string.split`, `string.lines`), parsing
(`string.parse_i64`, `string.parse_f64`), and UTF-8 iteration (`string.utf8_chars`).

See [Arrays, slices and strings](spec:arrays-slices-strings).
