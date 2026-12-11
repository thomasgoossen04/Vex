# Email Anatomy: RFC 5322 Addresses, MIME Trees & Character Encodings

If you open a raw `.eml` file in a text editor, it rarely looks like a clean UTF-8 document. You see
headers like `Subject: =?UTF-8?Q?Caf=C3=A9_report?=`, strange boundary strings like
`--bound_9f2a`, and bodies full of `=3D` or Base64 blocks. Understanding **why** emails look this
way will save you from the most common bugs in mail clients (mojibake, broken replies, missing
attachments, and security vulnerabilities).

---

## 1. Why email is layered on 7-bit ASCII

Email predates UTF-8, images, and PDFs by decades. Original SMTP (1982) could only reliably carry
**7-bit US-ASCII** lines shorter than 998 bytes, separated by `CRLF` (`\r\n`). Everything modern
email supports — international text, HTML, inline images, and binary attachments — was layered on
top through two standards:

1. **RFC 5322** defines the top-level message structure: a block of `Name: Value` **headers**, a
   blank line (`\r\n\r\n`), and a **body**. Long header values can be *folded* across multiple lines
   by starting continuation lines with a space or tab.
2. **MIME (Multipurpose Internet Mail Extensions)** defines how to carry non-ASCII text in headers
   (**RFC 2047**), non-ASCII filenames in parameters (**RFC 2231**), binary data in bodies
   (**Content-Transfer-Encoding**: `quoted-printable` or `base64`), and nested multi-part structures
   (**`multipart/*`**).

### Two distinct concepts: Transfer Encoding vs Charset

Beginners often confuse these two layers:
- **Content-Transfer-Encoding** (`base64`, `quoted-printable`, `7bit`, `8bit`) turns arbitrary
  bytes into safe 7-bit ASCII for transport. Decoding it gives you **raw bytes**.
- **Character Set (`charset=utf-8`, `iso-8859-1`, `windows-1252`)** tells you how to interpret
  those raw bytes as Unicode text.

`mail.mime.decode_body` undoes the transfer encoding (giving raw bytes, ideal for PDFs/PNGs), while
`mail.mime.decode_text` undoes *both* transfer encoding and legacy charsets (converting ISO-8859-1
or Windows-1252 into valid UTF-8 for display).

---

## 2. How MIME multipart trees work

A typical modern email is a **tree** of parts, each separated by a `boundary` string declared in its
parent's `Content-Type` header:

```mermaid
flowchart TD
    ROOT["Part 0: multipart/mixed<br/>(outer container)"]
    ALT["Part 1: multipart/alternative<br/>(pick best format for viewer)"]
    TXT["Part 2: text/plain; charset=utf-8<br/>(plain-text fallback)"]
    HTML["Part 3: text/html; charset=utf-8<br/>(rich HTML version)"]
    ATT["Part 4: application/pdf<br/>Content-Disposition: attachment<br/>filename=invoice.pdf"]

    ROOT --> ALT
    ROOT --> ATT
    ALT --> TXT
    ALT --> HTML
```

The three multipart subtypes every mail client must understand:
- **`multipart/alternative`**: contains the *same* message in multiple formats, ordered from
  simplest (`text/plain`) to richest (`text/html`). A viewer renders **one** of them (never both!).
- **`multipart/related`**: groups an HTML body with its inline resources (such as `<img src="cid:logo@acme">`, looked up via `Content-ID` with `msg.find_content_id("logo@acme")`).
- **`multipart/mixed`**: combines the message body with downloadable **attachments** (`Content-Disposition: attachment`).

### Why `mail.mime` stores the tree as a flat slice

Pointer-heavy DOM trees are slow to walk and tedious to free. `mail.mime.parse(alloc, raw)` parses
the entire message **zero-copy** into a flat depth-first `Part[]` slice allocated from your arena:
- Every `Part` carries `parent`, `depth`, and `end` (the exclusive index where its subtree ends).
- Nesting depth (`MAX_DEPTH`) and total part count (`MAX_PARTS`) are bounded to protect your client
  against malicious deeply-nested "MIME bombs".
- Raw header and body slices point directly into `raw` — zero copies until you explicitly decode a
  part's body!

---

## 3. Parsing a real multipart message in Vex

Let's parse a complete multipart email containing an RFC 2047 encoded UTF-8 subject, both plain-text
and HTML alternatives, and a Base64-encoded attachment:

```vex
module postbox_mime;

import std.mem.arena_allocator.ArenaAllocator;
import std.mem.heap_allocator.HeapAllocator;
import std.string as str;
import std.string.builder;
import std.string.builder.StringBuilder;
import mail.mime;

int main() {
    mut HeapAllocator heap = HeapAllocator {};
    mut ArenaAllocator arena = ArenaAllocator { child: &mut heap };
    defer arena.destroy();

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

    // Zero-copy parse into a flat depth-first Part[] tree in `arena`.
    mime.Message msg = mime.parse(&mut arena, rb.view()).unwrap();

    // 1. Decode RFC 2047 subject header into UTF-8.
    string subj = msg.subject(&mut arena).unwrap();
    assert_eq(subj, "Café launch notes");

    // 2. Find and decode the best plain-text and HTML parts.
    usize txt_idx = msg.text_part().expect("missing text/plain");
    mut StringBuilder plain_sb = builder.create(&mut arena);
    msg.decode_text(txt_idx, &mut plain_sb).unwrap();
    assert(str.contains(plain_sb.view(), "café at 3pm!"));

    usize html_idx = msg.html_part().expect("missing text/html");
    mut StringBuilder html_sb = builder.create(&mut arena);
    msg.decode_text(html_idx, &mut html_sb).unwrap();
    assert(str.contains(html_sb.view(), "<b>café</b>"));

    // 3. Walk parts to collect downloadable attachments.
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

### Security hygiene for rendering HTML mail

A mail client must treat every incoming message as **untrusted input**:
- Never auto-load remote `<img src="https://...">` URLs without user consent — remote images act
  as tracking pixels that leak when and from what IP address the user opened the email.
- Always display both the sender's display name *and* their actual email address (`addr.local_part()`
  `@` `addr.domain()`), because an attacker can set the display name to `"CEO <ceo@yourcompany.com>"`
  while sending from `evil@attacker.example`.

Next, let's connect to a real mail server and learn how IMAP and JMAP keep your local inbox in sync
([Fetching Mail: IMAP vs JMAP](guide:mail-client/reading-mail-with-imap-and-jmap)).
