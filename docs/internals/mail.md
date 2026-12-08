# Mail package (`pkgs/mail`, opt-in `vex_packages = ["mail"]`)

Pure-Vex implementation of MIME, SMTP, IMAP and JMAP on top of `std.net`, `std.tls`, `std.http` and `std.json` (no external C dependencies, cross-compiles with `zig cc` to Linux, macOS and Windows).

## Architecture

- **Allocator convention**: Every function that returns parsed structures takes a `mut Allocator` and allocates all returned slices/strings there; callers typically pass an `ArenaAllocator` and reset or destroy it once done. Error reply text on clients (`smtp.Client.reply_text`, `imap.Client.status_text`, `jmap.Client.error_text`) is stored in a heap-owned `u8[]` buffer on the client (avoiding `@view` escape issues).
- **Flat MIME part tree (`src/mime.vx`)**: `mime.parse` is zero-copy — header names/values and raw bodies are views into the input `string`. Parts are stored in a single depth-first `Part[]` slice where `parts[0]` is the root message and the descendants of `parts[i]` are `parts[i + 1 .. parts[i].end]`. Each part carries its RFC 3501 IMAP section number (`1`, `1.2`, etc.). `message/rfc822` parts recurse into the same array; nesting past `MAX_DEPTH` or `MAX_PARTS` degrades to an opaque leaf.
- **IMAP response value tree (`src/imap/wire.vx`, `src/imap.vx`)**: Responses are parsed into a `Value` tree (`Nil`, `Atom`, `Number`, `Str`, `List`) with bracketed atoms kept intact (`BODY[HEADER.FIELDS (SUBJECT)]<0>`), `{N}`/`{N+}`/`~{N}` literals resolved, and nesting capped at `MAX_NESTING`. `imap.Client` buffers unsolicited events (`EXISTS`, `EXPUNGE`, `FETCH`, `VANISHED`, alerts) for retrieval via `take_events`, supports streaming large literals directly to an `io.Writer` (`uid_fetch_to`), and implements `IDLE` using `wait_readable(timeout)`.
- **Shared transport (`src/transport.vx`)**: `Conn` wraps either a plain `TcpStream` or a `TlsStream` with a read buffer (`read_line` returning `@view`, `read_exact`, `copy_exact`, `wait_readable`). `start_tls` rejects any pre-buffered plaintext bytes (mitigating STARTTLS response injection) before calling `std.tls.wrap_client`. Default `TlsOptions` (empty `ca_pem`) loads OS trust anchors via `std.tls.system_roots_pem`.
- **JMAP client (`src/jmap.vx`)**: Owns a keep-alive HTTP/1.1 connection over `transport.Conn` (handling chunked transfer encoding, redirects without HTTPS→HTTP downgrade, and one retry on stale keep-alive sockets), session discovery, batched method calls with result references, and blob upload/download.
- **Tests**: Unit tests live in `src/*.vx`; deterministic loopback transcript tests (`tests/smtp_test.vx`, `tests/imap_test.vx`, `tests/jmap_test.vx`) drive a scripted server (`tests/mock_server.vx`, supporting plain TCP, STARTTLS and implicit TLS with a localhost test cert); `tests/fuzz_test.vx` runs a deterministic mutating PRNG over every parser and decoder. Wired into `cargo test` via `mail_package_tests_pass` in `src/tests.rs`.

## Known limitations

- JMAP EventSource push is not implemented.
- IMAP `STORE (UNCHANGEDSINCE)` / `MODIFIED` is not handled.
- `jmap.Client.refresh_session` reloads from the stored session URL.
