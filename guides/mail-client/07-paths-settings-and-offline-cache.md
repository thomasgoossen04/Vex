# Local Storage: OS Paths, Layered Settings & Offline Mail Cache

A quick prototype writes `config.toml` and `mail.db` into the current working directory. On a real
desktop operating system, that breaks immediately:
- When a user launches Postbox from the macOS Dock, Windows Start Menu, or a Linux `.desktop`
  shortcut, the current working directory might be `/` or `C:\Program Files\Postbox` (read-only!).
- Backup tools (Time Machine, Borg, Windows Backup) expect **cache** files to be separable from
  **user data** and **config** files so they don't waste gigabytes backing up re-downloadable email
  caches.
- Power users on USB drives want **portable mode** where everything stays in a folder next to the
  executable.

---

## 1. Per-OS directories & portable mode (`app.paths`)

`app.paths.resolve("postbox", alloc)` follows every platform's native standard automatically:

| Directory | Linux (XDG) | macOS | Windows |
|-----------|-------------|-------|---------|
| `config` | `$XDG_CONFIG_HOME/postbox` (`~/.config/postbox`) | `~/Library/Application Support/postbox` | `%APPDATA%\postbox` |
| `data` | `$XDG_DATA_HOME/postbox` (`~/.local/share/postbox`) | `~/Library/Application Support/postbox` | `%APPDATA%\postbox` |
| `cache` | `$XDG_CACHE_HOME/postbox` (`~/.cache/postbox`) | `~/Library/Caches/postbox` | `%LOCALAPPDATA%\postbox\cache` |
| `logs` | `<data>/logs` | `~/Library/Logs/postbox` | `%LOCALAPPDATA%\postbox\logs` |
| `machine_config` | `/etc/postbox` (read-only) | `/Library/Application Support/postbox` | `%PROGRAMDATA%\postbox` |

**Portable mode**: if an empty file named `portable` (or `.portable`) sits beside the running
executable, `paths.resolve` redirects every directory into `<exe_dir>/data/{config,data,cache,logs,temp}`
with zero code changes in your app.

---

## 2. Layered typed settings (`app.settings`)

Mail clients have dozens of preferences (sync interval, block remote images, signature, theme) AND
corporate customers often need IT administrators to lock down security settings (for example,
forcing `block_remote_images = true` or forbidding plaintext IMAP).

`app.settings.Store<T>` solves all four requirements in one generic struct:
1. **Typed `@schema` + TOML**: define a plain Vex struct; `app.settings` decodes and encodes TOML
   automatically without hand-written parsers.
2. **Versioned schema migrations**: every saved file writes `schema_version = N`. When a user
   upgrades Postbox and an older `settings.toml` is loaded, your migration hook runs once to upgrade
   renamed or restructured fields cleanly.
3. **Read-only admin policy layer**: after loading `<config>/settings.toml`, `app.settings` overlays
   `<machine_config>/policy.toml` (if present). The user's `save()` never touches `policy.toml`, so
   IT policies always win on load and reload.
4. **Atomic writes & external hot-reload**: `save()` uses `fs.write_file_atomic`, and
   `reload_if_changed()` checks the file's modification timestamp and fires your `on_change`
   callback if the user edited `settings.toml` in a text editor!

---

## 3. Offline mail cache with `std.kv`

A desktop mail client must open instantaneously even on an airplane with no Wi-Fi. Store downloaded
headers and bodies in an embedded transactional `std.kv` database at `<paths.cache>/mailbox.kv` (or
`<paths.data>/mailbox.kv` if you want local-only archives included in user backups).

Here is a runnable example combining `app.paths`, `app.settings` (with a v1→v2 migration and a
read-only admin policy forcing `block_remote_images = true`), and a `std.kv` offline message cache:

```vex
module postbox_storage;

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

struct MailSettings {
    string theme;
    int sync_interval_secs;
    bool block_remote_images;
}

/// Migrates v1 `poll_minutes` into v2 `sync_interval_secs`.
void migrate_settings(u32 from_ver, toml.Value* raw, mut MailSettings* out) {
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

    // 1. Resolve portable directories in a temporary root for this test.
    mut builder.StringBuilder rb = builder.create(&mut arena);
    _ = path.join(&mut rb, fs.temp_dir(), "postbox-storage-guide");
    string root = rb.finish();
    paths.Paths dirs = paths.resolve_portable("postbox", root, &mut arena);
    dirs.ensure_all().unwrap();

    // 2. Write a legacy v1 user settings file + an IT admin policy file.
    mut builder.StringBuilder ub = builder.create(&mut arena);
    _ = path.join(&mut ub, dirs.config, "settings.toml");
    string user_path = ub.finish();
    fs.write_file(user_path, str.as_bytes("schema_version = 1\ntheme = \"nord\"\npoll_minutes = 5\nblock_remote_images = false\n")).unwrap();

    fs.make_dir_all(dirs.machine_config).unwrap();
    mut builder.StringBuilder pb = builder.create(&mut arena);
    _ = path.join(&mut pb, dirs.machine_config, "policy.toml");
    string policy_path = pb.finish();
    fs.write_file(policy_path, str.as_bytes("block_remote_images = true\n")).unwrap();

    // 3. Load: v1 migrates to 300s AND admin policy overrides block_remote_images -> true!
    MailSettings defs = MailSettings { theme: "geist_dark", sync_interval_secs: 60, block_remote_images: true };
    mut settings.Store<MailSettings> st = settings.load<MailSettings>(
        user_path, policy_path, defs, 2, migrate_settings, &mut arena
    ).unwrap();
    assert_eq(st.value.theme, "nord");
    assert_eq(st.value.sync_interval_secs, 300);
    assert_eq(st.value.block_remote_images, true);

    // 4. Cache a fetched message offline in std.kv under paths.cache.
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

Next, let's make sure Postbox **never** loses an unsaved draft if the battery dies or the app
crashes, and produces actionable logs and opt-in crash reports
([Draft Recovery, Crash Reports & Logging](guide:mail-client/draft-recovery-crash-reports-and-logging)).
