# Uniforms, push constants & animation

In the previous lesson, our triangle was completely static. To move objects, change colors, or pass
the current time to a shader, we need **uniforms** — small read-only parameters that stay constant
for every vertex and pixel of a single draw call.

## Push constants (`@gpu.push`)

In traditional graphics APIs, passing per-draw data requires allocating uniform buffers, descriptor
pools, and descriptor sets. Vex uses a **push-constant-first** model: mark a `pub struct` in your
`gpu module` with `@gpu.push`, take a read-only pointer to it in your shader, and push it directly
with `cmd.push_constants(&uniforms)`.

```vex ignore
gpu module anim_shaders;

import std.math;
import std.math.vec.*;

@gpu.push
@auto_pad
pub struct FrameUniforms {
    pub Vec4 tint;
    pub f32 time;
}

pub struct Vertex {
    @gpu.location(0) pub Vec3 pos;
    @gpu.location(1) pub Vec3 color;
}

pub struct Varyings {
    @gpu.builtin("position") pub Vec4 pos;
    @gpu.location(0) pub Vec3 color;
}

@gpu.vertex
pub Varyings vs_main(Vertex v, FrameUniforms* u) {
    f32 bob = 0.2 * math.sin(u.time * 2.0);
    return Varyings {
        pos: vec4(v.pos.x, v.pos.y + bob, v.pos.z, 1.0),
        color: v.color,
    };
}

@gpu.fragment
pub Vec4 fs_main(Varyings inp, FrameUniforms* u) {
    return vec4(
        inp.color.x * u.tint.x,
        inp.color.y * u.tint.y,
        inp.color.z * u.tint.z,
        u.tint.w,
    );
}
```

On the CPU side, `cmd.push_constants(&u)` is generic — it inspects `@sizeof(FrameUniforms)`
automatically so you never pass raw byte sizes or casts:

```vex
module main;

import std.core.*;
import std.math.vec.Vec4;
import std.math.vec.vec4;
import std.time;
import gpu;
import gpu.backend.*;

@auto_pad
struct FrameUniforms {
    Vec4 tint;
    f32 time;
}

int main() {
    mut gpu.Device dev = gpu.open_with(BackendKind.Null).expect("device");
    defer dev.destroy();

    time.Instant start = time.now();
    f32 elapsed = start.elapsed().as_secs_f64() as f32;

    FrameUniforms u = FrameUniforms {
        tint: vec4(1.0, 0.9, 0.8, 1.0),
        time: elapsed,
    };

    mut gpu.CommandList cmd = dev.begin_commands();
    cmd.push_constants(&u);
    // Or push by value for tiny structs:
    cmd.push_data(u);
    dev.submit_and_wait(&mut cmd).expect("submit");
    return 0;
}
```

## Alignment rules (and how Vex protects you)

One of the most notorious bugs in 3D graphics is **struct alignment mismatch**: C packs `Vec3` on a
4-byte boundary (12 bytes), whereas GPU `std140` / `std430` rules require `Vec3`, `Vec4`, and `Mat4`
to start on a **16-byte** boundary. If they disagree, the GPU silently reads garbage!

Vex's `gpu` emitter checks every `@gpu.push` struct at **compile time**:

- **Automatic padding with `@auto_pad`**: attach `@auto_pad` to any struct and Vex automatically
  emits C23 `alignas(8)` / `alignas(16)` on `Vec2`/`Vec3`/`Vec4`/`Mat3`/`Mat4` fields and rounds the
  struct's size up to a 16-byte boundary — so you never need manual `_pad0`/`_pad1`/`_pad2` fields!
- Without `@auto_pad`, if a `Vec3` is followed by another `Vec3` or `Vec4` without a 4-byte scalar
  in between, compilation fails immediately with an error showing the exact C23 vs GPU byte offsets.
- Keep `@gpu.push` structs at **128 bytes or less** for guaranteed cross-GPU portability (Vulkan's
  minimum guaranteed push-constant budget is 128 bytes). For larger scene data, store it in a
  `Buffer<T>` and put its 4-byte `BufferHandle` inside your `@gpu.push` struct!

Next: [Coordinate spaces & 3D cameras](guide:gpu/coordinate-spaces-and-3d-cameras).
