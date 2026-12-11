# Desktop Integration: Single Instance, `mailto:` Links, `.eml` Files & Autostart

A great desktop mail client feels native to the operating system:
- Clicking `mailto:support@acme.example?subject=Help` in a web browser opens a **Compose** pane in
  your already-running Postbox window.
- Double-clicking an `.eml` file opens it in Postbox instead of spawning a second competing process
  that fights over the `std.kv` mailbox lock.
- Clicking an external link in an email opens the user's default browser (`app.shell.open_url`),
  and clicking **Show in Folder** on a saved attachment highlights it in the OS file manager
  (`app.shell.reveal_in_file_manager`).

---

## 1. How single-instance forwarding works (`app.instance`)

When the OS launches Postbox to handle a `mailto:` URL or `.eml` file, it simply spawns a **new
process** with the URL or file path in `os.args()`. `app.instance.acquire` coordinates the two
processes with zero race conditions:

```mermaid
sequenceDiagram
    participant OS as OS Shell (Browser / File Manager)
    participant P2 as New Postbox Process (Secondary)
    participant P1 as Running Postbox (Primary)

    Note over P1: Holds exclusive flock on instance.lock<br/>Listening on AF_UNIX socket / Win32 Named Pipe
    OS->>P2: Launch: postbox "mailto:ada@example.com"
    P2->>P2: try_lock_exclusive(instance.lock) -> false!
    P2->>P1: IPC send: "mailto:ada@example.com\n"
    P2->>P2: Returns Role.Secondary -> exits 0 immediately
    Note over P1: guard.poll() returns ["mailto:ada@example.com"]<br/>Opens Compose pane pre-filled with To: ada@example.com
```

Because `try_lock_exclusive` is kernel-enforced, if the primary process ever crashes, the OS
releases the file lock automatically — there are **never** stale `.pid` files blocking the next
launch!

---

## 2. Shell registration across Linux, macOS, and Windows (`app.shell`)

Every desktop OS registers file associations and custom URL schemes differently:
- **Linux**: an XDG `.desktop` file under `~/.local/share/applications/<app_id>.desktop` with
  `MimeType=message/rfc822;x-scheme-handler/mailto;` (plus `xdg-mime default`), and
  `~/.config/autostart/<app_id>.desktop` for start-at-login.
- **macOS**: `CFBundleDocumentTypes` and `CFBundleURLTypes` inside `Postbox.app/Contents/Info.plist`,
  and `~/Library/LaunchAgents/<app_id>.plist` for start-at-login.
- **Windows**: per-user registry keys under `HKCU\Software\Classes\.eml` and
  `HKCU\Software\Classes\mailto` (no administrator elevation required!), plus an "Apps & features"
  entry under `HKCU\Software\Microsoft\Windows\CurrentVersion\Uninstall\<app_id>`.

`app.shell` provides pure template generators (`render_desktop_entry`, `render_info_plist`,
`render_windows_registry`) as well as live per-user helpers (`register_desktop_entry`,
`set_start_at_login`, `install_per_user`, `uninstall_per_user`).

---

## 3. Testing single-instance forwarding, recent files & shell descriptors

```vex
module postbox_shell;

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

            // 2. Simulate OS launching a second copy for a mailto: link and an .eml file.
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

    // 4. Track recently opened .eml files / drafts (deduplicated MRU).
    recent.record(dir, "/tmp/invoice.eml", "invoice.eml", 10, &mut arena).unwrap();
    recent.Item[] recents = recent.load(dir, &mut arena).unwrap();
    assert_eq(recents.len, 1);

    // 5. Generate OS shell descriptors for .eml files and mailto: links.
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

Now that Postbox behaves like a first-class native citizen, let's add commercial licensing, trials,
and feature entitlements ([Licensing, Trials & Entitlements](guide:mail-client/licensing-trials-and-entitlements)).
