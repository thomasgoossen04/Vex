# Clustering & deploying with `vexd`

Because you built WishBox as a **`web module`** — single-threaded handlers, zero mutable globals,
and all state stored in `@web.Table` (`c.tx`) — you do **not** need to rewrite a single route to
move from your laptop to a fault-tolerant 3-node cluster.

`vexd` is the single static cluster daemon (cross-compiled with `zig cc`) that runs on every node.
It owns:
- **Public HTTP(S) ingress** (`--tls-cert` / `--tls-key`, optional mTLS with `--tls-client-ca`) and
  **worker supervision** (`--workers N`): a built-in proxy spreads traffic over N worker processes
  and rolls releases out one worker at a time.
- **Replicated `std.kv` tables** via Raft consensus (if one node crashes, the remaining two keep
  serving with zero data loss).
- **Native Raft peer networking** (`--peer-listen` / `--peers`): elections, replication and
  follower-to-leader forwarding of every `c.tx` commit over framed TCP.
- **The private `/_admin` dashboard** (Cluster Map, hardware stats, shard placement, audit log,
  and live SSE logs).

```mermaid
flowchart TB
    Client["Users (Browsers)"] --> N1["Node 1 (vexd)\nRaft Leader + Workers"]
    Client --> N2["Node 2 (vexd)\nRaft Follower + Workers"]
    Client --> N3["Node 3 (vexd)\nRaft Follower + Workers"]
    N1 <-->|"peer port 7001\nAppendEntries + forwarded c.tx"| N2
    N1 <-->|"peer port 7001\nAppendEntries + forwarded c.tx"| N3
    N2 <-->|"Heartbeats & Elections"| N3
    Ops["Operator CLI\n(vex web ...)"] -->|"127.0.0.1:9090\nBearer Token"| N1
```

## Step 1: Prepare your `web module` & schema migrations

Before promoting a new version of WishBox across a cluster, database migrations (such as seeding
the initial admin account or backfilling a new field) must run **once** — never three times in
parallel on three nodes.

Tag migration functions with `@web.Migrate(version)`. `web.migrate.run_pending` runs each pending
version in ascending order and records `schema_version` atomically so re-runs are a no-op:

```vex
module wishbox_migrations;

import std.kv;
import std.kv.Db;
import web;
import web.migrate;

@web.Migrate(version: 1)
void m1_seed_admin() {
    // Runs once when moving from schema v0 -> v1 (seed initial admin user).
}

@web.Migrate(version: 2)
void m2_add_wishlist_index() {
    // Runs once when moving from schema v1 -> v2.
}

int main() {
    mut Db db = kv.open_memory(ctx.allocator, kv.default_options()).expect("kv");
    defer db.close();

    // First run executes v1 and v2 in order.
    usize ran = migrate.run_pending(&mut db).expect("migrations");
    assert_eq(ran, 2 as usize);
    assert_eq(migrate.current_version(&db).unwrap(), 2 as u32);

    // Subsequent boots or restarts are completely idempotent (0 migrations run).
    usize again = migrate.run_pending(&mut db).expect("idempotent");
    assert_eq(again, 0 as usize);
    return 0;
}
```

## Step 2: Bootstrap a 3-node `vexd` cluster

Install or cross-build `vexd` for your server architecture (`--target linux-static` or
`--target linux-arm64-static`), then start three nodes. Every node gets a unique `--node-id`
(1-9), its own Raft **peer port** (`--peer-listen`), and the peer ports of the *other* nodes
(`--peers id=addr,...`). The cluster size is the number of peers plus one, so every node must list
the same membership:

```sh
# Node 1 (omit --admin-token on first run to print a generated bootstrap token)
vexd --node-id 1 \
     --listen 0.0.0.0:8080 \
     --admin-listen 127.0.0.1:9090 \
     --admin-token "$VEX_ADMIN_TOKEN" \
     --peer-listen 10.0.0.1:7001 \
     --peers 2=10.0.0.2:7001,3=10.0.0.3:7001 \
     --workers 4 \
     --data-dir /var/lib/vexd/node1

# Node 2
vexd --node-id 2 \
     --listen 0.0.0.0:8080 \
     --admin-listen 10.0.0.2:9090 \
     --admin-token "$VEX_ADMIN_TOKEN" \
     --peer-listen 10.0.0.2:7001 \
     --peers 1=10.0.0.1:7001,3=10.0.0.3:7001 \
     --workers 4 \
     --data-dir /var/lib/vexd/node2

# Node 3
vexd --node-id 3 \
     --listen 0.0.0.0:8080 \
     --admin-listen 10.0.0.3:9090 \
     --admin-token "$VEX_ADMIN_TOKEN" \
     --peer-listen 10.0.0.3:7001 \
     --peers 1=10.0.0.1:7001,2=10.0.0.2:7001 \
     --workers 4 \
     --data-dir /var/lib/vexd/node3
```

