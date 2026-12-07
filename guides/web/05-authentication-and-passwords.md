# Authentication: passwords, sessions & login

Authentication answers one question: **who is making this request?** Never trust a user ID sent in
a header or query parameter. Instead, the server verifies a password once at login and issues an
unguessable **session cookie**.

```mermaid
sequenceDiagram
    participant B as Browser
    participant S as WishBox Server
    participant DB as web.table (std.kv)
    B->>S: POST /api/login { username, password }
    S->>DB: Lookup User by username
    S->>S: auth.verify_password(password, user.password_hash)
    S->>DB: auth.create_session(tx, user.id, role)
    S->>B: 200 OK + Set-Cookie: wb_session=<opaque>#59; HttpOnly#59; Secure#59; SameSite=Lax
    B->>S: GET /api/me (Cookie: wb_session=<opaque>)
    S->>DB: auth.get_session(tx, sid) -> Principal
    S->>B: 200 OK { subject, role }
```

## Rule 1: Never store plaintext passwords

If a database backup ever leaks, plaintext passwords expose your users everywhere. `web.auth`
provides `auth.hash_password` and `auth.verify_password` (PBKDF2-HMAC-SHA256 with a random per-user
salt and constant-time comparison).

## Rule 2: Server-side sessions with `HttpOnly` cookies

After verifying the password, `auth.create_session` generates a cryptographically random opaque
session ID and stores it in a `std.kv` `Table` with idle and absolute expiration timestamps.
Sending it via `auth.session_cookie_header` sets:
- **`HttpOnly`** — JavaScript cannot read the cookie (protects against XSS token theft).
- **`Secure`** — only sent over HTTPS.
- **`SameSite=Lax`** — blocks most cross-site request forgery automatically.

## Building login, logout, and session lookup

```vex
module wishbox_auth;

import std.core.*;
import std.http;
import std.mem.arena_allocator.ArenaAllocator;
import std.string as str;
import web;
import web.auth;
import web.table;

struct User {
    u64 id;
    string username;
    string password_hash;
    string role; // "user" or "admin"
}

struct LoginReq {
    string username;
    string password;
}

table.Table<User> USERS = table.Table<User> { name: "users" };
table.Table<auth.Session> SESSIONS = table.Table<auth.Session> { name: "sessions" };

@web.Post("/api/login")
web.Resp login(mut web.Ctx* c) {
    LoginReq req = c.json_body<LoginReq>() catch return web.status(400);
    if (mut table.Tx* tx = c.tx) {
        Option<User> found = tx.get(USERS, req.username) catch return web.status(500);
        if (found.is_none()) return web.status(401);
        User u = found.unwrap();

        if (!auth.verify_password(c.alloc, req.password, u.password_hash)) {
            return web.status(401);
        }

        // Create a server-side session (30 min idle, 24 h max lifetime).
        auth.Session sess = auth.create_session(tx, SESSIONS, c.alloc, u.username, "", u.role, 1000, 1800, 86400)
            catch return web.status(500);
        string cookie_hdr = auth.session_cookie_header("wb_session", sess.id, 86400);
        return web.text("logged in").with_header("Set-Cookie", cookie_hdr);
    }
    return web.status(500);
}

@web.Get("/api/me")
web.Resp me(mut web.Ctx* c) {
    Option<string> sid = c.cookie("wb_session");
    if (sid.is_none()) return web.status(401);
    if (mut table.Tx* tx = c.tx) {
        Option<auth.Session> s = auth.get_session(tx, SESSIONS, sid.unwrap(), 1050)
            catch return web.status(500);
        if (s.is_none()) return web.status(401);
        return web.text(s.unwrap().subject);
    }
    return web.status(500);
}

int main() {
    mut table.Store store = table.open_memory(ctx.allocator).expect("store");
    defer store.close();
    mut ArenaAllocator arena = ArenaAllocator { child: ctx.allocator };
    defer arena.destroy();

    // Seed Alice with a salted PBKDF2 hash (low iterations here only to keep the doc test fast;
    // use `auth.hash_password` in production!).
    string hash = auth.hash_password_with_iters(&mut arena, "correct-horse-battery", 1000).unwrap();
    mut table.Tx seed = table.begin(&mut store).unwrap();
    User alice = User { id: 1, username: "alice", password_hash: hash, role: "user" };
    seed.put(USERS, "alice", &alice).unwrap();
    seed.commit().unwrap();
    seed.destroy();

    mut web.Header[1] empty;
    // Wrong password -> 401
    web.Resp bad = web.handle_with_store(&mut store, http.Method.Post, "/api/login", "{\"username\":\"alice\",\"password\":\"wrong\"}", empty[0..0], &mut arena);
    assert_eq(bad.status, 401);

    // Correct password -> 200 + Set-Cookie
    web.Resp ok = web.handle_with_store(&mut store, http.Method.Post, "/api/login", "{\"username\":\"alice\",\"password\":\"correct-horse-battery\"}", empty[0..0], &mut arena);
    assert_eq(ok.status, 200);
    string set_cookie = ok.header("Set-Cookie").unwrap();
    assert(str.contains(set_cookie, "HttpOnly"), "HttpOnly flag set");

    // Extract "wb_session=<id>" from Set-Cookie and call GET /api/me
    usize semi = str.find_byte(set_cookie, ';').unwrap();
    string cookie_pair = str.slice(set_cookie, 0, semi);
    web.Header[1] ck_hdr = [web.Header { name: "Cookie", value: cookie_pair }];
    web.Resp who = web.handle_with_store(&mut store, http.Method.Get, "/api/me", "", ck_hdr, &mut arena);
    assert_eq(who.status, 200);
    assert_eq(who.body, "alice");
    return 0;
}
```

