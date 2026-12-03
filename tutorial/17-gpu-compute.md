# GPU compute (`compute module`)

A `compute module` lets you write data-parallel GPU kernels in Vex and compile them to **OpenCL C**
(`.cl`, the default) or **CUDA C** (`.cu`). The compiler writes the generated kernel source next to
your build output and embeds it into the binary so CPU code can load and dispatch it with
`std.compute`. Both runtimes load their drivers dynamically at runtime (`libOpenCL`, or `libcuda` +
`libnvrtc`), so no GPU SDK headers or libraries are needed at compile time.

In this lesson we build a complete GPU program that renders a crisp, smoothly colored **1920×1080
Mandelbrot fractal** with 3×3 supersampling and saves it to a compressed PNG file — with zero
external dependencies. The full runnable project lives in `examples/fractal/`.

## 1. Project layout and backend selection

Create a `vmm` package with three source files:

```text
fractal/
├── vmm.toml
└── src/
    ├── fractal_kernel.vx   # compute module (runs on the GPU)
    ├── png.vx              # pure-Vex PNG writer
    └── main.vx             # host driver (runs on the CPU)
```

In `vmm.toml`, choose the default GPU backend under `[compute]` (`"opencl"` is the default if
omitted; you can always override it on the command line with `-D COMPUTE_BACKEND=cuda`):

```toml
[package]
name = "fractal"
version = "0.1.0"

[dependencies]

[compute]
backend = "opencl"   # "opencl" (default) or "cuda"
```

## 2. Writing the GPU kernel (`compute module`)

Every `compute module` implicitly imports `std.compute` as `compute`. Inside it:

- Mark GPU entry points with `@compute.kernel`. Kernels must be `pub`, return `void`, and take only
  slices (`T[]`, `mut T[]`), primitives, simple enums, or structs defined in the same `compute`
  module (`E0953`).
- Non-kernel helper functions in the module compile to device helpers (`static` in OpenCL,
  `__device__ static` in CUDA).
- `pub struct` and `pub enum` declarations are shared directly with CPU code, guaranteeing matching
  memory layouts when uploading buffers.
- Calling a `compute module` function directly from CPU code is rejected (`E0954`); always launch
  kernels via `std.compute`.
- To keep kernels portable to GPUs, `compute` modules forbid (`E0952`) `@c_import`, pointer casts,
  `@slice`, recursion, `Arena`, `ctx`, CPU threads, tagged unions, and interfaces.

Here is `src/fractal_kernel.vx`. It uses double-precision (`f64`) coordinates for sharp deep zooms,
a large bailout radius (`256² = 65536`) with a continuous escape-time formula to eliminate color
banding, an Inigo Quilez-style cosine palette, and 3×3 supersampling for crisp anti-aliased
filaments:

