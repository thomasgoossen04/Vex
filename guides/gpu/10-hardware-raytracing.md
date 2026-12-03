# Hardware raytracing

Rasterization (drawing triangles into a depth buffer) is blazing fast for primary visibility, but
effects like crisp shadows, mirror reflections, and global illumination are much easier and more
accurate with **raytracing** — shooting a geometric `Ray` from a surface point and asking the GPU:
*"what triangle does this ray hit first?"*

Modern GPUs include dedicated raytracing hardware (RT cores) that accelerates ray-triangle tests
using a two-level spatial tree called an **Acceleration Structure**:

1. **BLAS (Bottom-Level Acceleration Structure)** — wraps one mesh's vertex & index buffers. Build
   it once when loading a 3D model.
2. **TLAS (Top-Level Acceleration Structure)** — holds a list of scene **instances** (`RtInstance`),
   each referencing a `BlasHandle` plus a `Mat3x4` world transform. Rebuild or update it each frame
   as objects move.

## Checking hardware support

Not every GPU or backend supports hardware raytracing. Always query `dev.capabilities()` so your
engine can gracefully fall back to raster shadows on older hardware:

- **DirectX 12** (`BackendKind.DirectX12`, Windows) — supports inline hardware ray queries
  (`caps.ray_query`) via **DXR 1.1** and Shader Model 6.5 `RayQuery` (compiled dynamically via
  `dxcompiler.dll` / `dxil.dll`).
- **Vulkan 1.3** (`BackendKind.Vulkan`, Windows & Linux) — supports both inline ray queries
  (`caps.ray_query`, `VK_KHR_ray_query`) and full raytracing pipelines (`caps.raytracing_pipeline`,
  `VK_KHR_ray_tracing_pipeline`). On macOS, Vulkan runs through MoltenVK, which has no raytracing
  extensions, so it reports both as `false` there; use Metal for raytracing on a Mac.
- **Metal** (`BackendKind.Metal`, macOS) — supports inline ray queries (`caps.ray_query`) on GPUs
  where `MTLDevice.supportsRaytracing` is true (Apple silicon, recent AMD), lowered to MSL
  `metal::raytracing::intersector`. Metal has no raygen/miss/hit pipeline stages, so
  `raytracing_pipeline` is `false`.
- **DirectX 11** and **OpenGL** report `ray_query = false` and `raytracing_pipeline = false`.

```vex
module main;

import std.core.*;
import gpu;
import gpu.backend.*;

int main() {
    mut gpu.Device dev = gpu.open_with(BackendKind.Null).expect("device");
    defer dev.destroy();

    Capabilities caps = dev.capabilities();
    if (caps.ray_query) {
        // Inline raytracing in fragment or compute shaders is available!
    }
    if (caps.raytracing_pipeline) {
        // Full recursive raytracing pipelines (ray_gen / miss / closest_hit) are available!
    }
    return 0;
}
```

## Building a BLAS and TLAS

```vex
module main;

import std.core.*;
import gpu;
import gpu.shader.BlasHandle;
import gpu.shader.TlasHandle;
import gpu.backend.*;

int main() {
    mut gpu.Device dev = gpu.open_with(BackendKind.Null).expect("device");
    defer dev.destroy();

    // 1. Create BLAS from a mesh's vertex/index buffers
    BlasHandle blas = dev.create_blas(BlasDesc {
        vertex_stride: 12, // 3 x f32 position
        vertex_count: 3,
        opaque: true,
    }).expect("blas");
    defer dev.destroy_blas(blas);

    // 2. Create TLAS for up to 64 scene instances
    TlasHandle tlas = dev.create_tlas(TlasDesc { max_instances: 64 }).expect("tlas");
    defer dev.destroy_tlas(tlas);

    // 3. Build on the GPU
    mut gpu.CommandList cmd = dev.begin_commands();
    cmd.build_blas(blas);
    cmd.barrier(Barrier.AccelBuildToTrace);
    cmd.build_tlas(tlas, [
        RtInstance {
            transform: mat3x4_identity(),
            custom_index: 0,
            mask: 0xFF,
            sbt_offset: 0,
            blas: blas,
        },
    ]);
    cmd.barrier(Barrier.AccelBuildToTrace);
    dev.submit_and_wait(&mut cmd).expect("submit");
    return 0;
}
```

## Inline ray queries (`RayQuery`)

The easiest way to add raytraced shadows, reflections, or full ray-cast rendering to any raster or
compute pass is **inline ray queries** right inside your `@gpu.fragment` or `@gpu.compute` shader —
no separate raytracing pipeline or SBT needed! Just put your `TlasHandle` inside your `@gpu.push`
struct and import `std.math.geom.Ray`:

- **`gpu.trace_ray_any(tlas, ray, t_min, t_max) -> bool`** — fast boolean occlusion check (stops at
  the first hit; ideal for shadows!).
- **`gpu.trace_ray_closest(tlas, ray, t_min, t_max) -> gpu.RayHit`** — returns a `RayHit` with
  `hit`, `t`, `instance_id`, `custom_index`, `primitive_id`, `barycentrics`, and `front_face`
  (ideal for primary rays, reflections, and picking!).

