# Realtime, background work & scaling out

Lesson 10 got WishBox onto three nodes. This lesson adds the tiers that make a cluster useful: pushing
changes to browsers, work that must happen exactly when a request commits, state that has one owner,
and data that outgrows one Raft group. Every snippet below runs as written.

## Embedding the cluster runtime

`vexd` supervises and proxies your release, but state replication lives in your service. The
`web.node` module is the whole node in one value (Raft store, peer links and every tier below).
You start it once, give each request a transaction on its store, and call `pump` from your event
loop:

```vex
module example;

import std.net;
import std.string as str;
import web.node;
import web.peer;
import web.table;

int main() {
    mut peer.PeerAddr[1] nobody;     // a one-node cluster has no peers
    mut node.Node* n = node.Node.create(ctx.allocator, node.NodeOptions {
        node_id: 1,
        peers: nobody[0..0],
        peer_listen: net.socket_addr(net.localhost_v4(), 0),
        data_dir: "",
    }).unwrap();
    defer n.destroy();
    bool led = n.wait_for_leader(3000);
    assert(led);

    // Every `c.tx` commit on `n.store` goes through the Raft log (a quorum of the peers listed in
    // `NodeOptions.peers`), then applies on every replica.
    mut table.Tx tx = table.begin(&mut n.store).unwrap();
    tx.put_raw("wishes", str.as_bytes("w1"), str.as_bytes("moon")).unwrap();
    tx.commit().unwrap();
    tx.destroy();
    return 0;
}
```

Pass `peers` for a real cluster (the other nodes' peer addresses) and call `peer.set_cluster_key(...)`
before `start` to encrypt the links. The loop of a server is then: accept a connection, serve it with
`web.handle_with_store(&mut n.store, ...)`, `n.pump()`, and about once a second `n.background(now_ms)`.

## Live queries: push changes to browsers

A handler returns `c.subscribe(TABLE)` and the server keeps that connection open, streaming every
**committed** change of the table as Server-Sent Events. The stream is driven by the Raft apply
stream of the node the browser is connected to, so every node shows the same changes in the same
order, and a browser that reconnects with `Last-Event-ID` resumes without gaps.

```vex
module example;

import std.string as str;
import web.kv_store;
import web.livequery;

int main() {
    mut kv_store.PersistentRaftKv rkv = kv_store.PersistentRaftKv.open_memory(ctx.allocator, 1, 1, 3, 1).unwrap();
    defer rkv.close();
    for (_ in 0..8) { _ = rkv.tick(); }                 // a single node elects itself

    mut livequery.Subscription sub = livequery.subscribe(&rkv, "wishes", false);
    _ = rkv.put("wishes", str.as_bytes("w1"), str.as_bytes("moon")).unwrap();
    _ = rkv.put("other", str.as_bytes("x"), str.as_bytes("ignored")).unwrap();
    _ = rkv.apply_committed().unwrap();

    string events = livequery.poll(&mut sub, &rkv, ctx.allocator).unwrap();
    assert(str.contains(events, "event: change"));
    assert(str.contains(events, "\"key\":\"w1\""));
    assert(!str.contains(events, "ignored"));            // only the subscribed table
    return 0;
}
```

## Background work that cannot be lost

`c.after("topic", payload)` writes a job row **inside the request's transaction** (a transactional
outbox): the job exists if and only if the request committed. A `@web.Queue("topic")` function
consumes it. `@web.Cron("every 30s")` or `@web.Cron("*/15 * * * *")` runs a function on a schedule.

```vex
module example;

import web.jobs;

int main() {
    // Schedules: fixed intervals and 5-field cron (minute hour day month weekday).
    jobs.Schedule every = jobs.parse_schedule("every 30s").unwrap();
    assert_eq(every.every_ms, 30000 as u64);
    jobs.Schedule nightly = jobs.parse_schedule("0 3 * * *").unwrap();
    assert(nightly.is_cron);
    assert(jobs.parse_schedule("61 * * * *").is_err());

    // 2024-01-01 03:00:00 UTC.
    assert(jobs.due(&nightly, 0, 1704078000000));
    // Already ran this minute: not due again.
    assert(!jobs.due(&nightly, 1704078000000, 1704078030000));
    return 0;
}
```

Delivery is **at-least-once** (a crash after the consumer ran but before its row was deleted runs it
again), so consumers must be idempotent. Cron jobs run once per tick across the cluster: a job
belongs to one node (the leader, or `hash(name) % nodes + 1` in sharded mode) and claims each run by
committing its last-run time before executing.

## Entities: one owner, no races

