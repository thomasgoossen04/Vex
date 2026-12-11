# How Email Actually Works & Setting Up Postbox

Most tutorials jump straight into library calls and assume you already know how email crosses the
internet, why desktop apps cannot just dump files in the current directory, or how a single codebase
can render both a GPU-accelerated desktop window and an interactive web page. This guide takes a
different approach: before we write code for each layer, we explain **the underlying concept and why
the design exists**, then build it cleanly with Vex's standard library and first-party packages.

Over 12 lessons, you will build **Postbox** — a complete native desktop **and** web-based email
client with:
- **Real email protocols** (`mail`): RFC 5322 address parsing, MIME multipart trees, IMAP with
  `IDLE` push and `QRESYNC` delta sync, JMAP batched JSON sync, and SMTP sending.
- **One UI for desktop and web** (`ui` + `uic`): a responsive three-pane inbox, reader, and
  composer that runs natively on Vulkan/Metal/D3D12/OpenGL/Software *and* in the browser via
  `Renderer.WebSsr` or `Renderer.WebStatic` (WASM).
- **Production desktop glue** (`app`): per-OS directories and portable mode, typed TOML settings
  with admin policy overlays and schema migrations, single-instance `mailto:` forwarding, rotating
  logs, crash-safe draft recovery, opt-in crash reports, and `.eml` shell integration.
- **Commercial distribution** (`signed` + `license` + `update`): offline-verifiable signed leases,
  trials, ethical read-only degradation, signed static update feeds with automatic crash rollback,
  and OS packaging with `vxbundle`.

---

## What actually happens when you send an email?

Email is not a single protocol. Unlike the web — where HTTP handles almost everything — email was
designed as a relay network of specialized programs, each with its own role and protocol:

```mermaid
sequenceDiagram
    participant A as Alice's Postbox (MUA)
    participant MSA as Alice's Mail Server (MSA / MTA)
    participant MX as Bob's Mail Server (MTA / MDA)
    participant B as Bob's Postbox (MUA)

    A->>MSA: SMTP Submission (port 465 TLS or 587 STARTTLS)
    Note over MSA: Checks auth, DKIM-signs message,<br/>looks up DNS MX record for bob.example
    MSA->>MX: Server-to-Server SMTP (port 25 + STARTTLS)
    Note over MX: Runs SPF/DKIM/DMARC checks,<br/>stores message in Bob's mailbox
    MX-->>B: IMAP IDLE push (port 993) or JMAP EventSource
    B->>MX: IMAP FETCH / JMAP Email/get
    MX->>B: RFC 5322 + MIME message bytes
```

Understanding the four acronyms makes every error message and configuration screen make sense:

1. **MUA (Mail User Agent)** — the client application (Postbox, Thunderbird, Apple Mail, Fastmail
   web). It never talks directly to the recipient's mail server.
2. **MSA (Mail Submission Agent)** — *your* provider's server that accepts outgoing mail from an
   authenticated MUA (port **465** with implicit TLS, or port **587** with STARTTLS).
3. **MTA (Mail Transfer Agent)** — relays mail between domains using DNS **MX** (Mail Exchange)
   records over port 25. As a client author, you never speak port 25 directly.
4. **MDA (Mail Delivery Agent) & Mailbox Store** — writes incoming mail into folders (`INBOX`,
   `Sent`, `Archive`) and serves it to MUAs over **IMAP** (port **993** TLS / **143** STARTTLS) or
   **JMAP** (HTTPS port **443**).

### Why transport security has two modes: Implicit TLS vs STARTTLS

Every `mail.Endpoint` in Vex has a `Security` setting with three values:
- **`Security.Tls` (default, zero value)** — *Implicit TLS*. The TCP connection immediately begins a
  TLS handshake before a single protocol byte is exchanged (SMTP port 465, IMAP port 993, JMAP port
  443). This is the modern standard (RFC 8314) because a network attacker cannot strip a `STARTTLS`
  upgrade command.
- **`Security.StartTls`** — *Opportunistic/Explicit upgrade*. The client connects in plaintext
  (SMTP port 587, IMAP port 143), reads the server greeting, sends `STARTTLS`, and upgrades the
  socket to TLS before sending credentials. Still required by some legacy or corporate servers.
