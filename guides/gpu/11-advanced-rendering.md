# Render targets, MSAA, stencil & indirect draws

A render pass does not have to draw to the window. This lesson covers the techniques most renderers
are built from: drawing into textures, smoothing edges, masking pixels, and letting the GPU decide
what to draw.

## Rendering to a texture

Shadow maps, mirrors, and post-processing all work the same way: render into an offscreen
**render target**, then sample it in a later pass. Give the texture both usages, and transition it
between the two roles:

```vex
module main;

import std.core.*;
import std.math.vec.vec4;
import gpu;
import gpu.backend.*;

int main() {
    mut gpu.Device dev = gpu.open_with(BackendKind.Null).expect("device");
    defer dev.destroy();

    mut gpu.Texture scene = dev.create_texture(TextureDesc {
        width: 640,
        height: 360,
        format: TextureFormat.RGBA16_Float, // HDR: colors may exceed 1.0
        usage: TEX_COLOR_ATTACHMENT | TEX_SAMPLED,
    }).expect("scene target");
    defer scene.destroy();

    mut gpu.CommandList cmd = dev.begin_commands();
    cmd.begin_render_pass(RenderPassDesc {
        color_attachments: [ColorAttachment { texture: scene.handle(), clear_color: vec4(0.0, 0.0, 0.0, 1.0) }],
    });
    // ...draw the scene...
    cmd.end_render_pass();
    cmd.texture_barrier(scene.handle(), ResourceState.ColorAttachment, ResourceState.ShaderRead);
    // ...a second pass samples `scene.handle()` and draws to the window...
    _ = dev.submit_and_wait(&mut cmd).expect("submit");
    return 0;
}
```

A pipeline's `color_formats` (and `depth_format`) must match the attachments it draws into, so a
pipeline for this pass lists `TextureFormat.RGBA16_Float`.

Every backend stores render targets with the top row first, so reading one back, sampling it,
`frag_coord`, viewports and scissor rectangles all count from the top left.

## Choosing a GPU

`gpu.enumerate_adapters(&mut arena, BackendKind.Vulkan)` lists the graphics cards with their names,
kinds and video memory. Pass an adapter's `index` as `DeviceDesc.adapter_index` to open it, for a
"graphics card" setting in your options menu. Without it, `DeviceDesc.power` picks one.

## Multisample anti-aliasing (MSAA)

Triangle edges look jagged because each pixel is either inside a triangle or not. With **MSAA** each
pixel stores several samples, and averaging them (the **resolve**) smooths the edges. You need three
things to agree:

1. Attachments created with `TextureDesc.sample_count` (2, 4 or 8, up to
   `capabilities().max_sample_count`).
2. A pipeline with the same `RasterPipelineDesc.sample_count`.
3. A single-sample `resolve_target` on the color attachment, which receives the result when the pass
   ends.

Multisampled textures can only be rendered to; sample the resolve target instead.

```vex
module main;

import std.core.*;
import gpu;
import gpu.backend.*;

int main() {
    mut gpu.Device dev = gpu.open_with(BackendKind.Null).expect("device");
    defer dev.destroy();

    mut u32 samples = 4;
    if (dev.capabilities().max_sample_count < samples) samples = 1;

    mut gpu.Texture result = dev.create_texture(TextureDesc {
        width: 640, height: 360, format: TextureFormat.RGBA8_UNorm,
        usage: TEX_COLOR_ATTACHMENT | TEX_SAMPLED,
    }).expect("resolve target");
    defer result.destroy();

    mut gpu.Texture msaa = dev.create_texture(TextureDesc {
        width: 640, height: 360, format: TextureFormat.RGBA8_UNorm,
        usage: TEX_COLOR_ATTACHMENT, sample_count: samples,
    }).expect("msaa target");
    defer msaa.destroy();

    mut ColorAttachment color = ColorAttachment { texture: msaa.handle() };
    if (samples > 1) {
        color.resolve_target = result.handle();
        color.store = StoreOp.DontCare; // only the resolved image is kept
    } else {
        color.texture = result.handle();
    }

    mut gpu.CommandList cmd = dev.begin_commands();
    cmd.begin_render_pass(RenderPassDesc { color_attachments: [color] });
    cmd.end_render_pass();
    _ = dev.submit_and_wait(&mut cmd).expect("submit");
    return 0;
}
```

## Stencil testing

A **stencil buffer** holds a small integer per pixel, next to depth. One draw writes a value, later
draws only pass where the value matches: that is how selection outlines, portals and UI clipping
masks work. Use a depth format with stencil (`Depth24_Stencil8` or `Depth32_Float_Stencil8`; not
every GPU has both, so fall back if creating the texture fails), describe the test in the pipeline's
`stencil` field, and set the reference value while recording:

```vex
module main;

import gpu.backend.*;

int main() {
    // First pipeline: mark every pixel the shape covers with the reference value.
    StencilFace mark = StencilFace { pass: StencilOp.Replace, compare: CompareOp.Always };
    // Second pipeline: draw only where the stored value equals the reference.
    StencilFace masked = StencilFace { compare: CompareOp.Equal };

    StencilState write_mask = StencilState { enabled: true, front: mark, back: mark };
    StencilState test_mask = StencilState { enabled: true, front: masked, back: masked };
    _ = write_mask;
    _ = test_mask;
    return 0;
}
```

Set `compare` explicitly, because its zero value is `CompareOp.Less`. Between the two draws, call
`cmd.set_stencil_reference(1)`. `DepthAttachment` controls clearing and keeping the stencil values
with `stencil_load`, `stencil_store` and `clear_stencil`.

## Indirect draws

With thousands of objects, issuing one draw call each from the CPU becomes the bottleneck.
**Indirect draws** read their arguments from a buffer, so a compute shader can cull invisible objects
and write only the draws that remain:

```vex
module main;

import std.core.*;
import gpu;
import gpu.backend.*;

int main() {
    mut gpu.Device dev = gpu.open_with(BackendKind.Null).expect("device");
    defer dev.destroy();

    DrawIndirectArgs[2] draws = [
        DrawIndirectArgs { vertex_count: 3, instance_count: 1 },
        DrawIndirectArgs { vertex_count: 6, instance_count: 10, first_vertex: 3 },
    ];
    mut gpu.Buffer<DrawIndirectArgs> args = dev.create_buffer_from<DrawIndirectArgs>(
        draws, USAGE_INDIRECT, MemoryLocation.CpuToGpu
    ).expect("args");
    defer args.destroy();

    mut gpu.CommandList cmd = dev.begin_commands();
    if (dev.capabilities().multi_draw_indirect) {
        cmd.draw_indirect(args.handle(), 0, 2, 0); // 2 draws; stride 0 = tightly packed
    }
    _ = dev.submit_and_wait(&mut cmd).expect("submit");
    return 0;
}
```

(In a real frame this sits inside a render pass with a pipeline bound.) `draw_indexed_indirect` reads
`DrawIndexedIndirectArgs`. When `capabilities().indirect_count` is true, `draw_indirect_count` and
`draw_indexed_indirect_count` also read the *number* of draws from a buffer, capped at the maximum you
pass.

Next: [Frames in flight & tooling](guide:gpu/frames-in-flight-and-tooling).
