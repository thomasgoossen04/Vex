# Feature review decisions: `with`, `errdefer`, `distinct` (2026-11-27)

Features are judged by spec/26-idiomatic-vex.md ("How to judge a feature"): each should lower to C you
could have written by hand and remove code people write all the time.

- **Accepted and implemented:** `with` (scoped assignment), `errdefer`, `distinct` nominal types.
  Behaviour: spec/06-statements.md, spec/25-error-handling.md, spec/03-types.md. Lowering of `with` /
  `errdefer`: [`docs/internals/c-lowering.md`](../c-lowering.md).
- **Rejected for now:** if-unwrap of Option/Result, labeled break, richer match patterns, enum reflection,
  `@repr` enums, overflow semantics, flag enums.
- `with` has no block form (write `{ with ...; ... }`): one way to say it.
- `errdefer` has no `errdefer (e) stmt` form binding the error; add it only if a real need shows up.
