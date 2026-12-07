# Admin accounts & role-based access control

Authentication tells you *who* is calling (`alice` or `admin`). **Authorization** decides *what*
they are allowed to do.

In WishBox, we want an **admin account** that can:
1. **Create** new family/friend accounts (with an initial password and role).
2. **Edit** existing accounts (change display name, role, or reset a forgotten password).
3. **Delete** accounts (and refuse to let an admin accidentally delete their own active account).

Regular users must receive `403 Forbidden` if they try to call any `/api/admin/*` route.

## Declarative guards with `@web.Require`

Once your auth middleware calls `c.set_principal(web.Principal.create(username, scopes, roles))`,
you can tag any admin route with `@web.Require(role: "admin")`. The router checks the principal
automatically before your handler even runs:
- Not logged in → `401 Unauthorized`
- Logged in without `"admin"` role → `403 Forbidden`
- Logged in as `"admin"` → handler runs!

```mermaid
flowchart TD
    Req["POST /api/admin/users"] --> Auth["@web.Middleware(auth)\nLoads session -> c.set_principal(...)"]
    Auth --> Guard{"@web.Require(role: admin)"}
    Guard -- "No principal" --> U401["401 Unauthorized"]
    Guard -- "role != admin" --> F403["403 Forbidden"]
    Guard -- "role == admin" --> Handler["admin_create_user(c)\nHashes password & writes to USERS table"]
```

## Full admin account CRUD (create, edit, delete)

