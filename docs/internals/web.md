# `web` package

`pkgs/web` is the attribute-routed fullstack web service package (`vex_packages = ["web"]`).

## `web` module kind (`pkgs/web/emitter/main.vx`)

Registered in `pkgs/web/vmm.toml` under `[module_kinds] web = { path = "emitter/main.vx" }`, so any
project depending on `web` can write `web module service;`:
- Auto-imports `web` as its prelude.
- Enforces single-threaded, side-effect-controlled handlers: disallows `spawn` / `parallel for` /
  `Mutex` / `atomic` (`allow_threads = false`), `@c_import` (`allow_c_import = false`), and direct
  I/O (`std.fs.*`, `std.net.*`, `std.process.*`, `std.thread.*`).
- Rejects mutable globals in `web module`s.
- Validates route paths (`/` prefix, <= 8 `:param` segments, no duplicate `:param`), checks literal
  `c.param("...")` calls inside handlers against the route's declared `:param` segments at compile
  time, and checks `@web.Table` structs tag exactly one `@web.Key` field.

## Routing, transactions & middleware (`pkgs/web/src/lib.vx`)

- Route attributes: `@web.Get`, `@web.Post`, `@web.Put`, `@web.Delete`, `@web.Page`, `@web.Static`
  (`path`, optional `use: [...]`) and `@web.Rpc` (`name`, optional `use: [...]`, served at
  `POST /_rpc/<name>`).
- Middleware: `@web.Middleware("name", weight: N, global: bool, after: bool)` on `web.Flow (mut web.Ctx*)`.
  Pre-handler middlewares run sorted by `weight` ascending (source order on ties); `after: true`
  middlewares run in reverse weight order.
- Guards: `@web.Require(scope: "...", role: "...")` is matched by function name against `@collect(Require)`
  and enforces `c.principal()` (401/403). `@web.OnError` hooks 5xx responses.
- `Ctx` provides `param`, `query_param`, `header` (case-insensitive), `cookie`, `json_body<T>`,
  `json_resp<T>`, `principal`/`set_principal`, `require_scope`/`require_role`, `set_header`, a
  per-request `mut Allocator alloc`, and an optional `pub mut table.Tx? tx`.
- `web.handle_with_store(store, ...)` opens a `table.Tx` per request, attaches it to `c.tx`,
  auto-commits when `status < 500`, and retries up to `MAX_TX_RETRIES = 5` on `TxError.Conflict`.
- Note on C23 lowering: file-scope `@collect` tables with slice attribute fields (`use: ["auth"]`)
  rely on `emit_array_to_slice` in `src/c_emitter.rs` emitting `(T const[]){ ... }` compound literals.

## Modules in `pkgs/web/src/`

- `table.vx` (`web.table`): optimistic transactional `Table<V>` over `std.kv` + `std.pack` (`@schema`).
  Snapshot reads, read-your-writes, per-key version tracking, `TxError.Conflict` detection, and atomic
  `kv.WriteTxn` apply.
- `page.vx` (`web.page`): `@web.Page` / `@web.Static` HTML5 rendering with base64-encoded `std.pack`
  initial state (`<script id="__vex_state" type="application/vex-pack">`) and `decode_state<T>`.
