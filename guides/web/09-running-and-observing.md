# Running the server, observability & deployment

Everything you wrote in Lessons 1–8 runs identically in tests (`web.handle_with_store`) and on a
real network socket (`web.server`). In production, you separate **public traffic** from
**operator observability**:

```mermaid
flowchart LR
    Users["Users (Browsers)"] -->|":8080 (Public Ingress)"| Server["WishBox Server\nweb.server"]
    Ops["Operator / Prometheus"] -->|"127.0.0.1:9090 (Admin Port)\nBearer Token"| Admin["Admin Listener\n/_admin, /_admin/metrics"]
    Server --> KV["wishbox.kv\n(std.kv + Raft)"]
    Server -. "Counters & Histograms" .-> Admin
```

- **Public ingress (`:8080`)** serves only your WishBox routes (`@web.Get`, `@web.Post`,
  `@web.Page`, etc.) and never exposes `/_admin*`.
- **Private admin listener (`127.0.0.1:9090`)** serves `/_admin` (HTML overview + SVG Cluster
  Map), `/_admin/metrics` (Prometheus exposition format), and `/_admin/api/stats` (JSON), gated by
  a Bearer token.

## Serving real HTTP traffic + private `/_admin`

```vex
module wishbox_server;

import std.core.*;
import std.http;
import std.io;
import std.net;
import std.string as str;
import web;
import web.obs;
import web.server;
import web.table;

@web.Get("/health")
web.Resp health(mut web.Ctx* c) {
    return web.text("ok");
}

bool serve_public_once(net.TcpListener* l, mut table.Store* st, mut obs.Metrics* m) {
    return server.serve_one_with_store(l, st, m).is_ok();
}

bool serve_admin_once(net.TcpListener* l, obs.Metrics* m, server.AdminConfig* cfg) {
    return server.serve_admin_one(l, m, cfg).is_ok();
}

int main() {
    mut table.Store store = table.open_memory(ctx.allocator).expect("store");
    defer store.close();
    mut obs.Metrics metrics = obs.Metrics {};

    // 1. Public listener on an ephemeral port (use 8080 in production).
    mut net.TcpListener pub_l = net.listen(net.socket_addr(net.localhost_v4(), 0)).unwrap();
    defer pub_l.close();
    net.SocketAddr pub_addr = pub_l.local_addr().unwrap();

    mut u8[1024] buf;
    mut usize n = 0;
    scope {
        var srv = spawn serve_public_once(&pub_l, &mut store, &mut metrics);
        mut net.TcpStream c = net.connect(pub_addr).unwrap();
        defer c.close();
        io.write_str(&mut c, "GET /health HTTP/1.1\r\nHost: wishbox\r\n\r\n").unwrap();
        while (true) {
            usize got = c.read(@slice(&mut buf[n], 1024 - n)).unwrap();
            if (got == 0) break;
            n += got;
        }
        _ = srv.wait();
    }
    assert(str.starts_with(str.from_bytes(buf[0..n]), "HTTP/1.1 200 OK"), "public health ok");

    // 2. Private admin listener with Bearer token authentication.
    mut net.TcpListener adm_l = net.listen(net.socket_addr(net.localhost_v4(), 0)).unwrap();
    defer adm_l.close();
    net.SocketAddr adm_addr = adm_l.local_addr().unwrap();
    server.AdminConfig adm_cfg = server.AdminConfig {
        bind_addr: "127.0.0.1",
        port: 9090,
        enabled: true,
        token: "ops-secret-token",
    };

    n = 0;
    scope {
        var srv = spawn serve_admin_once(&adm_l, &metrics, &adm_cfg);
        mut net.TcpStream c = net.connect(adm_addr).unwrap();
        defer c.close();
        io.write_str(&mut c, "GET /_admin/metrics HTTP/1.1\r\nHost: admin\r\nAuthorization: Bearer ops-secret-token\r\n\r\n").unwrap();
        while (true) {
            usize got = c.read(@slice(&mut buf[n], 1024 - n)).unwrap();
            if (got == 0) break;
            n += got;
        }
        _ = srv.wait();
    }
    assert(str.contains(str.from_bytes(buf[0..n]), "vex_http_requests_total 1"), "prometheus metrics");
    return 0;
}
```

Now that WishBox runs cleanly on one node with private observability, the next two lessons show how
to set up a **multi-node `vexd` cluster**, run `@web.Migrate` schema migrations once, deploy
WishBox with canary rollouts and instant rollback, and then add realtime pushes, background jobs,
owned entities and sharded tables.