- **`Security.Plain`** — unencrypted. Only ever appropriate for loopback test servers (`127.0.0.1`).

By default, `mail.TlsOptions {}` verifies the server's certificate chain against your operating
system's root certificate store (`std.tls.system_roots_pem`). Never set `insecure_skip_verify = true`
outside automated tests.

---

## How the Vex desktop + mail stack layers together

Every package in this stack is layered cleanly so non-UI tools (CLI utilities, servers, sync daemons)
never pay for graphics or windowing:

```mermaid
flowchart TD
    STD["std (net, tls, http.client, kv, toml, json, archive, fs, os)"]
    SIGNED["pkgs/signed (Ed25519 signed envelopes + keyrings)"]
    MAIL["pkgs/mail (address, encoding, mime, smtp, imap, jmap)"]
    UPDATE["pkgs/update (signed feeds, download, inplace/launcher/handoff)"]
    LICENSE["pkgs/license (leases, trials, HMAC state, clock rollback)"]
    UI["pkgs/ui + pkgs/uic (GPU / Software / WebSSR / WebStatic UI)"]
    APP["pkgs/app (paths, settings, instance, logs, recovery, crash, shell, app.ui)"]
    POSTBOX["Postbox (your mail client)"]

    STD --> SIGNED
    STD --> MAIL
    STD --> UI
    SIGNED --> UPDATE
    SIGNED --> LICENSE
    UPDATE --> APP
    LICENSE --> APP
    UI --> APP
    APP --> POSTBOX
    MAIL --> POSTBOX
```

Because `pkgs/app` transitively pulls in `update`, `license`, `signed`, `uic`, `ui`, and `gpu`, your
project manifest only needs two lines in `vex_packages`:

```toml
[package]
name = "postbox"
version = "0.1.0"
vex_packages = ["app", "mail"]
```

---

## Memory model for a mail client: arenas vs long-lived heap

Before writing our first line of Postbox code, notice a pattern you will see throughout all 12
lessons:

- **Per-message / per-frame work uses an `ArenaAllocator`**. Parsing a 500 KiB MIME email creates
  dozens of header views, decoded strings, and `Part` slices. Instead of freeing 80 individual
  allocations when you switch emails, pass an `ArenaAllocator` to `mail.mime.parse` and call
  `arena.destroy()` (or `arena.reset()`) in one O(1) operation.
- **Long-lived application state uses `ctx.allocator`** (the heap) — such as your open `TextArea`
  buffer, cached folder list, or `std.kv` database handle.

Here is a runnable first check that imports both `mail` and `app`, validates an email address, and
resolves Postbox's standard OS directories in a scratch arena:

```vex
module postbox_intro;

import std.mem.arena_allocator.ArenaAllocator;
import std.mem.heap_allocator.HeapAllocator;
import mail;
import mail.address;
import app.paths;

int main() {
    mut HeapAllocator heap = HeapAllocator {};
    mut ArenaAllocator arena = ArenaAllocator { child: &mut heap };
    defer arena.destroy();

    // 1. Parse an RFC 5322 address and inspect its parts.
    mail.Address addr = address.parse(&mut arena, "\"Ada Lovelace\" <ada@analytical.engine>").unwrap();
    assert_eq(addr.name, "Ada Lovelace");
    assert_eq(addr.local_part(), "ada");
    assert_eq(addr.domain(), "analytical.engine");

    // 2. Resolve per-OS directories (XDG on Linux, ~/Library on macOS, %APPDATA% on Windows).
    paths.Paths dirs = paths.resolve("postbox", &mut arena).unwrap();
    assert(dirs.config.len > 0);
    assert(dirs.data.len > 0);
    assert(dirs.logs.len > 0);
    return 0;
}
```

In the next lesson, we dive deep into the wire format of an email message: RFC 5322 headers,
character encodings, and MIME multipart trees ([Email Anatomy: Addresses, MIME & Encodings](guide:mail-client/parsing-addresses-and-mime)).
