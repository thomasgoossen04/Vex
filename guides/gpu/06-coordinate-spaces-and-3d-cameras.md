# Coordinate spaces & 3D cameras

So far we have placed vertices directly in 2D screen coordinates (`-1` to `+1`). Real 3D games need
objects positioned in a 3D world, viewed through a movable camera with perspective (distant objects
look smaller than nearby ones).

## The three transformation matrices (MVP)

In 3D graphics, a vertex travels through four coordinate spaces using three `4x4` matrices from
`std.math.mat`:

1. **Model matrix (`M`)** — moves, rotates, and scales a mesh from its own local origin into the
   **World Space** (e.g. placing a tree at `(10, 0, -5)`).
2. **View matrix (`V`)** — positions and aims the **Camera** using `mat.look_at(eye, target, up)`.
   Mathematically, moving the camera forward is the same as moving the entire world backward.
3. **Projection matrix (`P`)** — squashes the 3D camera frustum (pyramid of vision) into the GPU's
   clip box using `mat.perspective_zo(fov_y, aspect, near, far)`. Objects closer to the
   camera appear larger; objects farther away shrink toward the horizon.

`gpu` uses the same clip space on every backend: `x` and `y` in `[-1, 1]` with +Y up (`y = +1` is
the top of the render target), and depth in **`[0, 1]`** (near plane = 0, far plane = 1), like
Vulkan, Direct3D and Metal; the OpenGL backend is normalized to match. That is why the camera uses
the `_zo` ("zero to one") projections from `std.math.mat`. The plain `mat.perspective` and
`mat.orthographic` produce OpenGL-style `[-1, 1]` depth and would clip geometry near the camera.

Because matrix multiplication is associative, we multiply them once on the CPU into a single
**`mvp = P * V * M`** matrix and send that 64-byte `Mat4` to the vertex shader:

```vex
module main;

import std.math;
import std.math.vec.vec3;
import std.math.mat;
import std.math.mat.Mat4;

int main() {
    Mat4 trans = mat.translate(vec3(0.0, 0.0, -3.0));
    Mat4 rot = mat.rotate(vec3(0.0, 1.0, 0.0), 0.5);
    Mat4 model = trans.mul(&rot);
    Mat4 view = mat.look_at(
        vec3(0.0, 1.5, 3.0), // camera position (eye)
        vec3(0.0, 0.0, 0.0), // point we are looking at
        vec3(0.0, 1.0, 0.0), // world "up" direction
    );
    f32 aspect = 1280.0 / 720.0;
    Mat4 proj = mat.perspective_zo(math.deg_to_rad(60.0), aspect, 0.1, 100.0);

    Mat4 pv = proj.mul(&view);
    Mat4 mvp = pv.mul(&model);
    _ = mvp;
    return 0;
}
```

Inside your `@gpu.vertex` shader, transforming a 3D point is one line:

```vex ignore
Vec4 clip_pos = u.mvp.mul_vec4(vec4(v.pos.x, v.pos.y, v.pos.z, 1.0));
```

## Index buffers (`draw_indexed`)

A cube has 6 faces = 12 triangles = 36 triangle corners, but only **8 unique corners** (or 24 when
each face has its own normal/UV). Duplicating vertices wastes memory and vertex-shader work.

An **index buffer** (`Buffer<u32>` or `Buffer<u16>`) stores a list of vertex indices so triangles
can share vertices:

```vex
module main;

import std.core.*;
import gpu;
import gpu.backend.*;

int main() {
    mut gpu.Device dev = gpu.open_with(BackendKind.Null).expect("device");
    defer dev.destroy();

    // Two triangles sharing vertices 0 and 2 to form a quad:
    u32[6] indices = [0, 1, 2, 0, 2, 3];
    mut gpu.Buffer<u32> ibuf = dev.create_buffer_from<u32>(
        indices,
        USAGE_INDEX,
        MemoryLocation.CpuToGpu
    ).expect("index buffer");
    defer ibuf.destroy();

    mut gpu.CommandList cmd = dev.begin_commands();
    cmd.bind_index_buffer(ibuf.handle());
    cmd.draw_indexed(6, 1, 0, 0, 0);
    dev.submit_and_wait(&mut cmd).expect("submit");
    return 0;
}
```