- `rpc.vx` (`web.rpc`): `std.pack`-framed `@web.Rpc` (`arg<Req>`, `reply<Res>`, `call<Req, Res>`).
- `mw.vx` (`web.mw`): `request_id`, `body_limit`, `security_headers`, `cors`, `csrf`, `RateLimiter`, `etag`, `compress` (gzip/deflate).
- `auth.vx` (`web.auth`): constant-time compare, Bearer (RFC 6750), Basic (RFC 7617), JWT HS256, EdDSA/Ed25519, RS256 and ES256 (RFC 7515/7518/7519/8037/8725; `split_jws` enforces a single allowed `alg`), HMAC webhooks, HOTP/TOTP (RFC 4226/6238), signed session cookies (RFC 6265bis), hashed API keys, PBKDF2-HMAC-SHA256 password hashing, `Table`-backed sessions, and single-use magic-link tokens.
- `jwks.vx` (`web.jwks`): RFC 7517 JWK/JWKS parser (`OKP`/`Ed25519`, `RSA`, `EC`/`P-256`, `oct`), `kid` lookup, rate-limited refresh window, and `verify_jwt` dispatch by key type.
- `oidc.vx` (`web.oidc`): RFC 7636 PKCE S256, OIDC Discovery, URL builders, provider presets (Auth0, Google, Entra, Okta, GitHub, Keycloak, Generic), authorization server metadata + `AuthCode` table, and WebAuthn/FIDO2 challenge + `clientDataJSON` verification.
- `secrets.vx` (`web.secrets`): `std.kv`-backed encrypted-at-rest `SecretStore` (`enable_replication` routes ciphertext and audit rows through a `Store.remote_commit`-style hook; audit keys become `timestamp||node||seq`; reads fail closed without quorum) (SHA-256 CTR + Encrypt-then-MAC HMAC-SHA256) with atomic master key rotation and append-only audit log.
- `obs.vx` (`web.obs`): structured log ring buffer, request/status/byte/conflict counters, latency histogram, Prometheus `/_admin/metrics`, JSON `/_admin/api/stats`, `/_admin` HTML overview, and node-local `KvTelemetry` (`std.kv`-backed 1s/1m/1h downsampled metric buckets, bounded retention, filtered log queries, and SSE formatting).
- `peer.vx` (`web.peer`): live Raft networking. `PeerNet` is a single-threaded, non-blocking poller (`pump`) that ticks `PersistentRaftKv`, accepts/reads framed peer connections, applies committed entries and flushes the Raft outbox over cached outbound TCP connections. Frame = 4-byte length + kind byte (`FRAME_ENVELOPE`, `FRAME_TX`, `FRAME_TX_REPLY`) + body. Transactions: `table.Tx.commit` with a `Store.remote_commit` hook encodes a `table.TxPayload` (read set with seen versions + writes); `submit_tx` proposes it locally on the leader or forwards it over a short TCP connection (`FRAME_TX`) to `node.leader_id`'s peer port; the leader proposes `KvOp{table: "__web_tx"}` and answers `FRAME_TX_REPLY` once `tx_result(index)` appears. Validation happens in the state machine (`kv_store.apply_tx_op` → `table.apply_payload`, version stamp = log index), so every replica reaches the same Ok/Conflict. Outcomes live in the local `__web_tx_result` table (last 1024 indexes). No TLS/auth on the peer port yet.
- `server.vx` (`web.server`): HTTP/1.1 server over `std.net` + `std.http` with per-request `ArenaAllocator`, full header forwarding, and a separate `AdminConfig` listener (default `127.0.0.1:9090`, Bearer token optional; `/_admin*` is not exposed on public ingress by default).
- `raft.vx` (`web.raft`): deterministic Raft consensus state machine (elections, heartbeats, `AppendEntries`, `RequestVote`, `InstallSnapshot`, log compaction, commit index, `.fresh` `begin_read_index`/`is_read_ready`, `poll_committed`).
- `kv_store.vx` (`web.kv_store`): `PersistentRaftKv` persisting Raft term/vote/log/snapshots in `std.kv` with restart recovery, snapshot compaction/restore, and `.fresh` linearizable reads.
- `cluster.vx` (`web.cluster`): `ReplicatedKv`, `ControlPlane` (nodes, services, canary/rollback, shards, audit log), and framed `std.pack` TCP transport over `std.net`.
- `migrate.vx` (`web.migrate`): `@web.Migrate(version)` runner executing pending migrations once in version order with atomic `schema_version` tracking in `std.kv`.
- `scatter.vx` (`web.scatter`): multi-node HTTP scatter-gather fan-out for stats and timestamp-merged logs across peer admin endpoints with graceful gap reporting for unreachable peers.
- `admin_ui.vx` (`web.admin_ui`): full `/_admin` HTML/SVG/JSON dashboard (graphical SVG Cluster Map with CPU/mem rings, leader badges, lag-colored Raft links, shard placement matrix, SSE `/_admin/api/logs/stream`, `POST /_admin/api/deploy`, and `POST /_admin/api/action`).

## Cluster runtime

