# `pkgs/mail` — Temporary Implementation Plan

> **DELETE THIS FILE** once the `pkgs/mail` package is completed.

## Progress (as of 2026-12-07) — READ THIS FIRST

Phases 1–4 are implemented and tested; Phase 5 (hardening/integration) is partly done.
`cd pkgs/mail && ../../target/debug/vmm test` → **46 tests pass** (unit tests in `src/`, transcript tests in `tests/`).
Nothing has been committed (the user commits/pushes themselves).

### What exists

| File | Contents |
|------|----------|
| `src/lib.vx` (`mail`) | `MailError` (+ `error_name`, `from_io`), `Security` (Tls/StartTls/Plain, zero = Tls), `TlsOptions` (empty `ca_pem` = system roots), `Endpoint` (host/port/security/tls/timeout), `Auth` (Password / OAuth2), `Address` (+ `domain`, `local_part`), `dup` |
| `src/encoding.vx` | QP encode/decode, lenient base64 decode + 76-col encode, `decode_transfer`, `Charset` (UTF-8 lossy, Latin-1, CP1252, Latin-9, Unknown), RFC 2047 `decode_header` / `encode_words` / `encode_header_text`, RFC 2231 `decode_ext_value` / `encode_ext_value`, IMAP modified UTF-7 |
| `src/address.vx` | lenient RFC 5322 `parse_list` / `parse` (groups, comments, routes, encoded names), `format` / `format_list`, `is_valid_addr` |
| `src/mime.vx` | zero-copy `parse` into flat depth-first `Part[]` (`end` = subtree end, IMAP `section` numbers, message/rfc822 nesting, MAX_DEPTH/MAX_PARTS), `param` (RFC 2231 continuations, encoded words), header/subject/from/to/date queries, `text_part`/`html_part`/`is_attachment`/`find_content_id`, `decode_body`/`decode_text`, `parse_date`/`format_date`, pub `days_from_civil`, `Draft` + `render` (text/alt/related/mixed, QP/base64, Bcc hidden), `guess_content_type` |
| `src/transport.vx` | `Conn` (buffered TCP/TLS, `start_tls` rejects pre-buffered data, `read_line` (@view), `read_exact`, `copy_exact`, send/flush, `wait_readable`), SASL PLAIN / XOAUTH2 helpers |
| `src/smtp.vx` | `Client.connect` (EHLO/HELO fallback, STARTTLS), `Capabilities`, `login` (PLAIN/LOGIN/XOAUTH2), `mail_from`/`rcpt_to`/`data` (dot-stuffing), `send_raw` (RSET on refusal, keeps reply), `send(Draft*)`, `rset`/`noop`/`quit`, `reply_code`/`reply_text` |
| `src/imap/wire.vx` | `Value` tree parser (atoms w/ brackets, literals `{N}`/`{N+}`/`~{N}`, nesting limit), `Response` (Status/Data/Continue), `Command` builder (quoting, literals, LITERAL+, UTF-7/UTF-8 mailboxes), `seq_set` / `expand_seq_set` |
| `src/imap.vx` | `Client`: connect/greeting/PREAUTH/STARTTLS, capabilities, `login` (AUTHENTICATE PLAIN/XOAUTH2 w/ SASL-IR, LOGIN fallback, LOGINDISABLED), `enable`, `list`, `select`/`examine`/`select_qresync`, `status`, create/delete/rename/subscribe, `close_mailbox`/`unselect`, `search`/`uid_search` (+ESEARCH), `fetch`/`uid_fetch`/`uid_fetch_changes` (CHANGEDSINCE/VANISHED), `uid_fetch_to` (streams literal to io.Writer), `store`/`uid_store`, `uid_copy`/`uid_move` (MOVE or COPY+STORE+UID EXPUNGE fallback, COPYUID), `append` (APPENDUID), `expunge`/`uid_expunge`, IDLE (`idle_start`/`idle_wait(timeout)`/`idle_done`), unsolicited `Event`s via `take_events`, `parse_fetch` (ENVELOPE, BODYSTRUCTURE flattened w/ sections, MODSEQ, EMAILID/THREADID, sections) |
| `src/jmap.vx` | own keep-alive HTTP/1.1 client (redirects, chunked, stale-connection retry, no https→http downgrade), session discovery, `Batch` + `send` + `response_args`, `mailboxes`, `query_emails`, `get_emails`, `query_and_get` (result reference), `changes`, `update_emails`/`set_keyword`/`move_emails`/`destroy_emails`, `threads`, `identities`, `upload`/`download`, `import_email`, `submit(Draft*)`, `parse_utc_date`, `error_text` |
| `tests/mock_server.vx` | scripted loopback server (Send/Expect/ReadData/ReadBytes/StartTls/Sleep), test cert for `localhost` |
| `tests/smtp_test.vx`, `tests/imap_test.vx`, `tests/jmap_test.vx` | transcript tests (plain, STARTTLS, implicit TLS, errors); jmap uses an HTTP mock built on `std.http.read_request` |

