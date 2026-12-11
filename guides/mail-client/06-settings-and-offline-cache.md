# Part 6: OS Paths, Settings & Offline Cache

A prototype writes `config.toml` and `mailbox.kv` into the current working directory. On a real
desktop, that breaks as soon as a user launches Postbox from the Dock, Start Menu, or a read-only
install folder.

In this part, we create `src/store/storage.vx` to own all persistent disk state:
1. **Per-OS directories & portable mode** (`app.paths`)
2. **Typed TOML settings** with schema migrations and IT admin policy overlays (`app.settings`)
3. **An offline mail cache** (`std.kv`) so Postbox opens instantaneously with no Wi-Fi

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
    │   └── storage.vx  ← NEW: OS paths, layered settings, std.kv offline cache
    └── ui/
        └── shell.vx
```

---

## 2. How `app.paths` and `app.settings` work

- **`app.paths.resolve("postbox", alloc)`** resolves the right native locations automatically:
  XDG (`~/.config/postbox`, `~/.local/share/postbox`, `~/.cache/postbox`) on Linux, `~/Library/...`
  on macOS, and `%APPDATA%` / `%LOCALAPPDATA%` on Windows. Drop an empty file named `portable` next
  to the executable and every path redirects into `<exe_dir>/data/` with zero code changes.
- **`app.settings.Store<T>`** encodes and decodes a plain Vex struct to TOML via `@schema`,
  runs a migration hook when `schema_version` increases, overlays a read-only
  `<machine_config>/policy.toml` (so corporate IT can lock `block_remote_images = true`), and saves
  atomically.

---

## 3. Building `src/store/storage.vx`

This runnable module resolves directories, migrates a v1 settings file to v2, applies a read-only
admin policy overlay, and caches a message offline in `std.kv`:

```vex
module postbox.store.storage;

import std.core.*;
import std.fs;
import std.kv;
import std.kv.TableDef;
import std.mem.arena_allocator.ArenaAllocator;
import std.mem.heap_allocator.HeapAllocator;
import std.path;
import std.string as str;
import std.string.builder;
import std.toml;
import app.paths;
import app.settings;

pub struct MailSettings {
    pub string theme;
    pub int sync_interval_secs;
    pub bool block_remote_images;
}

/// Upgrades v1 `poll_minutes` to v2 `sync_interval_secs`.
pub void migrate_settings(u32 from_ver, toml.Value* raw, mut MailSettings* out) {
    if (from_ver < 2) {
        Option<i64> mins = raw.get("poll_minutes").as_i64();
        if (mins.is_some()) {
            out.sync_interval_secs = (mins.unwrap() * 60) as int;
        }
    }
}

int main() {
    mut HeapAllocator heap = HeapAllocator {};
    mut ArenaAllocator arena = ArenaAllocator { child: &mut heap };
    defer arena.destroy();

    // 1. Resolve portable directories in a temp root for testing.
    mut builder.StringBuilder rb = builder.create(&mut arena);
    _ = path.join(&mut rb, fs.temp_dir(), "postbox-storage-guide");
    string root = rb.finish();
    paths.Paths dirs = paths.resolve_portable("postbox", root, &mut arena);
    dirs.ensure_all().unwrap();

    // 2. Simulate an older v1 user config + an IT admin policy file.
    mut builder.StringBuilder ub = builder.create(&mut arena);
    _ = path.join(&mut ub, dirs.config, "settings.toml");
    string user_path = ub.finish();
    fs.write_file(
        user_path,
        str.as_bytes("schema_version = 1\ntheme = \"nord\"\npoll_minutes = 5\nblock_remote_images = false\n")
    ).unwrap();

    fs.make_dir_all(dirs.machine_config).unwrap();
    mut builder.StringBuilder pb = builder.create(&mut arena);
    _ = path.join(&mut pb, dirs.machine_config, "policy.toml");
    string policy_path = pb.finish();
    fs.write_file(policy_path, str.as_bytes("block_remote_images = true\n")).unwrap();

    // 3. Load: v1 migrates to 300s AND admin policy forces block_remote_images = true.
    MailSettings defs = MailSettings { theme: "geist_dark", sync_interval_secs: 60, block_remote_images: true };
    mut settings.Store<MailSettings> st = settings.load<MailSettings>(
        user_path, policy_path, defs, 2, migrate_settings, &mut arena
    ).unwrap();
    assert_eq(st.value.theme, "nord");
    assert_eq(st.value.sync_interval_secs, 300);
    assert_eq(st.value.block_remote_images, true);

    // 4. Store and read back a cached message in std.kv under paths.cache.
    mut builder.StringBuilder kb = builder.create(&mut arena);
    _ = path.join(&mut kb, dirs.cache, "mailbox.kv");
    string db_path = kb.finish();
    _ = fs.remove(db_path);

    mut kv.Db db = kv.open(&mut heap, db_path, kv.default_options()).unwrap();
    defer db.close();

    TableDef<string, string> msgs = kv.define<string, string>("messages", kv.string_codec(), kv.string_codec());
    mut kv.WriteTxn wtx = db.begin_write().unwrap();
    var tbl = wtx.open_table(msgs).unwrap();
    wtx.put(tbl, "INBOX:4821", "From: ada@example.com\r\nSubject: Offline!\r\n\r\nCached locally.").unwrap();
    wtx.commit().unwrap();

    mut kv.ReadTxn rtx = db.begin_read().unwrap();
    defer rtx.end();
    var rtbl = rtx.table(msgs).unwrap();
    Option<string> cached = rtx.get(rtbl, "INBOX:4821").unwrap();
    assert(cached.is_some());
    assert(str.contains(cached.unwrap(), "Cached locally."));
    return 0;
}
```

Call `st.reload_if_changed(&mut arena)` periodically if you want edits made to `settings.toml` in
an external text editor to take effect live.

---

## Architecture note: one module owns the disk

By centralizing paths, settings, and `std.kv` inside `src/store/`, no other module hardcodes file
paths or touches raw TOML. And because `paths.resolve_portable` works in any temp directory, your
entire storage layer stays 100% unit-testable.

Next: let's make sure Postbox never loses an unsaved draft if the app crashes or the battery dies
in [Part 7: Never Lose a Draft (Recovery, Logs & Crash Reports)](guide:mail-client/draft-recovery-logs-and-crashes).
