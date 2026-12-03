# Lighting & materials

Why does a flat-colored 3D sphere look like a 2D circle, while a lit sphere immediately looks
three-dimensional? **Shading** — calculating how much light bounces off a surface toward the camera
based on the angle of that surface.

## Surface normals

A **normal** is a unit-length `Vec3` pointing straight out of a surface (perpendicular to it).
For example, a flat floor has normal `(0, 1, 0)` pointing straight up. Each vertex in a 3D mesh
carries its own normal (`@gpu.location(1) pub Vec3 normal;`), which the rasterizer interpolates
across every pixel of the triangle.

> **Tip:** Always call `.normalize()` on an interpolated normal in the fragment shader, because
> linear interpolation between two unit vectors can slightly shorten the vector!

## The Blinn-Phong lighting model

Most 3D engines start with three simple additive components:

1. **Ambient light** — a small constant floor of light (e.g. `0.15`) so shadowed areas are not pure
   pitch black.
2. **Diffuse light (Lambert)** — matte shading proportional to how directly the surface faces the
   light: `max(dot(normal, light_dir), 0.0)`. When the surface points straight at the sun, `dot = 1.0`
   (brightest); at 90 degrees or facing away, `dot <= 0.0` (dark).
3. **Specular highlight (Blinn-Phong)** — shiny glints on metal or plastic. Compute the **halfway
   vector** `H = normalize(light_dir + view_dir)` and raise `max(dot(normal, H), 0.0)` to a
   `shininess` power (e.g. `32.0` for plastic, `128.0` for polished metal).

## Writing a lit 3D shader in Vex

Because Vex shaders use `std.math` and `std.math.vec` directly, lighting math reads just like
ordinary Vex code:

```vex ignore
gpu module lit_shaders;

import std.math;
import std.math.vec.*;
import std.math.mat.Mat4;

@gpu.push
pub struct LitParams {
    pub Mat4 mvp;
    pub Vec3 light_dir; // normalized direction TOWARD the light
    pub f32 shininess;
    pub Vec3 camera_pos;
    pub f32 ambient;
    pub Vec4 base_color;
}

pub struct Vertex {
    @gpu.location(0) pub Vec3 pos;
    @gpu.location(1) pub Vec3 normal;
}

pub struct Varyings {
    @gpu.builtin("position") pub Vec4 pos;
    @gpu.location(0) pub Vec3 world_pos;
    @gpu.location(1) pub Vec3 normal;
}

@gpu.vertex
pub Varyings vs_main(Vertex v, LitParams* u) {
    return Varyings {
        pos: u.mvp.mul_vec4(vec4(v.pos.x, v.pos.y, v.pos.z, 1.0)),
        world_pos: v.pos,
        normal: v.normal,
    };
}

@gpu.fragment
pub Vec4 fs_main(Varyings inp, LitParams* u) {
    Vec3 n = inp.normal.normalize();
    Vec3 l = u.light_dir.normalize();
    Vec3 v = u.camera_pos.sub(inp.world_pos).normalize();
    Vec3 h = l.add(v).normalize();

    f32 ndotl = math.max_f(n.dot(l), 0.0);
    f32 ndoth = math.max_f(n.dot(h), 0.0);
    f32 spec = math.pow(ndoth, u.shininess);

    f32 lit = u.ambient + ndotl;
    Vec3 color = vec3(
        u.base_color.x * lit + spec,
        u.base_color.y * lit + spec,
        u.base_color.z * lit + spec,
    );
    return vec4(
        math.clamp_f(color.x, 0.0, 1.0),
        math.clamp_f(color.y, 0.0, 1.0),
        math.clamp_f(color.z, 0.0, 1.0),
        u.base_color.w,
    );
}
```

Notice how `LitParams` packs `Vec3 light_dir` + `f32 shininess` (16 bytes) and `Vec3 camera_pos` +
`f32 ambient` (16 bytes) so every field satisfies both C23 and GPU 16-byte alignment cleanly!

Next: [Compute shaders](guide:gpu/compute-shaders).
