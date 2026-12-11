# Escape summaries (src/analyzer/summary.rs, src/analyzer.rs)

Decided 2026-12-10: close the "callee stores a pointer parameter somewhere
long-lived" hole without lifetime annotations, by inferring one summary per function and checking call sites
against it. Read `analyzer-model.md` first.

## Summary

Per function (the generic definition for instances) and per parameter `i` that may hold a pointer
(`may_point`: pointers, slices, strings, interfaces, structs holding them):

- `escapes`: the parameter's value is stored somewhere long-lived: a global, `ctx`, memory reached through a
  pointer of unknown origin (heap, call result), a detached `spawn`, or a callee parameter that escapes.
- `flows[j]`: stored into memory reachable from parameter `j` (`*q = p`, `self.items.push(p)`). A relation,
  not an escape: callers passing two locals of the same block are fine.
- `returned`: flows into the return value (the result inherits the argument's origin at the call site).

Each fact keeps its first evidence (`Why`: span + text such as "stored into `G`" or "passed to `keep`,
which stores it into `G`"), so call-site errors can show the chain.

## Tracking inside a function

Origins stay as they are (parameters keep `Origin::External`); parameters are tracked in a side channel:
`pmasks: LocalId -> (direct, reach)` bitsets over parameter indexes (first 64 parameters).

- `direct`: the local may hold parameter `i`'s pointer value itself (copies, sub-slices, `&p.field`,
  by-value structs containing it). Only `direct` bits count for `escapes` and `returned`.
- `reach`: the local's pointers lead into memory reachable from parameter `i` at any depth (`self.items`,
  `cur = cur.next`). Used to classify store targets: a store into memory with `reach` bit `j` is `flows[j]`.
- `mask_of(e)` computes both for an expression; reads through a pointer turn `direct` into `reach`.
- Masks only grow (union on every assignment, no kill on overwrite): flow-insensitive, so branches need
  no merging for masks.

## Call sites

For a call with a known summary (direct calls, methods incl. the receiver as parameter 0, generic
instances via `FuncInfo::inst`, interface/bound calls = union over the implementations, function-pointer
calls = union over every address-taken function of the same signature, C functions = trusted):

- `escapes[k]`: argument `k` must not have a stack, local-arena, `@borrow`/`@view`, lock, scoped-job or
  `ctx.temp` origin (E0597 / E0598 / E0595 / E0912 / E0914 with a note naming the chain); a `direct`
  parameter bit in argument `k` makes the current parameter escape too.
- `flows[k] ∋ m`: argument `k` is stored into the pointee of argument `m`: same check as an assignment
  `*arg_m = arg_k` (target depth from `arg_m`'s origin), and parameter bits become `flows` of the
  current function.
- `returned[k]`: the call's origin is the worst origin of those arguments (instead of `External`), and its
  mask their masks.

## Order

`summary::order` builds the call graph (one cheap `walk_stmt` per function body) and Tarjan SCCs, callees
first. Functions are analyzed in that order, once; a recursive SCC is re-analyzed silently until its
summaries stop changing, then once more with diagnostics. The whole program is analyzed on every build (the
frontend is ~10 ms), so summaries need no incremental cache.

## Cost

Measured 2026-12-10 on `examples/ui_docs` (std + ui + uic, ~2500 functions): the analyzer went from
~4.4 ms to ~10.5 ms (call graph + Tarjan ~3 ms, the rest spread over mask bookkeeping and call
summaries). About 0.6% of a full build, ~4% of `vmm check`. The analyzer's id-keyed maps use `IdMap`
(a one-multiply hasher) because they are consulted for nearly every expression.

## Branch merging

`if`/`else`, `match` arms and loop bodies merge origins: each branch starts from the state before it, and
the state after is the `worst` per local of the branches that can fall through (a branch ending in
`return`/`break`/`continue`/`panic` does not), plus the state before for an `if` without `else` or a
loop. Before this, the last write in walk order won.

## Not done (accepted)

- Depth 1 only: a pointer read through a parameter (`h.p`) is not tracked as that parameter's value, so
  `G = h.p` with `h` pointing at a struct holding a stack pointer is not caught.
- Inference is the default, so an unpinned `pub` function's summary still follows its body.
- Possible follow-ups: `@noescape` on interface methods, checked against every implementation with the error
  at the implementation (then pin `fmt`, `log`, `io`, `mem.destroy` / `free_slice`, see std-conventions.md);
  a cheaper call-graph build (~3 ms of the analyzer's ~10.5 ms on `ui_docs`).

## Pins (`@noescape` / `@escapes`, 2026-12-11)

Function attributes (no parameter-attribute syntax), validated in `binder/reflect.rs` (`check_escape_pin`):
string arguments name parameters, none means every parameter (`AstPool::pinned_param_names`). The analyzer
applies them in `Analyzer::apply_pins` right after a body is walked, before the summary is stored: a
`@noescape` parameter whose inferred `escapes` is set is E0590 at the first hop of its `Why` (in a recursive
SCC only the final, reported round counts); an `@escapes` parameter gets `escapes = Why::at(attr span,
"declared `@escapes`")`, so call-site errors point at the attribute. Only `escapes` can be pinned; `flows`
and `returned` stay inferred.
