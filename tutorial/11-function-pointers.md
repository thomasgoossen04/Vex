# Function pointers

A function pointer has type `fn(A, B) -> R` (or `fn(A, B)` when returning `void`). Function
pointers carry no captured environment — they lower directly to C function pointers.

## Passing and storing function pointers

Any named, non-generic, non-variadic function whose signature matches converts directly to a
function pointer:

```vex
module main;

import std.fmt;

int add(int a, int b) { return a + b; }
int mul(int a, int b) { return a * b; }

int apply(int x, int y, fn(int, int) -> int op) {
    return op(x, y);
}

struct Ui { int clicks; }
struct Button { fn(mut Ui*) on_click; }     // `-> void` omitted

void count_click(mut Ui* ui) {
    ui.clicks += 1;
}

int main() {
    fmt.println("add={}, mul={}", [
        fmt.i(apply(3, 4, add) as i64),
        fmt.i(apply(3, 4, mul) as i64),
    ]);

    mut Ui ui = Ui {};
    Button btn = Button { on_click: count_click };
    btn.on_click(&mut ui);                  // fields of function type are called directly
    assert_eq(ui.clicks, 1);
    return 0;
}
```

## Nullable function pointers

Wrap a function pointer type in parentheses before `?` to make it nullable: `(fn(int) -> int)?`.
Like any nullable pointer, unwrap it before calling (`E0801`):

```vex
module main;

int double_it(int x) { return x * 2; }

int run_hook(int x, (fn(int) -> int)? hook) {
    if (fn(int) -> int f = hook) {
        return f(x);
    }
    return x;
}

int main() {
    assert_eq(run_hook(5, null), 5);
    assert_eq(run_hook(5, double_it), 10);
    return 0;
}
```

## Sorting with comparators

The standard library uses function pointers for custom comparators such as `std.sort.sort_by`:

```vex
module main;

import std.sort;

bool descending(int* a, int* b) {
    return *a > *b;
}

int main() {
    mut int[4] nums = [3, 1, 4, 2];
    sort.sort_by(&mut nums, descending);
    assert_eq(nums[0], 4);
    assert_eq(nums[3], 1);
    return 0;
}
```

Because there are no closures and generic functions cannot be converted directly to function
pointers (`E0843`), write a small concrete wrapper function — or use an `interface` when your
callback needs state.

See [Function pointers](spec:function-pointers).
