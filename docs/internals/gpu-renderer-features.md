# GPU package: renderer features (pkgs/gpu)

Added for Valdia's renderer (`Valdia/vex-upstream/gpu-renderer-feature-gaps`). Public API in `src/backend.vx` (types + `Backend` interface) and `src/lib.vx` (Device/Texture/CommandList/QuerySet/Fence); `src/bundle.vx` loads shader bundles.

## Backend coverage
- **Vulkan, OpenGL, Null**: everything implemented and tested (`tests/renderer_features_test.vx`; Vulkan clean under `VK_INSTANCE_LAYERS=VK_LAYER_KHRONOS_validation` + `VK_LAYER_ENABLES=VK_VALIDATION_FEATURE_ENABLE_SYNCHRONIZATION_VALIDATION_EXT`).
- **D3D12 / D3D11**: implemented; tested by `tests/renderer_features_test.vx` and `tests/d3d_features_test.vx` on an RTX 5070 Ti and WARP (adapter_index of "Microsoft Basic Render Driver"). Not yet run under the D3D debug layer (Windows "Graphics Tools" was not installed). Missing: D3D12 raytracing pipelines (the HLSL emitter has no ray stages), ASTC, D3D11 indirect count.
- **Vulkan raytracing pipelines** (up to 16 miss shaders and 16 hit groups with closest + any hit): the SBT
  is ray gen, misses, hit groups; records aligned to `shaderGroupHandleAlignment`, regions to
  `shaderGroupBaseAlignment`, ray gen size == stride. Tested in `tests/shader_exec_test.vx`.
- **Storage images** are descriptor binding 4. A texture with `TEX_STORAGE` rests in `GENERAL`
  (`vx_vk_tex_slot.rest`; every "back to resting layout" transition must use it) and is transitioned at
  creation. Cube textures share binding 1 with 2D ones. OpenGL binds image unit = texture slot.
- **`adapter_index`** past the last Vulkan device now fails (`NoAdapter`); it used to fall back silently.
- OpenGL used to ignore cull mode, front face, wireframe, depth compare and scissor, and treated
  `PremultipliedAlpha` as straight alpha. Fixed 2026-11-28; keep `check_raster_state` passing.
- **Metal**: stubs at the end of `metal.vx` (`TODO(gpu-renderer-feature-gaps)`): new formats (code > 8), MSAA, stencil, mip/layer writes -> `Unsupported`; resource barriers -> `Barrier.Full`; indirect/copies/mips/timestamps/labels are no-ops; caps report false; fences call `wait_idle`; `cmd_submit` accepts exactly one list.

