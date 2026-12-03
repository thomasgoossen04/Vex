# Expressions and literals

## Comments

`// to end of line` and `/* block */` (block comments do not nest). `///` starts a
[doc comment](spec:modules/doc-comments).

## Literals

| Kind | Examples | Type |
|------|----------|------|
| integer | `42`, `1_000_000`, `0xFF`, `0b1010` | the expected integer type, else `int` |
| float | `1.5`, `2.0e-3`, `1e9`, `0.5f` | the expected float type, else `f64` |
| character | `'a'`, `'\n'`, `'\x41'` | `u8` |
| string | `"hello\n"` | `string` |
| boolean | `true`, `false` | `bool` |
| null | `null` | any nullable pointer, interface or function pointer |

Underscores may separate digits. Escapes in character and string literals: `\n` `\t` `\r` `\0` `\\`
`\"` `\'` and `\xNN` (one byte); anything else is E0105. A string literal is UTF-8 and may contain any
character directly.

## Operators

From highest to lowest precedence:

| Operators | Notes |
|-----------|-------|
| `f(x)` `a.b` `a[i]` `a[lo..hi]` `T { ... }` | postfix |
| `-x` `!x` `~x` `*p` `&x` `&mut x` | unary |
| `as` | cast ([Types](spec:types/casts)) |
| `*` `/` `%` | |
| `+` `-` | |
| `<<` `>>` | |
| `<` `<=` `>` `>=` | |
| `==` `!=` | |
| `&` | bitwise and |
| `^` | bitwise xor |
| `\|` | bitwise or |
| `&&` | logical and (short-circuit) |
| `\|\|` | logical or (short-circuit) |
| `??` | null coalescing ([Null safety](spec:null-safety)) |
| `=` `+=` `-=` `*=` `/=` `%=` `&=` `\|=` `^=` `<<=` `>>=` | assignment, right-associative |

- Arithmetic needs operands of one numeric type after the implicit conversions of
  [Types](spec:types/implicit-conversions); mixing others is E0368 / E0369, using an operator on a type
  that does not support it E0600.
- A shift (`<<`, `>>`) has the type of its left operand; the count may be any integer type. An integer
  literal on the left takes the expected type, so `i64 big = 1 << 40;` shifts a 64-bit one.
- `&&`, `||` and `!` take `bool`. Comparisons yield `bool`. `==` and `!=` compare strings by bytes and
  plain structs (whose fields are all `eq`) field by field.
- Integer division by zero and overflow behave like C (overflow of signed integers is undefined);
  checked helpers live in `std.math`.
- Assignments chain from the right: `a = b = 0;` sets both.

```vex
# void demo(int a, int b, bool done) {
int mixed = (a + b) * 2 % 7;
bool both = a < b && !done;
u32 mask = 1 << 4 | 1 << 2;
f64 ratio = a as f64 / b as f64;
# }
```
