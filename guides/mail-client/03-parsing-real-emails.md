# Part 3: Reading Real `.eml` Files & MIME

Right now Postbox only displays hardcoded `MailItem` structs. Real emails arrive as raw RFC 5322 +
MIME text: encoded UTF-8 subjects (`=?UTF-8?Q?...?=`), `multipart/alternative` plain+HTML bodies,
and Base64 attachments.

Instead of leaking MIME parsing into our UI or network code, we isolate all message encoding and
decoding in one new module: `src/mail_io.vx`.

---

## 1. Where the project grows

```text
postbox/
└── src/
    ├── main.vx
    ├── model.vx
    ├── mail_io.vx      ← NEW: parse .eml/MIME -> MailItem, render Draft -> raw RFC 5322
    └── ui/
        └── shell.vx
```

---

## 2. The arena-per-message pattern

Parsing a 500 KiB email creates dozens of header slices and decoded buffers. Don't allocate and
free them one by one on the heap: pass a scratch `ArenaAllocator` to `mail.mime.parse`, extract the
decoded fields you need, and `arena.destroy()` (or `reset()`) in one O(1) call.

Two practical tips when working with `mail.mime`:
- **`decode_text`** undoes *both* transfer encoding (quoted-printable/Base64) and legacy charsets
  (ISO-8859-1, Windows-1252) → UTF-8 for display.
- **`decode_body`** undoes *only* transfer encoding → raw bytes for binary attachments (PDF, PNG).

---

## 3. Parsing addresses and multipart emails (`src/mail_io.vx`)

Here is the parsing side of `src/mail_io.vx`: it parses an RFC 5322 address, unpacks a multipart
email into its decoded subject, plain-text body, HTML body, and attachments:

```vex
module postbox.mail_io;

import std.mem.arena_allocator.ArenaAllocator;
import std.mem.heap_allocator.HeapAllocator;
import std.string as str;
import std.string.builder;
import std.string.builder.StringBuilder;
import mail;
import mail.address;
import mail.mime;

int main() {
    mut HeapAllocator heap = HeapAllocator {};
    mut ArenaAllocator arena = ArenaAllocator { child: &mut heap };
    defer arena.destroy();

    // 1. Parse a display name + email address.
    mail.Address sender = address.parse(&mut arena, "\"Claire\" <claire@studio.example>").unwrap();
    assert_eq(sender.name, "Claire");
    assert_eq(sender.local_part(), "claire");
    assert_eq(sender.domain(), "studio.example");

    // 2. Build a sample multipart email (plain + HTML + Base64 attachment).
    mut StringBuilder rb = builder.create(&mut arena);
    _ = rb.append("From: \"Claire\" <claire@studio.example>\r\n");
    _ = rb.append("To: team@studio.example\r\n");
    _ = rb.append("Subject: =?UTF-8?Q?Caf=C3=A9_launch_notes?=\r\n");
    _ = rb.append("Date: Thu, 11 Dec 2026 10:30:00 +0000\r\n");
    _ = rb.append("MIME-Version: 1.0\r\n");
    _ = rb.append("Content-Type: multipart/mixed; boundary=\"outer\"\r\n\r\n");
    _ = rb.append("--outer\r\n");
    _ = rb.append("Content-Type: multipart/alternative; boundary=\"inner\"\r\n\r\n");
    _ = rb.append("--inner\r\n");
    _ = rb.append("Content-Type: text/plain; charset=utf-8\r\n");
    _ = rb.append("Content-Transfer-Encoding: quoted-printable\r\n\r\n");
    _ = rb.append("Meet at the caf=C3=A9 at 3pm!\r\n");
    _ = rb.append("--inner\r\n");
    _ = rb.append("Content-Type: text/html; charset=utf-8\r\n\r\n");
    _ = rb.append("<p>Meet at the <b>café</b> at 3pm!</p>\r\n");
    _ = rb.append("--inner--\r\n");
    _ = rb.append("--outer\r\n");
    _ = rb.append("Content-Type: text/plain; name=\"agenda.txt\"\r\n");
    _ = rb.append("Content-Disposition: attachment; filename=\"agenda.txt\"\r\n");
    _ = rb.append("Content-Transfer-Encoding: base64\r\n\r\n");
    _ = rb.append("MS4gUmV2aWV3IG1lbnUK\r\n");
    _ = rb.append("--outer--\r\n");

    // Zero-copy parse into a flat Part[] slice inside `arena`.
    mime.Message msg = mime.parse(&mut arena, rb.view()).unwrap();
    string subj = msg.subject(&mut arena).unwrap();
    assert_eq(subj, "Café launch notes");

    // Pick and decode the plain-text and HTML alternatives.
    mut StringBuilder plain_sb = builder.create(&mut arena);
    msg.decode_text(msg.text_part().expect("text/plain"), &mut plain_sb).unwrap();
    assert(str.contains(plain_sb.view(), "café at 3pm!"));

    mut StringBuilder html_sb = builder.create(&mut arena);
    msg.decode_text(msg.html_part().expect("text/html"), &mut html_sb).unwrap();
    assert(str.contains(html_sb.view(), "<b>café</b>"));

    // Collect downloadable attachments.
    mut usize attachment_count = 0;
    for (i, p in msg.parts) {
        if (p.is_attachment()) {
            attachment_count += 1;
            mut StringBuilder att_sb = builder.create(&mut arena);
            msg.decode_body(i, &mut att_sb).unwrap();
            assert_eq(att_sb.view(), "1. Review menu\n");
        }
    }
    assert_eq(attachment_count, 1);
    return 0;
}
```

---

## 4. Rendering outgoing drafts to RFC 5322

The same `src/mail_io.vx` module also handles the reverse direction: turning a `mail.mime.Draft`
into valid RFC 5322 + MIME bytes for saving `.eml` drafts or submitting over SMTP:

```vex
module postbox.mail_render;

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

    mut StringBuilder raw_sb = builder.create(&mut arena);
    mime.render(&draft, &mut raw_sb).unwrap();
    string raw = raw_sb.view();

    // Round-trip check: parse our own output back.
    mime.Message parsed = mime.parse(&mut arena, raw).unwrap();
    string subj = parsed.subject(&mut arena).unwrap();
    assert_eq(subj, "Postbox 1.0 Launch");

    mut StringBuilder plain_sb = builder.create(&mut arena);
    parsed.decode_text(parsed.text_part().expect("text/plain"), &mut plain_sb).unwrap();
    assert(str.contains(plain_sb.view(), "launch checklist"));
    return 0;
}
```

### Two quick security rules for the reading pane

- **Block remote images by default** (`<img src="https://...">` acts as a tracking pixel).
- **Show both display name and raw address** (`"Claire <claire@studio.example>"`) so an attacker
  cannot spoof a sender via the display name alone.

---

## Architecture note: isolate wire formats

By putting both `parse` and `render` in `src/mail_io.vx`, the rest of Postbox never touches MIME
boundaries, charsets, or Base64. Next, let's connect Postbox to real mail servers in
[Part 4: Fetching Real Mail (IMAP & JMAP)](guide:mail-client/fetching-mail-imap-and-jmap).
