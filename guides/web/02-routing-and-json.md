# Routing, path parameters & JSON APIs

Plain text works for `/health`, but WishBox needs to exchange structured data: a wishlist item has
an `id`, a `title`, a `url`, and a `notes` field. On the web, the standard format for structured
data between a browser and a server is **JSON** (JavaScript Object Notation):

```json
{"title": "Mechanical Keyboard", "url": "https://example.com/kb", "notes": "Tactile switches"}
```

## Path parameters (`:name`)

Instead of writing a separate route for every user, a route path can contain **path parameters**
prefixed with `:`. For example, `/api/users/:username/items/:id` matches
`/api/users/alice/items/42` and binds:
- `c.param("username")` → `some("alice")`
- `c.param("id")` → `some("42")`

When you declare a file as a `web module`, the compiler even checks literal `c.param("...")` calls
against your route pattern at compile time so a typo like `c.param("user_id")` is caught before
you ever run the server.

## Decoding and encoding JSON

`web.Ctx` integrates directly with `std.json`:
- `c.json_body<T>()` parses `c.body` into any Vex struct `T` (allocating strings from `c.alloc`).
- `c.json_resp<T>(&val)` serializes `val` into an `application/json` `web.Resp`.

```vex
module wishbox_api;

import std.core.*;
import std.http;
import std.mem.arena_allocator.ArenaAllocator;
import std.string as str;
import web;

struct CreateItemReq {
    string title;
    string notes;
}

struct ItemPreview {
    string owner;
    u64 id;
    string title;
    string notes;
}

@web.Post("/api/users/:owner/items")
web.Resp preview_create(mut web.Ctx* c) {
    string owner = c.param("owner") ?? "";
    CreateItemReq req = c.json_body<CreateItemReq>() catch return web.status(400);
    if (req.title.len == 0) {
        return web.status(400);
    }
    ItemPreview created = ItemPreview {
        owner: owner,
        id: 1,
        title: req.title,
        notes: req.notes,
    };
    return c.json_resp<ItemPreview>(&created).with_status(201);
}

int main() {
    mut ArenaAllocator arena = ArenaAllocator { child: ctx.allocator };
    defer arena.destroy();
    mut web.Header[1] empty;

    web.Resp r = web.handle_with_headers(
        http.Method.Post,
        "/api/users/alice/items",
        "{\"title\":\"Noise-canceling headphones\",\"notes\":\"Black\"}",
        empty[0..0],
        &mut arena
    );
    assert_eq(r.status, 201);
    assert(str.contains(r.body, "\"owner\":\"alice\""), "owner echoed");
    assert(str.contains(r.body, "\"title\":\"Noise-canceling headphones\""), "title echoed");

    // Malformed JSON is rejected with 400 Bad Request.
    web.Resp bad = web.handle_with_headers(
        http.Method.Post,
        "/api/users/alice/items",
        "{not valid json",
        empty[0..0],
        &mut arena
    );
    assert_eq(bad.status, 400);
    return 0;
}
```

## Choosing the right HTTP status codes

A clean JSON API uses status codes consistently so clients know what happened without guessing:

| Code | Meaning | When WishBox uses it |
|---|---|---|
| `200 OK` | Request succeeded | Fetching a wishlist, updating an item |
| `201 Created` | New resource created | Adding a wishlist item, creating an account |
| `204 No Content` | Succeeded with empty body | Deleting an item or account, logging out |
| `400 Bad Request` | Client sent invalid input | Malformed JSON, empty title |
| `401 Unauthorized` | Not logged in | Missing or expired session cookie |
| `403 Forbidden` | Logged in, not allowed | Non-admin hitting an admin route, or owner trying to reserve their own item |
| `404 Not Found` | Resource does not exist | Unknown user or item ID |
| `409 Conflict` | State conflict | Item is already reserved by someone else |

Right now our handler only echoes data back — it does not save anything yet. In the next lesson,
you will store WishBox's users, wishlist items, and reservations in **transactional tables**.
