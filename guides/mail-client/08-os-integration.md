# Part 8: Feeling Native (Single Instance, `mailto:` & `.eml`)

A real desktop mail app integrates with the OS around it:
- Clicking a `mailto:ada@example.com` link in a browser opens the **Compose** pane inside your
  *already running* Postbox window instead of spawning a second process that fights over `mailbox.kv`.
- Double-clicking an `.eml` file opens it in Postbox and records it in recent files.
- Clicking a link in an email opens the default browser (`app.shell.open_url`), and **Show in
  Folder** on a saved attachment highlights it in the OS file manager
  (`app.shell.reveal_in_file_manager`).

---

## 1. Where the project grows

```text
postbox/
└── src/
    ├── main.vx
    ├── model.vx
    ├── mail_io.vx
    ├── sync/
    │   ├── client.vx
    │   └── outbox.vx
    ├── store/
    │   └── storage.vx
    ├── platform/
    │   ├── reliability.vx
    │   └── desktop.vx      ← NEW: single-instance IPC, recent .eml list, OS shell descriptors
    └── ui/
        └── shell.vx
```

---

## 2. How `app.instance`, `app.recent` and `app.shell` fit together

- **`app.instance.acquire`** takes a kernel file lock (`flock` / Win32 lock) and opens a local IPC
  socket/pipe. If Postbox is already running, the second process forwards its CLI args (`mailto:`
  URL or `.eml` path) to the primary process and exits `0`. The primary process calls
  `guard.poll(&mut arena)` each frame and opens Compose or loads the `.eml` file. If the primary
  ever crashes, the OS releases the lock automatically — no stale `.pid` files.
- **`app.recent`** keeps a deduplicated MRU list of recently opened `.eml` files or drafts.
- **`app.shell`** generates platform descriptors (`render_desktop_entry` for Linux XDG,
  `render_info_plist` for macOS, `render_windows_registry` for Windows `HKCU`) and provides
  per-user helpers (`register_desktop_entry`, `set_start_at_login`, `install_per_user`).

---

## 3. Building and testing `src/platform/desktop.vx`

```vex
module postbox.platform.desktop;

import std.fs;
import std.mem.arena_allocator.ArenaAllocator;
import std.mem.heap_allocator.HeapAllocator;
import std.path;
import std.string as str;
import std.string.builder;
import app.instance;
import app.recent;
import app.shell;

int main() {
    mut HeapAllocator heap = HeapAllocator {};
    mut ArenaAllocator arena = ArenaAllocator { child: &mut heap };
    defer arena.destroy();

    mut builder.StringBuilder db = builder.create(&mut arena);
    _ = path.join(&mut db, fs.temp_dir(), "postbox-shell-guide");
    string dir = db.finish();
    fs.make_dir_all(dir).unwrap();

    // 1. Primary instance acquires the lock & IPC endpoint.
    string[1] empty_args = [];
    mut instance.Role r1 = instance.acquire(dir, "postbox-guide", empty_args[0..0], &mut arena).unwrap();
    match (&mut r1) {
        instance.Role.Primary { guard } => {
            defer guard.close();

            // 2. OS launches a second copy for a mailto: link and an .eml file.
            string[2] incoming = ["mailto:ada@example.com?subject=Hello", "/tmp/invoice.eml"];
            instance.Role r2 = instance.acquire(dir, "postbox-guide", &incoming, &mut arena).unwrap();
            match (r2) {
                instance.Role.Secondary => {}
                instance.Role.Primary => { panic("expected Secondary"); }
            }

            // 3. Primary polls and receives both arguments cleanly.
            string[] got = guard.poll(&mut arena);
            assert_eq(got.len, 2);
            assert_eq(got[0], "mailto:ada@example.com?subject=Hello");
            assert_eq(got[1], "/tmp/invoice.eml");
        }
        instance.Role.Secondary => { panic("expected Primary"); }
    }

    // 4. Track recently opened .eml files (deduplicated MRU).
    recent.record(dir, "/tmp/invoice.eml", "invoice.eml", 10, &mut arena).unwrap();
    recent.Item[] recents = recent.load(dir, &mut arena).unwrap();
    assert_eq(recents.len, 1);

    // 5. Generate Linux .desktop and macOS Info.plist descriptors for .eml and mailto:.
    shell.FileAssoc[1] assocs = [shell.FileAssoc {
        extension: ".eml",
        mime_type: "message/rfc822",
        description: "Email Message",
    }];
    shell.Shortcut sc = shell.Shortcut {
        app_id: "postbox",
        name: "Postbox",
        exe_path: "/opt/postbox/postbox",
        url_scheme: "mailto",
        file_assocs: &assocs,
    };
    string desktop = shell.render_desktop_entry(&sc, &mut arena);
    assert(str.contains(desktop, "message/rfc822;x-scheme-handler/mailto;"));

    string plist = shell.render_info_plist(&sc, "com.example.postbox", "1.0.0", &mut arena);
    assert(str.contains(plist, "<string>eml</string>"));
    assert(str.contains(plist, "<string>mailto</string>"));
    return 0;
}
```

---

## Architecture note: keep OS integration testable

Notice we didn't have to install anything on your host OS to verify single-instance IPC, MRU
recents, or `.desktop`/`Info.plist` generation. Passing a directory into `desktop.vx` keeps OS
integration fast and safe to test in `vmm test`.

Next: let's add commercial distribution features — offline-verifiable licenses and safe
self-updating — in [Part 9: Licensing, Entitlements & Safe Self-Updating](guide:mail-client/licensing-and-self-updates).