```vex ignore
compute module fractal_kernel;

/// Camera and quality parameters shared between CPU and GPU.
pub struct Params {
    pub u32 width;
    pub u32 height;
    pub u32 max_iter;
    pub u32 aa;          // supersampling grid per axis (3 -> 3x3 = 9 samples/pixel)
    pub f64 center_x;
    pub f64 center_y;
    pub f64 span_x;      // width of the view in complex-plane units
}

/// Pure-arithmetic base-2 logarithm for positive `x` (portable across OpenCL and CUDA).
f64 log2_approx(f64 x) {
    mut f64 m = x;
    mut f64 exp = 0.0;
    while (m >= 2.0) {
        m *= 0.5;
        exp += 1.0;
    }
    while (m < 1.0) {
        m *= 2.0;
        exp -= 1.0;
    }
    f64 u = (m - 1.0) / (m + 1.0);
    f64 u2 = u * u;
    f64 ln_m = 2.0 * u * (1.0 + u2 * (0.3333333333333333 + u2 * (0.2 + u2 * (0.14285714285714285 + u2 * 0.1111111111111111))));
    return exp + ln_m * 1.4426950408889634;
}

/// Cosine of `2 * pi * turns` via range reduction + degree-8 Taylor polynomial.
f64 cos_turns(f64 turns) {
    f64 k = (turns as i64) as f64;
    mut f64 f = turns - k;
    if (f < 0.0) f += 1.0;
    if (f > 0.5) f = 1.0 - f;

    mut f64 sign = 1.0;
    if (f > 0.25) {
        f = 0.5 - f;
        sign = -1.0;
    }

    f64 x = f * 6.283185307179586;
    f64 x2 = x * x;
    f64 c = 1.0 - x2 * (0.5 - x2 * (0.041666666666666664 - x2 * (0.001388888888888889 - x2 * 0.0000248015873015873)));
    return sign * c;
}

/// Evaluates `(cx, cy)` and returns a smooth escape value, or `-1.0` if inside the set.
f64 mandelbrot_smooth(f64 cx, f64 cy, u32 max_iter) {
    // Quick cardioid and period-2 bulb interior rejection.
    f64 qx = cx - 0.25;
    f64 q = qx * qx + cy * cy;
    if (q * (q + qx) <= 0.25 * cy * cy) return -1.0;
    f64 bx = cx + 1.0;
    f64 b2 = bx * bx + cy * cy;
    if (b2 <= 0.0625) return -1.0;

    mut f64 zx = 0.0;
    mut f64 zy = 0.0;
    mut f64 zx2 = 0.0;
    mut f64 zy2 = 0.0;
    mut u32 iter = 0;

    while (iter < max_iter && zx2 + zy2 <= 65536.0) {
        zy = 2.0 * zx * zy + cy;
        zx = zx2 - zy2 + cx;
        zx2 = zx * zx;
        zy2 = zy * zy;
        iter += 1;
    }

    if (iter >= max_iter) return -1.0;

    f64 log_zn = 0.5 * log2_approx(zx2 + zy2);
    f64 nu = log2_approx(log_zn);
    return (iter as f64) + 1.0 - nu;
}

u8 to_u8(f64 v) {
    mut f64 x = v;
    if (x < 0.0) x = 0.0;
    if (x > 1.0) x = 1.0;
    return (x * 255.0 + 0.5) as u8;
}

/// Renders `width * height` RGB pixels into `pixels` (3 bytes per pixel, row-major).
@compute.kernel
pub void render_mandelbrot(Params[] cfg, mut u8[] pixels) {
    if (cfg.len == 0) return;
    Params p = cfg[0];
    usize gid = compute.global_id(0);
    usize total = (p.width as usize) * (p.height as usize);
    if (gid >= total) return;

    u32 px = (gid % (p.width as usize)) as u32;
    u32 py = (gid / (p.width as usize)) as u32;

    f64 w = p.width as f64;
    f64 h = p.height as f64;
    f64 span_y = p.span_x * (h / w);
    f64 x0 = p.center_x - 0.5 * p.span_x;
    f64 y0 = p.center_y - 0.5 * span_y;

    mut u32 aa = p.aa;
    if (aa < 1) aa = 1;
    f64 inv_aa = 1.0 / (aa as f64);

    mut f64 acc_r = 0.0;
    mut f64 acc_g = 0.0;
    mut f64 acc_b = 0.0;

    for (mut u32 sy = 0; sy < aa; sy += 1) {
        for (mut u32 sx = 0; sx < aa; sx += 1) {
            f64 u = ((px as f64) + ((sx as f64) + 0.5) * inv_aa) / w;
            f64 v = ((py as f64) + ((sy as f64) + 0.5) * inv_aa) / h;
            f64 cx = x0 + u * p.span_x;
            f64 cy = y0 + v * span_y;

            f64 smooth = mandelbrot_smooth(cx, cy, p.max_iter);
            if (smooth >= 0.0) {
                f64 t = log2_approx(smooth + 1.0) * 0.42;
                acc_r += 0.52 + 0.48 * cos_turns(t + 0.02);
                acc_g += 0.50 + 0.48 * cos_turns(t + 0.16);
                acc_b += 0.54 + 0.46 * cos_turns(t + 0.34);
            }
        }
    }

    f64 inv_samples = 1.0 / ((aa * aa) as f64);
    usize off = gid * 3;
    pixels[off] = to_u8(acc_r * inv_samples);
    pixels[off + 1] = to_u8(acc_g * inv_samples);
    pixels[off + 2] = to_u8(acc_b * inv_samples);
}
```

