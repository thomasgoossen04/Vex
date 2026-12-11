# Part 7: Never Lose a Draft (Recovery, Logs & Crash Reports)

Users forgive a rare crash; they never forgive losing a long email they were writing when it
happened. Now that Postbox has real mail and local storage, we start a `src/platform/` directory for
desktop reliability and OS plumbing — keeping it completely separate from mail logic and UI layout.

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
    │   └── reliability.vx  ← NEW: draft autosave journals, rotating logs, crash reports
    └── ui/
        └── shell.vx
```

---

## 2. Three small building blocks from `pkgs/app`

1. **Autosave journals (`app.recovery`)**: While the user types in the composer, call
   `recovery.autosave(...)` every ~15 seconds. It writes to a temp file, flushes to disk, and
   atomically renames over the journal — never half-written. Clear the journal on **Send** or
   **Discard** (`recovery.clear_journal`). On next launch, any leftover journals from
   `recovery.list_recoverable(...)` are shown in `app.ui.recovery_panel`.
2. **Rotating logs (`app.log.RotatingFileSink`)**: Writes timestamped logs to `<logs>/postbox.log`,
   rotates old files automatically so disk usage stays bounded, and keeps the last 64 lines in a
   ring buffer (`sink.recent_text(...)`) for crash reports.
3. **Opt-in crash reports (`app.crash`)**: `crash.install(...)` hooks OS crash signals/exceptions
   with zero heap allocation. On the next boot, `crash.pending_reports(...)` feeds
   `app.ui.crash_report_prompt` so the user can inspect and **opt in** before uploading
   (`crash.upload_report`) or dismissing (`crash.dismiss_report`).

---

## 3. Building and testing `src/platform/reliability.vx`

```vex
module postbox.platform.reliability;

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

    // 1. Rotating log sink with an in-memory tail for crash reports.
    mut app_log.RotatingFileSink sink = app_log.open(dir, "postbox", 4096, 3, &mut heap).unwrap();
    defer sink.close();
    sink.write(log.Level.Info, "sync", "Connected to imap.example.com");
    sink.write(log.Level.Error, "compose", "Simulated unexpected state");
    string tail = sink.recent_text(&mut arena);
    assert(str.contains(tail, "Connected to imap.example.com"));

    // 2. Autosave an in-progress draft (simulating a crash before Send).
    recovery.autosave(
        dir, "draft-99", "Re: Q4 Roadmap", "", str.as_bytes("Here are my detailed notes..."), &mut arena
    ).unwrap();

    // 3. Write a crash report containing the recent log tail.
    string rep_path = crash.write_report(dir, "Postbox", "1.0.0", "panic: test", tail, &mut arena).unwrap();

    // 4. On next launch: recover the unsaved draft and surface the pending crash report.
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

---

## Architecture note: isolate cross-cutting plumbing

Notice how `reliability.vx` doesn't know anything about IMAP, SMTP, or three-pane layouts. Grouping
cross-cutting desktop concerns under `src/platform/` keeps your core mail modules small and
readable.

Next: let's make Postbox feel native to the OS with single-instance `mailto:` links and `.eml`
file handling in [Part 8: Feeling Native (Single Instance, `mailto:` & `.eml`)](guide:mail-client/os-integration).
