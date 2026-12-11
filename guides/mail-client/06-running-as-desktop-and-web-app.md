# One Codebase, Two Targets: Native Desktop & Web-Based Mail Client

A unique superpower of Vex's `ui` package is that **the exact same `ui.View`** compiles to:
1. A **native desktop executable** (GPU-accelerated via Vulkan / Metal / DirectX 12 / OpenGL, with
   automatic fallback to the CPU `SoftwareBackend`).
2. A **web-based application** using either **`Renderer.WebSsr`** (interactive server-side rendering
   with gzipped DOM chunk patches) or **`Renderer.WebStatic`** (zero-server WebAssembly bundle).

For a mail client, however, there is one **crucial networking constraint** every engineer must
understand before choosing between Web SSR and Web Static.

---

## 1. The browser sandbox constraint for email

Web browsers **cannot open raw TCP sockets** to IMAP port 993 or SMTP port 465. They can only speak
HTTP(S) and WebSockets. That gives Postbox three clean deployment architectures:

```mermaid
flowchart LR
    subgraph DESKTOP["1. Native Desktop (Renderer.Auto)"]
        D_UI["PostboxView (GPU/Software)"] -->|Direct TLS| IMAP1["IMAP 993 / SMTP 465 / JMAP 443"]
    end

    subgraph SSR["2. Webmail via WebSsr (Renderer.WebSsr)"]
        BROWSER["Browser (HTML + tiny JS morph)"] <-->|HTTPS chunk patches| SERVER["Postbox Vex Server"]
        SERVER -->|Direct TLS| IMAP2["IMAP 993 / SMTP 465 / JMAP 443"]
    end

    subgraph WASM["3. Static Webmail (Renderer.WebStatic WASM)"]
        WASM_UI["PostboxView.wasm in Browser"] -->|HTTPS fetch| JMAP["JMAP Server / Web Proxy"]
    end
```

### Which web mode should you choose?

- **Use `Renderer.WebSsr` for universal IMAP/SMTP webmail**: because `PostboxView` executes on your
  Vex server, it can connect directly to *any* standard IMAP and SMTP server over `std.net` +
  `std.tls`! The browser receives instant HTML + tiny gzipped DOM patches on every click or keystroke
  (and shows an automatic reconnect banner if the user's Wi-Fi drops).
- **Use `Renderer.WebStatic` (`vmm build --target wasm --release`) for zero-server JMAP webmail**:
  the entire UI compiles to WebAssembly (`index.html` + `postbox.wasm`) that runs locally in the
  visitor's browser and talks directly to a JMAP HTTPS endpoint.

---

## 2. Switching renderers with `AppConfig`

You do not rewrite your UI to switch between desktop and web. You only change `ui.AppConfig.renderer`:

```vex no_run
module postbox_targets;

import std.core.*;
import std.os;
import ui;
import uic;

/// Picks Desktop GPU/Software by default, or Web SSR when `--web` is passed on the command line.
pub ui.AppConfig build_app_config() {
    mut ui.AppConfig cfg = ui.AppConfig.default("Postbox");
    cfg.storage_id = "postbox";
    cfg.theme = some(uic.geist_dark());

    for (arg in os.args()) {
        if (arg == "--web") {
            cfg.renderer = ui.Renderer.WebSsr;
            cfg.web_port = 8080;
        } else if (arg == "--export-wasm") {
            cfg.renderer = ui.Renderer.WebStatic;
            cfg.web_out_path = "dist/web";
        }
    }
    return cfg;
}
```

---

## 3. Portable UI state with `ui.store`

A mail client remembers small UI preferences everywhere it runs: which folder was last open, whether
the reading pane is collapsed, or the user's chosen theme (`"geist_dark"` vs `"geist_light"`).

`ui.store` gives you the exact same key-value API on **every** backend:
- **`store.local()`**: backed by a `std.kv` file in your user data directory on native desktop, and
  `window.localStorage` in the browser (`WebStatic`).
- **`store.session()`**: in-memory `std.kv` on native desktop, and `window.sessionStorage` in the
  browser (survives a page reload, clears when the tab closes).

And when you use `app.lifecycle.start` (Lesson 12), it automatically calls
`ui.store.set_data_dir(paths.data)` so `ui.store.local()` automatically respects portable mode!

```vex
module postbox_store;

import std.fs;
import std.mem.arena_allocator.ArenaAllocator;
import std.mem.heap_allocator.HeapAllocator;
import std.path;
import std.string.builder;
import ui.store;
import ui.store.Store;

int main() {
    mut HeapAllocator heap = HeapAllocator {};
    mut ArenaAllocator arena = ArenaAllocator { child: &mut heap };
    defer arena.destroy();

    mut builder.StringBuilder sb = builder.create(&mut arena);
    _ = path.join(&mut sb, fs.temp_dir(), "postbox-ui-store-guide.kv");
    string kv_path = sb.finish();
    _ = fs.remove(kv_path);

    mut Store* prefs = store.open_file(kv_path);
    defer prefs.close();

    bool ok1 = prefs.set("theme", "nord");
    bool ok2 = prefs.set_i64("active_folder", 2);
    bool ok3 = prefs.set_bool("compact_list", true);
    assert(ok1 && ok2 && ok3);

    assert_eq(prefs.get_i64("active_folder", 0), 2);
    assert_eq(prefs.get_bool("compact_list", false), true);
    return 0;
}
```

For small UI preferences, `ui.store` is ideal. For structured, human-editable configuration files
with schema migrations and enterprise IT policies, we use `app.paths` and `app.settings` — the topic
of the next lesson ([Paths, Layered Settings & Offline Cache](guide:mail-client/paths-settings-and-offline-cache)).
