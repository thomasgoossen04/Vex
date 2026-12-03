# Frames in flight & tooling

The last step from a demo to an engine is keeping the CPU and GPU busy at the same time, and having
the tools to see what both are doing.

## Fences

The GPU runs behind the CPU: `dev.submit` returns immediately, while the work is still queued. It
returns a `gpu.Fence`, a point on the device's submission timeline. Submissions finish in order, so a
finished fence means everything submitted before it has finished too.

- `dev.is_complete(fence)` checks without blocking.
- `dev.wait(fence)` blocks until the GPU reaches it.
- `dev.wait_timeout(fence, ns)` gives up with `GpuError.Timeout`.
- `gpu.Fence {}` is always complete, which makes it a convenient starting value.

`dev.submit_and_wait` is `submit` followed by a wait: fine for loading and tests, but in a frame loop
it leaves the CPU idle while the GPU draws.

## Frames in flight

If the CPU records frame 2 while the GPU draws frame 1, it must not overwrite data that frame 1 is
still reading. The standard solution is a small ring of per-frame resources (2 or 3 slots). Before
reusing a slot, wait for the fence of the frame that last used it:

```vex
module main;

import std.core.*;
import gpu;
import gpu.backend.*;

int main() {
    mut gpu.Device dev = gpu.open_with(BackendKind.Null).expect("device");
    defer dev.destroy();

    // One slice of 16 floats per frame in flight.
    mut gpu.Buffer<f32> ring = dev.create_buffer<f32>(2 * 16, USAGE_STORAGE, MemoryLocation.CpuToGpu).expect("ring");
    defer ring.destroy();
    mut gpu.Fence[2] in_flight = [gpu.Fence {}, gpu.Fence {}];

    for (frame in 0..6) {
        usize slot = (frame as usize) % 2;
        dev.wait(in_flight[slot]).expect("wait");

        // The GPU is done with this slot, so it is safe to overwrite.
        mut f32[16] data;
        data[0] = frame as f32;
        ring.write_at(slot * 16, data).expect("upload");

        mut gpu.CommandList cmd = dev.begin_commands();
        // ...record the frame, reading from this slot...
        in_flight[slot] = dev.submit(&mut cmd).expect("submit");
    }

    dev.wait_idle(); // before destroying resources the GPU may still use
    return 0;
}
```

The same rule applies to destroying things: only destroy a resource once the GPU has finished every
submission that used it.

## Several command lists and threads

Several command lists can be open at once. `dev.submit_all(&mut lists)` submits up to 64 of them, in
order, as one batch with one fence, and `cmd.discard()` drops a list you decided not to submit.

A device and everything created from it must be used by one thread at a time. The exception is
recording: when `capabilities().parallel_recording` is true, lists started with `begin_commands` on
the device thread may each be recorded on a different worker, as long as nothing else uses the device
until you submit them:

```vex ignore
mut gpu.CommandList shadows = dev.begin_commands();
mut gpu.CommandList opaque = dev.begin_commands();
scope {
    spawn record_shadows(&mut shadows, &scene);
    spawn record_opaque(&mut opaque, &scene);
}
mut gpu.CommandList[2] lists = [shadows, opaque];
gpu.Fence frame_done = try dev.submit_all(&mut lists);
```

Automatic texture state tracking follows recording order, so write each texture from only one of the
parallel lists, and move shared textures between roles with explicit `texture_barrier`s. When parallel
recording is not available, record the lists one after another.

A dedicated render thread that owns the device is also fine. OpenGL binds its context to a thread, so
call `dev.release_thread()` on the old thread before using the device on a new one (it does nothing on
other backends). Keep window event polling on the thread that created the window.

## Measuring GPU time

CPU timers cannot tell you how long the GPU took. **Timestamp queries** record the GPU clock, in
nanoseconds, at points in a command list:

```vex
module main;

import std.core.*;
import gpu;
import gpu.backend.*;

int main() {
    mut gpu.Device dev = gpu.open_with(BackendKind.Null).expect("device");
    defer dev.destroy();

    if (dev.capabilities().timestamp_queries) {
        mut gpu.QuerySet qs = dev.create_query_set(QueryKind.Timestamp, 2).expect("queries");
        defer qs.destroy();

        mut gpu.CommandList cmd = dev.begin_commands();
        cmd.reset_queries(&qs, 0, 2); // outside render passes, before writing
        cmd.write_timestamp(&qs, 0);
        cmd.dispatch(1, 1, 1);        // the work being measured
        cmd.write_timestamp(&qs, 1);
        gpu.Fence done = dev.submit(&mut cmd).expect("submit");
        dev.wait(done).expect("wait");

        mut u64[2] ticks;
        qs.read_results(0, &mut ticks).expect("results");
        assert(ticks[1] >= ticks[0], "timestamps are ordered");
    }
    return 0;
}
```

In a frame loop, read a frame's results when its slot comes around again, so you never stall waiting
for them.

## Debugging

- `DeviceDesc { validation: true }` enables the Khronos validation layer on Vulkan (when installed),
  which reports incorrect API usage.
- `cmd.push_debug_group("shadow pass")` / `cmd.pop_debug_group()` and `cmd.insert_debug_marker(...)`
  name parts of a command list in tools such as RenderDoc, PIX and Xcode
  (`capabilities().debug_labels` tells whether they reach the driver).

## Shader hot reload

Every `gpu module` build also writes `<module>.vxshaders`, a bundle with all of its shaders.
`import gpu.bundle;` loads one while your program runs, so you can tweak a shader without restarting.
Regenerate the bundle without building an executable:

```sh
vex artifacts src/shaders.vx --pkg gpu -o build
```

Then load it and create new pipelines from its entries:

```vex ignore
mut bundle.ShaderBundle shaders = try bundle.load_shader_bundle_file("build/shaders.vxshaders");
ShaderEntry cs = shaders.shader("cs_main").expect("entry");
mut gpu.Pipeline pipe = try dev.create_compute_pipeline(cs);
```

Keep the bundle alive while its entries and pipelines are used. When you swap in a new one, wait for
the frames that used the old pipelines before destroying them, then destroy the old bundle. Bundles
reload shader code only: if you change a `@gpu.push` struct or vertex layout, rebuild the program so
the CPU side matches.

---

Congratulations — you now have all the building blocks of a modern 3D graphics engine in Vex!
Explore the full API reference under **Modules → `gpu`** in the sidebar, or inspect the working
examples in `examples/triangle/`, `examples/raytracing/`, and `examples/gpu/`.
