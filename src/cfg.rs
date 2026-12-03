//! Conditional compilation: evaluates `@if` guards against the build configuration (`CfgEnv`) and removes
//! inactive items and statement branches from the AST before binding (spec/17-conditional-compilation.md).

use crate::ast::{AstPool, BinOp, ExprId, ExprKind, ModuleId, StmtKind, UnOp};
use crate::diagnostics::{Diagnostic, Diagnostics};
use crate::span::Span;
use crate::toolchain::{self, Toolchain};
use std::collections::{HashMap, HashSet};

const KNOWN_OS: &[&str] = &[
    "linux", "windows", "macos", "ios", "tvos", "watchos", "visionos", "freebsd", "netbsd", "openbsd", "dragonfly", "illumos", "solaris", "haiku", "wasi",
    "emscripten", "uefi", "freestanding", "other",
];
const KNOWN_ARCH: &[&str] = &[
    "x86_64", "x86", "aarch64", "aarch64_be", "arm", "armeb", "thumb", "thumbeb", "riscv32", "riscv64", "wasm32", "wasm64", "powerpc", "powerpc64",
    "powerpc64le", "mips", "mipsel", "mips64", "mips64el", "loongarch64", "s390x", "sparc", "sparc64", "avr", "msp430", "hexagon", "m68k", "xtensa",
];
const KNOWN_ABI: &[&str] = &[
    "gnu", "musl", "msvc", "none", "android", "eabi", "eabihf", "gnueabi", "gnueabihf", "musleabi", "musleabihf", "gnux32", "muslx32", "gnuabi64",
    "gnuabin32", "gnuilp32", "ilp32", "itanium", "cygnus", "simulator", "macabi", "ohos",
];
const KEYS_HELP: &str = "conditions use `target.os`, `target.arch`, `target.abi`, `target.pointer_width`, `build.debug`, `build.release`, \
`build.test`, `vex.version`, `vex.major`, `vex.minor`, `vex.patch`, `feature(\"name\")`, `define(\"NAME\")`, literals, `== != < <= > >=`, `&&`, `||` and `!`";

/// The build configuration `@if` conditions are evaluated against.
#[derive(Clone, Debug, Default)]
pub struct CfgEnv {
    pub os: String,
    pub arch: String,
    pub abi: String,
    pub pointer_width: u64,
    pub release: bool,
    pub test: bool,
    /// Enabled features (`--feature`, `vmm.toml [features]`).
    pub features: HashSet<String>,
    /// Declared features; `feature("x")` with an undeclared `x` is E0865. `None` accepts any name.
    pub known_features: Option<HashSet<String>>,
    /// `-D NAME[=value]` (value `1` when omitted).
    pub defines: HashMap<String, String>,
}

impl CfgEnv {
    /// Configuration for `toolchain`'s target (the host when `None` or native).
    pub fn new(toolchain: Option<&Toolchain>, release: bool, test: bool) -> CfgEnv {
        let (arch, os, abi) = toolchain::target_parts(toolchain.and_then(|t| t.target.as_deref()));
        CfgEnv { pointer_width: toolchain::pointer_width(&arch), arch, os, abi, release, test, ..Default::default() }
    }
}

#[derive(Clone, Debug)]
enum Val {
    Bool(bool),
    Str(String),
    Int(u64),
    /// `define("NAME")`: its value, or `None` when not defined.
    Define(Option<String>),
}

/// Evaluates `@if` guards (each condition once, memoized) and filters the AST. Inactive regions are collected
/// in `inactive` for the LSP and for passes that scan whole pools (embeds).
pub struct Cfg {
    pub env: CfgEnv,
    memo: HashMap<ExprId, Option<bool>>,
    pub inactive: Vec<Span>,
}

impl Cfg {
    pub fn new(env: CfgEnv) -> Cfg {
        Cfg { env, memo: HashMap::new(), inactive: Vec::new() }
    }

