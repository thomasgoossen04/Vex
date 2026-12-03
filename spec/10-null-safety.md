# Pointers and null safety

Pointers are non-null unless their type says otherwise. A nullable pointer must be checked before it is
used, and the compiler enforces that.

```vex
struct Node { int value; Node? next; }

int sum(Node? head) {
    mut int total = 0;
    Node? mut cur = head;
    while (true) {
        if (Node* n = cur) {          // unwrap: `n` is non-null inside
            total += n.value;
            cur = n.next;
        } else {
            break;
        }
    }
    return total;
}

int first_value(Node? head) {
    Node fallback = Node { value: -1 };
    Node* n = head ?? &fallback;      // `??` picks the right side when null
    return n.value;
}
```

## Pointer types

| Type | Meaning |
|------|---------|
| `T*` | non-null pointer to read-only `T` |
| `mut T*` | non-null pointer to mutable `T` |
| `T?` or `T*?` | nullable pointer to read-only `T` |
| `mut T?` | nullable pointer to mutable `T` |
| `void*`, `mut void*` | untyped pointer (C interop); not dereferenceable |

`&x` / `&mut x` take addresses; `*p` dereferences; `p.field` dereferences one level automatically.
Pointer arithmetic does not exist: use slices (`@slice(p, n)`) to address several elements.

## Rules

- `null` converts to any nullable pointer, nullable interface or nullable function pointer, and to
  nothing else. A non-null pointer converts to the nullable one implicitly.
- A nullable pointer cannot be dereferenced, field-accessed, indexed, called or used as a method
  receiver (E0801). Turn it into a non-null pointer first:
  - `if (T* x = maybe) { ... } [else { ... }]` (or `if (var x = maybe)`) binds `x` in the `then` branch;
  - `maybe ?? fallback` evaluates to `maybe` when it is non-null, else to `fallback` (which may itself be
    nullable or not; the result is non-null when `fallback` is).
- Pointers in imported C declarations are nullable, since C gives no guarantee.
- A non-null pointer variable must be initialized: `mut T* p;` without a value is an error.
- Pointers carry a lifetime origin that the analyzer tracks: a pointer to a local may not outlive it
  ([Safety checks](spec:safety-checks/pointer-lifetimes)).
