# Function pointers

`fn(A, B) -> R` is the type of a pointer to a function taking `A` and `B` and returning `R`. Function
pointers have no captured state: they are plain C function pointers.

```vex
struct Ui { int clicks; }
struct Button { fn(mut Ui*) -> void on_click; }

int add(int a, int b) { return a + b; }
void count(mut Ui* ui) { ui.clicks += 1; }

# void demo() {
fn(int, int) -> int op = add;
int three = op(1, 2);

mut Ui ui = Ui {};
Button b = Button { on_click: count };
b.on_click(&mut ui);                       // a field of function type is called directly

(fn(int) -> int)? cb = null;               // nullable function pointer
if (fn(int) -> int f = cb) { _ = f(1); }
# }
```

- `-> void` may be omitted: `fn(mut Ui*)` is `fn(mut Ui*) -> void`.
- A named, non-generic, non-variadic function (Vex or C) converts to a function pointer type when its
  signature matches exactly. Generic functions cannot (E0843).
- `(fn(..) -> R)?` is nullable; calling it without unwrapping is E0801. Unwrap with `if (fn(..) -> R f
  = cb)` or `cb ?? fallback`.
- Calling something that is not a function or function pointer is E0618.
