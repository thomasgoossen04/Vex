# Part 2: Splitting Data, State & UI Modules

Our single-file prototype works, which means we are ready to grow it. Before we bolt on search,
saved preferences, and webmail support, notice that `src/main.vx` is already mixing three different
jobs: **mail data**, **UI rendering**, and **app startup**.

In Vex, every file is a module whose path matches its `module` declaration (`src/model.vx` →
`module postbox.model;`). Splitting along clear responsibilities keeps compile times fast, makes
logic testable without opening a window, and prevents circular dependencies.

---

## 1. Where the project grows

```text
postbox/
├── vmm.toml
└── src/
    ├── main.vx         ← thin entry point (CLI flags + ui.run)
    ├── model.vx        ← NEW: pure data structs & state helpers
    └── ui/
        └── shell.vx    ← NEW: PostboxView split into focused pane functions
```

Notice the **one-way dependency rule**:
`main` → `ui.shell` → `model`.
`model` imports **zero** UI packages, so every later module (MIME parser, IMAP sync, offline cache)
can share `model` cleanly without pulling in graphics.

---

## 2. Extract pure data into `src/model.vx`

Move `MailItem`, folder IDs, and pure helpers like search filtering and unread counting into
`src/model.vx`. Because it has no UI dependencies, you can unit-test it directly:

```vex
module postbox.model;

import std.string as str;

pub enum Folder {
    Inbox,
    Sent,
    Drafts,
    Trash,
}

pub struct MailItem {
    pub string uid;
    pub Folder folder;
    pub string from;
    pub string subject;
    pub string body;
    pub bool unread;
}

pub usize unread_count(MailItem[] items, Folder folder) {
    mut usize n = 0;
    for (m in items) {
        if (m.folder == folder && m.unread) n += 1;
    }
    return n;
}

pub bool matches_query(MailItem* m, string query) {
    if (query.len == 0) return true;
    return str.contains(m.subject, query) || str.contains(m.from, query);
}

int main() {
    MailItem[2] msgs = [
        MailItem { uid: "1", folder: Folder.Inbox, from: "claire@studio.example", subject: "Launch", body: "Hi", unread: true },
        MailItem { uid: "2", folder: Folder.Sent, from: "me@studio.example", subject: "Re: Launch", body: "On it", unread: false },
    ];
    assert_eq(unread_count(&msgs, Folder.Inbox), 1);
    assert_eq(unread_count(&msgs, Folder.Sent), 0);
    assert(matches_query(&msgs[0], "claire"));
    assert(!matches_query(&msgs[0], "invoice"));
    return 0;
}
```

---

## 3. Split `render()` into pane helpers in `src/ui/shell.vx`

In a real app, a single 400-line `render()` becomes hard to read fast. Move `PostboxView` into
`src/ui/shell.vx` and break `render()` into small private helpers — one per pane:

```vex ignore
module postbox.ui.shell;

import postbox.model;
import ui;
import ui.cx.Cx;
import ui.element.Element;
// ...

pub mut Element* render(mut PostboxView* self, mut Cx* cx) {
    return ui.row().full_size().children([
        render_sidebar(self, cx),
        render_message_list(self, cx),
        render_detail_pane(self, cx),
    ]);
}
```

Each pane function takes `(mut PostboxView* self, mut Cx* cx)` and returns `mut Element*`. When we
add banners in Part 10 (update bar, license status, draft recovery), they drop right into the top
of `render()` without touching any pane.

---

## 4. Run the same UI on Desktop and Web (`src/main.vx`)

Because `PostboxView` only talks to `ui` and `uic`, `src/main.vx` can launch the **exact same UI**
as a native desktop app or a webmail app just by changing `ui.AppConfig.renderer`:

- **`Renderer.Auto` (default)** — native desktop window (GPU with automatic software fallback).
- **`Renderer.WebSsr` (`--web`)** — runs `PostboxView` on a Vex HTTP server and streams tiny DOM
  patches to the browser. Because the code runs on the server, it can talk to **any IMAP/SMTP
  server** directly (browsers themselves cannot open raw TCP sockets).
- **`Renderer.WebStatic` (`--export-wasm`)** — compiles the UI to WebAssembly (`vmm build --target
  wasm --release`) for zero-server webmail talking to a JMAP HTTPS endpoint.

```vex no_run
module postbox.targets;

import std.core.*;
import std.os;
import ui;
import uic;

/// Picks Desktop GPU/Software by default, Web SSR with `--web`, or static WASM with `--export-wasm`.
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

## 5. Remember UI preferences everywhere with `ui.store`

Before we build full disk settings in Part 6, small UI state (last open folder, selected theme,
compact list toggle) belongs in `ui.store`. It uses a `std.kv` file on desktop and
`window.localStorage` in the browser with the same API:

```vex
module postbox.ui_prefs;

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

---

## Architecture note: one-way dependencies

Keeping `model` free of `ui` imports is the single highest-leverage habit in a large Vex project.
Every module we add next — MIME parsing, IMAP/JMAP sync, SMTP sending, and offline storage — will
depend on `model`, while `ui.shell` simply renders whatever is in `model`.

Next: let's replace our mock strings with real email parsing and MIME support in
[Part 3: Reading Real `.eml` Files & MIME](guide:mail-client/parsing-real-emails).
