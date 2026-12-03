# Textures, UV coordinates & bindless resources

Solid colored triangles only get you so far. Real 3D scenes wrap 2D images — called **textures** —
onto triangles to represent wood grain, stone, UI icons, or character skins.

## UV coordinates

Every vertex on a textured mesh carries a 2D texture coordinate `Vec2 uv` (often called **UV** so
it isn't confused with 3D `X/Y/Z`):

- `(0.0, 0.0)` is one corner of the image.
- `(1.0, 1.0)` is the opposite corner.

Just like vertex colors, the rasterizer smoothly interpolates `uv` across every pixel of a triangle.

## Creating textures and samplers

A **Texture** holds the pixel data on the GPU, while a **Sampler** controls *how* the GPU reads
pixels between texel centers:

- **Filtering (`Filter`)**: `Filter.Linear` smoothly blends neighboring pixels (great for 3D
  surfaces); `Filter.Nearest` keeps crisp pixel edges (great for pixel art).
- **Wrap / Address mode (`AddressMode`)**: `AddressMode.Repeat` tiles the image when `uv > 1.0`;
  `AddressMode.ClampToEdge` stretches the edge pixel (best for UI sprites).

```vex
module main;

import std.core.*;
import gpu;
import gpu.backend.*;

int main() {
    mut gpu.Device dev = gpu.open_with(BackendKind.Null).expect("device");
    defer dev.destroy();

    // A 2x2 RGBA8 checkerboard texture (16 bytes: 4 pixels x 4 channels)
    u8[16] pixels = [
        255, 255, 255, 255,   40,  40,  40, 255,
         40,  40,  40, 255,  255, 255, 255, 255,
    ];
    mut gpu.Texture checker = dev.create_texture_rgba8(2, 2, pixels).expect("texture");
    defer checker.destroy();

    // SamplerDesc {} defaults to Linear + Repeat; override for crisp pixel art:
    mut gpu.Sampler nearest = dev.create_sampler(SamplerDesc {
        mag_filter: Filter.Nearest,
        min_filter: Filter.Nearest,
        address_u: AddressMode.Repeat,
        address_v: AddressMode.Repeat,
    }).expect("sampler");
    defer nearest.destroy();

    assert(checker.handle().is_valid(), "valid texture handle");
    assert(nearest.handle().is_valid(), "valid sampler handle");
    return 0;
}
```

## Mipmaps

A texture seen from far away covers only a few pixels, so sampling the full-size image skips most
texels and shimmers. **Mipmaps** are pre-shrunk copies (1/2, 1/4, ... down to 1x1) that the sampler
picks from automatically. Create the texture with `mip_levels` (`full_mip_count` gives a complete
chain), upload level 0, and let the GPU fill the rest:

```vex
module main;

import std.core.*;
import gpu;
import gpu.backend.*;

int main() {
    mut gpu.Device dev = gpu.open_with(BackendKind.Null).expect("device");
    defer dev.destroy();

    mut gpu.Texture tex = dev.create_texture(TextureDesc {
        width: 4,
        height: 4,
        mip_levels: full_mip_count(4, 4), // 4x4, 2x2, 1x1
        format: TextureFormat.RGBA8_UNorm,
        usage: TEX_SAMPLED | TEX_TRANSFER_DST | TEX_TRANSFER_SRC,
    }).expect("texture");
    defer tex.destroy();

    mut u8[64] pixels;
    for (i in 0..pixels.len) pixels[i] = 200;
    tex.write(pixels).expect("upload mip 0");

    mut gpu.CommandList cmd = dev.begin_commands();
    cmd.generate_mipmaps(&tex);
    _ = dev.submit_and_wait(&mut cmd).expect("submit");

    assert_eq(tex.mip_levels, 3 as u32);
    assert_eq(tex.mip_width(2), 1 as u32);
    return 0;
}
```

`generate_mipmaps` needs an uncompressed color format. If your asset pipeline already made the mips,
upload each one with `tex.write_mip(mip, layer, data)` instead (`read_mip` reads one back).

## Arrays, cube maps and compressed formats

- Set `dimension` to `TextureDimension.D2Array`, `Cube` or `D3`, and `depth_or_layers` to the layer
  count or depth. The `layer` argument of `write_mip` selects an array layer or cube face; a 3D
  texture is written as one whole volume. Shaders read cube maps with `gpu.sample_cube`.
- Besides the usual color and depth formats there are HDR render target formats such as
  `R11G11B10_Float`, and block-compressed `BC1`-`BC7` and `ASTC4x4` formats that stay compressed in
  VRAM. Check `capabilities().texture_compression_bc` / `texture_compression_astc` before creating
  one, and use `texture_data_size(format, width, height, depth)` to size uploads, which rounds up to
  whole 4x4 blocks.

## Streaming uploads and copies

`write` is the simplest way to upload. To upload as part of a frame (streaming, video, texture
atlases), put the texels in a buffer and record a copy into a command list:

```vex
module main;

import std.core.*;
import gpu;
import gpu.backend.*;

int main() {
    mut gpu.Device dev = gpu.open_with(BackendKind.Null).expect("device");
    defer dev.destroy();

    mut u8[16] texels;
    for (i in 0..texels.len) texels[i] = 255;
    mut gpu.Buffer<u8> staging = dev.create_buffer_from<u8>(texels, USAGE_TRANSFER_SRC, MemoryLocation.CpuToGpu).expect("staging");
    defer staging.destroy();

    mut gpu.Texture atlas = dev.create_texture(TextureDesc { width: 8, height: 8, format: TextureFormat.RGBA8_UNorm }).expect("atlas");
    defer atlas.destroy();

    mut gpu.CommandList cmd = dev.begin_commands();
    // Update just a 2x2 tile at (4, 4).
    cmd.copy_buffer_to_texture(
        BufferTextureLayout { buffer: staging.handle() },
        atlas.handle(),
        TextureRegion { x: 4, y: 4, width: 2, height: 2 }
    );
    _ = dev.submit_and_wait(&mut cmd).expect("submit");
    return 0;
}
```

The same family has `copy_texture_to_buffer` (readback), `copy_texture`, and `blit_texture` (a scaled,
filtered copy between uncompressed color textures). Zeroed `TextureRegion` fields mean "mip 0,
layer 0, the whole level".

## Bindless resources in Vex shaders

In older APIs, binding a texture meant building descriptor sets, matching binding numbers across
C++ and GLSL, and rebinding descriptor sets between every material.

In Vex `gpu`, **every texture and sampler is just a 4-byte handle** (`TextureHandle`,
`SamplerHandle`) that you put directly inside your `@gpu.push` struct:

```vex ignore
gpu module textured_shaders;

import std.math.vec.*;
import std.math.mat.Mat4;

@gpu.push
@auto_pad
pub struct DrawParams {
    pub Mat4 mvp;
    pub gpu.TextureHandle albedo;
    pub gpu.SamplerHandle smp;
}

pub struct Vertex {
    @gpu.location(0) pub Vec3 pos;
    @gpu.location(1) pub Vec2 uv;
}

pub struct Varyings {
    @gpu.builtin("position") pub Vec4 pos;
    @gpu.location(0) pub Vec2 uv;
}

@gpu.vertex
pub Varyings vs_main(Vertex v, DrawParams* u) {
    return Varyings {
        pos: u.mvp.mul_vec4(vec4(v.pos.x, v.pos.y, v.pos.z, 1.0)),
        uv: v.uv,
    };
}

@gpu.fragment
pub Vec4 fs_main(Varyings inp, DrawParams* u) {
    return gpu.sample(u.albedo, u.smp, inp.uv);
}
```

On **Vulkan 1.3**, handles index straight into a global bindless descriptor array. On **DirectX 12**,
**DirectX 11**, **Metal**, and **OpenGL**, the Vex `gpu` emitter records each handle's byte offset in the push
struct and the backend binds the texture, sampler, storage buffer, and TLAS slots automatically when
you call `cmd.push_constants(&params)` — your shader and CPU code stay 100% identical across
backends.

Next: [Lighting & materials](guide:gpu/lighting-and-materials).
