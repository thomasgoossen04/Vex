# GPU package: Metal backend, MSL emitter, Cocoa window (pkgs/gpu)

Added 2026-11-26. Files: `src/vx_objc.h`, `src/backends/vx_metal.h`, `src/backends/metal.vx`,
`emitters/gpu/msl.vx`, Cocoa section of `src/vx_window.h`. Verified on Apple M1 (macOS 27) under
`MTL_DEBUG_LAYER=1 MTL_SHADER_VALIDATION=1`: smoke test (copy, raster, sampled texture, compute,
BLAS/TLAS + ray query) and the triangle / raytracing examples on screen.

## Objective-C without Objective-C (`vx_objc.h`)
- Plain C23. dlopens `/usr/lib/libobjc.A.dylib` + Foundation, AppKit, QuartzCore, Metal frameworks;
  no SDK headers, no `-framework` link flags, so cross-compiling from Linux/Windows still works and
  `vx_objc_load()` just returns false off-Apple (the headers compile everywhere, no stub copy needed).
- Messages go through `objc_msgSend` cast to the exact prototype: `VX_MSG0..5(Ret, obj, "sel:", T1, a1, ...)`.
  C23 has no unprototyped calls, so the explicit types are mandatory (floats would otherwise promote).
- Structs returned in memory (NSRect, MTLAccelerationStructureSizes) need `objc_msgSend_stret` on
  x86_64: use `vx_objc_msg_rect` / `vx_objc_msg_as_sizes`. arm64 has no stret.
- Every entry point that calls autoreleasing APIs wraps them in `vx_objc_pool_push/pop` and
  `retain`s what it keeps (command buffers, encoders, drawables).
- `vx_window.h` defines `_POSIX_C_SOURCE`, which hides `RTLD_DEFAULT` on Darwin: dlsym through
  `vx_objc.foundation_lib` instead.

## MSL emitter (`emitters/gpu/msl.vx`)
- Mirrors `hlsl.vx`; entry function is `vx_main` (`main` is not allowed). Registered as
  `vx_gpu_shader_desc.msl_src/msl_len` (appended to the struct) and `ShaderEntry.msl`; debug dump `<prefix>.metal`.
- Metal binds resources as entry-point arguments, so each push-struct handle becomes an argument at a
  fixed slot shared with `vx_metal.h`: push bytes `buffer(0)`, storage buffers `buffer(1+slot)`
  (`device uchar*`, typed by cast at each load/store), TLAS `buffer(17+slot)`, vertex buffers
  `buffer(24+slot)` (vertex descriptor), textures `texture(slot)`, samplers `sampler(slot)`.
  Slots come from `reflect.collect_push_bindings` (same as HLSL).
- Push struct `_vx_Push` is emitted with explicit `uchar _vx_padN[k]` padding and `packed_floatN`
  vectors so it matches the C23 layout byte for byte; vector push fields are unwrapped with
  `floatN(...)` on access so overloads resolve.
- Textures used with `image_load/store` anywhere in the module become `access::read_write`.
- Inline RT: `_vx_trace_ray_any/closest` helpers over `metal::raytracing::intersector<triangle_data, instancing>`;
  `custom_index` = `user_instance_id` (needs UserID instance descriptors, see below).
- Identifiers that collide with MSL/C++ words (`half`, `ray`, `vertex`, `device`, ...) get a `_` suffix.
- Same limits as HLSL: helpers cannot use push handles; no `buffer_len`, `sample_cube`, `inverse`;
  struct `buffer_load<T>` uses MSL struct layout (float3 is 16 bytes there).

## Metal backend (`vx_metal.h`)
- Buffers: Shared storage on unified memory (and for CpuToGpu/GpuToCpu), Private + staging blits on
  discrete GPUs. `write/read_buffer` and texture uploads first wait for the last committed command buffer.
- Textures are always Private; upload/readback via blit through a staging buffer. `Depth24_Stencil8`
  maps to `Depth32Float_Stencil8` (Apple GPUs lack D24S8).
