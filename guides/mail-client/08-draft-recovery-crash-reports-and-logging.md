# Reliability: Crash-Safe Drafts, Autosave Recovery, Rotating Logs & Crash Reports

Users forgive a rare crash. Users **never** forgive losing a 40-minute email they were composing
when the crash happened. Building rock-solid reliability into Postbox requires four simple,
battle-tested patterns from `pkgs/app`.

---

## 1. Why naïve file writes corrupt data (and how atomic saves fix it)

When a naive program calls `fs.write_file("draft.eml", bytes)`:
1. The OS opens `"draft.eml"` with `O_TRUNC`, immediately erasing the old contents to 0 bytes.
2. It writes the new bytes into the kernel page cache (not yet on disk!).
3. If the process crashes or power fails between step 1 and the disk flush, the user is left with a
   0-byte or half-written file.

**Crash-safe saving (`fs.write_file_atomic` and `app.recovery.save_safe`)** eliminates that window:
1. Optionally copies the existing file to `<path>.bak` (`keep_backup = true`).
2. Writes the complete new contents to a sibling temporary file in the same directory.
3. Calls `fsync` (`FlushFileBuffers` on Windows / `F_FULLFSYNC` on macOS) so the bytes hit stable
   storage.
4. Atomically renames the temporary file over the target (`rename` / `MoveFileExW`), then syncs the
   parent directory.

At every microsecond, the target file is either the complete old version or the complete new
version — never truncated, never half-written.

---

## 2. Per-draft autosave journals (`app.recovery`)

While the user is typing a reply, Postbox periodically writes an **autosave journal** under
`<paths.data>/recovery/<doc_id>.journal.json`:
- Call `recovery.autosave(dirs.data, draft_id, subject, orig_path, bytes, alloc)` every ~15 seconds
  or on typing idle.
- When the user clicks **Send** or **Discard**, call `recovery.clear_journal(dirs.data, draft_id, alloc)`.
- On the next startup, call `recovery.list_recoverable(dirs.data, alloc)`. If any journals remain,
  the previous session did not exit cleanly — display **`app.ui.recovery_panel`** so the user can
  restore every unsaved draft with one click!

---

## 3. Rotating logs with an in-memory tail (`app.log`)

Unbounded log files eventually fill a user's disk. `app.log.RotatingFileSink` implements
`std.log.Sink`:
- Writes ISO-8601 timestamped lines to `<paths.logs>/postbox.log`.
- Automatically rotates `postbox.log` → `postbox.log.1` → `postbox.log.2` ... whenever the active
  file exceeds `max_bytes` (default 5 MiB, keeping 5 backups).
- Keeps a 64-line **in-memory ring buffer** (`sink.recent_text(alloc)`) so crash reports can attach
  the last 64 log events without re-reading disk.

---

## 4. OS crash handlers & opt-in reporting (`app.crash`)

`crash.install(dirs.logs, "Postbox", "1.0.0", alloc)` registers:
- **`sigaction`** for `SIGSEGV`, `SIGABRT`, `SIGFPE`, `SIGILL`, and `SIGBUS` on Linux/macOS (with
  `backtrace_symbols_fd` where available), writing directly via async-signal-safe `open`/`write`
  with **zero heap allocation**.
- **`SetUnhandledExceptionFilter`** on Windows.

On the next launch, `crash.pending_reports(dirs.logs, alloc)` finds any report saved by the prior
crash. Show **`app.ui.crash_report_prompt`** so the user can inspect and **opt in** to uploading it
(`crash.upload_report(url, &report, http_opts, alloc)`) or dismiss it (`crash.dismiss_report`).
Never upload crash reports silently without consent — especially in a mail client!

```vex
module postbox_reliability;

import std.fs;
import std.log;
import std.mem.arena_allocator.ArenaAllocator;
import std.mem.heap_allocator.HeapAllocator;
import std.path;
import std.string as str;
import std.string.builder;
import app.crash;
import app.log as app_log;
import app.recovery;

int main() {
    mut HeapAllocator heap = HeapAllocator {};
    mut ArenaAllocator arena = ArenaAllocator { child: &mut heap };
    defer arena.destroy();

    mut builder.StringBuilder db = builder.create(&mut arena);
    _ = path.join(&mut db, fs.temp_dir(), "postbox-rel-guide");
    string dir = db.finish();
    fs.make_dir_all(dir).unwrap();

    // 1. Rotating log sink with in-memory tail.
    mut app_log.RotatingFileSink sink = app_log.open(dir, "postbox", 4096, 3, &mut heap).unwrap();
    defer sink.close();
    sink.write(log.Level.Info, "sync", "Connected to imap.example.com");
    sink.write(log.Level.Error, "compose", "Simulated unexpected state");
    string tail = sink.recent_text(&mut arena);
    assert(str.contains(tail, "Connected to imap.example.com"));

    // 2. Autosave an unsaved draft (simulating a crash before Send).
    recovery.autosave(
        dir, "draft-99", "Re: Q4 Roadmap", "", str.as_bytes("Here are my detailed notes..."), &mut arena
    ).unwrap();

    // 3. Record a crash report containing the recent log tail.
    string rep_path = crash.write_report(dir, "Postbox", "1.0.0", "panic: test", tail, &mut arena).unwrap();

    // 4. On next launch: discover both the unsaved draft AND the pending crash report.
    recovery.Entry[] drafts = recovery.list_recoverable(dir, &mut arena).unwrap();
    assert_eq(drafts.len, 1);
    assert_eq(drafts[0].title, "Re: Q4 Roadmap");
    assert_eq(str.from_bytes(drafts[0].content), "Here are my detailed notes...");
    recovery.clear_journal(dir, "draft-99", &mut arena).unwrap();

    crash.Report[] reports = crash.pending_reports(dir, &mut arena).unwrap();
    assert(reports.len >= 1);
    crash.dismiss_report(rep_path).unwrap();
    return 0;
}
```

Next, let's integrate Postbox with the operating system: single-instance `mailto:` forwarding,
`.eml` file associations, recent documents, and autostart
([Single Instance & OS Shell Integration](guide:mail-client/single-instance-and-os-shell-integration)).