```vex
module wishbox_admin;

import std.core.*;
import std.http;
import std.mem.arena_allocator.ArenaAllocator;
import std.string as str;
import web;
import web.auth;
import web.table;

struct User {
    string username;
    string display_name;
    string password_hash;
    string role;
}

struct UserView {
    string username;
    string display_name;
    string role;
}

struct CreateUserReq {
    string username;
    string display_name;
    string password;
    string role;
}

struct EditUserReq {
    string display_name;
    string password; // optional: empty keeps existing password
    string role;
}

table.Table<User> USERS = table.Table<User> { name: "users" };
table.Table<auth.Session> SESSIONS = table.Table<auth.Session> { name: "sessions" };

@web.Middleware("auth", weight: 10)
web.Flow require_session(mut web.Ctx* c) {
    Option<string> sid = c.cookie("wb_session");
    if (sid.is_none()) return web.Flow.Next; // @web.Require will return 401
    if (mut table.Tx* tx = c.tx) {
        Option<auth.Session> s_opt = auth.get_session(tx, SESSIONS, sid.unwrap(), 1000)
            catch return web.Flow.Next;
        if (s_opt.is_some()) {
            auth.Session s = s_opt.unwrap();
            string[1] roles = [s.roles];
            string[1] empty_scopes = [""];
            c.set_principal(web.Principal.create(s.subject, empty_scopes[0..0], roles));
        }
    }
    return web.Flow.Next;
}

/// Admin: create a new user account.
@web.Post("/api/admin/users", use: ["auth"])
@web.Require(role: "admin")
web.Resp admin_create_user(mut web.Ctx* c) {
    CreateUserReq req = c.json_body<CreateUserReq>() catch return web.status(400);
    if (req.username.len == 0 || req.password.len < 8) return web.status(400);
    if (mut table.Tx* tx = c.tx) {
        Option<User> exists = tx.get(USERS, req.username) catch return web.status(500);
        if (exists.is_some()) return web.status(409);

        string hash = auth.hash_password_with_iters(c.alloc, req.password, 1000)
            catch return web.status(500);
        mut string role = "user";
        if (req.role.len > 0) role = req.role;
        User u = User {
            username: req.username,
            display_name: req.display_name,
            password_hash: hash,
            role: role,
        };
        tx.put(USERS, req.username, &u) catch return web.status(500);
        UserView view = UserView { username: u.username, display_name: u.display_name, role: u.role };
        return c.json_resp<UserView>(&view).with_status(201);
    }
    return web.status(500);
}

/// Admin: edit an existing user account (display name, role, optional password reset).
@web.Put("/api/admin/users/:username", use: ["auth"])
@web.Require(role: "admin")
web.Resp admin_edit_user(mut web.Ctx* c) {
    string target = c.param("username") ?? "";
    EditUserReq req = c.json_body<EditUserReq>() catch return web.status(400);
    if (mut table.Tx* tx = c.tx) {
        Option<User> found = tx.get(USERS, target) catch return web.status(500);
        if (found.is_none()) return web.status(404);
        mut User u = found.unwrap();
        if (req.display_name.len > 0) u.display_name = req.display_name;
        if (req.role.len > 0) u.role = req.role;
        if (req.password.len >= 8) {
            u.password_hash = auth.hash_password_with_iters(c.alloc, req.password, 1000)
                catch return web.status(500);
        }
        tx.put(USERS, target, &u) catch return web.status(500);
        UserView view = UserView { username: u.username, display_name: u.display_name, role: u.role };
        return c.json_resp<UserView>(&view);
    }
    return web.status(500);
}

/// Admin: delete a user account (cannot delete yourself).
@web.Delete("/api/admin/users/:username", use: ["auth"])
@web.Require(role: "admin")
web.Resp admin_delete_user(mut web.Ctx* c) {
    string target = c.param("username") ?? "";
    web.Principal actor = c.principal().unwrap();
    if (actor.subject == target) return web.status(400); // refuse self-deletion
    if (mut table.Tx* tx = c.tx) {
        Option<User> found = tx.get(USERS, target) catch return web.status(500);
        if (found.is_none()) return web.status(404);
        tx.del(USERS, target) catch return web.status(500);
        return web.status(204);
    }
    return web.status(500);
}

int main() {
    mut table.Store store = table.open_memory(ctx.allocator).expect("store");
    defer store.close();
    mut ArenaAllocator arena = ArenaAllocator { child: ctx.allocator };
    defer arena.destroy();

    // Seed an admin session and a regular user session.
    mut table.Tx seed = table.begin(&mut store).unwrap();
    auth.Session admin_s = auth.create_session(&mut seed, SESSIONS, &mut arena, "admin", "", "admin", 900, 3600, 86400).unwrap();
    auth.Session alice_s = auth.create_session(&mut seed, SESSIONS, &mut arena, "alice", "", "user", 900, 3600, 86400).unwrap();
    seed.commit().unwrap();
    seed.destroy();

    string admin_ck = string.format(ctx.temp, "wb_session=%.*s", admin_s.id.len as int, admin_s.id.ptr);
    string alice_ck = string.format(ctx.temp, "wb_session=%.*s", alice_s.id.len as int, alice_s.id.ptr);
    web.Header[1] as_admin = [web.Header { name: "Cookie", value: admin_ck }];
    web.Header[1] as_alice = [web.Header { name: "Cookie", value: alice_ck }];

    // 1. Non-admin Alice is blocked with 403 Forbidden.
    web.Resp denied = web.handle_with_store(&mut store, http.Method.Post, "/api/admin/users", "{\"username\":\"bob\",\"display_name\":\"Bob\",\"password\":\"secret1234\",\"role\":\"user\"}", as_alice, &mut arena);
    assert_eq(denied.status, 403);

    // 2. Admin creates Bob -> 201 Created.
    web.Resp created = web.handle_with_store(&mut store, http.Method.Post, "/api/admin/users", "{\"username\":\"bob\",\"display_name\":\"Bob\",\"password\":\"secret1234\",\"role\":\"user\"}", as_admin, &mut arena);
    assert_eq(created.status, 201);
    assert(str.contains(created.body, "\"username\":\"bob\""), "bob created");

    // 3. Admin edits Bob's display name -> 200 OK.
    web.Resp edited = web.handle_with_store(&mut store, http.Method.Put, "/api/admin/users/bob", "{\"display_name\":\"Robert\",\"password\":\"\",\"role\":\"user\"}", as_admin, &mut arena);
    assert_eq(edited.status, 200);
    assert(str.contains(edited.body, "\"display_name\":\"Robert\""), "bob edited");

    // 4. Admin cannot delete themselves -> 400; deleting Bob succeeds -> 204.
    web.Resp self_del = web.handle_with_store(&mut store, http.Method.Delete, "/api/admin/users/admin", "", as_admin, &mut arena);
    assert_eq(self_del.status, 400);
    web.Resp deleted = web.handle_with_store(&mut store, http.Method.Delete, "/api/admin/users/bob", "", as_admin, &mut arena);
    assert_eq(deleted.status, 204);
    return 0;
}
```

Notice also that `UserView` never includes `password_hash` — the same projection discipline that
protects wishlist surprises also protects password hashes!

In the next lesson, you will build **Server-Side Rendered (SSR) HTML pages** with embedded
`std.pack` state for instant page loads and client hydration.