## Beyond passwords: tokens from an identity provider, client certificates and passkeys

Sooner or later users arrive with a token from Google, Entra, Okta or your own identity provider
(IdP) instead of a password. `web.auth`, `web.jwks`, `web.fetch`, `web.auth.mtls` and `web.webauthn`
verify them without trusting anything the client says about itself:

- **JWTs**: `jwt_verify_hs256` (shared secret), `jwt_verify_eddsa` (Ed25519), `jwt_verify_rs256`
  (RSA-PKCS1 + SHA-256) and `jwt_verify_es256` (ECDSA P-256). Each verifier accepts **only its own**
  `alg`, so a token cannot talk you into a weaker algorithm (`none`, or HS256 signed with the public key),
  and always enforces `exp`, `nbf`, and your expected issuer and audience.
- **JWKS**: the IdP publishes its public keys at a URL. `jwks.parse_jwks` reads them (`RSA`, `EC`,
  `OKP`, `oct`), `cache.verify_jwt` picks the key by the token's `kid` and checks the algorithm agrees
  with the key type. `fetch.jwks_cached(...)` downloads the document over HTTPS (verified with the CA
  you configure) into a table, so every node and worker shares one copy: it refetches only after the
  TTL, and a token with an unknown `kid` can force a refresh at most once per rate-limit window, so a
  flood of forged tokens cannot hammer the IdP. `fetch.discover(issuer)` reads the OIDC discovery
  document for you.

```vex no_run
module example;

import std.mem.arena_allocator.ArenaAllocator;
import web.auth;
import web.jwks;

// A real ES256 token (signed with OpenSSL) and the matching public key in JWKS form.
string JWKS = "{\"keys\": [{\"kty\": \"EC\", \"crv\": \"P-256\", \"kid\": \"ec-1\", \"alg\": \"ES256\", \"use\": \"sig\", \"x\": \"-3RsGRAxnKdLfIQdlFynZoYtvl3ed3Jna5xI0BMW5Xw\", \"y\": \"4hQErd0ShzbZph3wCto2zybhorXoR_lnDl-7LpWQ0bg\"}]}";
string TOKEN = "eyJhbGciOiAiRVMyNTYiLCAidHlwIjogIkpXVCIsICJraWQiOiAiZWMtMSJ9.eyJzdWIiOiAidXNlci05IiwgImlzcyI6ICJodHRwczovL2lkcC5leGFtcGxlIiwgImF1ZCI6ICJ2ZXgtYXBpIiwgImV4cCI6IDQxMDI0NDQ4MDAsICJuYmYiOiAwLCAiaWF0IjogMTAwMCwgInNjb3BlIjogInRvZG9zOnJlYWQiLCAicm9sZSI6ICJhZG1pbiJ9.n6RdyBUQz0mE_tMwrdsdG4N1h893ONOlpr7vyaUpdNNhUxo1ORLhhs3HROxMJ9f_IXOdQNbl4WASN2GrXnd4dQ";

int main() {
    mut ArenaAllocator arena = ArenaAllocator { child: ctx.allocator };
    defer arena.destroy();
    jwks.JwksCache keys = jwks.parse_jwks(&mut arena, JWKS, 1000, 3600, 60).unwrap();
    auth.JwtVerifyOpts opts = auth.JwtVerifyOpts {
        expected_iss: "https://idp.example", expected_aud: "vex-api", now_unix: 2000, clock_skew_sec: 30,
    };
    auth.JwtClaims claims = keys.verify_jwt(&mut arena, TOKEN, &opts).unwrap();
    assert_eq(claims.sub, "user-9");
    assert_eq(claims.role, "admin");

    // Wrong audience: rejected even though the signature is fine.
    auth.JwtVerifyOpts other = auth.JwtVerifyOpts {
        expected_iss: "https://idp.example", expected_aud: "someone-else", now_unix: 2000, clock_skew_sec: 30,
    };
    var wrong = keys.verify_jwt(&mut arena, TOKEN, &other);
    assert_eq(wrong.unwrap_err(), auth.AuthError.InvalidAudience);
    return 0;
}
```

- **Client certificates (mTLS)**: start `vexd` with `--tls-client-ca ca.pem` (or call `tls.listen`
  with `client_ca_pem` and `require_client_cert`) and a client without a certificate signed by that CA
  never completes the handshake. The verified certificate becomes an identity: `mtls.identity_from_stream`
  gives its Common Name and an RFC 8705 thumbprint, and `mtls.token_bound_to(token, identity)` accepts
  an access token only from the certificate it was issued to (`cnf.x5t#S256`), so a stolen token is useless
  without the private key. Behind `vexd` the identity arrives as the `X-Client-Cert-CN` and
  `X-Client-Cert-SHA256` headers, which are stripped from client input.
- **Passkeys (WebAuthn / FIDO2)**: `oidc.create_webauthn_challenge` and `verify_client_data_json` check the
  browser's side of the ceremony; `webauthn.verify_registration` then verifies the authenticator's CBOR
  attestation (`none`, and `packed` with self-attestation or an `x5c` certificate) and returns the
  credential to store; `webauthn.verify_assertion` verifies each login signature (ES256, RS256 or EdDSA)
  and returns the new signature counter. A counter that does not increase means a cloned authenticator
  (`CounterRegression`), so store the returned value after every login.

Checking `c.cookie("wb_session")` inside every single route would get repetitive fast. In the
next lesson, you will move authentication, CSRF protection, and security headers into reusable
**middleware**.
