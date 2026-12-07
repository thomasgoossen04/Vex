# Storing data with transactional tables

A real web app must remember data across requests and restarts. In `web`, persistent storage is
built on `web.table`, which wraps `std.kv` (an embedded copy-on-write B+ tree database) and
`std.pack` (`@schema`-driven binary serialization, so you never write manual codecs).

## Designing WishBox's data model

Before writing code, draw the **tables** your app needs. Notice a deliberate design choice: we
store **reservations** separately from **wishlist items** (or as dedicated fields) keyed by
`item_id`. That separation makes our privacy rule easy to reason about.

```mermaid
erDiagram
    USER ||--o{ WISH_ITEM : owns
    WISH_ITEM ||--o| RESERVATION : "reserved or bought by"
    USER {
        u64 id PK
        string username
        string password_hash
        string role
    }
    WISH_ITEM {
        u64 id PK
        u64 owner_id FK
        string title
        string url
        string notes
    }
    RESERVATION {
        u64 item_id PK
        u64 claimed_by_user_id FK
        bool bought
    }
```

## Why transactions matter: the double-gift race

Imagine **Bob** and **Carol** open **Alice's** wishlist at the exact same time. Both see
*"Espresso Machine"* as available and both click **Reserve** at the exact same millisecond.

Without transactions, Bob's write and Carol's write would overwrite each other and Alice would get
two espresso machines! `web.table` solves this with **optimistic transactions**:

```mermaid
sequenceDiagram
    participant Bob as Request 1 (Bob)
    participant Carol as Request 2 (Carol)
    participant DB as web.table (std.kv)
    Bob->>DB: Snapshot read (item 10 -> unreserved, v0)
    Carol->>DB: Snapshot read (item 10 -> unreserved, v0)
    Bob->>DB: Commit reservation (expects v0 -> succeeds, now v1)
    Carol->>DB: Commit reservation (expects v0 -> CONFLICT!)
    Note over Carol: web.handle_with_store automatically retries Carol's handler
    Carol->>DB: Retry snapshot read (item 10 -> reserved by Bob, v1)
    Carol-->>Carol: Returns 409 Conflict ("Already reserved")
```

When you use `web.handle_with_store(&mut store, ...)`, the runtime automatically:
1. Opens a fresh snapshot `table.Tx` and attaches it to `c.tx`.
2. Runs your handler.
3. Calls `tx.commit()` when your handler returns a status `< 500`.
4. Automatically **retries** your handler if another request modified a key you read (`TxError.Conflict`).

## Using `c.tx` in handlers

```vex
module wishbox_storage;

import std.core.*;
import std.http;
import std.mem.arena_allocator.ArenaAllocator;
import std.string as str;
import web;
import web.table;

@web.Table(consistency: web.Consistency.Strong, name: "wish_items")
struct WishItem {
    @web.Key u64 id;
    u64 owner_id;
    string title;
    string notes;
}

struct AddItemReq {
    u64 owner_id;
    string title;
    string notes;
}

table.Table<WishItem> ITEMS = table.Table<WishItem> { name: "wish_items" };

@web.Post("/api/items")
web.Resp add_item(mut web.Ctx* c) {
    AddItemReq req = c.json_body<AddItemReq>() catch return web.status(400);
    if (mut table.Tx* tx = c.tx) {
        WishItem[] all = tx.list(ITEMS) catch return web.status(500);
        u64 next_id = (all.len as u64) + 1;
        WishItem item = WishItem {
            id: next_id,
            owner_id: req.owner_id,
            title: req.title,
            notes: req.notes,
        };
        tx.put_u64(ITEMS, next_id, &item) catch return web.status(500);
        return c.json_resp<WishItem>(&item).with_status(201);
    }
    return web.status(500);
}

@web.Get("/api/items/:id")
web.Resp get_item(mut web.Ctx* c) {
    u64 id = str.parse_u64(c.param("id") ?? "", 10) catch return web.status(400);
    if (mut table.Tx* tx = c.tx) {
        Option<WishItem> found = tx.get_u64(ITEMS, id) catch return web.status(500);
        if (found.is_none()) return web.status(404);
        WishItem item = found.unwrap();
        return c.json_resp<WishItem>(&item);
    }
    return web.status(500);
}

int main() {
    mut table.Store store = table.open_memory(ctx.allocator).expect("open store");
    defer store.close();
    mut ArenaAllocator arena = ArenaAllocator { child: ctx.allocator };
    defer arena.destroy();
    mut web.Header[1] empty;

    web.Resp created = web.handle_with_store(
        &mut store,
        http.Method.Post,
        "/api/items",
        "{\"owner_id\":1,\"title\":\"Cast-iron skillet\",\"notes\":\"12 inch\"}",
        empty[0..0],
        &mut arena
    );
    assert_eq(created.status, 201);

    web.Resp fetched = web.handle_with_store(
        &mut store,
        http.Method.Get,
        "/api/items/1",
        "",
        empty[0..0],
        &mut arena
    );
    assert_eq(fetched.status, 200);
    assert(str.contains(fetched.body, "Cast-iron skillet"), "stored in std.kv");
    return 0;
}
```

In production, swap `table.open_memory(...)` for `table.open(ctx.allocator, "wishbox.kv")` and
every committed transaction is durably fsynced to disk.

Next, you will implement **WishBox's core privacy rule**: making sure a wishlist owner can *never*
see who reserved or bought an item on their own list.