Per-key state such as a chat room, a cart or a game match is an **entity**: exactly one node (the
owner) runs its messages one at a time, found by rendezvous hashing over the live nodes. The state
lives in a replicated row, so when the owner dies the next owner continues from the last committed
state.

```vex
module example;

import web.entity;

int main() {
    u32[3] nodes = [1, 2, 3];
    u32 owner = entity.owner_of("cart/42", nodes[0..3]);
    // Every node computes the same owner...
    assert_eq(entity.owner_of("cart/42", nodes[0..3]), owner);
    // ...and losing a node that does not own the entity never moves it.
    mut u32[2] survivors = [owner, 0];
    if (owner == 1) { survivors[1] = 2; } else { survivors[1] = 1; }
    assert_eq(entity.owner_of("cart/42", survivors[0..2]), owner);
    return 0;
}
```

## WebSockets and live sessions

`@web.Ws("/ws")` routes accept an upgrade into a **room** with `ws.upgrade_response(c, room)`. All
sockets of a room live on the room's owner node: a request that lands elsewhere is answered
`307` toward the owner (`live.route_upgrade`), `@web.Live` handlers run on the owner, and
`live.publish(room, text)` works from any node (it is forwarded over the peer link when needed).

```vex
module example;

import std.string as str;
import web.ws;

int main() {
    // The RFC 6455 handshake: the accept key for a client key.
    assert_eq(ws.accept_key(ctx.allocator, "dGhlIHNhbXBsZSBub25jZQ=="), "s3pPLMBiTxaQ9kYGzzhZRbK+xOo=");
    // A text frame as the server sends it.
    mut u8[] frame = ws.encode_frame(ctx.allocator, ws.OP_TEXT, str.as_bytes("hi"));
    assert_eq(frame.len, 4 as usize);
    return 0;
}
```

## Eventual tier: counters and caches without consensus

Rate limits, analytics and caches rarely need a quorum. `web.eventual` provides gossip-replicated
CRDTs: grow/shrink counters, last-writer-wins registers, and a global fixed-window rate limiter.
Replicas converge no matter the delivery order, with duplicates and delays; `node.Node.create` wires the
gossip for you.

```vex
module example;

import web.eventual;

int main() {
    mut eventual.Eventual a = eventual.create(ctx.allocator, 1);
    mut eventual.Eventual b = eventual.create(ctx.allocator, 2);
    defer a.destroy();
    defer b.destroy();
    a.incr("visits", 5);
    b.incr("visits", 7);
    b.set("motd", "hello", 10);
    a.merge_bytes(b.encode(ctx.allocator).unwrap()).unwrap();
    b.merge_bytes(a.encode(ctx.allocator).unwrap()).unwrap();
    assert_eq(a.count("visits"), 12 as i64);
    assert_eq(b.count("visits"), 12 as i64);
    assert_eq(a.get("motd").unwrap(), "hello");
    return 0;
}
```

The rate limiter can over-admit by the gossip lag, so use a normal transaction when a limit must be exact.

## Sharded tables

One Raft group tops out at one leader's write throughput. `web.shard` splits the key space into ranges,
each its own Raft group (**multi-Raft**), served by the same processes:

- `ShardMap.route(key)` finds the owning range; `split(key)` carves one in two and `merge` folds it back;
  `place` picks the least-loaded nodes for a new replica set.
- A **split** is a replicated command: when it applies, every replica moves the rows at or above the
  key (with their concurrency versions) into the new group and stops accepting writes there. A router
  holding a stale map is rejected on apply and retries, so rows can never land in the wrong shard.
- `commit_cross` commits writes spanning several shards atomically with **two-phase commit**: every
  participant validates and locks, and only if all agree do they all apply. A conflict aborts everything
  and releases the locks.

```vex
module example;

import web.shard;

int main() {
    mut shard.ShardMap map = shard.ShardMap.create(ctx.allocator, [1, 2, 3]);
    defer map.destroy();
    map.apply_split("m", 2);
    assert_eq(map.route("apple").id, 1 as u32);
    assert_eq(map.route("zebra").id, 2 as u32);

    // The least loaded nodes host a new shard.
    u32[5] nodes = [1, 2, 3, 4, 5];
    u32[5] load = [4, 1, 1, 0, 2];
    u32[5] picked = shard.place(nodes[0..5], load[0..5], 3);
    assert_eq(picked[0], 4 as u32);
    return 0;
}
```

`GET /_admin/api/runtime` shows each node's Raft state, shard ranges with their roles, queue depth
and open WebSocket/stream counts.

Congratulations! You have built **WishBox** from a single `/health` route into a privacy-safe,
authenticated, transactional, cluster-deployable fullstack Vex web application.
