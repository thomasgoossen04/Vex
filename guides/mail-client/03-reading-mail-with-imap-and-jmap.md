# Fetching Mail: IMAP vs JMAP, Sync State & Real-Time Push

Once you can parse an email, the next question is: **how does Postbox download your mailbox and stay
in sync without re-downloading 50,000 messages on every launch?**

Two protocols solve this problem in very different ways: **IMAP** (the universal workhorse supported
by almost every mail provider) and **JMAP** (the modern JSON-over-HTTP replacement, RFC 8620/8621).
`pkgs/mail` implements both in pure Vex.

---

## 1. The IMAP mental model

IMAP is a **stateful, session-oriented** TCP/TLS protocol. One connection selects one mailbox at a
time (`SELECT INBOX`). To build a reliable IMAP client, you must understand four identifiers:

1. **Sequence numbers (`1..N`)** — temporary positions in the currently selected mailbox. If message
   #3 is deleted and expunged, message #4 immediately becomes #3! **Never store sequence numbers in
   your local database.**
2. **UIDs (`u32`)** — strictly increasing, immutable identifiers within a mailbox. Once message UID
   `4821` is assigned, it never changes. Always use `uid_fetch`, `uid_search`, `uid_store`,
   `uid_move`, and `uid_expunge`.
3. **`UIDVALIDITY` (`u32`)** — a generation stamp on the mailbox. If the server ever rebuilds the
   mailbox from scratch, `UIDVALIDITY` changes. When your cached `UIDVALIDITY` disagrees with the
   server's, throw away the local cache for that folder and resync from scratch.
4. **`MODSEQ` (`u64`) & `QRESYNC`** — every flag change (`\Seen`, `\Flagged`) or deletion bumps the
   mailbox's modification sequence number. With `QRESYNC` (`select_qresync` + `uid_fetch_changes`),
   Postbox sends its last known `MODSEQ` and the server replies with *only* the messages whose flags
   changed (`CHANGEDSINCE`) and the UIDs that were deleted (`VANISHED`).

### Real-time push without polling: `IMAP IDLE`

Polling `NOOP` every 10 seconds wastes battery and gets your client rate-limited. Instead, IMAP
supports **`IDLE`** (RFC 2177): the client sends `IDLE`, the server holds the TCP socket open and
immediately pushes an untagged `* 42 EXISTS` event the millisecond new mail arrives.

```mermaid
sequenceDiagram
    participant C as Postbox (IMAP Client)
    participant S as IMAP Server (port 993)

    C->>S: LOGIN / AUTHENTICATE XOAUTH2
    C->>S: ENABLE QRESYNC CONDSTORE
    C->>S: SELECT INBOX (QRESYNC uidvalidity modseq)
    S-->>C: VANISHED [12, 15] + FETCH changes
    C->>S: IDLE
    Note over C,S: Socket sleeps with zero polling...
    S-->>C: * 43 EXISTS (new mail arrived!)
    C->>S: DONE
    C->>S: UID FETCH 4822 (ENVELOPE BODYSTRUCTURE FLAGS)
    S-->>C: Message metadata
```

---

## 2. The JMAP mental model (RFC 8620 / 8621)

IMAP was designed in the 1980s for stateful terminals and takes multiple round-trips just to open an
inbox. **JMAP** fixes this by running over standard **HTTPS + JSON**:

- **Session Discovery**: a single `GET /.well-known/jmap` returns the API URL, account ID, and
  capabilities.
- **Batched Calls with Back-References**: in **one HTTP POST**, Postbox can ask for *"the 50 newest
  email IDs in Inbox"* (`Email/query`) **and** *"the headers + preview of those exact IDs"*
  (`Email/get`, referencing the first call's result on the server).
- **State Strings for Delta Sync**: every response includes a `state` token (e.g. `"m48291"`). Next
  time, Postbox calls `Email/changes(sinceState: "m48291")` to fetch only created, updated, and
  destroyed message IDs.
- **Web-friendly**: because JMAP is plain HTTPS, it works cleanly through corporate proxies, on
  flaky mobile networks, and even from browser WASM builds!

---

## 3. Writing a unified sync layer in Vex

Notice how cleanly both `mail.imap` and `mail.jmap` map into the same `Summary` struct that our UI
and local cache will consume:

```vex no_run
module postbox_sync;

import std.core.*;
import std.mem.Allocator;
import std.time;
import mail;
import mail.imap;
import mail.jmap;

/// Lightweight message row stored in our local cache and rendered in the message list.
pub struct MessageSummary {
    pub string uid;
    pub string from;
    pub string subject;
    pub string preview;
    pub bool unread;
}

/// Connects to an IMAP server over implicit TLS, selects INBOX, and waits for new mail with IDLE.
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

    // Fetch headers & flags for the newest messages (UIDs 1..* in a small mailbox).
    if (st.exists > 0) {
        imap.FetchItem[] items = try c.uid_fetch(alloc, "1:*", "(UID FLAGS ENVELOPE)");
        _ = items;
    }

    // Enter IDLE for up to 5 minutes waiting for server push notifications.
    try c.idle_start();
    _ = try c.idle_wait(alloc, time.from_secs(300));
    _ = try c.idle_done(alloc);
    return ok(st.uid_validity);
}

/// Connects to a JMAP server, runs session discovery, and fetches the newest 25 inbox messages
/// in a single batched HTTP round-trip.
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

    // Fetch mailboxes to inspect roles, then query + get in one batched request.
    jmap.Mailbox[] boxes = try c.mailboxes(alloc);
    if (boxes.len == 0) return ok(0);

    jmap.Query q = jmap.Query { limit: 25 };
    string[1] empty_props = [];
    jmap.Page page = try c.query_and_get(alloc, &q, empty_props[0..0], false);
    return ok(page.emails.len);
}
```

### Threading rule for a responsive UI

Network I/O **must never** run on the UI render thread — a 3-second TLS handshake or a 5-minute
`IMAP IDLE` would freeze the window. In Postbox, spawn a dedicated background sync thread
(`std.thread.spawn`) that pushes `SyncEvent` values into a `std.sync.Channel`, and let the UI poll
`channel.try_recv()` once per frame.

Next, let's build the outgoing path: composing MIME drafts and sending them with SMTP
([Composing & Sending with SMTP](guide:mail-client/composing-and-sending-with-smtp)).