- Render PSOs depend on attachment formats, which a raster desc does not pin down for swapchains
  (layer is BGRA8). The slot keeps the `MTLRenderPipelineDescriptor` and caches up to 4 PSO variants
  keyed by (color, depth) format of the current pass; the declared variant is built eagerly to surface errors.
- Push constants/bindings are applied lazily at draw/dispatch time (`setVertexBytes`/`setFragmentBytes`/`setBytes`,
  rounded to 16 bytes) by reading handle ids out of the push bytes at the reflected offsets.
- Encoders opened on demand (render/compute/blit/accel); `barrier` = end encoder (Metal tracks hazards
  between encoders). Each AS build gets its own encoder.
- TLAS uses `MTLAccelerationStructureUserIDInstanceDescriptor` (68 bytes, packed 4x3 column-major
  transform, `DisableTriangleCulling` like DXR) and an NSArray of referenced BLASes; binding a TLAS
  calls `useResource` on every BLAS (required for instance ASes). `caps.ray_query` = `supportsRaytracing`;
  `raytracing_pipeline` is false (Metal has no raygen/miss/hit stages).
- Swapchain: `CAMetalLayer` attached to the window's `NSView` (`NativeSurface.window`), frame texture
  id `0x7F000000`, present = small command buffer with `presentDrawable:`.

## Cocoa window
- `setActivationPolicy:Regular` + `finishLaunching` once, NSWindow (not released when closed), events
  pumped with `nextEventMatchingMask:` and forwarded with `sendEvent:` except plain key events (avoid beep).
- Size and mouse coordinates are reported in backing pixels with `scale_factor = 1.0`, matching Win32,
  because apps size swapchains with `win.size()`. Close = window no longer visible (and not minimized);
  Cmd+Q / Cmd+W also close. FlagsChanged + NX_DEVICE* bits give left/right modifier key events.

## Vulkan on macOS (MoltenVK), added the same day
- `vx_vulkan.h` loads `libvulkan.1.dylib` (loader) or `libMoltenVK.dylib` (ICD directly), trying the
  plain name, `$VULKAN_SDK/lib`, `/opt/homebrew/lib`, `/usr/local/lib` (dyld does not search Homebrew).
  Homebrew's `molten-vk` ships only MoltenVK, no loader; loading it directly works.
- Instance: `VK_KHR_surface`, `VK_EXT_metal_surface`, and `VK_KHR_portability_enumeration` +
  `VK_INSTANCE_CREATE_ENUMERATE_PORTABILITY_BIT_KHR` (the loader hides portability drivers otherwise).
- Device: `VK_KHR_portability_subset` is enabled whenever advertised (spec requirement); it stays in
  the no-RT fallback extension list (`base_ext_n`).
- Surface kind 4 (Cocoa): a retained `CAMetalLayer` is attached to the NSView and passed to
  `vkCreateMetalSurfaceEXT`; `vx_vk_destroy_surface` detaches and releases it.
- Verified on M1 + MoltenVK 1.4.2: Vulkan smoke test (raster, bindless textures, compute) passes and the
  triangle example presents. MoltenVK has no `VK_KHR_ray_query`, so `ray_query = false`; `Auto` keeps Metal first.
- Shipping: `pkgs/gpu/vmm.toml` declares MoltenVK as a `[[runtime_libs]]` entry (os = macos, searched in
  `$VULKAN_SDK/lib`, `/opt/homebrew/lib`, `/usr/local/lib`), so `vmm build|run|test` copy it next to the
  executable when the build machine has it (generic vmm feature, `bundle_runtime_libs` in src/vmm.rs).
  `vx_vulkan.h` tries `@executable_path/libMoltenVK.dylib` and `@executable_path/../Frameworks/` first,
  so the bundled copy wins (verified with lsof on the triangle example). Missing MoltenVK is silent
  (only `--verbose`); Metal needs nothing.