### std changes made (part of this work; need docs/skill sync)

- `std.tls.system_roots_pem(alloc)` (SSL_CERT_FILE, Unix bundle files, Windows ROOT store via new `vx_tls_windows_roots` in `std/src/vx_tls.h`); `src/toolchain.rs` now links `crypt32` on Windows (`system_libs`).
- `std.net.TcpStream.wait_readable(timeout)` (`vx_net_wait_readable` in `vx_net.h`) and `std.tls.TlsStream.wait_readable(timeout)` (`vx_tls_has_buffered`).
- Tests added in `std/tests/net_test.vx` and `std/tests/crypto_tls_test.vx` (pass natively; `vmm test --no-run --target windows` in `std/` builds).

### Remaining work (in order)

1. **Fuzz/malformed tests**: add `tests/fuzz_test.vx` (deterministic PRNG mutating/splicing sample inputs) feeding `mime.parse`, `address.parse_list`, `encoding.decode_header`/`qp_decode`/`base64_decode`/`utf7_imap_decode`, `mime.parse_date`, `jmap.parse_utc_date`, `wire.parse_response`, `imap.parse_fetch`, `wire.expand_seq_set`; assert no panic/hang.
2. **Doc examples**: module-level ```vex blocks in `lib.vx`, `address.vx`, `encoding.vx`, `mime.vx` wrap code in `test "..." {}`; convert them to plain bodies (the doc-test convention, see `pkgs/ecs/src/lib.vx`) so `vmm test --doc` has no warnings. Run `vmm test --doc` and fix anything failing (smtp/imap/jmap examples are `no_run` and must still compile).
3. **Warnings**: run `vmm test` / `vmm check` and remove every warning in `src/` and `tests/`.
4. **Wire into the suite**: add `mail_package_tests_pass` to `src/tests.rs` next to `ecs_package_tests_pass`; cross-check `vmm test --no-run --target windows` and `--target macos` in `pkgs/mail`.
5. **Docs**: add a `mail` section to `.agents/skills/writing-vex/SKILL.md` (package overview, allocator convention, clients) and document the std additions (`tls.system_roots_pem`, `wait_readable`) in the std sections there; add `docs/internals/mail.md` (architecture: flat part tree, response value tree, transport, mock-server tests) and note `crypt32` in `docs/internals/toolchain.md`; update the package list comment in `scripts/build-docs.sh`.
6. **Known limitations / possible follow-ups**: JMAP EventSource push not implemented; IMAP `STORE (UNCHANGEDSINCE)`/`MODIFIED` not handled; `refresh_session` reloads from the stored session URL; analyzer lets `ok(builder.view())` escape (we use `finish()` where results outlive the builder).
7. Run `./test.sh --quick` (and the std/mail tests), delete stray files (`pkgs/mail/target` is gitignored), then **delete this file**.

### Gotchas learned (Vex)

- No renaming in match bindings (`Response.Status { tag: rtag }` is a syntax error): rename the conflicting local instead.
- `break` inside `match` only leaves the match (W0005): use a flag.
- `panic(...)`/`assert(...)` as a match arm expression needs braces: `else => { panic("x"); }`.
- Assertions may not contain `&mut` calls (E0870): hoist into a local.
- A method named `list` clashes with `import std.collections.list` → `import std.collections.list as lists;`.
- `@view` results cannot be returned/stored from a method: keep text in a heap `u8[]` field + len (see `smtp.reply_text`, `imap.status_text`) or use `builder.finish()`.
- No adjacent string-literal concatenation or multi-line literals.

## Required Reading Before Designing the API

Before designing any public types, functions, error enums, or module layouts for `pkgs/mail`, **read [`spec/26-idiomatic-vex.md`](../../spec/26-idiomatic-vex.md)** (Idiomatic Vex) in full. Design the developer API in its spirit:
- Plain structs and enums for data; free functions (with `self` receivers where natural) for behaviour.
- Explicit allocators / arenas (`ctx.allocator` / `ctx.temp` or explicit `mut Allocator` / `mut Arena*` parameters) with clear ownership and zero hidden allocations.
- Explicit error enums (`Result<T, MailError>` / `Status<MailError>`), early returns, no hidden control flow.
- Simple, readable, composable APIs over clever abstractions — ask: *can a reader tell what it does without looking anything up?*
- Consistent, cross-platform behaviour across Linux, macOS, and Windows.

Also review [`CONTRIBUTING.md`](../../CONTRIBUTING.md) and [`.agents/skills/writing-vex/SKILL.md`](../../.agents/skills/writing-vex/SKILL.md) before writing code, and keep `///` doc comments (with compiling ```` ```vex ```` doc-test examples) up to date as modules are added.

## Goal

Provide an opt-in, pure-Vex first-party package (`pkgs/mail`) covering the core mail protocols and message formats needed to build a cross-platform mail client (e.g. with `pkgs/ui` + `pkgs/uic`), with zero external system dependencies so cross-compilation with `zig cc` works out of the box.

## Foundations Already in `std`

