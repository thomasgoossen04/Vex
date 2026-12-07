# Middleware, CSRF & security headers

As your app grows, many routes need the exact same checks before (or after) running: assigning a
request ID, adding security headers, checking the logged-in user's session, or blocking Cross-Site
Request Forgery (**CSRF**).

Instead of copy-pasting those checks into every route, `web` gives you **middleware**: plain
functions `web.Flow (mut web.Ctx*)` tagged with `@web.Middleware`.

```mermaid
flowchart LR
    Req["Incoming Request"] --> M1["weight: 1\nrequest_id (global)"]
    M1 --> M2["weight: 5\nsecurity_headers (global)"]
    M2 --> M3["weight: 20\nrequire_login (use: [auth])"]
    M3 -- "Flow.Stop (401)" --> Resp["HTTP Response"]
    M3 -- "Flow.Next" --> M4["weight: 25\ncsrf (use: [csrf])"]
    M4 -- "Flow.Next" --> H["Route Handler"]
    H --> A1["after: true\netag / logging"]
    A1 --> Resp
```

- **`global: true`** runs on every route automatically.
- **Named middleware** (default `global: false`) runs only on routes that opt in via
  `use: ["auth", "csrf"]`.
- Returning `web.Flow.Next` continues the chain; returning `web.Flow.Stop` immediately sends
  `c.response` without running the handler.

## What is CSRF and why does WishBox need it?

Because browsers automatically attach cookies to requests, a malicious website could submit a
hidden form to `POST https://wishbox.example/api/items/1/claim` using your session cookie.
**Double-submit CSRF protection** (`web.mw.csrf`) stops this: a mutating request (`POST`, `PUT`,
`DELETE`) must include a custom `X-CSRF-Token` header whose value matches a `csrf` cookie. Another
website can never read your cookie to copy it into a header.

## Wiring middleware in WishBox

```vex
module wishbox_mw;

import std.core.*;
import std.http;
import web;
import web.mw;

@web.Middleware("req_id", weight: 1, global: true)
web.Flow attach_req_id(mut web.Ctx* c) {
    return mw.request_id(c);
}

@web.Middleware("security", weight: 5, global: true)
web.Flow attach_security(mut web.Ctx* c) {
    return mw.security_headers(c);
}

@web.Middleware("csrf", weight: 25)
web.Flow check_csrf(mut web.Ctx* c) {
    return mw.csrf(c, "csrf", "X-CSRF-Token");
}

@web.Post("/api/items/1/claim", use: ["csrf"])
web.Resp claim(mut web.Ctx* c) {
    return web.status(204);
}

int main() {
    // Missing CSRF token -> 403 Forbidden (handler never runs).
    web.Resp blocked = web.handle(http.Method.Post, "/api/items/1/claim", "");
    assert_eq(blocked.status, 403);

    // Matching cookie + header -> passes through to handler + gets security & request-id headers!
    web.Header[2] hdrs = [
        web.Header { name: "Cookie", value: "csrf=tok-99" },
        web.Header { name: "X-CSRF-Token", value: "tok-99" },
    ];
    web.Resp ok = web.handle_with_headers(http.Method.Post, "/api/items/1/claim", "", hdrs, ctx.allocator);
    assert_eq(ok.status, 204);
    assert(ok.header("X-Request-Id").is_some(), "request id attached");
    assert_eq(ok.header("X-Content-Type-Options").unwrap(), "nosniff");
    assert_eq(ok.header("X-Frame-Options").unwrap(), "DENY");
    return 0;
}
```

Next, you will add **role-based access control** and build the **admin account management**
endpoints to create, edit, and delete users safely.
