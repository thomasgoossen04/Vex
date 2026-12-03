# GPU package: shader emitters (pkgs/gpu/emitters/gpu)

`main.vx` runs `glsl` (also computes bindings / vertex attrs / local size), `hlsl`, `msl`, then `spirv` per entry.

## Contract
- **SPIR-V is the reference.** Anything it cannot lower is a hard error (E0953); it never drops code. (Before
  2026-11-28 unknown statements and calls were silently skipped: `for`, helpers, arrays, `_ = call()`.)
- Other targets that cannot express an entry give it an empty source plus warning W0004
  (`warn_unsupported`, only when SPIR-V succeeded), so one weak target never blocks a build. GLSL stays
  silent for ray tracing (`rt_only`): `Capabilities` reports it.
- New intrinsic: declare in `src/shader.vx`, lower in `spirv.vx` and `glsl.vx`, report it as unsupported in
  the rest, and add a slot to `tests/exec_shaders.vx` that checks the computed value on real hardware.

## SPIR-V
- Types, pointers, constants and function types are cached (`TyInfo` table); every `Val` carries its type.
- `is_place` (pure) then `emit_place`; never probe by emitting. Locals are scoped by truncating the list.
- All buffers are ONE `uint[]` descriptor array; typed values are built word by word with the C layout
  (`load_words`/`store_words`), so no scalar-block-layout feature and `vec3` stride 12 matches the host.
  GLSL does the same with generated accessor functions.
- Only reachable helpers are emitted; recursion is checked over call edges.
- Structured control flow: `match` is nested if/else (a flat chain jumping to a common label is invalid).
  Loops are header -> check -> body -> continue, so conditions may contain control flow (`&&` uses `OpPhi`).

## Gotchas found on hardware
- `OpSRem`/`OpSMod` with negative operands is undefined in Vulkan (NVIDIA gives unsigned results): emit
  `a - b * (a / b)`. GLSL `%` is undefined for negatives too (`_vx_rem`).
- GLSL/HLSL/MSL: `ExprIR.text` of an `Assign` is the operator WITHOUT `=` (`+`); all three used to emit
  `x += y` as `x + y`.
- Bindless indexing and format-less storage images need device features
  (`shader*ArrayDynamicIndexing`, `shaderStorageImage{Read,Write}WithoutFormat`, stores in vertex/fragment).

## Verifying
`vex artifacts shaders.vx --pkg gpu -o dir` writes `.vxshaders`; split it into per-entry `.spv`/GLSL/HLSL and
run `spirv-val --target-env vulkan1.3`, `glslangValidator`, `dxc` (ray queries need `*s_6_5`).
`tests/shader_exec_test.vx` executes every construct on each Vulkan adapter and OpenGL with validation.
