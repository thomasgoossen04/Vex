# SIMD vector types and `std.math.backend.simd`

User docs: `spec/03-types.md` (types and operations).

- Types: `Type::Simd` in `src/types.rs`; typing in `src/binder/simd.rs`; lowering in `src/c_emitter/simd.rs`.
- C lowering: `__attribute__((vector_size(N)))` + `__builtin_shufflevector` + `[[maybe_unused]] static inline`
  helpers emitted per used SIMD type in `emit_types`. Works in single-file and split builds, clean under
  `clang` and `zig cc` with `-std=c23 -Wall -Wextra -pedantic -Werror`.
- Unaligned `.load` / `.store` go through `memcpy`.
- `std.math.backend.simd` (`std/src/math/backend/simd.vx`): pure-Vex `f32x4` backend for `Vec4`, `Mat4`
  (mul, mul_vec4, inverse), `Quat` mul and bulk `f32` slice kernels. Selected by `@if` on `x86_64` and
  `aarch64`; other targets, or `-D VEX_MATH_BACKEND=scalar`, use `std.math.backend.scalar` with no SIMD code.
- Not done: CPU feature flags for wider ISAs than SSE2/NEON; scalar struct
  lowering for non-GCC/Clang C compilers.
