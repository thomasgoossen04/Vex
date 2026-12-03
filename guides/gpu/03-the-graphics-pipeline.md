# The graphics pipeline & shaders

To draw a 3D scene, the GPU runs your geometry through a fixed sequence of stages called the
**graphics pipeline**. Understanding this pipeline is the single most important concept in 3D
graphics — once it clicks, everything else (cameras, textures, shadows, post-processing) makes
immediate sense.

## From 3D points to 2D pixels

Every 3D model — a character, a tree, a mountain — is made of **triangles**. Each triangle has 3
corners called **vertices**. A vertex carries data like its 3D position, color, or texture
coordinates.

When you issue a draw call, the GPU processes triangles in three main steps:

1. **Vertex Shader (`@gpu.vertex`)** — runs once **per vertex**. Its job is to transform each
   vertex's position into screen coordinates and pass any per-vertex attributes (like color or UV)
   down the pipeline.
2. **Rasterizer (hardware)** — groups every 3 vertices into a triangle, figures out which pixels on
   the screen lie inside that triangle, and smoothly **interpolates** (blends) the vertex outputs
   across those pixels. For example, if one corner is red and another is blue, pixels halfway
   between them automatically receive purple!
3. **Fragment Shader (`@gpu.fragment`)** — runs once **per covered pixel** (called a *fragment*).
   Its job is to compute the final `Vec4(r, g, b, a)` color written to the screen.

## Normalized Device Coordinates (NDC)

The vertex shader outputs a special position in **Normalized Device Coordinates (NDC)**:

- `x` goes from `-1.0` (left edge of the screen) to `+1.0` (right edge).
- `y` goes from `-1.0` (bottom edge) to `+1.0` (top edge): +Y is up on every backend.
- `z` is depth, from `0.0` (near) to `1.0` (far).
- `w` is the perspective divisor (use `1.0` for 2D / untransformed positions).

Anything outside `[-1, 1]` is clipped off-screen automatically by the GPU hardware.

## Writing shaders in Vex (`gpu module`)

Instead of maintaining separate GLSL or HLSL files and external build scripts, Vex lets you write
shaders directly in a **`gpu module`**. Every `gpu module` automatically imports `gpu.shader` as
`gpu` and compiles directly to **SPIR-V 1.6** (for Vulkan), **HLSL** (for DirectX 12 and DirectX 11),
**MSL** (for Metal), and **GLSL** (for OpenGL) inside the Vex compiler.

Even better: shaders use the exact same `std.math` types (`Vec2`, `Vec3`, `Vec4`, `Mat3`, `Mat4`)
and can share `pub struct` definitions with your CPU code!

```vex ignore
gpu module triangle_shaders;

import std.math.vec.*;

pub struct VertexIn {
    @gpu.location(0) pub Vec3 pos;
    @gpu.location(1) pub Vec3 color;
}

pub struct VertexOut {
    @gpu.builtin("position") pub Vec4 pos;
    @gpu.location(0) pub Vec3 color;
}

@gpu.vertex
pub VertexOut vs_main(VertexIn v) {
    return VertexOut {
        pos: vec4(v.pos.x, v.pos.y, v.pos.z, 1.0),
        color: v.color,
    };
}

@gpu.fragment
pub Vec4 fs_main(VertexOut inp) {
    return vec4(inp.color.x, inp.color.y, inp.color.z, 1.0);
}
```

Notice the two attributes on struct fields:

- **`@gpu.location(N)`** connects vertex buffer attributes into the vertex shader, and connects
  vertex shader outputs to fragment shader inputs. Matching locations (`0` -> `0`) are automatically
  interpolated by the rasterizer.
- **`@gpu.builtin("position")`** tells the GPU that `pos` is the clip-space vertex position.

## What is allowed inside a `gpu module`?

GPUs do not have heap allocators, OS threads, or recursion. The compiler enforces a GPU-safe subset
on `gpu module` files automatically (reporting `E0952` if you accidentally use `Arena`, `@c_import`,
`spawn`, or recursion), and prevents you from accidentally calling a shader function directly on the
CPU (`E0954`).

Meanwhile, any `pub struct` declared in a `gpu module` is compiled for **both** CPU and GPU, so your
vertex and uniform types are always guaranteed to stay in sync.

Next: [Hello triangle](guide:gpu/hello-triangle).