- `node.vx` (`web.node`): the whole node in one value (`Node`: `PersistentRaftKv`, `PeerNet`, `table.Store`, entities, sockets, live queries, sessions, eventual replica, `ShardedStore`, `Runtime`). `start` fills it in place (it holds pointers to its own fields, so it must not move). `vexd` and embedding services both use it.
- `runtime.vx` (`web.runtime`): `Runtime` ties the tiers together: `attach` installs `peer.app_handler` (channel 1/3 entity, 2 rooms), gossip and `attach_store`; `pump` is one event-loop step; `run_background` drains `@web.Queue` and runs `@web.Cron` (leader drains the queue; cron ownership via `CronMode`).
- `peer.vx` (`web.peer`): frames `FRAME_ENVELOPE/TX/TX_REPLY` (primary group), `FRAME_SHARD/SHARD_TX/SHARD_OP` (secondary Raft groups; `ExtraGroup.members` maps local ids to physical nodes), `FRAME_GOSSIP` (eventual snapshots), `FRAME_APP` (channel byte + payload for entity and room forwarding). `set_cluster_key` seals every frame with XChaCha20-Poly1305 (HKDF-derived key, random nonce, timestamp inside the sealed bytes, 60 s window); an unauthenticated frame errors and the connection is dropped. `submit_op(shard, which, payload)` submits a plain tx or a 2PC step to the shard leader.
- `kv_store.vx` additions: a bounded in-memory **change feed** (`changes`, `changes_since`) published after every apply (plain ops and the writes of valid txs); `SPLIT_TABLE` ops (`apply_split` hands rows `>= key` and their `__web_versions` to `split_sink` and deletes them locally; `upper_bound` persisted in `__web_range`; writes at or above it are rejected on apply; an empty key is a merge); `PREPARE/COMMIT/ABORT_TABLE` ops for 2PC (`__web_locks`, `__web_stage`; locked keys reject other txs; outcomes recorded in `__web_tx_result`).
- `shard.vx` (`web.shard`): `ShardMap` (sorted ranges, `route`, `apply_split`, `apply_merge`, `place`), `ShardedStore` (heap-allocated `PersistentRaftKv` per group registered with `PeerNet.add_group`; `sync` consumes split/merge change events to create children and update the map), and `commit_cross` (prepare on each participant, then commit or abort; no durable coordinator log, `abort_cross` is the operator recovery).
- `entity.vx` (`web.entity`): `owner_of` is rendezvous hashing over the live set; `run_local` runs the handler in a `table.Tx` over `__web_entity` (retry on conflict); `send`/`ask_start`/`ask_poll`/`on_app` forward to the owner over `FRAME_APP`.
- `ws.vx` / `live.vx`: RFC 6455 handshake and framing, `Hub` (per-room connections; non-blocking `pump`; no fragmentation support), `Live` (owner routing, `publish`, `@web.Live` handlers, `CHANNEL_LIVE` forwarding).
- `livequery.vx`: `Subscription`/`poll` format change events as SSE; `Hub` holds adopted sockets and `pump` streams them. `web.subscribe` (`c.subscribe`) only tags the response (`X-Vex-Subscribe`); the server adopts the connection.
- `eventual.vx`: `GCounter`/PN-counters/LWW registers; `merge_bytes` is the join; `allow` is a fixed-window global rate limit (over-admits by the gossip lag).
- `outbox.vx` / `jobs.vx`: `c.after` writes a `JobRow` into `__web_queue` inside the request tx; `drain` runs handlers then deletes the row (at-least-once); `run_cron` claims a run by committing `last_run_ms` before executing; schedules are `every N[smhd]` or 5-field cron (UTC).
- `fetch.vx` (`web.fetch`): outbound HTTP(S) GET with `std.tls`; `jwks_cached` keeps the JWKS in the replicated `__web_jwks_cache` table (TTL + forced-refresh window); `discover` fetches OIDC discovery.
- `webauthn.vx`: minimal CBOR reader, COSE keys (EC2/RSA/OKP), authenticator data, attestation `none`/`packed` (self or `x5c` P-256 leaf), ES256/RS256/EdDSA assertions, signCount clone check.
- `auth/mtls.vx`: certificate identity (CN, RFC 8705 thumbprint) and `cnf.x5t#S256` token binding.
- `rpc.vx`: on `wasm32` the call goes through the host import `env.vex_fetch` (`vx_web_fetch.h`); native builds dispatch in-process. The wasm path is compiled only for `target.arch == "wasm32"`.

## Daemon, supervisor and CLI

