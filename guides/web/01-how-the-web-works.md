# How the web works & your first route

If you know how to write a Vex program that reads files or prints to a terminal, you already know
almost everything you need to build a web application. The web is not magic — it is a simple
request-and-response conversation between a **browser** (the client) and your **Vex program**
(the server).

In this guided tutorial, you will build **WishBox**, a complete fullstack web app from scratch:
- Each person has a **wishlist** of gifts they would like to receive.
- Friends and family can browse someone else's wishlist and mark an item as **reserved** or
  **bought** so nobody accidentally buys the same gift twice.
- **The golden rule:** the wishlist owner can **never** see whether an item on their own list has
  been reserved or bought — the surprise stays intact.
- Users log in with **real authentication** (hashed passwords, secure session cookies, CSRF
  protection), and an **admin account** can create, edit, and delete user accounts.

Each lesson introduces **one new concept** and adds it to WishBox.

## What happens when a browser opens a URL?

When you type `https://wishbox.example/users/alice/wishlist` into a browser, it opens a network
connection to your server and sends a plain-text **HTTP request**:

```mermaid
sequenceDiagram
    participant B as Browser (Client)
    participant S as Vex Web Server
    B->>S: GET /users/alice/wishlist (HTTP Request)
    Note over S: Router matches @web.Get("/users/:user/wishlist")
    S->>B: 200 OK + HTML or JSON (HTTP Response)
```

Every HTTP request has four main parts:
1. **Method** — what the client wants to do: `GET` (read), `POST` (create), `PUT` (update), or
   `DELETE` (remove).
2. **Path** — which resource it wants, such as `/health` or `/users/alice/wishlist`.
3. **Headers** — key/value metadata like `Cookie`, `Authorization`, or `Content-Type`.
4. **Body** — optional data sent with `POST`/`PUT` (for example, a JSON object describing a new
   wishlist item).

Your server answers with an **HTTP response** made of a **status code** (`200 OK`, `201 Created`,
`401 Unauthorized`, `403 Forbidden`, `404 Not Found`), response **headers**, and a **body** (plain
text, JSON, or HTML).

## Enabling the `web` package (`web module`)

Create a new `vmm` project and enable the opt-in `web` package in `vmm.toml`:

```toml
[package]
name = "wishbox"
version = "0.1.0"
vex_packages = ["web"]
```

In a real WishBox project, put your routes in a **`web module`** (`web module wishbox;`). The
`web` module kind automatically imports `web` and enforces **cluster readiness** at compile time:
- No `spawn`, `parallel for`, or threads (the `vexd` host runs one single-threaded worker per core).
- No mutable globals (all state lives in `@web.Table` so any node in a cluster can handle any request).
- No direct `std.fs` / `std.net` / `std.process` I/O.
- Compile-time checking of `:param` names against `c.param("...")` calls and `@web.Key` on tables.

*(The runnable single-file snippets below use `module ...;` so they can also include an inline `int main()` test driver; in your project, keep your routes in `src/service.vx` as `web module service;` and let `vexd` host them.)*

## Your first route

In Vex, a **route** is just a normal function with the signature `web.Resp (mut web.Ctx*)` tagged
with an attribute like `@web.Get("/path")`. You never write a central routing table by hand — the
compiler collects all tagged functions automatically with `@collect` ([Attributes](spec:attributes)).

```vex
module wishbox;

import std.http;
import web;

@web.Get("/health")
web.Resp health(mut web.Ctx* c) {
    return web.text("WishBox is running");
}

int main() {
    // `web.handle` runs the router directly in memory — no socket needed for tests!
    web.Resp ok = web.handle(http.Method.Get, "/health", "");
    assert_eq(ok.status, 200);
    assert_eq(ok.body, "WishBox is running");

    // Wrong HTTP method on a known path returns 405 Method Not Allowed.
    web.Resp wrong_method = web.handle(http.Method.Post, "/health", "");
    assert_eq(wrong_method.status, 405);

    // Unknown path returns 404 Not Found.
    web.Resp missing = web.handle(http.Method.Get, "/does-not-exist", "");
    assert_eq(missing.status, 404);
    return 0;
}
```

Notice two things that will stay true for the entire tutorial:
- **Handlers are plain functions:** `(mut web.Ctx*) -> web.Resp`. They do not manage sockets or
  threads; the server runtime handles I/O for you.
- **Instant in-memory testing:** `web.handle(...)` runs your real router and handlers without
  opening a TCP port, so you can test every feature of WishBox in milliseconds.

In the next lesson, you will add **path parameters** and **JSON APIs** so clients can send and
receive structured wishlist items.