```vex ignore
// Inside a @gpu.fragment or @gpu.compute shader with `u.tlas: gpu.TlasHandle`:
Ray primary = Ray { origin: cam_pos, dir: ray_dir };
gpu.RayHit hit = gpu.trace_ray_closest(u.tlas, primary, 0.001, 100.0);
if (hit.hit) {
    Vec3 hit_pos = cam_pos.add(ray_dir.scale(hit.t));
    Ray shadow_ray = Ray { origin: hit_pos.add(light_dir.scale(0.01)), dir: light_dir };
    bool in_shadow = gpu.trace_ray_any(u.tlas, shadow_ray, 0.004, 50.0);
    // Shade using hit.custom_index, hit.primitive_id, hit.barycentrics, and in_shadow
}
```

The exact same shader compiles to **DXR 1.1 `RayQuery` (HLSL SM 6.5 DXIL)** on DirectX 12,
**`SPV_KHR_ray_query` (SPIR-V 1.6)** on Vulkan 1.3, and an MSL `intersector` on Metal.

## Full raytracing pipelines

For multi-bounce path tracing on Vulkan, Vex also supports full raytracing pipelines. Check
`caps.raytracing_pipeline` first. Four kinds of shader take part:

- a **ray generation** shader runs once per `cmd.trace_rays(width, height, 1)` cell, and starts rays
  with `gpu.trace_ray`;
- a **miss** shader runs when a ray hits nothing;
- a **closest hit** shader runs for the nearest hit;
- an **any-hit** shader runs for each candidate hit on geometry that is not opaque, and may reject it
  with `gpu.ignore_intersection()`.

They talk through a **payload**, a struct you mark `@gpu.payload`:

```vex ignore
gpu module rt;

import std.math.vec.*;
import std.math.geom.Ray;

@gpu.payload
pub struct Payload { pub Vec4 color; }

@gpu.hit_attrib
pub struct Hit { pub Vec2 barycentrics; }

@gpu.push
pub struct Params { pub gpu.TlasHandle tlas; pub gpu.BufferHandle pixels; }

@gpu.ray_gen
pub void rg_main(Params* u) {
    u32 x = gpu.launch_id(0);
    u32 y = gpu.launch_id(1);
    f32 sx = (x as f32) / (gpu.launch_size(0) as f32) * 2.0 - 1.0;
    f32 sy = 1.0 - (y as f32) / (gpu.launch_size(1) as f32) * 2.0;
    Ray ray = Ray { origin: vec3(sx, sy, -2.0), dir: vec3(0.0, 0.0, 1.0) };
    mut Payload p;
    gpu.trace_ray<Payload>(u.tlas, 0, 0xFF, 0, 0, 0, ray, 0.001, 100.0, &mut p);
    gpu.buffer_store<Vec4>(u.pixels, (y * gpu.launch_size(0) + x) as usize, p.color);
}

@gpu.miss
pub void miss_main(mut Payload* p) {
    p.color = vec4(0.1, 0.1, 0.2, 1.0);
}

@gpu.closest_hit
pub void chit_main(mut Payload* p, Hit* hit) {
    p.color = vec4(hit.barycentrics.x, hit.barycentrics.y, 0.2, 1.0);
}
```

`gpu.trace_ray` takes the acceleration structure, ray flags (`gpu.RAY_*`), an instance cull mask, the
hit group offset and stride, the index of the miss shader, the ray and its range, and the payload.
Hit shaders can also ask for `gpu.instance_id()`, `gpu.instance_custom_index()`,
`gpu.primitive_id()`, `gpu.ray_t_max()` (the hit distance) and the world-space ray.

On the CPU, list the shaders in an `RtPipelineDesc`. `miss_index` selects from `miss`, and an
instance's `sbt_offset` selects from `hit_groups`. The backend builds the shader binding table:

```vex ignore
mut gpu.Pipeline pipe = try dev.create_rt_pipeline(RtPipelineDesc {
    ray_gen: gpu.shader("rt", "rg_main"),
    miss: [gpu.shader("rt", "miss_main")],
    hit_groups: [RtHitGroup { closest_hit: some(gpu.shader("rt", "chit_main")) }],
    max_recursion_depth: 1, // raise it when hit shaders trace further rays
});
cmd.bind_rt_pipeline(&pipe);
cmd.push_constants(&params);
cmd.trace_rays(width, height, 1);
```

## Trying the multi-backend raytracing example

A complete runnable example lives in `examples/raytracing/`. It builds BLAS meshes for spinning 3D
crystals and a checkerboard floor, rebuilds the TLAS every frame, and traces primary and shadow rays
in real time. Click the top-left button or press **`B`** to hot-switch live between **DirectX 12
(DXR 1.1)**, **Vulkan 1.3 (`VK_KHR_ray_query`)**, and **Metal** (whichever your platform has):

```sh
cd examples/raytracing
vmm run
```

You can also pick a starting backend or run a fixed frame count with environment variables:

```sh
VEX_GPU_BACKEND=dx12 vmm run
VEX_GPU_BACKEND=vulkan vmm run
VEX_GPU_BACKEND=metal vmm run
```

Next: [Render targets, MSAA, stencil & indirect draws](guide:gpu/advanced-rendering).
