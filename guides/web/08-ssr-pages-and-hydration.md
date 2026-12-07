# Server-rendered pages & client hydration

So far we have built JSON APIs. To give users a real web UI in their browser, a server sends
**HTML**. In `web`, a route tagged with `@web.Page("/path")` renders HTML directly on the server
(**Server-Side Rendering**, or SSR) and optionally embeds the initial Vex state encoded with
`std.pack` + base64 so a WebAssembly client (`wasm32`) can hydrate the exact same struct without
an extra round-trip.

```mermaid
sequenceDiagram
    participant B as Browser
    participant S as WishBox Server
    B->>S: GET /wishlists/alice (Cookie: wb_session=...)
    Note over S: Renders HTML + embeds <script id="__vex_state"> (std.pack)
    S->>B: 200 OK text/html (instant first paint!)
    Note over B: Optional wasm client reads __vex_state via page.decode_state<T>
```

Because the server picks **which view struct to embed** (`OwnerPageState` vs `FriendPageState`),
the embedded `__vex_state` blob obeys WishBox's golden rule too: Alice's browser never even
receives reservation data in the initial HTML or hydration payload.

## Rendering a wishlist page with `@web.Page`

```vex
module wishbox_pages;

import std.core.*;
import std.http;
import std.mem.arena_allocator.ArenaAllocator;
import std.string as str;
import web;
import web.page;

struct FriendItem {
    u64 id;
    string title;
    string status;
}

struct WishlistPageState {
    string owner;
    bool is_owner;
    FriendItem[] items;
}

@web.Page("/wishlists/:owner")
web.Resp wishlist_page(mut web.Ctx* c) {
    string owner = c.param("owner") ?? "alice";
    string viewer = c.header("x-viewer") ?? "bob";
    bool is_owner = viewer == owner;

    // For the owner, status is always blank (never queried or leaked).
    mut string s1 = "bought";
    mut string s2 = "available";
    if (is_owner) {
        s1 = "";
        s2 = "";
    }
    mut FriendItem[2] items = [
        FriendItem { id: 1, title: "Chess Set", status: s1 },
        FriendItem { id: 2, title: "Pour-Over Kettle", status: s2 },
    ];
    WishlistPageState state = WishlistPageState {
        owner: owner,
        is_owner: is_owner,
        items: items,
    };

    string heading = string.format(ctx.temp, "<h1>%.*s's Wishlist</h1>", owner.len as int, owner.ptr);
    return page.render_with_state<WishlistPageState>(
        c,
        "WishBox",
        "",
        heading,
        &state,
        "/client.js"
    ).unwrap();
}

int main() {
    mut ArenaAllocator arena = ArenaAllocator { child: ctx.allocator };
    defer arena.destroy();

    // Friend (Bob) gets HTML + hydrated state with "bought" status.
    web.Header[1] as_bob = [web.Header { name: "X-Viewer", value: "bob" }];
    web.Resp bob_html = web.handle_with_headers(http.Method.Get, "/wishlists/alice", "", as_bob, &mut arena);
    assert_eq(bob_html.status, 200);
    assert(str.contains(bob_html.body, "<h1>alice's Wishlist</h1>"), "SSR heading");
    string bob_b64 = page.extract_state_b64(bob_html.body).unwrap();
    WishlistPageState bob_state = page.decode_state<WishlistPageState>(&mut arena, bob_b64).unwrap();
    assert_eq(bob_state.items[0].status, "bought");

    // Owner (Alice) gets HTML + hydrated state with NO reservation status.
    web.Header[1] as_alice = [web.Header { name: "X-Viewer", value: "alice" }];
    web.Resp alice_html = web.handle_with_headers(http.Method.Get, "/wishlists/alice", "", as_alice, &mut arena);
    string alice_b64 = page.extract_state_b64(alice_html.body).unwrap();
    WishlistPageState alice_state = page.decode_state<WishlistPageState>(&mut arena, alice_b64).unwrap();
    assert_eq(alice_state.items[0].status, "");
    return 0;
}
```

In the final lesson, you will bind WishBox to a real TCP socket with `web.server`, expose
Prometheus metrics and the built-in `/_admin` dashboard on a separate private admin port, and
package it for deployment with `vex web`.
