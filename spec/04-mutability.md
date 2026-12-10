# Variables and mutability

Bindings are immutable by default; `mut` opts in. For pointers, `mut` also decides whether the data
behind the pointer may be changed.

```vex
struct Player { pub int hp; }

# void demo() {
mut Player pl = Player { hp: 10 };

int x = 5;                    // immutable
mut int y = 5;                // mutable
y += x;

Player* p = &pl;              // read-only pointee, fixed binding
mut Player* q = &mut pl;      // mutable pointee and binding
q.hp = 20;
Player* mut cursor = &pl;     // reassignable binding, read-only pointee
cursor = p;
# }
```

## Rules

- A leading `mut` makes the binding mutable. If the type is a pointer, slice or interface, it also makes
  the first level of the pointee mutable: `mut T*` points to mutable data.
- `mut` **between the type and the name** (`T* mut name`, `Node? mut cur`) makes only the binding
  mutable. This is how a cursor over read-only data is declared.
- In type positions without a binding (fields, parameters, return types), `mut T*` means "pointer to
  mutable `T`". Struct fields are never declared `mut` themselves: a field is mutable whenever the struct
  value holding it is.
- `&x` makes a read-only pointer `T*`. `&mut x` makes `mut T*` and requires `x` to be a mutable place
  (E0596). A `mut T*` parameter needs `&mut` at the call site; the compiler never adds it implicitly
  except for method receivers.
- Assigning to an immutable binding or global is E0384; writing through a read-only pointer, slice or
  string is E0594.
- Immutable locals must be initialized (E0381). `mut` locals without an initializer start
  zero-initialized, except when zero is not a valid value: a non-null pointer, interface or function
  pointer, or a struct, array or tagged union holding one (`mut List<int> xs;` would have a null
  allocator) always needs a value (E0381). The same holds for `mut` globals.
- `string` data is always immutable.

```vex compile_fail E0384
# void demo() {
int x = 1;
x = 2;            // E0384: `x` is not `mut`
# }
```

## Globals

Top-level variables follow the same rules. Their initializer must be a constant expression (E0015):
literals, constant arithmetic, `&other_global`, struct and array literals of constants, `@embed`,
`@sizeof` / `@alignof`.

```vex
pub int MAX_PLAYERS = 8;
mut int frame_count;                 // zero-initialized (an `int` may be zero; a `T*` may not)
int[3] PRIMES = [2, 3, 5];
```