- `proxy.vx` (`web.proxy`): non-blocking TCP relay with a stable and a canary pool; canary selection is Bresenham-style (`floor((n+1)*pct/100) > floor(n*pct/100)`), dead backends are marked not ready and skipped.
- `supervisor.vx` (`web.supervisor`): owns the public listener and the worker processes. The **control worker** (`CONTROL_SLOT`) is a permanent `vexd --worker` with the admin API and Raft; service workers are proxied. Releases are driven by `<data-dir>/control.json` (`seq`-ordered `deploy`/`rollback` orders): rolling swap launches the replacement on a new port, waits for it to accept connections, then retires the old worker (3 s drain); canary starts a separate pool; rollback drops the canary or swaps back to the previous release. Crashed workers restart on the same port.
- `sandbox.vx` + `vx_sandbox.h`: `vexd --sandbox-exec [--sandbox-ro a,b] [--sandbox-rw c] -- prog args` applies `no_new_privs`, Landlock (ABI 1-3; files get file-only rights) and a seccomp deny list, then `execv`s. A kernel without Landlock reports it in the mask; a failed `apply` aborts instead of running unconfined.
- `pkgs/web/vexd/src/main.vx`: three roles (node, supervisor, sandbox trampoline). Node mode runs `web.node`, serves HTTP or HTTPS (`--tls-cert/--tls-key`, mTLS via `--tls-client-ca`; identity reaches handlers as `X-Client-Cert-CN/-SHA256` after stripping client-sent copies), adopts SSE/WebSocket upgrades for plain listeners, and exposes `GET /_admin/api/runtime`. Release plumbing: `POST /_admin/api/artifacts/<sha256>` stores the file (re-hashed) and replicates the bytes into `__web_artifacts`; `POST /_admin/api/deploy` (409 `artifact_missing` for an unknown digest) replicates a record into `__web_deploy/current`; every node's `deploy_sync` follows the change feed, materialises artifacts, runs migrations through a lease (`__web_lease`: optimistic tx reading version 0, only one commit wins; the winner runs `<release> --migrate`, then writes `__web_migrate_done/<version>`; others wait) and finally writes `control.json` for its supervisor.
- `pkgs/web/vexd/src/feed.vx` (`--update-feed`, supervisor mode only): a thread that polls a signed feed with `update.client` (data in `<data-dir>/feed/`), copies the binary named after the product into `artifacts/<sha256>`, runs `--migrate` on it, and writes `control.json` with `seq` = Unix ms, the same scheme as admin pushes, so the two interleave by time. It is per node: nothing is replicated, every node that should follow the feed needs the flags, and migrations run once on each of them. `<data-dir>/feed/deployed` records the last version taken from the feed, so a manual rollback is not undone by the next poll. A canary deployed this way is promoted by hand. `vexd` therefore depends on the `update` package; `web` itself does not. Test: `vexd_deploys_from_an_update_feed`.
- `src/web_cli.rs` + `src/main.rs`: `vex web <build|deploy|status|logs|top|rollback>`; `deploy` builds, uploads the binary to the artifacts endpoint, then posts the release.
- `src/vmm.rs`: `[c] c_sources` compiles and caches vendored `.c` files per target via `toolchain.rs`; BearSSL 0.6 is compiled on demand only when `vx_tls.h` is referenced (tree-shaken otherwise). Everything BearSSL-backed (`std.tls`, `std.crypto.pki`) references `vx_tls.h`.

## std foundations, guide & examples

- `std/src/os/stats.vx` + `std/src/vx_stats.h`: cross-platform CPU/mem/disk/process stats (`std.os.stats`).
- `std/third_party/monocypher/` + `std/third_party/bearssl/` + `std/src/crypto/{sha512,hkdf,pbkdf2,argon2,aead,ed25519,pki}.vx` + `std/src/tls.vx`: vendored Monocypher 4.0.2 & BearSSL 0.6 with RFC-tested crypto primitives and TLS 1.2 client/server streams. `pki` adds RS256/ES256 verification and leaf-certificate P-256 key extraction; `tls` supports client certificates (`ClientConfig.client_cert_pem/client_key_pem`) and mTLS servers (`ServerConfig.client_ca_pem` + `require_client_cert`, `peer_certificate`, `peer_common_name`; the server wraps BearSSL's X.509 engine to capture the verified leaf).
- `guides/web/`: 11-lesson guided tutorial building the fullstack **WishBox** app with Mermaid diagrams (rendered in `vex docs`); every non-`ignore` snippet is compiled and run by `cargo test guide_examples_compile_and_run` (blocks that need BearSSL are `no_run`).
- `examples/web_hello`, `examples/todo` (`web module service;` using `c.tx` directly + OIDC login test).

## Not done

- Fibers for blocking outbound calls (needs stackful coroutines in the language runtime).
- Durable 2PC coordinator log, dynamic cluster membership, per-node identity on the peer link (a shared key is used instead of TLS), WebSocket fragmentation, WebSocket/SSE upgrades over TLS listeners.
