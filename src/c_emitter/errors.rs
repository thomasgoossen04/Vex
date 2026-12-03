//! C lowering of `try`, `catch` and `??` on `Option` / `Result` (spec/25-error-handling.md).
//!
//! `try` and `catch` are hoisted: their operand goes into a temporary declared on the lines before the
//! statement that contains them, followed by an `if` on its tag that returns (or runs the handler); the
//! expression itself becomes the success payload. The binder only allows them where the statement runs
//! them exactly once, in order. `??` keeps its laziness with a comma expression on a pre-declared temporary.

use super::*;
use crate::binder::{TryKind, TryShape};

impl Emitter<'_> {
    /// Whether emitting `e` writes lines before its statement (`try`, `catch`, or `??` on a computed `Option`).
    pub(super) fn needs_pre_lines(&self, e: ExprId) -> bool {
        let mut found = false;
        self.ast.walk_expr(e, &mut |x| match &self.ast.expr(x).kind {
            ExprKind::Try { .. } | ExprKind::Catch { .. } => found = true,
            ExprKind::Coalesce { lhs, .. } if !self.is_simple(*lhs) && self.sema.try_shape(self.ast, self.sema.ty(*lhs)).is_some() => found = true,
            _ => {}
        });
        found
    }

    /// Evaluates `operand` into a fresh temporary on its own line and returns the temporary's name (not
    /// `const`, so the payload can be used as a mutable value).
    fn try_temp(&mut self, operand: ExprId) -> String {
        let value = self.expr(operand);
        let tmp = self.fresh_tmp("try");
        let decl = self.decl(self.sema.ty(operand), true, &tmp);
        self.line(&format!("{decl} = {value};"));
        tmp
    }

    /// `tmp.data.Some.value` / `tmp.data.Ok.value`; empty for a `Status`.
    fn success_value(&self, tmp: &str, shape: &TryShape) -> String {
        if shape.kind == TryKind::Status {
            return String::new();
        }
        let ok = &self.sema.enums[&shape.decl].variants[shape.ok];
        format!("{tmp}.data.{}.value", local_name(&ok.name))
    }

    /// `tmp.tag != <Some/Ok tag>`.
    pub(super) fn failed(&self, tmp: &str, shape: &TryShape) -> String {
        format!("{tmp}.tag != {}", self.sema.enums[&shape.decl].variants[shape.ok].c_tag)
    }

    /// The value the function returns when `try` meets the failure in `tmp` (the binder checked it fits).
    fn try_failure_value(&self, tmp: &str, shape: &TryShape, operand_ty: TypeId) -> String {
        if self.ret == operand_ty {
            return tmp.to_string();
        }
        let Some(r) = self.sema.try_shape(self.ast, self.ret) else { return tmp.to_string() };
        let rinfo = &self.sema.enums[&r.decl];
        let fail = &rinfo.variants[r.fail];
        if r.kind == TryKind::Option {
            return format!("({}){{ .tag = {} }}", rinfo.c_name, fail.c_tag);
        }
        let from = &self.sema.enums[&shape.decl].variants[shape.fail];
        let error = local_name("error");
        format!("({}){{ .tag = {}, .data.{} = {{ .{error} = {tmp}.data.{}.{error} }} }}", rinfo.c_name, fail.c_tag, local_name(&fail.name), local_name(&from.name))
    }

    /// `try operand`: hoists the operand, returns its failure (running the pending `defer`s), and yields the success payload.
    pub(super) fn try_expr(&mut self, operand: ExprId) -> String {
        let operand_ty = self.sema.ty(operand);
        let Some(shape) = self.sema.try_shape(self.ast, operand_ty) else { return "0".into() };
        let tmp = self.try_temp(operand);
        self.line(&format!("if ({}) {{", self.failed(&tmp, &shape)));
        self.indent += 1;
        let ret = self.try_failure_value(&tmp, &shape, operand_ty);
        self.return_c(ret, true);
        self.indent -= 1;
        self.line("}");
        self.success_value(&tmp, &shape)
    }

    /// `operand catch (name) handler`: hoists the operand, runs the handler (with `name` bound to the error)
    /// on failure, and yields the success payload.
    pub(super) fn catch_expr(&mut self, e: ExprId, operand: ExprId, handler: StmtId) -> String {
        let Some(shape) = self.sema.try_shape(self.ast, self.sema.ty(operand)) else { return "0".into() };
        let tmp = self.try_temp(operand);
        self.line(&format!("if ({}) {{", self.failed(&tmp, &shape)));
        if let Some(&l) = self.sema.catch_locals.get(&e) {
            let info = self.sema.local(l);
            let decl = self.decl(info.ty, false, &local_name(&info.name));
            let fail = &self.sema.enums[&shape.decl].variants[shape.fail];
            let value = format!("{tmp}.data.{}.{}", local_name(&fail.name), local_name("error"));
            self.indent += 1;
            self.line(&format!("{decl} = {value};"));
            self.indent -= 1;
        }
        self.body(handler, false);
        self.line("}");
        self.success_value(&tmp, &shape)
    }

    /// `lhs ?? rhs` on an `Option` / `Result`: `l.tag == OK ? l.data.Ok.value : rhs` (`rhs` stays lazy); a
    /// computed `lhs` is assigned to a temporary declared before the statement, inside a comma expression.
    pub(super) fn coalesce_value(&mut self, e: ExprId, lhs: ExprId, rhs: ExprId, shape: &TryShape) -> String {
        let lt = self.sema.ty(lhs);
        let wrapped = self.sema.ty(e) == lt;
        let ok_tag = self.sema.enums[&shape.decl].variants[shape.ok].c_tag.clone();
        let (assign, l) = if self.is_simple(lhs) {
            (None, self.expr(lhs))
        } else {
            let tmp = self.fresh_tmp("or");
            let ct = self.c_type(lt);
            self.line(&format!("{ct} {tmp};"));
            (Some(self.expr(lhs)), tmp)
        };
        let r = self.wrap(rhs, 4);
        let value = if wrapped { l.clone() } else { self.success_value(&l, shape) };
        let pick = format!("{l}.tag == {ok_tag} ? {value} : {r}");
        match assign {
            Some(v) => format!("({l} = {v}, {pick})"),
            None => pick,
        }
    }
}