    /// Drops the inactive top-level items of module `m`. Returns `false` (and empties the module) when its
    /// module guard `@if(c);` does not hold.
    pub fn filter_module(&mut self, ast: &mut AstPool, m: ModuleId, diags: &mut Diagnostics) -> bool {
        if let Some(g) = ast.module(m).guard
            && !self.cond(ast, g, diags).unwrap_or(false)
        {
            ast.modules[m.idx()].decls.clear();
            if let Some(file) = ast.module(m).path.first().map(|i| i.span.file_id) {
                self.inactive.push(Span { file_id: file, start: 0, end: u32::MAX });
            }
            return false;
        }
        let decls = std::mem::take(&mut ast.modules[m.idx()].decls);
        let mut reported = HashSet::new();
        let mut kept = Vec::with_capacity(decls.len());
        for d in decls {
            match ast.decl_guard.get(&d).copied() {
                Some(g) if !self.guard_active(ast, g, diags) => {
                    if reported.insert(g) {
                        self.inactive.push(ast.cfg_guards[g as usize].span);
                    }
                }
                _ => kept.push(d),
            }
        }
        ast.modules[m.idx()].decls = kept;
        true
    }

    /// Splices every active statement-level `@if` branch into its enclosing block and drops inactive ones.
    /// Run once after all modules are loaded.
    pub fn filter_stmts(&mut self, ast: &mut AstPool, diags: &mut Diagnostics) {
        if ast.stmt_guard.is_empty() {
            return;
        }
        // The parser creates children before their parents, so walking ids in order flattens nested `@if`s.
        for i in 0..ast.stmts.len() {
            let StmtKind::Block(list) = &ast.stmts[i].kind else { continue };
            if !list.iter().any(|s| ast.stmt_guard.contains_key(s)) {
                continue;
            }
            let list = list.clone();
            let mut out = Vec::with_capacity(list.len());
            for s in list {
                let Some(g) = ast.stmt_guard.get(&s).copied() else {
                    out.push(s);
                    continue;
                };
                if self.guard_active(ast, g, diags) {
                    if let StmtKind::Block(inner) = &ast.stmt(s).kind {
                        out.extend(inner.iter().copied());
                    }
                } else {
                    self.inactive.push(ast.cfg_guards[g as usize].span);
                }
            }
            ast.stmts[i].kind = StmtKind::Block(out);
        }
    }

    fn guard_active(&mut self, ast: &AstPool, g: u32, diags: &mut Diagnostics) -> bool {
        let terms = ast.cfg_guards[g as usize].terms.clone();
        let mut active = true;
        for (e, expected) in terms {
            // Evaluate every term (not short-circuit) so errors in any condition are reported.
            if self.cond(ast, e, diags) != Some(expected) {
                active = false;
            }
        }
        active
    }

    fn cond(&mut self, ast: &AstPool, e: ExprId, diags: &mut Diagnostics) -> Option<bool> {
        if let Some(r) = self.memo.get(&e) {
            return *r;
        }
        let r = match self.value(ast, e, diags) {
            Some(Val::Bool(b)) => Some(b),
            Some(Val::Define(v)) => Some(v.is_some()),
            Some(_) => {
                diags.push(
                    Diagnostic::error("E0860", "`@if` condition is not a boolean", ast.expr(e).span, "not a `bool`")
                        .with_help("compare it, e.g. `target.os == \"linux\"`"),
                );
                None
            }
            None => None,
        };
        self.memo.insert(e, r);
        r
    }