## Direct3D (vx_d3d_common.h, vx_d3d12.h, vx_d3d11.h)
- `vx_d3d_common.h`: format table indexed by `format_code` (depth formats are typeless resources so they can be sampled; copies move the depth plane only), region resolution, buffer layouts, blit HLSL, structs shared with the `.vx` modules (they must exist outside `_WIN32`, as do stubs with matching signatures).
- D3D12 command lists: pool of 64 (`id = (gen << 8) | slot+1`), fenced by `sub_fence`. Each list owns pages of 128 draws (push-constant upload + shader-visible SRV/UAV and sampler heaps), allocated on demand, plus temporary buffers freed when the GPU finishes.
- D3D12 states: textures always return to `resting` after every command (render passes transition attachments and back), buffers are tracked per list and returned to COMMON at submit. So lists may be submitted in any order or discarded. Keep this invariant in new commands. Texture barriers therefore only emit UAV barriers.
- D3D12 copies whose pitch/offset miss the 256/512-byte footprint rules are re-packed through a temporary buffer on the GPU.
- D3D has no blit: both backends draw a full-screen triangle (`vx_d3d_blit_consts`); mip generation uses the same path. A blit clobbers pipeline state, so `after_blit` restores the pipeline and push constants.
- Vertex bindings are stored and re-applied on raster pipeline bind, because the stride belongs to the pipeline.
- D3D11 runs commands while recording (like OpenGL). Fences are a ring of 64 event queries; each timestamp has its own disjoint query. Buffer <-> texture copies go through staging + CPU memory.
- Texture/sampler/pipeline handle slots are still never reused (512 per kind for the device's lifetime).

## Vulkan (vx_vulkan.h)
- Command lists: pool of 64 `vx_vk_cmdlist` (own VkCommandPool + buffer each, so lists can record on different threads). Id = `(gen << 8) | (slot + 1)`; `vx_vk_list` returns only recording lists. `cmd_begin` must run on the device thread (it touches the pool table).
- Timeline: each submit = one batch with its own VkFence in `batches[v % 64]`; `completed_value` advances in submission order (`vx_vk_poll`), lists in flight are freed when their batch completes. Submitting batch v waits for batch v-64.
- Swapchain: ring of 9 acquire semaphores (reused once the batch that waited on them finished) + one render-done semaphore per image; the batch containing a list that rendered to the swapchain image (`uses_swap`) waits/signals them; present no longer calls vkQueueWaitIdle. Present with an unconsumed acquire submits an empty batch first.
- Texture layout tracking: one layout per texture for all subresources, in recording order (not thread safe across lists recorded in parallel: documented). Resting layout is SHADER_READ (bindless descriptors are written with it); copies/blits/mips transition back to it. Explicit full-range barriers use the tracked layout as oldLayout and update it; partial ranges trust the caller's `before`.
- Textures have `view` (all mips/layers, depth aspect only) and `rt_view` (mip 0/layer 0, full aspect). Only 2D single-sample textures get a bindless slot. Format support is checked with vkGetPhysicalDeviceFormatProperties (`vx_vk_format_supported`).
- Device creation enables supported core features (multiDrawIndirect, BC/ASTC, fillModeNonSolid, ...) and Vulkan 1.2 drawIndirectCount + indexing caps the SPIR-V emitter declares; VK_EXT_debug_utils when present; `DeviceDesc.validation` enables the Khronos layer.
- `vx_VkPhysicalDeviceLimits` is now the full struct (the old padded one was 4 bytes off); layouts were checked with `_Static_assert` against /usr/include/vulkan/vulkan_core.h.

## OpenGL (vx_opengl.h)
- Commands execute while recording; `cmd_begin` just hands out ids, `parallel_recording` is false.
- Thread binding: `thread_local vx_gl_tls_current`; `cur(self)` in opengl.vx calls `vx_gl_make_current` before every call; `release_thread` unbinds. `destroy_surface` resets it so the headless context is rebound lazily.
- Fences: glFenceSync ring of 64; without sync objects submit falls back to glFinish.
- Optional procs are loaded by both WGL and EGL paths via the `VX_GL_OPTIONAL_PROCS` X-macro; features check their pointers. MSAA resolve = glBlitFramebuffer at end of pass; stencil state is applied at pipeline bind and on `set_stencil_reference`.

## Null
Executes at record time; textures store every subresource (layer-major, then mip). `tex_copy` returns a copy of the record because `@borrow` List results can't be returned (the pixel slice still aliases storage).

## Shader bundles (hot reload)
- The gpu emitter (`emitters/gpu/main.vx` + `reflect.append_bundle_entry`) writes `<c_prefix>.vxshaders`: text (kind files are Rust `String`s, must be UTF-8), tokens with `<len>:<bytes>` strings and hex SPIR-V words. Format documented in reflect.vx; keep it in sync with `src/bundle.vx`.
- `bundle.vx` parses into an ArenaAllocator owned by the bundle and builds real `vx_gpu_shader_desc` records (backends read bindings/vertex attrs through `raw_desc`).
- `vex artifacts <file> [-o dir]` (src/main.rs) runs the front end + module kinds and writes only kind files.

## Gotchas
- `mem.alloc_slice(arena, 0)` fails with OutOfMemory on ArenaAllocator: guard zero-length allocations.
- `Option` declares `None` first, so an omitted `depth_format` is `None`. (Backends still treat only depth formats as depth.)
- AMD (RADV) has no D24_UNORM_S8_UINT.
- Swapchain pipelines must declare `surface.format()`.
- Under Wine 11.22 (2026-11-28) the old D3D12 smoke-test hang is gone; the D3D tests fail instead: no
  `dxcompiler.dll` (SM 6.5), vkd3d-shader lacks `RWByteAddressBuffer.InterlockedAdd` (the HLSL emitter's
  helper), and the D24 depth-plane copy assertion in `d3d_features_test.vx` differs.