## 3. Saving the RGB buffer as a PNG

Because Vex's standard library includes `std.compress` (zlib/DEFLATE), `std.hash` (`crc32`),
`std.bytes`, and `std.fs`, writing a valid 8-bit RGB PNG takes only ~65 lines (`src/png.vx`):

```vex
module png;

import std.bytes;
import std.collections.list;
import std.collections.list.List;
import std.compress;
import std.core.*;
import std.fs;
import std.hash;
import std.io;
import std.mem;
import std.string;

void append_u32_be(mut List<u8>* out, u32 v) {
    mut u8[4] buf;
    bytes.put_u32_be(&mut buf, v);
    _ = out.extend(buf);
}

void append_chunk(mut List<u8>* out, string tag, u8[] payload) {
    append_u32_be(out, payload.len as u32);
    usize type_start = out.len();
    _ = out.extend(string.as_bytes(tag));
    _ = out.extend(payload);
    u8[] view = out.items();
    u32 crc = hash.crc32(view[type_start..view.len]);
    append_u32_be(out, crc);
}

pub Result<usize, string> write_rgb(string path, u32 width, u32 height, u8[] rgb) {
    usize row_bytes = (width as usize) * 3;
    if (rgb.len != row_bytes * (height as usize)) return err("pixel buffer size mismatch");

    // Prepend filter byte 0 (None) to each scanline.
    usize raw_len = (row_bytes + 1) * (height as usize);
    mut u8[] scanlines = mem.alloc_slice<u8>(ctx.allocator, raw_len).expect("oom");
    defer mem.free_slice(ctx.allocator, scanlines);

    for (y in 0 as usize..(height as usize)) {
        usize dst_off = y * (row_bytes + 1);
        usize src_off = y * row_bytes;
        scanlines[dst_off] = 0;
        _ = bytes.copy(@slice(&mut scanlines[dst_off + 1], row_bytes), rgb[src_off..(src_off + row_bytes)]);
    }

    mut u8[] idat = compress.zlib_compress(ctx.allocator, scanlines) catch {
        return err("zlib compression failed");
    };
    defer mem.free_slice(ctx.allocator, idat);

    mut List<u8> out = list.with_capacity<u8>(ctx.allocator, idat.len + 64).expect("oom");
    defer out.destroy();

    u8[8] sig = [137, 80, 78, 71, 13, 10, 26, 10];
    _ = out.extend(sig);

    mut u8[13] ihdr;
    bytes.put_u32_be(&mut ihdr, width);
    bytes.put_u32_be(@slice(&mut ihdr[4], 4), height);
    ihdr[8] = 8;   // 8 bits per channel
    ihdr[9] = 2;   // RGB
    append_chunk(&mut out, "IHDR", ihdr);
    append_chunk(&mut out, "IDAT", idat);
    append_chunk(&mut out, "IEND", sig[0..0]);

    u8[] png_bytes = out.items();
    fs.write_file(path, png_bytes) catch (e) {
        return err(io.error_name(e));
    }
    return ok(png_bytes.len);
}
```

## 4. Dispatching from CPU code (`std.compute`)

On the host side (`src/main.vx`), import `std.compute` and `fractal_kernel`:

1. Call `compute.open()` to open the default GPU matching the compiled backend (or
   `compute.create_device(compute.Backend.OpenCL | compute.Backend.Cuda)`).
2. Load and JIT-compile the embedded kernel module with `dev.load("fractal_kernel")` and look up
   the entry point with `prog.get_kernel("render_mandelbrot")`.
3. Upload `Params` via `dev.alloc_from<fractal_kernel.Params>(...)` and allocate the output buffer
   with `dev.alloc<u8>(byte_count)`.
4. Bind arguments with `kern.reset_args()` + `kern.push_buf(...)` (scalar arguments use
   `push_i32`, `push_u32`, `push_i64`, `push_u64`, `push_usize`, `push_f32`, `push_f64`) and launch
   with `kern.dispatch(num_pixels, 256)`.
