# Part 4: Fetching Real Mail (IMAP & JMAP)

With our UI and MIME layer in place, it's time to pull real messages from a mail server. Most
providers speak **IMAP** (port 993 over TLS), while modern providers like Fastmail also support
**JMAP** (batched JSON over HTTPS, which also works from WASM).

Instead of scattering protocol code into `ui.shell`, we introduce a `src/sync/` directory that
hides both protocols behind one clean boundary.

---

## 1. Where the project grows

```text
postbox/
└── src/
    ├── main.vx
    ├── model.vx
    ├── mail_io.vx
    ├── sync/
    │   └── client.vx   ← NEW: IMAP + JMAP fetch & push behind one facade
    └── ui/
        └── shell.vx
```

---

## 2. Three rules that prevent 90% of mail sync bugs

1. **Always default to `mail.Security.Tls`** (implicit TLS, OS root certs verified automatically).
   Only use `Security.StartTls` for legacy port 143/587 servers and `Security.Plain` for local
   test servers.
2. **Store IMAP `UID`s, never sequence numbers.** Sequence numbers shift whenever a message is
   deleted; `UID`s stay fixed for the lifetime of a `UIDVALIDITY` generation. Use `uid_fetch`,
   `uid_store`, and `uid_move` — and if `UIDVALIDITY` changes, wipe that folder's cache and resync.
3. **Never block the UI thread.** Run `sync/client.vx` on a background thread (`std.thread.spawn`)
   that pushes `SyncEvent` updates into a `std.sync.Channel`, and poll `channel.try_recv()` from
   your UI. Use `IMAP IDLE` (not a polling timer) to get instant push notifications for new mail.

---

## 3. Unified IMAP & JMAP sync (`src/sync/client.vx`)

Both backends produce the exact same `MessageSummary` rows for the UI and local cache:

```vex no_run
module postbox.sync.client;

import std.core.*;
import std.mem.Allocator;
import std.time;
import mail;
import mail.imap;
import mail.jmap;

/// Lightweight row shared by the message list and offline cache.
pub struct MessageSummary {
    pub string uid;
    pub string from;
    pub string subject;
    pub string preview;
    pub bool unread;
}

/// Connects to IMAP over implicit TLS, selects INBOX, fetches headers, and waits for new mail via IDLE.
pub Result<u32, mail.MailError> sync_imap_inbox(
    string host,
    string user,
    string pass,
    mut Allocator alloc
) {
    mail.Endpoint ep = mail.Endpoint {
        host: host,
        port: 993,
        security: mail.Security.Tls,
        timeout: time.from_secs(30),
    };
    mut imap.Client c = try imap.Client.connect(alloc, &ep);
    defer c.close();

    try c.login(mail.Auth.Password { user: user, password: pass });
    imap.MailboxStatus st = try c.select(alloc, "INBOX");

    if (st.exists > 0) {
        imap.FetchItem[] items = try c.uid_fetch(alloc, "1:*", "(UID FLAGS ENVELOPE)");
        _ = items;
    }

    // Sleep on the socket waiting for server push instead of polling.
    try c.idle_start();
    _ = try c.idle_wait(alloc, time.from_secs(300));
    _ = try c.idle_done(alloc);
    return ok(st.uid_validity);
}

/// Connects to JMAP over HTTPS and fetches the newest 25 messages in one batched round-trip.
pub Result<usize, mail.MailError> sync_jmap_inbox(
    string session_url,
    string bearer_token,
    mut Allocator alloc
) {
    jmap.Options opts = jmap.Options {
        session_url: session_url,
        auth: mail.Auth.OAuth2 { user: "", token: bearer_token },
        timeout: time.from_secs(30),
    };
    mut jmap.Client c = try jmap.Client.connect(alloc, &opts);
    defer c.close();

    jmap.Mailbox[] boxes = try c.mailboxes(alloc);
    if (boxes.len == 0) return ok(0);

    jmap.Query q = jmap.Query { limit: 25 };
    string[1] empty_props = [];
    jmap.Page page = try c.query_and_get(alloc, &q, empty_props[0..0], false);
    return ok(page.emails.len);
}
```

For large mailboxes, both protocols also support incremental delta sync so you never re-download
thousands of messages on restart: `select_qresync` + `uid_fetch_changes` on IMAP (`MODSEQ`), and
`Email/changes` with a saved `state` token on JMAP.

---

## Architecture note: one facade, multiple backends

Notice that `ui.shell` doesn't import `mail.imap` or `mail.jmap`. It only talks to `postbox.sync`.
If you later add a local mbox importer or a mock sync backend for UI tests, nothing in the UI
changes.

Next: let's wire up the **Send** button with SMTP in
[Part 5: Wiring the Composer & Sending via SMTP](guide:mail-client/sending-mail-with-smtp).