`--workers 4` runs the node as a supervisor with four service workers (Step 3). Within a second or two the nodes elect a leader; `/_admin/map` shows it and the shard's replica
set. Kill the leader and the remaining two elect a new one automatically.

How a write travels (for a service that embeds the cluster runtime with `web.node`, shown in the next lesson; `vexd`'s own control worker uses it for the admin API and release records): the handler runs on whichever node received the request and buffers its
`c.tx` reads and writes. On commit, that read-set and write-set are sent to the **Raft leader**
(directly, if the node is the leader). The leader proposes them, and when the entry reaches a
quorum **every replica re-validates the read-set against its own committed key versions** and applies
the writes (or rejects them). The result is identical on all nodes, so a stale read surfaces as
the same `TxError.Conflict` you already retry on a single node. Two things to keep in mind:

- A follower's own copy catches up a moment after the commit returns, so a read right after a
  write on a *different* node may be slightly stale; reads that must be current use the `.fresh`
  read tier.
- Writes need a quorum: with two of three nodes down, commits fail (after a 3 s timeout) instead of
  losing data.

> **Secure the peer port.** Add `--cluster-key "$VEX_CLUSTER_KEY"` (the same secret, at least 16
> bytes, on every node) and every peer frame is encrypted and authenticated with
> XChaCha20-Poly1305 (a random nonce per frame, a timestamp inside the sealed data so replays older
> than a minute are rejected). Without the key the link is plain TCP, so bind it to a private
> network or WireGuard interface either way.
>
> **HTTPS.** `--tls-cert cert.pem --tls-key key.pem` serves public ingress over TLS 1.2 with the
> bundled BearSSL. Adding `--tls-client-ca ca.pem` demands a client certificate signed by that CA
> (mTLS); the verified identity reaches your handlers as the `X-Client-Cert-CN` and
> `X-Client-Cert-SHA256` headers (client-supplied copies of these headers are always stripped).
> WebSocket and live-query upgrades need a plain listener, so terminate TLS in front of those
> endpoints or use a separate port.
>
> `vexd join --seed` only checks that the seed is reachable — membership comes from `--peers`.

> Keep `--admin-listen` bound to `127.0.0.1` or a private VPN/WireGuard interface — never expose
> port `9090` to the public internet.

## Step 3: Build & deploy with canary rollouts

Start each node with `--workers N` and `--data-dir`. The node then runs as a **supervisor**:

- a permanent **control worker** (admin API, the Raft node, deploy bookkeeping),
- N **service workers** on loopback ports (`--worker-base-port`, default `18000`), and
- a **proxy** on the public port that spreads connections over the ready workers, never sends traffic
  to one that stopped accepting connections, and restarts workers that crash.

`vex web build` compiles your server binary (and optional `wasm32` client bundle) into
`target/web-dist/` with a content-addressed SHA-256 `manifest.json`. `vex web deploy` builds,
**uploads the binary** to the admin endpoint (`vexd` re-hashes it and stores it as
`<data-dir>/artifacts/<sha256>`; uploads are limited to 16 MiB), then records the release:

```mermaid
sequenceDiagram
    participant Dev as Developer (vex web deploy)
    participant Adm as vexd Admin API (:9090)
    participant Raft as Raft group (every node)
    participant Sup as Supervisor + proxy (every node)
    Dev->>Adm: POST /_admin/api/artifacts/<sha256> (binary)
    Adm->>Raft: replicate artifact bytes
    Dev->>Adm: POST /_admin/api/deploy { version: "1.1.0", canary_pct: 25 }
    Adm->>Raft: replicate deploy record
    Raft-->>Sup: every node sees the record
    Note over Raft: one node wins the migration lease,<br/>runs `release --migrate`, records "done"
    Sup->>Sup: start canary workers, wait until they accept connections
    Sup-->>Dev: 25% of new connections reach 1.1.0
```

A release binary has a small contract: it is started as

```sh
<release> --listen 127.0.0.1:<port> --node-id <n> --data-dir <data-dir>/releases/<version>
```

and answers `<release> --migrate --data-dir <dir>` by running its pending `@web.Migrate` steps and
exiting `0` (`migrate.run_pending`, Step 1). The migration runs **once per version across the whole
cluster**: the nodes race for a lease with an optimistic Raft transaction (only one commit can win),
the winner runs the command, and the others wait for its "done" record. A failed migration blocks
the rollout and is written to the audit log.

Unless you pass `--no-sandbox`, every release (and its migration) is started through
`vexd --sandbox-exec`: **Landlock** limits it to read-only access to the system libraries and
read-write access to its own `releases/<version>` directory (no `/home`, no other tenants' data), and
**seccomp** blocks `ptrace`, `mount`, `bpf`, kernel-module loading and similar syscalls. If the
sandbox cannot be applied the release is not started.

```sh
# 1. Cross-build a release artifact bundle (optional --target linux-static)
vex web build --release

# 2. Deploy v1.1.0 as a 25% canary (replicas = how many canary workers)
vex web deploy http://127.0.0.1:9090 \
    --service wishbox \
    --version 1.1.0 \
    --canary 25 \
    --replicas 2 \
    --release \
    --token "$VEX_ADMIN_TOKEN"

# 3. Watch live traffic, hardware usage, and logs across the cluster
vex web status --admin http://127.0.0.1:9090 --token "$VEX_ADMIN_TOKEN"
vex web top    --admin http://127.0.0.1:9090 --token "$VEX_ADMIN_TOKEN"
vex web logs   --admin http://127.0.0.1:9090 --token "$VEX_ADMIN_TOKEN"

# 4. Promote to 100% (a rolling swap: new worker up first, then the old one drains),
#    OR roll back instantly
vex web deploy   http://127.0.0.1:9090 --service wishbox --version 1.1.0 --canary 100 --token "$VEX_ADMIN_TOKEN"
vex web rollback wishbox --admin http://127.0.0.1:9090 --token "$VEX_ADMIN_TOKEN"
```

How the pieces behave:

| Order | What happens |
|-------|--------------|
| `--canary 1..99` | `replicas` canary workers start; exactly that percentage of new connections (evenly interleaved, not random bursts) goes to them; the rest stays on the stable release. |
| `--canary 0` or `100` | **Rolling swap.** For each stable worker a replacement on a fresh port starts, joins the proxy once it accepts connections, and only then is the old worker taken out of rotation; it keeps serving its open connections for a 3-second drain period before it stops. A replacement that never comes up leaves the old workers in place. |
| `rollback` | Drops the canary pool if there is one; otherwise rolls the stable pool back to the previous release. |

Stopping `vexd` (SIGINT/SIGTERM) stops its workers too.

## Step 4: Operating the cluster (`/\_admin` dashboard)

Open `http://127.0.0.1:9090/_admin` (with your Bearer token) to inspect:
- **Cluster Map (`/_admin/map`):** live SVG graph of all nodes with CPU/memory rings, Raft leader
  badges, replication lag links, and the shard replica placement matrix.
- **Prometheus metrics (`/_admin/metrics`):** scrape directly from Prometheus for long-term charts
  and Alertmanager alerting rules.
- **Live log stream (`/_admin/api/logs/stream`):** real-time `text/event-stream` SSE tail.
- **Node maintenance (`POST /_admin/api/action`):** drain a node (`drain`) before OS upgrades,
  transfer a shard leader (`leader_transfer`), or remove a retired node (`remove`), with every
  operator action recorded in `/_admin/audit`.

## Known limits

- Cluster membership is static (`--peers`); adding a node means restarting the others with the new
  list. Shard replicas are fixed when a shard is created (a split child keeps its parent's
  replicas).
- The peer link is sealed with a shared key, not certificates; there is no per-node identity.
- Cross-shard transactions use two-phase commit without a durable coordinator log: if the
  coordinating node dies between the phases, run `shard.abort_cross` to release the locks.
- Release binaries must honour `--listen`, `--node-id`, `--data-dir` and `--migrate` as described
  above; a service that wants replicated state embeds the `web.runtime` pieces itself (the next
  lesson shows them).

The next lesson adds what makes a cluster worth having: realtime pushes, background jobs, single-owner
state and sharded tables.