5. Download the pixels with `d_pixels.read_into(host_pixels)` and save `fractal.png`.

```vex ignore
module main;

import std.compute;
import std.core.*;
import std.fmt;
import std.mem;
import std.os;
import std.time;
import fractal_kernel;
import png;

int main() {
    string[] args = os.args();
    mut string out_path = "fractal.png";
    if (args.len >= 2) out_path = args[1];

    // Seahorse Valley double-spiral view at Full HD with 3x3 supersampling.
    fractal_kernel.Params params = fractal_kernel.Params {
        width: 1920,
        height: 1080,
        max_iter: 1200,
        aa: 3,
        center_x: -0.7436438870371587,
        center_y: 0.13182590420531197,
        span_x: 0.0045,
    };

    mut compute.Device dev = compute.open().expect("open compute device");
    defer dev.destroy();
    fmt.println("GPU: {} ({})", [fmt.s(dev.name()), fmt.s(dev.backend_name())]);

    mut compute.Program prog = dev.load("fractal_kernel").expect("load kernel");
    defer prog.destroy();

    mut compute.Kernel kern = prog.get_kernel("render_mandelbrot").expect("lookup kernel");
    defer kern.destroy();

    usize num_pixels = (params.width as usize) * (params.height as usize);
    usize byte_count = num_pixels * 3;

    fractal_kernel.Params[1] cfg_arr = [params];
    mut compute.Buffer<fractal_kernel.Params> d_cfg = dev.alloc_from<fractal_kernel.Params>(cfg_arr).expect("upload config");
    defer d_cfg.destroy();

    mut compute.Buffer<u8> d_pixels = dev.alloc<u8>(byte_count).expect("alloc pixels");
    defer d_pixels.destroy();

    time.Instant t_gpu = time.now();
    kern.reset_args();
    kern.push_buf(&d_cfg);
    kern.push_buf(&d_pixels);
    _ = kern.dispatch(num_pixels, 256).expect("dispatch");
    f64 gpu_ms = t_gpu.elapsed().as_secs_f64() * 1000.0;

    mut u8[] host_pixels = mem.alloc_slice<u8>(ctx.allocator, byte_count).expect("oom");
    defer mem.free_slice(ctx.allocator, host_pixels);
    _ = d_pixels.read_into(host_pixels).expect("readback");

    usize bytes_written = png.write_rgb(out_path, params.width, params.height, host_pixels).expect("write png");
    fmt.println("Rendered {}x{} in {:.1} ms -> {} ({} bytes)", [
        fmt.u(params.width as u64),
        fmt.u(params.height as u64),
        fmt.f(gpu_ms),
        fmt.s(out_path),
        fmt.u(bytes_written as u64),
    ]);
    return 0;
}
```

## 5. Running on OpenCL and CUDA

From `examples/fractal/`, run with OpenCL (the default) or switch to CUDA with a single build
define — no code changes required:

```sh
# OpenCL backend (generates target/debug/fractal_kernel.cl)
vmm run

# CUDA backend (generates target/debug/fractal_kernel.cu)
vmm run -D COMPUTE_BACKEND=cuda
```

You can also pass a custom output path:

```sh
vmm run -- seahorse.png
```

## Intrinsics quick reference

Inside any `compute module`, the implicit `compute` prelude provides:

- **Indexing**: `compute.global_id(dim)`, `compute.global_size(dim)`, `compute.local_id(dim)`,
  `compute.local_size(dim)`, `compute.group_id(dim)`, `compute.num_groups(dim)`.
- **Synchronization**: `compute.barrier()` (work-group memory barrier).
- **Global atomics**: `compute.atomic_add_{i32,u32,i64,u64}`, `compute.atomic_min_{i32,i64}`,
  `compute.atomic_max_{i32,i64}`, `compute.atomic_cas_{i32,u32,i64,u64}`.

See [Module kinds — `compute` modules](spec:module-kinds/compute-modules) for the full reference.