    fn value(&mut self, ast: &AstPool, e: ExprId, diags: &mut Diagnostics) -> Option<Val> {
        let ex = ast.expr(e);
        match &ex.kind {
            ExprKind::Bool(b) => Some(Val::Bool(*b)),
            ExprKind::Int(v) => Some(Val::Int(*v)),
            ExprKind::Str(s) => Some(Val::Str(String::from_utf8_lossy(s).into_owned())),
            ExprKind::Unary { op: UnOp::Not, operand } => self.cond(ast, *operand, diags).map(|b| Val::Bool(!b)),
            ExprKind::Binary { op: op @ (BinOp::And | BinOp::Or), lhs, rhs } => {
                let (l, r) = (self.cond(ast, *lhs, diags), self.cond(ast, *rhs, diags));
                Some(Val::Bool(if *op == BinOp::And { l? && r? } else { l? || r? }))
            }
            ExprKind::Binary { op, lhs, rhs } if op.is_comparison() => {
                let (l, r) = (self.value(ast, *lhs, diags), self.value(ast, *rhs, diags));
                self.check_known(ast, *lhs, *rhs, diags);
                self.check_known(ast, *rhs, *lhs, diags);
                self.compare(*op, l?, r?, ex.span, diags).map(Val::Bool)
            }
            ExprKind::Field { .. } | ExprKind::Ident(_) => {
                let key = path_of(ast, e)?;
                let v = match key.as_str() {
                    "target.os" => Val::Str(self.env.os.clone()),
                    "target.arch" => Val::Str(self.env.arch.clone()),
                    "target.abi" => Val::Str(self.env.abi.clone()),
                    "target.pointer_width" => Val::Int(self.env.pointer_width),
                    "build.debug" => Val::Bool(!self.env.release),
                    "build.release" => Val::Bool(self.env.release),
                    "build.test" => Val::Bool(self.env.test),
                    "vex.version" => Val::Str(crate::version::VERSION.to_string()),
                    "vex.major" => Val::Int(crate::version::SemVer::current().major),
                    "vex.minor" => Val::Int(crate::version::SemVer::current().minor),
                    "vex.patch" => Val::Int(crate::version::SemVer::current().patch),
                    _ => {
                        diags.push(
                            Diagnostic::error("E0861", format!("unknown `@if` key `{key}`"), ex.span, "unknown key").with_help(KEYS_HELP),
                        );
                        return None;
                    }
                };
                Some(v)
            }
            ExprKind::Call { callee, type_args, args } if type_args.is_empty() => {
                let ExprKind::Ident(f) = &ast.expr(*callee).kind else { return self.unsupported(ex.span, diags) };
                if f != "feature" && f != "define" {
                    return self.unsupported(ex.span, diags);
                }
                let [arg] = args.as_slice() else { return self.unsupported(ex.span, diags) };
                let ExprKind::Str(name) = &ast.expr(*arg).kind else {
                    diags.push(Diagnostic::error("E0860", format!("`{f}` takes a string literal"), ast.expr(*arg).span, "expected a string literal"));
                    return None;
                };
                let name = String::from_utf8_lossy(name).into_owned();
                if f == "feature" {
                    if let Some(known) = &self.env.known_features
                        && !known.contains(&name)
                    {
                        let mut d = Diagnostic::error("E0865", format!("unknown feature `{name}`"), ast.expr(*arg).span, "not declared in `vmm.toml`");
                        let mut names: Vec<&str> = known.iter().map(String::as_str).collect();
                        names.sort();
                        d = match suggest(&name, &names) {
                            Some(s) => d.with_help(format!("did you mean `{s}`?")),
                            None => d.with_help("declare it under `[features]` in `vmm.toml`"),
                        };
                        diags.push(d);
                        return None;
                    }
                    Some(Val::Bool(self.env.features.contains(&name)))
                } else {
                    Some(Val::Define(self.env.defines.get(&name).cloned()))
                }
            }
            _ => self.unsupported(ex.span, diags),
        }
    }

    fn unsupported(&self, span: Span, diags: &mut Diagnostics) -> Option<Val> {
        diags.push(Diagnostic::error("E0860", "unsupported expression in `@if` condition", span, "not allowed here").with_help(KEYS_HELP));
        None
    }

