# Part 5: Wiring the Composer & Sending via SMTP

In Part 1, clicking **Send** just changed a status label to `"Queued in Outbox"`. Now let's make
it deliver real email through an SMTP submission server — while keeping outgoing delivery cleanly
separated from incoming sync.

---

## 1. Where the project grows

```text
postbox/
└── src/
    ├── main.vx
    ├── model.vx
    ├── mail_io.vx
    ├── sync/
    │   ├── client.vx   (incoming: IMAP & JMAP)
    │   └── outbox.vx   ← NEW: outgoing SMTP submission & retry policy
    └── ui/
        └── shell.vx
```

---

## 2. Submitting a `Draft` over SMTP (`src/sync/outbox.vx`)

`mail.smtp.Client.send(&draft)` takes the exact same `mail.mime.Draft` we tested in Part 3. It
automatically handles:
- **Bcc privacy**: includes Bcc recipients in the SMTP `RCPT TO` envelope while omitting them from
  the rendered message headers.
- **Dot-stuffing**: escapes lines beginning with `.` so message bodies are never truncated.

```vex no_run
module postbox.sync.outbox;

import std.core.*;
import std.mem.Allocator;
import std.time;
import mail;
import mail.mime;
import mail.smtp;

/// Submits a rendered draft to an SMTP submission server over implicit TLS (port 465).
pub Status<mail.MailError> submit_draft(
    string smtp_host,
    string user,
    string pass,
    mime.Draft* draft,
    mut Allocator alloc
) {
    mail.Endpoint ep = mail.Endpoint {
        host: smtp_host,
        port: 465,
        security: mail.Security.Tls,
        timeout: time.from_secs(30),
    };
    mut smtp.Client c = try smtp.Client.connect(alloc, &ep, "postbox.local");
    defer c.close();

    try c.login(mail.Auth.Password { user: user, password: pass });
    try c.send(draft);
    _ = c.quit();
    return Status.Ok;
}
```

### Handling SMTP results in your Outbox

Use the first digit of the server's reply code to decide what happens to a queued message:
- **`2xx`** — accepted; move the message from `Outbox` to `Sent`.
- **`4xx`** — temporary error (server busy, greylisting); keep in `Outbox` and retry with backoff.
- **`5xx`** — permanent error (invalid recipient, message too large); stop retrying and display
  `c.reply_text()` in the UI status bar.

### Threading replies

When the user clicks **Reply**, attach two headers to the outgoing `Draft`:
- `In-Reply-To: <original-message-id>`
- `References: <existing-references> <original-message-id>`

That keeps your replies grouped into conversation threads in every mail client.

---

## Architecture note: split read and write paths

Putting incoming sync in `sync/client.vx` and outgoing delivery in `sync/outbox.vx` avoids a single
sprawling `network.vx` file. Each file stays under ~150 lines, with its own error handling and
retry rules.

Right now, closing Postbox loses everything we fetched. Next, let's give Postbox proper OS
directories, typed settings, and an instant offline cache in
[Part 6: OS Paths, Settings & Offline Cache](guide:mail-client/settings-and-offline-cache).
