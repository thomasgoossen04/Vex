# `web` package plan: status (TEMPORARY: delete before any commit)

Everything in the original plan is implemented and tested except the item marked **not done**.

## 1. Live multi-node cluster wiring: done
- [x] Raft peer loop: `web.peer.PeerNet` (non-blocking poller run from the node's event loop).
- [x] Follower-to-leader `c.tx` forwarding: `Store.remote_commit` + `peer.attach_store`; validation in `kv_store.apply_tx_op`.
- [x] Native HTTPS: `web.server.serve_tls*`, `vexd --tls-cert/--tls-key/--tls-client-ca`.
- [x] Peer link security: shared-key sealed frames (`--cluster-key`, XChaCha20-Poly1305) instead of TLS/mTLS.
- [x] Binary upload, SHA-256 storage, replicated artifacts, replicated deploy records.
- [x] Migrations once via Raft (optimistic lease) before promotion.
- [x] Supervisor + proxy: rolling swap, canary split, instant rollback (`web.supervisor`, `web.proxy`).
- [x] Linux sandbox: Landlock + seccomp (`vexd --sandbox-exec`).

## 2. Auth, crypto, frontend: done
- [x] RS256 / ES256 JWT, JWKS RSA/EC keys, `std.crypto.pki`, X.509 client certs and mTLS (`std.tls`, `web.auth.mtls`).
- [x] Remote HTTPS JWKS + OIDC discovery with a shared cache (`web.fetch`).
- [x] WebAuthn attestation and COSE assertion verification (`web.webauthn`).
- [x] `web.secrets` replication through Raft (`enable_replication`).
- [x] wasm32 `fetch` stub in `web.rpc.call`.
- [x] Spec section (`spec/20-module-kinds.md`) and tutorial index link.

## 3. Scale-out: done
- [x] Sharded tables / multi-Raft, split, merge, placement (`web.shard`) and cross-shard 2PC (`commit_cross`).
- [x] Entity tier, `@web.Ws` / `@web.Live` owner routing (`web.entity`, `web.ws`, `web.live`).
- [x] Eventual tier (`web.eventual`, gossip over `PeerNet`).
- [x] Queue / Cron (`web.outbox`, `web.jobs`, `c.after`).
- [x] Live queries (`c.subscribe`, `web.livequery`, change feed).
- [ ] **Not done:** fibers for blocking outbound calls (needs language/runtime support for stackful coroutines).

## Repo rules
- Delete this file (`temp_plan.md`) before any commit.
- `docs/internals/web.md` and `.agents/skills/writing-vex/SKILL.md` are kept in sync.
- Run `./test.sh` (at least `--quick`) before finishing.
