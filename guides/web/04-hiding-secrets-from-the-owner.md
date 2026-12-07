# Views & privacy: hiding reservations from the owner

One of the most common security mistakes in web development is **returning database structs
directly to the browser** and trying to hide secret fields with CSS or client-side JavaScript.
Anyone can open their browser's DevTools Network tab and inspect the raw JSON!

WishBox's golden rule must be enforced **on the server, in the response types themselves**:
- When **Alice** views **Alice's** wishlist, the response is an `OwnerWishView` — a struct that
  **does not even have** `reserved`, `bought`, or `reserved_by` fields.
- When **Bob** views **Alice's** wishlist, the response is a `FriendWishView` — which includes
  `status` (`"available"`, `"reserved"`, `"bought"`) and `claimed_by_me` so Bob can reserve,
  mark as bought, or unreserve his own claim.
- If Alice tries to call `POST /api/items/:id/reserve` on her own item, the server rejects it
  with `403 Forbidden`.

```mermaid
flowchart LR
    DB["Stored Tables\nWishItem + Reservation"] --> Check{"viewer_id == item.owner_id?"}
    Check -- "Yes (Owner)" --> Owner["OwnerWishView\n{ id, title, notes }\nNO reservation fields!"]
    Check -- "No (Friend)" --> Friend["FriendWishView\n{ id, title, notes, status, claimed_by_me }"]
```

Because `OwnerWishView` physically lacks those fields, it is **impossible** for the JSON serializer
to leak them to the wishlist owner.

## Implementing reservation coordination & projection