    /// E0862 when `key_expr` is `target.os/arch/abi` and `lit` a string literal that is not a known value.
    fn check_known(&self, ast: &AstPool, key_expr: ExprId, lit: ExprId, diags: &mut Diagnostics) {
        let ExprKind::Str(s) = &ast.expr(lit).kind else { return };
        let Some(key) = path_of(ast, key_expr) else { return };
        let known = match key.as_str() {
            "target.os" => KNOWN_OS,
            "target.arch" => KNOWN_ARCH,
            "target.abi" => KNOWN_ABI,
            _ => return,
        };
        let s = String::from_utf8_lossy(s);
        if known.contains(&s.as_ref()) {
            return;
        }
        let mut d = Diagnostic::error("E0862", format!("unknown value `{s}` for `{key}`"), ast.expr(lit).span, "never matches any target");
        d = match suggest(&s, known) {
            Some(k) => d.with_help(format!("did you mean `\"{k}\"`?")),
            None => d.with_note(format!("known values: {}", known.join(", "))),
        };
        diags.push(d);
    }

    fn compare(&self, op: BinOp, l: Val, r: Val, span: Span, diags: &mut Diagnostics) -> Option<bool> {
        use std::cmp::Ordering;
        let ord: Option<Ordering> = match (&l, &r) {
            (Val::Str(a), Val::Str(b)) => Some(a.cmp(b)),
            (Val::Int(a), Val::Int(b)) => Some(a.cmp(b)),
            (Val::Bool(a), Val::Bool(b)) => Some(a.cmp(b)),
            (Val::Define(a), Val::Str(b)) | (Val::Str(b), Val::Define(a)) => {
                a.as_ref().map(|a| if matches!(l, Val::Define(_)) { a.as_str().cmp(b) } else { b.as_str().cmp(a) })
            }
            (Val::Define(a), Val::Int(b)) | (Val::Int(b), Val::Define(a)) => match a.as_deref().map(str::parse::<u64>) {
                Some(Ok(a)) => Some(if matches!(l, Val::Define(_)) { a.cmp(b) } else { b.cmp(&a) }),
                _ => None,
            },
            _ => {
                diags.push(Diagnostic::error("E0860", "`@if` comparison between different kinds of values", span, "mismatched operands"));
                return None;
            }
        };
        let ordered = !matches!(op, BinOp::Eq | BinOp::Ne);
        if ordered && matches!((&l, &r), (Val::Str(_), Val::Str(_)) | (Val::Bool(_), Val::Bool(_))) {
            diags.push(Diagnostic::error("E0860", "only `==` and `!=` compare strings and booleans in `@if`", span, "use `==` or `!=`"));
            return None;
        }
        // An undefined `define("X")` equals nothing.
        let Some(ord) = ord else { return Some(op == BinOp::Ne) };
        Some(match op {
            BinOp::Eq => ord == Ordering::Equal,
            BinOp::Ne => ord != Ordering::Equal,
            BinOp::Lt => ord == Ordering::Less,
            BinOp::Le => ord != Ordering::Greater,
            BinOp::Gt => ord == Ordering::Greater,
            _ => ord != Ordering::Less,
        })
    }
}

/// `a.b.c` as a dotted string, for key lookups.
fn path_of(ast: &AstPool, e: ExprId) -> Option<String> {
    match &ast.expr(e).kind {
        ExprKind::Ident(n) => Some(n.clone()),
        ExprKind::Field { base, name } => Some(format!("{}.{}", path_of(ast, *base)?, name.name)),
        _ => None,
    }
}

/// Closest candidate within edit distance 2.
fn suggest<'a>(word: &str, candidates: &[&'a str]) -> Option<&'a str> {
    candidates.iter().map(|c| (edit_distance(word, c), *c)).filter(|(d, _)| *d <= 2).min_by_key(|(d, _)| *d).map(|(_, c)| c)
}

fn edit_distance(a: &str, b: &str) -> usize {
    let b: Vec<char> = b.chars().collect();
    let mut prev: Vec<usize> = (0..=b.len()).collect();
    for (i, ca) in a.chars().enumerate() {
        let mut cur = vec![i + 1];
        for (j, cb) in b.iter().enumerate() {
            cur.push((prev[j] + usize::from(ca != *cb)).min(prev[j + 1] + 1).min(cur[j] + 1));
        }
        prev = cur;
    }
    prev[b.len()]
}
