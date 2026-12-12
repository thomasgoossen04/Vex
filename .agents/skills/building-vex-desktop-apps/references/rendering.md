# Components, interaction and rendering

## Build a view

Use `ui.View` with `render` for frame construction and `on_action` for commands. Widget factories use the active frame context. Element pointers, `cx.fmt` results and frame-allocated strings expire after the frame. Copy any value that must survive into owned storage. Reuse stateful controls and destroy them when their owner closes.

A minimal interaction probe for a package with `app` enabled, in `src/main.vx`:

```vex
module main;

import ui;
import ui.cx.Cx;
import ui.element.Element;
import ui.event.Action;
import uic;

struct Demo : ui.View {
    bool visible;
}

pub mut Element* render(mut Demo* self, mut Cx* cx) {
    mut Element* body = ui.column().full_size().padding(16.0).gap(8.0)
        .background(cx.theme().background);
    _ = body.child(uic.btn_outline("Toggle details").id("details").on_click_action(Action.of(1)));
    if (self.visible) _ = body.child(uic.body_text("Details are visible."));
    return body;
}

pub void on_action(mut Demo* self, Action act, mut Cx* cx) {
    if (act.kind == 1) {
        self.visible = !self.visible;
        cx.request_redraw();
    }
}

int main() {
    mut Demo view = Demo {};
    ui.run(&mut view, ui.AppConfig.default("Interaction probe")) catch return 1;
    return 0;
}
```

For production, name actions and route shortcuts, menu entries and toolbar buttons through the same command. Choose either dispatched actions or immediate queries for a given event to avoid double application. Check the specific widget contract. For example, `uic.segmented` returns an element whose `selected()` yields an optional index, while `uic.switch_toggle` updates a mutable boolean. Read changes after building the control. For custom interactive rows set a stable ID, cursor, focusability and hover visual, call `cx.apply_interaction` before querying `clicked()`, and provide equivalent keyboard input. A stable ID follows an item across sorting, renaming or filtering. Avoid duplicate IDs derived from repeated labels.

## Exploit uic before writing controls

Consult `vex docs show uic` and drill into the module for a component's state and event contract.

| Need | Starting point | Design decision |
| --- | --- | --- |
| Application frame | `uic.layout_shell` with `app_shell`, `master_detail`, `split_pane`, `status_bar` | `app_shell` supplies scrolling. Compose rows and columns directly for a fixed canvas with separate scrolling panes. A ratio split alone supplies no drag behavior. |
| Commands and navigation | `uic.button`, `uic.navigation`, `uic.overlays` | Use tabs, breadcrumbs, menus, tooltips or a command palette according to the requested navigation. Share enabled state across all ways to invoke a command. |
| Forms and editing | `uic.inputs`, `ui.controls.TextField`, `uic.text_area.TextArea` | Retain buffers, selection and cursor across frames. Use `uic.text_area` for multiline plain text. Rich editable documents need a document model, ranges, formatting runs, layout, undo and selection. |
| Data and status | `uic.data`, `uic.widgets`, `uic.badge` | Tables, trees, timelines, key/value rows, filters, color pickers, sparklines, progress, banners and empty states. Window large lists around visible rows and keep selection by record ID. |
| Text and documents | `uic.typography`, `uic.rich_text` | Markdown, highlighted code, diffs and log viewers are display components. Keep the source separate and parse large documents when changed. |
| HTML | `uic.webview`, `uic.webview.WebviewOptions` | Native HTML/CSS via litehtml requires `default = ["html"]` under `[features]`. Check `full_html()` and plan a fallback. This renderer has no JavaScript runtime. Keep remote content opt-in and validate link actions. |
| Appearance | `uic.theme`, `uic.icons`, `uic.tokens` | Resolve a `ui.theme.Theme` once per change and call `cx.set_theme`. Use `LucideIcon` with `icon_styled` or custom vector strokes. Derive previews from the same resolver. |

## Frame and input pitfalls

- Size flexible areas with `grow`, explicit minimums, `shrink`, clipping and truncation. Give a scroller a constrained parent height and a stable ID. A fixed footer belongs outside the scroller. Retain independent scroll positions for independent pages.
- For a splitter, capture the pressed ID and pointer offset. Use logical mouse coordinates and the container bounds, clamp both adjacent sizes, and release on mouse up or focus loss. `cx.rect_of` can be absent on the first frame. Avoid converting the same coordinates to physical pixels twice.
- A visual backdrop alone does not guarantee input isolation. Handle hit testing, focus, shortcuts and wheel events while a modal is open. Prevent underlying commands, remember prior focus and restore it on close. Test tab traversal, Escape and text input with modifier keys.
- Use `cx.animate_id` with a stable key for short transitions. Request redraw while work or animation needs it. Keep polling bounded at idle. A GPU frame still costs CPU time for layout, text shaping, image transfers and event processing.

## Choose a rendering path

1. **Regular components** suit text, icons, controls and low-count diagrams. Use `ui.image(key, width, height, rgba)` for RGBA8 pixels. The GPU backend caches by key. Keep it stable for identical pixels and change it when content or dimensions change. Keep the buffer alive through presentation.
2. **Portable element shader** suits dense grids, procedural previews, gradients, scopes and analytical 2D effects. Put the shader in a separate module. Keep interaction and semantic labels in ordinary UI. The compiler emits GPU shader artifacts and a native implementation for software rendering and testing.
3. **Dedicated gpu pipeline** suits geometry, depth, multiple passes, large textures or compute. Consult `vex docs show guide:gpu/advanced-rendering` and `vex docs show guide:gpu/frames-in-flight-and-tooling`. Distinguish `gpu module` pipelines from `ui_shader module` fragments. Select a supported backend integration early. `ui.image` takes CPU pixels, so do not assume it accepts a GPU texture. Measure readback, synchronization and upload costs before committing to per-frame transfers.

### Portable shader probe

Add `src/meter.vx` beside the interaction probe:

```vex
ui_shader module meter;

import std.math.vec.*;
import ui.shader.UiFragment;
import ui.shader.UiShaderParams;

@ui_shader.fragment
pub Vec4 fill(UiFragment inp, UiShaderParams* u) {
    if (inp.uv.x < u.p0.x) return vec4(u.p0.y, u.p0.z, u.p0.w, u.opacity);
    return vec4(0.0, 0.0, 0.0, 0.0);
}
```

Import `meter` in the view file and insert this statement before returning the body:

```vex
_ = body.child(ui.shader("meter", "fill", meter.fill)
    .shader_params([0.65, 0.22, 0.56, 0.91]).full_width().height(8.0));
```

- The module and entry strings must match the imported function. Here the first float is the fraction and the next three are RGB. In the product clamp the fraction, take colors from the design, and prefer a standard progress widget for ordinary progress.
- `inp.uv` runs from top left (0,0) to bottom right (1,1). `u.size` is logical element size and `u.viewport` is physical viewport size. Guard zero sizes. Correct aspect ratio for circles, use logical distance for constant line widths, and respect `u.opacity` and `u.corner_radius` when masking.
- `shader_params` supplies up to eight floats via `p0` and `p1`. Use `u.time` with `shader_animated(true)` only when time drives visible changes. Keep per-pixel work bounded. Check `shader_aa` and `shader_fallback_color` on your version. Verify GPU compilation, software output and the cost of large surfaces separately.
- For 3D, size targets from the laid-out viewport and scale, recreate them on size changes, skip zero extents and keep resources alive through in-flight submissions. Reuse pipelines and buffers. Transform pointer coordinates relative to the viewport for picking. Test resize, minimize, loss of focus and fallback when no device is available.
