# Getting started with `gpu`

If you have never written graphics code before, a GPU can feel like a mysterious black box. In
practice, it is built on one simple idea: while your CPU has a handful of very fast cores designed
for complex sequential logic, your **GPU** (Graphics Processing Unit) has thousands of smaller cores
designed to run the exact same small program on millions of pixels or vertices at the same time.

This guide teaches you 3D graphics and GPU programming from scratch using Vex's built-in `gpu`
package — no prior Vulkan, OpenGL, or linear-algebra background required. By the end, you will know
how to open a window, draw 3D lit and textured meshes, run GPU compute shaders, and trace rays with
hardware raytracing.

## Enabling the `gpu` package

The `gpu` package ships with Vex, but it is **opt-in** so ordinary CLI tools do not pay for
graphics code they do not use. Enable it in `vmm.toml` under `[package]`:

```toml
[package]
name = "my_game"
version = "0.1.0"
vex_packages = ["gpu"]
```

For single-file experiments with `vex`, pass `--pkg gpu` on the command line:

```sh
vex run --pkg gpu hello_gpu.vx
```

That single line gives you three things with zero external SDK downloads:

1. **`import gpu;`** — the host GPU API (`Device`, `Buffer<T>`, `Texture`, `Pipeline`, `CommandList`).
2. **`import gpu.window;`** — cross-platform windowing and input (Wayland, X11, Win32, Cocoa, and headless mode).
3. **`gpu module`** — Vex shader modules compiled directly to **SPIR-V 1.6**, **HLSL** (Shader Model 5.0 / 6.5 DXIL), **MSL**, and **GLSL** with no external SDK downloads.

## Opening a GPU device

Everything on the GPU starts with a `Device`, which represents your connection to the graphics card.
Call `gpu.open()` to pick the best available backend automatically:

```vex
module main;

import std.core.*;
import std.fmt;
import gpu;
import gpu.backend.*;

int main() {
    mut gpu.Device dev = gpu.open().expect("failed to open GPU");
    defer dev.destroy();

    Capabilities caps = dev.capabilities();
    fmt.println("GPU: {} (compute={}, ray_query={}, rt_pipeline={})", [
        fmt.s(caps.device_name),
        fmt.b(caps.compute),
        fmt.b(caps.ray_query),
        fmt.b(caps.raytracing_pipeline),
    ]);
    return 0;
}
```

Pair `gpu.open()` with `defer dev.destroy();` just like an `Arena` or `File`.

## Backends and graceful fallback

Vex's `gpu` package is built on a pluggable `Backend` interface. When you call `gpu.open()` (or
`BackendKind.Auto`), it picks the best available backend for your platform:

1. **DirectX 12** (`BackendKind.DirectX12`, Windows) — primary modern Windows backend with compute
   and DXR 1.1 inline hardware raytracing (`ray_query`).
2. **Vulkan 1.3** (`BackendKind.Vulkan`, Windows & Linux, and macOS through MoltenVK) — primary cross-platform modern backend
   with compute, inline ray queries (`VK_KHR_ray_query`), and full raytracing pipelines.
3. **Metal** (`BackendKind.Metal`, macOS) — native macOS backend with compute and inline hardware
   raytracing (`ray_query`) on Apple silicon and supported AMD GPUs.
4. **DirectX 11** (`BackendKind.DirectX11`, Windows) — broad Windows compatibility backend with
   rasterization and compute (`cs_5_0`).
5. **OpenGL 4.5 / 3.3** (`BackendKind.OpenGL`, Windows & Linux) — broad compatibility fallback for
   older PCs and VMs.
6. **Null** (`BackendKind.Null`, all platforms) — a headless no-op backend for unit tests and CI
   without a GPU.

On Windows, `Auto` tries **DirectX 12 → Vulkan 1.3 → DirectX 11 → OpenGL → Null**. On Linux, it
tries **Vulkan 1.3 → OpenGL → Null**. On macOS, it tries **Metal → Vulkan (MoltenVK, if installed) → Null**.

You can also choose a backend explicitly with `gpu.open_with(BackendKind.DirectX12)` /
`gpu.open_with(BackendKind.Vulkan)` / `gpu.open_with(BackendKind.Metal)` / `gpu.open_with(BackendKind.Null)` or configure adapter
selection with `gpu.create_device(DeviceDesc { ... })`:

```vex
module main;

import std.core.*;
import gpu;
import gpu.backend.*;

int main() {
    // Prefer an integrated GPU on laptops (ideal for 2D tools and editors)
    mut gpu.Device dev = gpu.create_device(DeviceDesc {
        backend: BackendKind.Null,
        power: PowerPreference.LowPower,
    }).expect("failed to create device");
    defer dev.destroy();

    assert(dev.capabilities().max_push_constant_size >= 128, "push constants available");
    return 0;
}
```

Because Vex zero-initializes omitted struct fields, `DeviceDesc {}` automatically selects
`BackendKind.Auto` and `PowerPreference.HighPerformance` (preferring a discrete GPU). While developing,
set `validation: true` to have Vulkan check your API usage with the Khronos validation layer (when it
is installed).

Next: [Windows, events, and input](guide:gpu/windows-and-input).
