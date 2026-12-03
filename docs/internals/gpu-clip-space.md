# GPU package: clip-space contract (pkgs/gpu)

One projection matrix must work on every `gpu` backend, so clip space is normalized to the
Vulkan/D3D/Metal convention:

- **Depth `[0, 1]`.** Vulkan, D3D11/12, Metal are native.
- **+Y up in NDC, row 0 = top of the render target**, so readback, sampling, `frag_coord`, viewport and
  scissor agree. Vulkan uses a negative-height viewport (`vx_vk_cmd_begin_render_pass`).
- **OpenGL** (`vx_gl_apply_clip_control`, `src/backends/vx_opengl.h`): `glClipControl(GL_UPPER_LEFT,
  GL_ZERO_TO_ONE)` on GL >= 4.5. It stores render targets top row first and keeps front faces as defined in
  clip space (no `glFrontFace` swap). It is per-context state: call it after every new context is current.
  Without it, the GLSL emitter's `#ifndef VX_GL_CLIP_CONTROL` block remaps depth and negates
  `gl_Position.y`, and pipeline bind swaps the winding. (That path is effectively unused: the emitter only
  writes `#version 450`.)
- **OpenGL windows:** frames are drawn into `swap_tex` (an RGBA8 texture) and `vx_gl_present_surface` blits
  it flipped onto the bottom-up default framebuffer (scissor disabled). Swapchain passes can use depth.
- Checked by `check_orientation` in `tests/shader_exec_test.vx` on Vulkan and OpenGL.

Projection helpers: `std.math.mat.perspective_zo`, `perspective_reverse_zo`, `perspective_infinite_zo`,
`perspective_infinite_reverse_zo`, `orthographic_zo` (`[0, 1]`); `perspective` / `orthographic` stay
OpenGL `[-1, 1]` for compatibility. User docs: `pkgs/gpu/src/lib.vx` module doc, `spec/20-module-kinds.md`,
`guides/gpu/06-coordinate-spaces-and-3d-cameras.md`.
