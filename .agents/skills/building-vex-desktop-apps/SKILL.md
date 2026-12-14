---
name: building-vex-desktop-apps
description: Build, refine, test, or ship native desktop GUI applications in Vex with app, uic, ui and gpu. Use for desktop views, controls, rendering, settings, document workflows and signed updates. Skip for unrelated CLI, web-only or game tasks.
---

# Build a Vex desktop app

## Start with the requested product

Read the request, existing screens, project instructions, manifest and target platforms. Identify the user's primary task and what they should see on launch. Work within the requested scope. The stack below is a menu of capabilities. Adding a button does not require adding a licensing system or an updater.

**User direction wins.** A named reference, screenshot, mockup, platform convention, existing design system or specific interaction counts as direction. Follow it for layout, information hierarchy, behavior and visual treatment. Keep any unspecified details consistent with that direction. Never import a generic shell into a directed design.

- For “build a Word-like editor”, start with a document page, ribbon tabs and contextual formatting tools, text selection, keyboard commands and zoom. Map them to Vex components. Skip the visual defaults.
- For “fix the sidebar in this app”, match the existing interface and limit the change to that interaction.
- For “build a desktop CSV viewer” with no UI direction or established style, read [Optional visual defaults](references/visual-defaults.md). Use only the pieces that help browse the data. A small utility may need just a toolbar and table.

Use the technical guidance below with any design. Read [Components and rendering](references/rendering.md) for view code, rich content, input, shaders, custom canvases and GPU work. Read [Persistence and shipping](references/shipping.md) for settings, documents, crash handling, licensing, updates, installers or distribution.

## Select the stack

Use the sibling `writing-vex` skill for language rules. From the project root, check `vmm --version`, `vex docs list`, `vex docs search <term> --pkg <package>` and `vex docs show <path>`. Prefer the installed signatures over snippets from another release. In a Vex checkout, consult `examples/ui_demo`, `examples/office_app`, `pkgs/*/tests` and `guides/desktop/`. Installed projects may only have the terminal docs.

For a new native application add `vex_packages = ["app"]` under `[package]` in `vmm.toml`. Merge with existing entries. Keep the project's Vex version constraint compatible with the APIs used. For a small UI-only tool or an existing package, use the narrowest layer needed.

| Layer | Responsibility |
| --- | --- |
| `app` | OS directories, lifecycle, single-instance IPC, logging, preferences, recovery, recent documents, desktop integration and ready-made dialogs in `app.ui` |
| `uic` | Themed controls, layout, navigation, typography, icons, overlays, data views, rich text and optional native HTML |
| `ui` | Window and frame loop, view contract, layout, focus, events, animation, drawing, image presentation, portable UI shaders, storage and test backends |
| `gpu` | Window/device APIs, render targets, graphics and compute pipelines for custom rendering |
| `update`, `signed`, `license` | Signed release feeds, download and staging, install strategies and optional entitlement checks |
| `std` | Files, serialization, collections, allocators, processes, workers, channels, time and diagnostics |

`app` pulls in `uic` → `ui` → `gpu`, plus `update` and `license` with `signed`. Import each module used in source. Aliasing `app.ui` as `app_ui` avoids a collision with `ui`. A package dependency alone enables no update service, license requirement or network access.

## Assemble one working path

1. Keep the entry point responsible for arguments, runtime and exit status. Parse headless commands before opening a window. Separate durable domain state and commands from the view, platform services and disk format. Keep long-lived edit buffers and selections in view state. Start with one action whose visible result survives the next frame.
2. For a simple window, implement `ui.View` and use `ui.run` with `ui.AppConfig.default`. For integrated startup use `app.lifecycle.Config` with a stable app ID, display name and version. `app.lifecycle.run` is the convenience path. Prefer explicit `start` / `shutdown` when you need runtime handles, settings before the first frame or a visible backend error.
3. On `StartResult.Secondary` exit successfully. On `Ready` retain the runtime, defer `app.lifecycle.shutdown`, bind the rotating sink via `ctx.log_sink`, and construct the view from the runtime directories and loaded state. Match `AppConfig.storage_id` to the stable app ID. Apply the initial theme before `ui.run`. Report startup failures and return a failing exit code. For single-instance apps, process the initial arguments and poll `runtime.instance_guard` for forwarded requests using the same validation and dirty-document handling.
For long text use `.wrap()` on a label inside a container with a real width (labels run on one line otherwise), and `ui.stick_to_bottom(ui.scroll_y(id))` for chats and logs.

4. Keep `render` fast. It can run many times without a user action. Start expensive work once on a command or state transition. Give a worker its own scratch storage and immutable input. Communicate progress, cancellation and owned results through a channel or synchronized snapshot. Drain bounded work on the UI thread, reject stale results by job or document ID and redraw when something changes. Never pass a frame pointer across threads.
5. Tear down in reverse ownership order. Stop accepting actions, finish or cancel writes, signal and join workers, destroy retained controls and graphics resources, shut down the runtime, then release backing allocators. Keep shutdown reachable on window close, failed initialization and restart.

## Verify the product

- Run `vmm check`, `vmm build` and `vmm test`. Use `vmm dev` for supported hot reload workflows and `vmm run` for an actual launch. A clean type check alone cannot show whether a control is reachable.
- Test the domain command independently. For interaction tests create `ui.backend.NullBackend`, `ui.cx.Cx` and `ui.draw.DrawList`. Step once with `ui.step_frame` to populate hit regions. Find a stable ID with `cx.rect_of`, enqueue mouse down/up or key events, step again and assert the resulting state and layout. Use distinct frames for a drag. Exercise cancel as well as commit.
- Render representative states using `ui.backend.software.SoftwareSurface` and inspect its RGBA8 data or capture the native window. Inspect normal and narrow sizes, long labels, empty and populated data, errors, focus, scrolling, modal layering, scaling and the themes the product supports. Verify the requested reference visually. A null backend exercises behavior only.
- For startup smoke tests use isolated data directories and a bounded frame count via `AppConfig.max_frames`. Keep that limit out of normal launches. Test the actual GPU path where required. Report exactly which backends, platforms and release paths ran.
