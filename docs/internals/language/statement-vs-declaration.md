# Statement vs declaration

The parser decides between a declaration and an expression statement with `looks_like_decl`: starts with `mut`/`var`, or `Ident(.Ident)* [*|?]* [mut] Ident`. So `a * b;` parses as a declaration of `b` (meaningless as an expression anyway). Struct literals are only parsed after a path when `{` is followed by `}` or `ident :`, so `if (x) {` is never a struct literal (conditions are always parenthesized).
