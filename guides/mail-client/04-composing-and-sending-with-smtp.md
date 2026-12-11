# Composing & Sending: Drafts, MIME Rendering & SMTP

Sending an email has two cleanly separated steps:
1. **Rendering a valid RFC 5322 + MIME byte stream** from a structured draft (headers, plain text,
   optional HTML, attachments, `Message-ID`, `Date`, `In-Reply-To`).
2. **Submitting those bytes to your Mail Submission Agent (MSA)** via **SMTP** (or JMAP
   `EmailSubmission/set`).

---

## 1. Envelope vs Headers (and how `Bcc:` actually works)

One of the most important concepts in email is the distinction between the **SMTP Envelope** and the
**Message Headers** — just like a paper letter inside a postal envelope:

- The **SMTP Envelope** (`MAIL FROM:<alice@a.example>` and `RCPT TO:<bob@b.example>`,
  `RCPT TO:<carol@c.example>`) tells the mail servers where to deliver the message and where to send
  bounces.
- The **Message Headers** (`From:`, `To:`, `Cc:`, `Subject:`) are what the recipient sees inside the
  letter.

That is why **Bcc (Blind Carbon Copy)** works: a Bcc recipient is included in the SMTP `RCPT TO`
envelope so the server delivers them a copy, **but omitted from the rendered message headers** so
other recipients never see their address. `mail.smtp.Client.send(&draft)` handles this automatically!

---

## 2. The SMTP conversation & retry semantics

```mermaid
sequenceDiagram
    participant C as Postbox (MUA)
    participant S as SMTP Server (port 465 TLS)

    S-->>C: 220 mail.example ESMTP ready
    C->>S: EHLO postbox.local
    S-->>C: 250-AUTH PLAIN XOAUTH2 / 250-SIZE 52428800
    C->>S: AUTH PLAIN <base64>
    S-->>C: 235 Authentication successful
    C->>S: MAIL FROM:<alice@example.com>
    S-->>C: 250 OK
    C->>S: RCPT TO:<bob@example.com>
    S-->>C: 250 OK
    C->>S: DATA
    S-->>C: 354 End data with <CR><LF>.<CR><LF>
    C->>S: <RFC 5322 + MIME bytes, dot-stuffed>\r\n.\r\n
    S-->>C: 250 2.0.0 Queued as 8F3A1
    C->>S: QUIT
```

Pay close attention to the **first digit** of an SMTP reply code when building an Outbox queue:
- **`2xx`** — accepted and queued by the server; move the message from `Outbox` to `Sent`.
- **`4xx`** — **temporary failure** (e.g. `421` server busy, `451` greylisted). Keep the message in
  `Outbox` and retry with exponential backoff.
- **`5xx`** — **permanent failure** (e.g. `550` invalid recipient, `552` message too large). Do
  *not* retry automatically; surface the error text (`client.reply_text()`) to the user.

### Dot-stuffing

Because SMTP ends the `DATA` phase with a line containing a single dot (`\r\n.\r\n`), any line in
your message that starts with `.` must have an extra `.` prepended (`..`). `mail.smtp` performs
dot-stuffing automatically so you never truncate an email that happens to contain a line starting
with a period.

---

## 3. Rendering a `Draft` and verifying round-trip integrity

Let's build a runnable example that constructs a `mail.mime.Draft` with both plain-text and HTML
bodies plus an attachment, renders it to RFC 5322 bytes with `mail.mime.render`, and parses it back
with `mail.mime.parse` to verify every field round-trips cleanly:

```vex
module postbox_compose;

import std.mem.arena_allocator.ArenaAllocator;
import std.mem.heap_allocator.HeapAllocator;
import std.string as str;
import std.string.builder;
import std.string.builder.StringBuilder;
import mail;
import mail.mime;

int main() {
    mut HeapAllocator heap = HeapAllocator {};
    mut ArenaAllocator arena = ArenaAllocator { child: &mut heap };
    defer arena.destroy();

    mail.Address[1] to_list = [mail.Address { name: "Bob", addr: "bob@example.com" }];
    mime.Attachment[1] atts = [mime.Attachment {
        filename: "notes.txt",
        content_type: "text/plain",
        data: str.as_bytes("Launch checklist:\n1. Ship Postbox\n"),
    }];

    mime.Draft draft = mime.Draft {
        from: mail.Address { name: "Alice", addr: "alice@example.com" },
        to: &to_list,
        subject: "Postbox 1.0 Launch",
        text: "Hi Bob,\n\nSee the attached launch checklist.\n",
        html: "<p>Hi Bob,</p><p>See the attached <b>launch checklist</b>.</p>",
        attachments: &atts,
    };

    // Render to a valid RFC 5322 + MIME multipart message.
    mut StringBuilder raw_sb = builder.create(&mut arena);
    mime.render(&draft, &mut raw_sb).unwrap();
    string raw = raw_sb.view();
    assert(str.contains(raw, "Subject: Postbox 1.0 Launch"));
    assert(str.contains(raw, "multipart/mixed"));

    // Parse it right back to verify our outgoing message is 100% well-formed.
    mime.Message parsed = mime.parse(&mut arena, raw).unwrap();
    string subj = parsed.subject(&mut arena).unwrap();
    assert_eq(subj, "Postbox 1.0 Launch");

    usize plain_idx = parsed.text_part().expect("text/plain");
    mut StringBuilder plain_sb = builder.create(&mut arena);
    parsed.decode_text(plain_idx, &mut plain_sb).unwrap();
    assert(str.contains(plain_sb.view(), "launch checklist"));

    usize html_idx = parsed.html_part().expect("text/html");
    mut StringBuilder html_sb = builder.create(&mut arena);
    parsed.decode_text(html_idx, &mut html_sb).unwrap();
    assert(str.contains(html_sb.view(), "<b>launch checklist</b>"));
    return 0;
}
```

To submit `draft` over TLS to an SMTP server, connect with `mail.smtp.Client.connect` and call
`c.send(&draft)`:

```vex no_run
module postbox_send;

import std.core.*;
import std.mem.Allocator;
import std.time;
import mail;
import mail.mime;
import mail.smtp;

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

### Threading replies properly

When the user clicks **Reply**, set two headers on the `Draft` (or via custom headers):
- `In-Reply-To: <original-message-id>`
- `References: <existing-references> <original-message-id>`

That is how every mail client groups messages into conversation threads!

Now that Postbox can parse, fetch, and send real email, let's build its three-pane user interface
with `ui` and `uic` ([Designing the Mail UI](guide:mail-client/building-the-mail-ui-with-uic)).
