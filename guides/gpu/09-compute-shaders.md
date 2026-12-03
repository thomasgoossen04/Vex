# Compute shaders

GPUs are not just for drawing triangles. A **compute shader** (`@gpu.compute`) lets you run
general-purpose parallel code across thousands of GPU threads — ideal for particle simulations,
procedural terrain, physics, skeletal skinning, image post-processing, or frustum culling.

## Workgroups and thread IDs

When you dispatch a compute shader, you organize threads into a 3D grid of **workgroups**:

- The shader declares its **local workgroup size** via `@gpu.compute(local_x: 64, local_y: 1, local_z: 1)`.
  A workgroup of 64 threads is a great default (matching modern AMD/NVIDIA wave/warp sizes).
- On the CPU, `cmd.dispatch(group_x, group_y, group_z)` launches `group_x * group_y * group_z`
  workgroups.
- To process `N` items with `local_x = 64`, dispatch `(N + 63) / 64` groups and guard with
  `if (idx < u.count)` inside the shader!
- Inside the shader, `gpu.global_id(0)` returns the unique global thread index along X (`0`, `1`,
  `2`, ...).

## Writing a compute shader in Vex

Pass `BufferHandle` fields inside a `@gpu.push` struct and read/write elements with
`gpu.buffer_load<T>` and `gpu.buffer_store<T>`:

```vex ignore
gpu module particles;

@gpu.push
pub struct SimParams {
    pub gpu.BufferHandle input_buf;
    pub gpu.BufferHandle output_buf;
    pub u32 count;
    pub f32 scale;
}

@gpu.compute(local_x: 64, local_y: 1, local_z: 1)
pub void cs_scale(SimParams* u) {
    u32 idx = gpu.global_id(0);
    if (idx < u.count) {
        f32 v = gpu.buffer_load<f32>(u.input_buf, idx as usize);
        gpu.buffer_store<f32>(u.output_buf, idx as usize, v * u.scale);
    }
}
```

## Sharing results between invocations

Thousands of invocations run at once, so adding to a counter with `buffer_load` and `buffer_store`
loses updates. The atomic intrinsics read, change and write one `u32` element in a single step and
return the old value: `gpu.atomic_add_u32` (also `_i32`), `atomic_min_u32`, `atomic_max_u32`,
`atomic_exch_u32` and `atomic_cas_u32`. A typical use is collecting the visible objects of a culling
pass into a compact list:

```vex ignore
if (is_visible) {
    u32 slot = gpu.atomic_add_u32(u.count, 0, 1); // reserve one entry
    gpu.buffer_store<u32>(u.visible, slot as usize, idx);
}
```

`gpu.buffer_len<T>(buf)` gives the number of elements of a buffer. The element type `T` of the buffer
intrinsics can be any struct made of 32-bit fields; its layout in the shader is the same as on the
CPU, so you can write a `Buffer<Particle>` from your game code and load `Particle` values in the
shader.

Compute shaders can also write textures. Create one with `TEX_STORAGE` usage and use
`gpu.image_load(tex, x, y)` and `gpu.image_store(tex, x, y, color)`.

## Dispatching and barriers

GPUs execute commands asynchronously and overlap work whenever possible. When a compute shader
writes to a buffer that a later compute shader or vertex shader will read, insert a **`cmd.barrier`**
so the GPU finishes writing before the next stage reads:

- `Barrier.ComputeToCompute` — between two dependent compute dispatches.
- `Barrier.ComputeToRaster` — after a compute shader updates a vertex/instance buffer, before drawing.
- `Barrier.TransferToShader` — after copying data into a buffer, before shaders read it.

```vex
module main;

import std.core.*;
import gpu;
import gpu.backend.*;

int main() {
    mut gpu.Device dev = gpu.open_with(BackendKind.Null).expect("device");
    defer dev.destroy();

    f32[4] data = [1.0, 2.0, 3.0, 4.0];
    mut gpu.Buffer<f32> src = dev.create_buffer_from<f32>(data, USAGE_STORAGE | USAGE_TRANSFER_SRC, MemoryLocation.CpuToGpu).expect("src");
    defer src.destroy();
    mut gpu.Buffer<f32> dst = dev.create_buffer<f32>(4, USAGE_STORAGE | USAGE_TRANSFER_DST, MemoryLocation.GpuToCpu).expect("dst");
    defer dst.destroy();

    mut gpu.CommandList cmd = dev.begin_commands();
    cmd.copy_buffer(src.handle(), 0, dst.handle(), 0, 4 * @sizeof(f32));
    cmd.barrier(Barrier.TransferToShader); // before any shader reads `dst`
    _ = dev.submit_and_wait(&mut cmd).expect("submit");

    mut f32[4] out;
    dst.read_into(&mut out).expect("readback");
    assert_eq(out[3], 4.0 as f32);
    return 0;
}
```

### Per-resource barriers

`cmd.barrier` is coarse: it makes *all* work of one kind wait for all of another. When you know which
resource changes role, say exactly that with its state before and after:

```vex ignore
// A compute pass wrote `visible`; the vertex stage reads it next.
cmd.buffer_barrier(visible.handle(), ResourceState.ShaderWrite, ResourceState.ShaderRead);
// A render pass drew into `scene`; a post-processing pass samples it.
cmd.texture_barrier(scene.handle(), ResourceState.ColorAttachment, ResourceState.ShaderRead);
```

To transition several resources at once, or only some mips, layers or bytes, pass slices of
`TextureBarrier` and `BufferBarrier` to `cmd.barriers(textures, buffers)`.

## Indirect dispatch

Sometimes only the GPU knows how much work comes next, for example after one compute pass has
filtered a list. `cmd.dispatch_indirect` reads the workgroup counts (`DispatchIndirectArgs`) from a
buffer, which an earlier shader can write without a round trip to the CPU:

```vex
module main;

import std.core.*;
import gpu;
import gpu.backend.*;

int main() {
    mut gpu.Device dev = gpu.open_with(BackendKind.Null).expect("device");
    defer dev.destroy();

    DispatchIndirectArgs[1] groups = [DispatchIndirectArgs { x: 4, y: 1, z: 1 }];
    mut gpu.Buffer<DispatchIndirectArgs> args = dev.create_buffer_from<DispatchIndirectArgs>(
        groups, USAGE_INDIRECT | USAGE_STORAGE, MemoryLocation.CpuToGpu
    ).expect("args");
    defer args.destroy();

    mut gpu.CommandList cmd = dev.begin_commands();
    // ...a culling pass would write `args` here...
    cmd.buffer_barrier(args.handle(), ResourceState.ShaderWrite, ResourceState.IndirectArgument);
    cmd.dispatch_indirect(args.handle(), 0);
    _ = dev.submit_and_wait(&mut cmd).expect("submit");
    return 0;
}
```

> **Note:** Check `dev.capabilities().compute` if you want to support very old OpenGL 3.3 drivers
> that lack compute shaders. On DirectX 12, DirectX 11, Metal, Vulkan 1.3, and OpenGL 4.3+, `compute` is
> always `true`.

Next: [Hardware raytracing](guide:gpu/hardware-raytracing).