```vex
module wishbox_privacy;

import std.core.*;
import std.http;
import std.mem.arena_allocator.ArenaAllocator;
import std.string as str;
import web;
import web.table;

struct WishItem {
    u64 id;
    u64 owner_id;
    string title;
    string notes;
}

struct Reservation {
    u64 item_id;
    u64 claimed_by;
    bool bought;
}

/// What the wishlist owner sees: zero reservation fields exist on this type.
struct OwnerWishView {
    u64 id;
    string title;
    string notes;
}

/// What friends/family see when coordinating gifts for someone else.
struct FriendWishView {
    u64 id;
    string title;
    string notes;
    string status;      // "available" | "reserved" | "bought"
    bool claimed_by_me;
}

table.Table<WishItem> ITEMS = table.Table<WishItem> { name: "wish_items" };
table.Table<Reservation> RESERVATIONS = table.Table<Reservation> { name: "reservations" };

/// Helper: reads the viewer ID from a test header (Lesson 5 replaces this with real sessions!).
u64 viewer_id(web.Ctx* c) {
    string raw = c.header("x-viewer-id") ?? "0";
    return str.parse_u64(raw, 10) catch return 0;
}

@web.Get("/api/items/:id")
web.Resp view_item(mut web.Ctx* c) {
    u64 id = str.parse_u64(c.param("id") ?? "", 10) catch return web.status(400);
    u64 viewer = viewer_id(c);
    if (mut table.Tx* tx = c.tx) {
        Option<WishItem> found = tx.get_u64(ITEMS, id) catch return web.status(500);
        if (found.is_none()) return web.status(404);
        WishItem item = found.unwrap();

        // GOLDEN RULE: Owner gets OwnerWishView (never touches RESERVATIONS).
        if (viewer == item.owner_id) {
            OwnerWishView v = OwnerWishView {
                id: item.id,
                title: item.title,
                notes: item.notes,
            };
            return c.json_resp<OwnerWishView>(&v);
        }

        // Friends see coordination status.
        Option<Reservation> res = tx.get_u64(RESERVATIONS, id) catch return web.status(500);
        mut string st = "available";
        mut bool mine = false;
        if (res.is_some()) {
            Reservation r = res.unwrap();
            if (r.bought) { st = "bought"; } else { st = "reserved"; }
            mine = r.claimed_by == viewer;
        }
        FriendWishView fv = FriendWishView {
            id: item.id,
            title: item.title,
            notes: item.notes,
            status: st,
            claimed_by_me: mine,
        };
        return c.json_resp<FriendWishView>(&fv);
    }
    return web.status(500);
}

struct ClaimReq {
    bool bought;
}

@web.Post("/api/items/:id/claim")
web.Resp claim_item(mut web.Ctx* c) {
    u64 id = str.parse_u64(c.param("id") ?? "", 10) catch return web.status(400);
    u64 viewer = viewer_id(c);
    if (viewer == 0) return web.status(401);
    ClaimReq req = c.json_body<ClaimReq>() catch return web.status(400);

    if (mut table.Tx* tx = c.tx) {
        Option<WishItem> found = tx.get_u64(ITEMS, id) catch return web.status(500);
        if (found.is_none()) return web.status(404);
        WishItem item = found.unwrap();

        // Owner can never reserve/buy their own wishlist item.
        if (viewer == item.owner_id) return web.status(403);

        Option<Reservation> existing = tx.get_u64(RESERVATIONS, id) catch return web.status(500);
        if (existing.is_some() && existing.unwrap().claimed_by != viewer) {
            return web.status(409); // Already claimed by someone else!
        }

        Reservation next = Reservation { item_id: id, claimed_by: viewer, bought: req.bought };
        tx.put_u64(RESERVATIONS, id, &next) catch return web.status(500);
        return web.status(204);
    }
    return web.status(500);
}

int main() {
    mut table.Store store = table.open_memory(ctx.allocator).expect("store");
    defer store.close();
    mut ArenaAllocator arena = ArenaAllocator { child: ctx.allocator };
    defer arena.destroy();

    // Seed one item owned by Alice (user 1).
    mut table.Tx seed = table.begin(&mut store).unwrap();
    WishItem gift = WishItem { id: 1, owner_id: 1, title: "Chess Set", notes: "Wood" };
    seed.put_u64(ITEMS, 1, &gift).unwrap();
    seed.commit().unwrap();
    seed.destroy();

    // Bob (user 2) reserves and marks it as bought.
    web.Header[1] as_bob = [web.Header { name: "X-Viewer-Id", value: "2" }];
    web.Resp claimed = web.handle_with_store(&mut store, http.Method.Post, "/api/items/1/claim", "{\"bought\":true}", as_bob, &mut arena);
    assert_eq(claimed.status, 204);

    // Carol (user 3) cannot steal Bob's reservation -> 409 Conflict.
    web.Header[1] as_carol = [web.Header { name: "X-Viewer-Id", value: "3" }];
    web.Resp stolen = web.handle_with_store(&mut store, http.Method.Post, "/api/items/1/claim", "{\"bought\":false}", as_carol, &mut arena);
    assert_eq(stolen.status, 409);

    // Bob sees status = "bought" and claimed_by_me = true.
    web.Resp bob_view = web.handle_with_store(&mut store, http.Method.Get, "/api/items/1", "", as_bob, &mut arena);
    assert(str.contains(bob_view.body, "\"status\":\"bought\""), "bob sees bought");
    assert(str.contains(bob_view.body, "\"claimed_by_me\":true"), "bob owns claim");

    // Alice (the owner!) sees ONLY id, title, notes — NEVER status or bought!
    web.Header[1] as_alice = [web.Header { name: "X-Viewer-Id", value: "1" }];
    web.Resp alice_view = web.handle_with_store(&mut store, http.Method.Get, "/api/items/1", "", as_alice, &mut arena);
    assert(str.contains(alice_view.body, "Chess Set"), "alice sees her item");
    assert(!str.contains(alice_view.body, "bought"), "alice NEVER sees bought");
    assert(!str.contains(alice_view.body, "status"), "alice NEVER sees status");
    return 0;
}
```

Right now we trusted an `X-Viewer-Id` header so we could focus purely on privacy projections. Of
course, in a real app anyone could spoof a header! In the next lesson, you will replace it with
**real authentication**: hashed passwords and server-side session cookies.
