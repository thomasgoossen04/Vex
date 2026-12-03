//! C23 emission for built-in SIMD vector types (`__attribute__((vector_size(N)))`)
//! and their inline load/store/math/shuffle helpers.

use super::*;
use crate::binder::{BuiltinCall, SimdOp};

impl Emitter<'_> {
    /// True if any SIMD `sqrt` call is present (requires `<math.h>`).
    pub(super) fn needs_simd_math(&self) -> bool {
        self.sema.builtin_calls.values().any(|bc| matches!(bc, BuiltinCall::Simd(SimdOp::Sqrt, _)))
    }

    /// Emits `typedef`s and `static inline` helpers for every SIMD vector type present in `all_types`.
    pub(super) fn emit_simd_types(&mut self, all_types: &[TypeId]) {
        let mut simds: Vec<(String, TypeId, TypeId, u8)> = Vec::new();
        let mut seen: HashSet<String> = HashSet::new();
        for &tid in all_types {
            if let Type::Simd { elem, lanes } = self.sema.types.get(tid).clone() {
                let cname = self.c_type(tid);
                if seen.insert(cname.clone()) {
                    simds.push((cname, tid, elem, lanes));
                }
            }
        }
        if simds.is_empty() {
            return;
        }
        simds.sort_by(|a, b| a.0.cmp(&b.0));

        // 1. Emit all vector typedefs first (so `select` helpers can reference mask typedefs).
        for (cname, _, elem, lanes) in &simds {
            let elem_c = self.c_type(*elem);
            let bytes = self.sema.types.simd_elem_bytes(*elem) * (*lanes as usize);
            let _ = writeln!(self.out, "typedef {elem_c} {cname} __attribute__((vector_size({bytes})));");
        }

        // 2. Emit `static inline` helpers for each used SIMD type.
        for (cname, _, elem, lanes) in &simds {
            let elem_c = self.c_type(*elem);
            let n = *lanes as usize;
            let is_float = self.sema.types.is_float(*elem);
            let is_signed = matches!(self.sema.types.get(*elem), Type::Int(k) if k.signed());

            // splat
            let splat_elems = vec!["x"; n].join(", ");
            let _ = writeln!(self.out, "[[maybe_unused]] static inline {cname} {cname}_splat({elem_c} x) {{ return ({cname}){{ {splat_elems} }}; }}");

            // load / store (unaligned via memcpy — compiles to movups / ldr q0 with zero UB)
            let _ = writeln!(
                self.out,
                "[[maybe_unused]] static inline {cname} {cname}_load(const {elem_c}* p) {{ {cname} v; memcpy(&v, p, sizeof(v)); return v; }}"
            );
            let _ = writeln!(
                self.out,
                "[[maybe_unused]] static inline void {cname}_store({cname} v, {elem_c}* p) {{ memcpy(p, &v, sizeof(v)); }}"
            );

            // bounds-checked slice load / store
            let _ = writeln!(
                self.out,
                "[[maybe_unused]] static inline {cname} {cname}_load_slice(const {elem_c}* p, size_t len, size_t off) {{ if (off > len || {n} > len - off) vx_panic(\"simd slice load out of bounds\"); {cname} v; memcpy(&v, p + off, sizeof(v)); return v; }}"
            );
            let _ = writeln!(
                self.out,
                "[[maybe_unused]] static inline void {cname}_store_slice({cname} v, {elem_c}* p, size_t len, size_t off) {{ if (off > len || {n} > len - off) vx_panic(\"simd slice store out of bounds\"); memcpy(p + off, &v, sizeof(v)); }}"
            );

            // min / max
            let min_lanes: Vec<String> = (0..n).map(|i| format!("a[{i}] < b[{i}] ? a[{i}] : b[{i}]")).collect();
            let max_lanes: Vec<String> = (0..n).map(|i| format!("a[{i}] > b[{i}] ? a[{i}] : b[{i}]")).collect();
            let _ = writeln!(
                self.out,
                "[[maybe_unused]] static inline {cname} {cname}_min({cname} a, {cname} b) {{ return ({cname}){{ {} }}; }}",
                min_lanes.join(", ")
            );
            let _ = writeln!(
                self.out,
                "[[maybe_unused]] static inline {cname} {cname}_max({cname} a, {cname} b) {{ return ({cname}){{ {} }}; }}",
                max_lanes.join(", ")
            );

            // abs (float and signed integers)
            if is_float || is_signed {
                let abs_lanes: Vec<String> = (0..n)
                    .map(|i| {
                        if is_float {
                            format!("a[{i}] < 0 ? -a[{i}] : a[{i}]")
                        } else {
                            format!("a[{i}] < 0 ? ({elem_c})(-a[{i}]) : a[{i}]")
                        }
                    })
                    .collect();
                let _ = writeln!(
                    self.out,
                    "[[maybe_unused]] static inline {cname} {cname}_abs({cname} a) {{ return ({cname}){{ {} }}; }}",
                    abs_lanes.join(", ")
                );
            }

            // sqrt (float only, only if needed so `<math.h>` isn't required otherwise)
            if is_float && self.needs_simd_math() {
                let fn_name = if *elem == TypePool::F64 { "sqrt" } else { "sqrtf" };
                let sqrt_lanes: Vec<String> = (0..n).map(|i| format!("{fn_name}(a[{i}])")).collect();
                let _ = writeln!(
                    self.out,
                    "[[maybe_unused]] static inline {cname} {cname}_sqrt({cname} a) {{ return ({cname}){{ {} }}; }}",
                    sqrt_lanes.join(", ")
                );
            }

            // horizontal sum
            let sum_expr: Vec<String> = (0..n).map(|i| format!("a[{i}]")).collect();
            let _ = writeln!(
                self.out,
                "[[maybe_unused]] static inline {elem_c} {cname}_sum({cname} a) {{ return ({elem_c})({}); }}",
                sum_expr.join(" + ")
            );

            // select (emit only when the matching signed mask type is also in `simds`)
            let mask_prefix = match self.sema.types.simd_elem_bytes(*elem) {
                1 => "vx_i8x",
                2 => "vx_i16x",
                4 => "vx_i32x",
                _ => "vx_i64x",
            };
            let mask_c = format!("{mask_prefix}{n}");
            if seen.contains(&mask_c) {
                let sel_lanes: Vec<String> = (0..n).map(|i| format!("m[{i}] ? a[{i}] : b[{i}]")).collect();
                let _ = writeln!(
                    self.out,
                    "[[maybe_unused]] static inline {cname} {cname}_select({mask_c} m, {cname} a, {cname} b) {{ return ({cname}){{ {} }}; }}",
                    sel_lanes.join(", ")
                );
            }
        }
    }

    /// Emits a `BuiltinCall::SimdNew` or `BuiltinCall::Simd`.
    pub(super) fn simd_builtin(&mut self, e: ExprId, bc: BuiltinCall, callee: ExprId, args: &[ExprId]) -> Option<String> {
        match bc {
            BuiltinCall::SimdNew(ty) => {
                let parts: Vec<String> = args.iter().map(|a| self.expr(*a)).collect();
                let body = format!("{{ {} }}", parts.join(", "));
                Some(if self.const_ctx { body } else { format!("({}){body}", self.c_type(ty)) })
            }
            BuiltinCall::Simd(op, ty) => {
                let ExprKind::Field { base: recv, .. } = self.ast.expr(callee).kind else { unreachable!() };
                let cname = self.c_type(ty);
                let val_recv = |this: &mut Self| {
                    let r = this.wrap(recv, 15);
                    if this.sema.types.is_ptr(this.sema.ty(recv)) { format!("(*{r})") } else { r }
                };
                Some(match op {
                    SimdOp::Zero => {
                        if self.const_ctx { "{0}".into() } else { format!("({cname}){{0}}") }
                    }
                    SimdOp::Splat => format!("{cname}_splat({})", self.expr(args[0])),
                    SimdOp::Load => format!("{cname}_load({})", self.expr(args[0])),
                    SimdOp::LoadSlice => {
                        let s = self.wrap(args[0], 16);
                        let off = self.expr(args[1]);
                        format!("{cname}_load_slice({s}.ptr, {s}.len, (size_t)({off}))")
                    }
                    SimdOp::Store => {
                        let v = val_recv(self);
                        let p = self.expr(args[0]);
                        format!("{cname}_store({v}, {p})")
                    }
                    SimdOp::StoreSlice => {
                        let v = val_recv(self);
                        let s = self.wrap(args[0], 16);
                        let off = self.expr(args[1]);
                        format!("{cname}_store_slice({v}, {s}.ptr, {s}.len, (size_t)({off}))")
                    }
                    SimdOp::Min => format!("{cname}_min({}, {})", val_recv(self), self.expr(args[0])),
                    SimdOp::Max => format!("{cname}_max({}, {})", val_recv(self), self.expr(args[0])),
                    SimdOp::Abs => format!("{cname}_abs({})", val_recv(self)),
                    SimdOp::Sqrt => format!("{cname}_sqrt({})", val_recv(self)),
                    SimdOp::Sum => format!("{cname}_sum({})", val_recv(self)),
                    SimdOp::Select => {
                        let m = val_recv(self);
                        let t = self.expr(args[0]);
                        let f = self.expr(args[1]);
                        format!("{cname}_select({m}, {t}, {f})")
                    }
                    SimdOp::Swizzle => {
                        let v = val_recv(self);
                        let idxs: Vec<String> = self.sema.simd_shuffles.get(&e).map(|v| v.iter().map(|i| i.to_string()).collect()).unwrap_or_default();
                        format!("__builtin_shufflevector({v}, {v}, {})", idxs.join(", "))
                    }
                    SimdOp::Shuffle => {
                        let v = val_recv(self);
                        let o = self.expr(args[0]);
                        let idxs: Vec<String> = self.sema.simd_shuffles.get(&e).map(|v| v.iter().map(|i| i.to_string()).collect()).unwrap_or_default();
                        format!("__builtin_shufflevector({v}, {o}, {})", idxs.join(", "))
                    }
                })
            }
            _ => None,
        }
    }
}