## Depth testing (the Z-buffer)

Without a **depth buffer**, whichever triangle you draw *last* overwrites whatever was drawn before
it — even if it is actually behind a wall!

A depth texture (`TextureFormat.Depth32_Float`) stores the distance of the closest pixel drawn so
far. Enable depth testing in your `RasterPipelineDesc` and attach the depth texture to your render
pass:

```vex
module main;

import std.core.*;
import std.math.vec.vec4;
import gpu;
import gpu.backend.*;

int main() {
    mut gpu.Device dev = gpu.open_with(BackendKind.Null).expect("device");
    defer dev.destroy();

    mut gpu.Texture color_tex = dev.create_texture(TextureDesc {
        width: 800,
        height: 600,
        format: TextureFormat.RGBA8_UNorm,
        usage: TEX_COLOR_ATTACHMENT,
    }).expect("color target");
    defer color_tex.destroy();

    mut gpu.Texture depth_tex = dev.create_texture(TextureDesc {
        width: 800,
        height: 600,
        format: TextureFormat.Depth32_Float,
        usage: TEX_DEPTH_ATTACHMENT,
    }).expect("depth target");
    defer depth_tex.destroy();

    // The pipeline must opt into depth testing and name the depth format:
    //     depth: depth_state,
    //     depth_format: some(TextureFormat.Depth32_Float),
    DepthState depth_state = DepthState {
        test_enabled: true,
        write_enabled: true,
        compare: CompareOp.Less,
    };
    _ = depth_state;

    mut gpu.CommandList cmd = dev.begin_commands();
    cmd.begin_render_pass(RenderPassDesc {
        color_attachments: [ColorAttachment { texture: color_tex.handle(), clear_color: vec4(0.1, 0.1, 0.15, 1.0) }],
        depth_attachment: some(DepthAttachment { texture: depth_tex.handle(), clear_depth: 1.0 }),
    });
    cmd.end_render_pass();
    dev.submit_and_wait(&mut cmd).expect("submit");
    return 0;
}
```

Notice `clear_depth: 1.0` (the farthest possible depth in NDC) and `CompareOp.Less` (a new pixel
replaces the old one only if it is *closer* than the stored depth).

### Reversed-Z and an infinite far plane

With a standard projection, most of the depth buffer's precision is spent right in front of the
near plane, so distant surfaces start to flicker against each other (z-fighting). Modern renderers
flip the depth range: **reversed-Z** maps the near plane to `1` and the far plane to `0`. Combined
with a `Depth32_Float` buffer, whose floats are densest near `0`, precision becomes almost uniform
over distance, so the far plane can even be pushed to infinity:

```vex
module main;

import std.math;
import std.math.mat;
import std.math.mat.Mat4;
import gpu.backend.*;

int main() {
    f32 aspect = 1280.0 / 720.0;
    // near plane -> depth 1, infinitely far -> depth 0; no far plane to tune.
    Mat4 proj = mat.perspective_infinite_reverse_zo(math.deg_to_rad(60.0), aspect, 0.1);
    _ = proj;

    DepthState depth_state = DepthState {
        test_enabled: true,
        write_enabled: true,
        compare: CompareOp.Greater, // closer now means *larger* depth
    };
    _ = depth_state;
    return 0;
}
```

Clear the depth attachment with `clear_depth: 0.0` (now the farthest value) and use
`CompareOp.Greater` (or `GreaterOrEqual`). `mat.perspective_reverse_zo` is the same with a finite
far plane. On OpenGL 3.3, which lacks `glClipControl`, reversed-Z renders correctly but without the
precision gain; every other backend (and OpenGL 4.5) gets the full benefit.

Next: [Textures, UV coordinates & bindless resources](guide:gpu/textures-and-samplers).