Leverage existing `std` modules rather than reimplementing primitives:
- `std.net` (`TcpStream`, DNS/socket addressing)
- `std.tls` (`TlsStream`, `tls.connect_host`, and **`tls.wrap_client`** for `STARTTLS` upgrades on an existing `TcpStream`)
- `std.http` + `std.json` (for JMAP and OAuth2 token flows)
- `std.encoding.base64`, `std.encoding.hex`, `std.encoding.url`
- `std.crypto` (CRAM-MD5 / SASL helpers if needed)
- `std.io` (`Reader`, `Writer`), `std.bytes`, `std.string`, `std.time`

If a genuinely general-purpose primitive is missing in `std` (e.g., socket timeouts or RFC 5322 date parsing), add it cleanly to `std` rather than duplicating it.

## Proposed Module Structure

```text
pkgs/mail/
├── vmm.toml
├── src/
│   ├── lib.vx          # Package root, shared types (Address, Mailbox, MailError, Auth, etc.)
│   ├── transport.vx    # Internal plain-TCP / TLS / STARTTLS buffered line stream over std.net + std.tls
│   ├── mime.vx         # RFC 5322 headers/messages, MIME multipart parsing & building, encodings
│   ├── smtp.vx         # SMTP client (implicit TLS + STARTTLS, PLAIN/LOGIN/XOAUTH2, send)
│   ├── imap.vx         # IMAP4rev1/rev2 client (parser, commands, IDLE, UIDPLUS, MOVE, CONDSTORE/QRESYNC, XOAUTH2)
│   └── jmap.vx         # JMAP client (RFC 8620/8621 over std.http + std.json)
└── tests/
    └── ...             # Unit tests and deterministic protocol transcript / mock-server tests
```

## Phased Milestones

### Phase 1 — Shared Core & `mail.mime`
- Shared types: `Address`, `Header`, `Message`, `Part`, `Attachment`, `MailError`.
- Address list parsing & formatting (RFC 5322 display names, angle-addrs, groups).
- Header folding/unfolding, RFC 2047 encoded-words (`=?UTF-8?B?...?=` / `=?UTF-8?Q?...?=`), RFC 2231 parameter continuations.
- Transfer encodings: Base64 (via `std.encoding.base64`), Quoted-Printable encode/decode, 7bit/8bit/binary.
- Multipart parser & builder (`multipart/mixed`, `multipart/alternative`, `multipart/related`), tolerant of real-world malformed mail.
- Character set handling (UTF-8 native, plus pragmatic decoding for common legacy charsets like ISO-8859-1 / Windows-1252).

### Phase 2 — Shared Transport & `mail.smtp`
- Internal buffered line/chunk transport supporting plain `TcpStream`, implicit TLS (`465`), and `STARTTLS` upgrade (`587`) via `std.tls.wrap_client`.
- SMTP client: `EHLO`, capability parsing, `STARTTLS`, `AUTH` (`PLAIN`, `LOGIN`, `XOAUTH2`), `MAIL FROM`, `RCPT TO`, `DATA` (dot-stuffing), `RSET`, `QUIT`.
- High-level helper to send a `mime.Message` cleanly.

### Phase 3 — `mail.jmap`
- JMAP Core (RFC 8620) session discovery, authentication (Bearer / Basic), batched method calls, blob upload/download.
- JMAP Mail (RFC 8621): `Mailbox/get`, `Email/query`, `Email/get`, `Email/set`, `Email/changes`, `EmailSubmission/set`, `Thread/get`.
- Built directly on `std.http` + `std.json`.

### Phase 4 — `mail.imap`
- IMAP tokenizer & S-expression response parser (tagged/untagged/continuation responses, literals `{N}` / `{N+}`, `ENVELOPE`, `BODYSTRUCTURE`, flags, `UID`).
- Connection lifecycle: implicit TLS (`993`), `STARTTLS` (`143`), `CAPABILITY`, `LOGIN`, `AUTHENTICATE` (`PLAIN`, `XOAUTH2`), `LOGOUT`, `NOOP`.
- Folder & message operations: `LIST`, `SELECT`/`EXAMINE`, `CREATE`/`DELETE`/`RENAME`, `SEARCH`/`UID SEARCH`, `FETCH`/`UID FETCH` (headers, envelopes, body sections, streaming large parts), `STORE`/`UID STORE`, `COPY`/`MOVE`, `APPEND`, `EXPUNGE`.
- Modern client extensions: `IDLE` (push notifications with clean cancellation/timeout), `UIDPLUS`, `MOVE`, `CONDSTORE` / `QRESYNC` (incremental sync).

### Phase 5 — Hardening & Integration
- Comprehensive unit tests + deterministic protocol transcript / loopback tests (no live internet required for `vmm test`).
- Fuzz/malformed-input test cases for MIME and IMAP parsers.
- Verify `vmm test` and `vmm test --doc` pass cleanly, and wire `pkgs/mail` into the repo's package test suite (`test.sh` / docs) if appropriate.
- **Delete `pkgs/mail/temp_plan.md`**.
