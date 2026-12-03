# Hello triangle

Drawing your first triangle is the "Hello, World!" of 3D graphics. It ties together everything we
have learned so far:

1. Upload 3 vertices into a GPU **`Buffer<Vertex>`**.
2. Create a **`Pipeline`** combining your vertex and fragment shaders.
3. Record a **`CommandList`** that begins a render pass, binds the pipeline and vertex buffer, and
   calls `cmd.draw(3, 1, 0, 0)`.
4. Submit the command list to the GPU with `dev.submit_and_wait(&mut cmd)`.

## Step 1: The shader module (`src/shaders.vx`)

Create `src/shaders.vx` with a vertex struct, a varying struct, and our vertex + fragment entry
points:

```vex ignore
gpu module shaders;

import std.math.vec.*;

pub struct Vertex {
    @gpu.location(0) pub Vec3 pos;
    @gpu.location(1) pub Vec3 color;
}

pub struct Varyings {
    @gpu.builtin("position") pub Vec4 pos;
    @gpu.location(0) pub Vec3 color;
}

@gpu.vertex
pub Varyings vs_main(Vertex v) {
    return Varyings {
        pos: vec4(v.pos.x, v.pos.y, v.pos.z, 1.0),
        color: v.color,
    };
}

@gpu.fragment
pub Vec4 fs_main(Varyings inp) {
    return vec4(inp.color.x, inp.color.y, inp.color.z, 1.0);
}
```

## Step 2: Uploading vertices to the GPU

The GPU cannot read directly from your CPU stack variables. Instead, you allocate a typed
`gpu.Buffer<T>` in GPU memory. `dev.create_buffer_from<T>` allocates the buffer and uploads your
slice in one line:

```vex
module main;

import std.core.*;
import std.math.vec.Vec3;
import std.math.vec.vec3;
import gpu;
import gpu.backend.*;

struct Vertex {
    Vec3 pos;
    Vec3 color;
}

int main() {
    mut gpu.Device dev = gpu.open_with(BackendKind.Null).expect("device");
    defer dev.destroy();

    Vertex[3] verts = [
        Vertex { pos: vec3( 0.0,  0.5, 0.0), color: vec3(1.0, 0.0, 0.0) }, // top (red)
        Vertex { pos: vec3(-0.5, -0.5, 0.0), color: vec3(0.0, 1.0, 0.0) }, // bottom-left (green)
        Vertex { pos: vec3( 0.5, -0.5, 0.0), color: vec3(0.0, 0.0, 1.0) }, // bottom-right (blue)
    ];

    mut gpu.Buffer<Vertex> vbuf = dev.create_buffer_from<Vertex>(
        verts,
        USAGE_VERTEX,
        MemoryLocation.CpuToGpu
    ).expect("vertex buffer");
    defer vbuf.destroy();

    assert_eq(vbuf.len, 3 as usize);
    return 0;
}
```

### Memory locations

When creating a buffer, `MemoryLocation` tells the driver where to place it:

- `MemoryLocation.GpuOnly` — fastest VRAM for static meshes and render targets.
- `MemoryLocation.CpuToGpu` — host-visible memory for data uploaded from the CPU.
- `MemoryLocation.GpuToCpu` — host-visible memory for reading GPU results back to the CPU.

## Step 3: Creating the pipeline and recording a render pass

A **`RasterPipeline`** bundles your vertex shader, fragment shader, blending, depth state, and
target texture formats into a compiled GPU state object. You create pipelines once at startup and
reuse them every frame:

```vex ignore
mut gpu.Pipeline pipe = dev.create_raster_pipeline(RasterPipelineDesc {
    vertex: gpu.shader("shaders", "vs_main"),
    fragment: gpu.shader("shaders", "fs_main"),
    color_formats: [TextureFormat.RGBA8_UNorm], // the format of `target`
}).expect("pipeline");
defer pipe.destroy();
```

When the pipeline draws to a window, use `color_formats: [surface.format()]`: swapchains are
`BGRA8_UNorm` on most Vulkan drivers and `RGBA8_UNorm` on OpenGL.

Notice what you did **not** have to write: no vertex-input layout tables (`VkVertexInputAttributeDescription`)
and no descriptor set layouts. The Vex `gpu` emitter reflects your `Vertex` struct's `@gpu.location`
fields and stride automatically!

Now record and submit the draw call into a `CommandList`:

```vex ignore
mut gpu.CommandList cmd = dev.begin_commands();
cmd.begin_render_pass(RenderPassDesc {
    color_attachments: [
        ColorAttachment {
            texture: target.handle(),
            load: LoadOp.Clear,
            clear_color: vec4(0.05, 0.05, 0.08, 1.0),
        }
    ],
});
cmd.bind_raster_pipeline(&pipe);
cmd.bind_vertex_buffer(vbuf.handle());
cmd.draw(3, 1, 0, 0); // 3 vertices, 1 instance, starting at vertex 0
cmd.end_render_pass();

_ = dev.submit_and_wait(&mut cmd).expect("submit");
```

Submitting returns a `gpu.Fence` that marks this work on the GPU's timeline. `submit_and_wait` has
already waited for it, so we discard it with `_ =`; real frame loops use it to run
[several frames in flight](guide:gpu/frames-in-flight-and-tooling).

Let's unpack `begin_render_pass`:

- **`color_attachments`** lists the texture(s) the fragment shader writes to (either an offscreen
  `Texture` or `frame.texture` from a `Surface`).
- **`load: LoadOp.Clear`** wipes the texture to `clear_color` before drawing (the default when
  omitted). Use `LoadOp.Load` to draw on top of existing pixels.

You can see complete runnable projects in `examples/triangle/` (an interactive window with live
backend hot-switching across DirectX 12, DirectX 11, Metal, Vulkan, and OpenGL) and `examples/gpu/`, and
run either with `vmm run`.

Next: [Uniforms, push constants & animation](guide:gpu/uniforms-and-push-constants).
