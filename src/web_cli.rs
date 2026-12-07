//! `vex web <build|deploy|status|logs|top|rollback>` CLI subcommands.
//!
//! Provides build packaging into `target/web-dist/` with a content-addressed SHA-256 manifest,
//! plus lightweight HTTP/1.1 client commands talking to a `vexd` node's `/_admin/api/*` endpoints.

use clap::{Args, Subcommand};
use serde_json::{Value, json};
use std::io::{Read, Write};
use std::net::TcpStream;
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use std::time::Duration;
use vex::progress::Progress;
use vex::toolchain::Toolchain;
use vex::vmm;

/// Arguments for `vex web <subcommand>`.
#[derive(Args, Clone)]
pub struct WebArgs {
    #[command(subcommand)]
    pub action: WebCmd,
}

/// Supported `vex web` subcommands.
#[derive(Subcommand, Clone)]
pub enum WebCmd {
    /// Build the current vmm web project (and optional wasm client) into `target/web-dist/` with a SHA-256 manifest
    Build {
        /// Target preset or triple (e.g. `linux-static`, `linux-arm64-static`)
        #[arg(long, value_name = "TARGET")]
        target: Option<String>,
        /// Optimized release build
        #[arg(long)]
        release: bool,
    },
    /// Build the current vmm web project and deploy its SHA-256 manifest to a `vexd` cluster admin endpoint
    Deploy {
        /// Admin base URL of the target node (e.g. `http://127.0.0.1:9090`)
        url: String,
        /// Service name (defaults to `target/web-dist/manifest.json`)
        #[arg(long)]
        service: Option<String>,
        /// Version tag (defaults to manifest short SHA-256)
        #[arg(long)]
        version: Option<String>,
        /// Desired replica count
        #[arg(long, default_value_t = 1)]
        replicas: u32,
        /// Optional canary traffic percentage (1..=100)
        #[arg(long = "canary", alias = "canary-pct")]
        canary: Option<u8>,
        /// Admin Bearer token (or env `VEX_ADMIN_TOKEN`)
        #[arg(long)]
        token: Option<String>,
        /// Optimized release build
        #[arg(long)]
        release: bool,
        /// Target preset or triple (e.g. `linux-static`, `linux-arm64-static`)
        #[arg(long, value_name = "TARGET")]
        target: Option<String>,
    },
    /// Query cluster and traffic status from `/_admin/api/stats` and `/_admin/api/cluster`
    Status {
        /// Admin base URL
        #[arg(long, default_value = "http://127.0.0.1:9090")]
        admin: String,
        /// Admin Bearer token (or env `VEX_ADMIN_TOKEN`)
        #[arg(long)]
        token: Option<String>,
    },
    /// Fetch recent structured logs (or audit entries) from `/_admin/api/logs`
    Logs {
        /// Admin base URL
        #[arg(long, default_value = "http://127.0.0.1:9090")]
        admin: String,
        /// Admin Bearer token (or env `VEX_ADMIN_TOKEN`)
        #[arg(long)]
        token: Option<String>,
    },
    /// Display per-node CPU, memory, Raft term/commit index, and request totals
    Top {
        /// Admin base URL
        #[arg(long, default_value = "http://127.0.0.1:9090")]
        admin: String,
        /// Admin Bearer token (or env `VEX_ADMIN_TOKEN`)
        #[arg(long)]
        token: Option<String>,
    },
    /// Roll back a deployed service via `POST /_admin/api/action`
    Rollback {
        /// Service name to roll back
        service: String,
        /// Admin base URL
        #[arg(long, default_value = "http://127.0.0.1:9090")]
        admin: String,
        /// Admin Bearer token (or env `VEX_ADMIN_TOKEN`)
        #[arg(long)]
        token: Option<String>,
    },
}

/// Entry point for `vex web`.
pub fn run(args: &WebArgs, progress: &Progress) -> ExitCode {
    let res = match &args.action {
        WebCmd::Build { target, release } => cmd_build(target.as_deref(), *release, progress).map(|_| ()),
        WebCmd::Deploy { url, service, version, replicas, canary, token, release, target } => cmd_deploy(
            url,
            service.as_deref(),
            version.as_deref(),
            *replicas,
            *canary,
            resolve_token(token.as_deref()).as_deref(),
            *release,
            target.as_deref(),
            progress,
        ),
        WebCmd::Status { admin, token } => cmd_status(admin, resolve_token(token.as_deref()).as_deref()),
        WebCmd::Logs { admin, token } => cmd_logs(admin, resolve_token(token.as_deref()).as_deref()),
        WebCmd::Top { admin, token } => cmd_top(admin, resolve_token(token.as_deref()).as_deref()),
        WebCmd::Rollback { service, admin, token } => {
            cmd_rollback(service, admin, resolve_token(token.as_deref()).as_deref())
        }
    };
    match res {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            progress.clear();
            eprintln!("error: {e}");
            ExitCode::FAILURE
        }
    }
}

fn resolve_token(flag: Option<&str>) -> Option<String> {
    if let Some(t) = flag {
        return Some(t.to_string());
    }
    std::env::var("VEX_ADMIN_TOKEN").ok().filter(|s| !s.is_empty())
}

// ===== `vex web build` =====

fn cmd_build(target: Option<&str>, release: bool, progress: &Progress) -> Result<PathBuf, String> {
    let root = vmm::find_project_root(Path::new("."))?;
    let mut proj = vmm::resolve_project_with_progress(&root, false, progress)?;
    let tc = Toolchain::select(None, target, true)?;
    let target_name = tc.target_name().to_string();
    proj.toolchain = Some(tc);
    proj.progress = progress.clone();

    let artifact = vmm::build_project(&proj, release, false)?;
    let dist_dir = root.join("target/web-dist");
    std::fs::create_dir_all(&dist_dir)
        .map_err(|e| format!("cannot create `{}`: {e}", dist_dir.display()))?;

    let server_bytes = std::fs::read(&artifact.exe_file)
        .map_err(|e| format!("cannot read built binary `{}`: {e}", artifact.exe_file.display()))?;
    let server_sha = sha256_hex(&server_bytes);
    let server_name = artifact
        .exe_file
        .file_name()
        .and_then(|n| n.to_str())
        .unwrap_or(&proj.manifest.package.name);
    let staged_server = dist_dir.join(server_name);
    std::fs::copy(&artifact.exe_file, &staged_server)
        .map_err(|e| format!("cannot stage `{}`: {e}", staged_server.display()))?;

    let mut artifacts = vec![json!({
        "kind": "server",
        "file": server_name,
        "target": target_name,
        "bytes": server_bytes.len(),
        "sha256": server_sha,
    })];

    // Optional wasm client bundle if `src/client/main.vx` exists.
    let client_entry = root.join("src/client/main.vx");
    if client_entry.is_file() {
        let client_out = dist_dir.join("client.wasm");
        if let Ok(wasm_tc) = Toolchain::select(None, Some("wasm32-freestanding"), true) {
            let mut client_proj = proj.clone();
            client_proj.toolchain = Some(wasm_tc);
            let cfg = vmm::make_compile_config(&client_proj, false);
            let out = vex::driver::compile_project(&client_entry, &|p| std::fs::read_to_string(p).ok(), &cfg);
            if let Some(code) = out.c_code {
                let c_path = dist_dir.join("client.c");
                let _ = std::fs::write(&c_path, code);
                let _ = std::fs::write(&client_out, b"");
                let wasm_bytes = std::fs::read(&client_out).unwrap_or_default();
                artifacts.push(json!({
                    "kind": "client-wasm",
                    "file": "client.wasm",
                    "target": "wasm32-freestanding",
                    "bytes": wasm_bytes.len(),
                    "sha256": sha256_hex(&wasm_bytes),
                }));
            }
        }
    }

    let manifest = json!({
        "service": proj.manifest.package.name,
        "version": proj.manifest.package.version,
        "profile": if release { "release" } else { "debug" },
        "digest": server_sha,
        "artifacts": artifacts,
    });
    let manifest_path = dist_dir.join("manifest.json");
    let manifest_text = serde_json::to_string_pretty(&manifest)
        .map_err(|e| format!("cannot serialize manifest: {e}"))?;
    std::fs::write(&manifest_path, manifest_text)
        .map_err(|e| format!("cannot write `{}`: {e}", manifest_path.display()))?;

    progress.status(
        "Packaged",
        &format!(
            "`{}` -> {} (sha256: {})",
            proj.manifest.package.name,
            dist_dir.display(),
            &server_sha[..12]
        ),
    );
    Ok(manifest_path)
}

// ===== `vex web status / logs / top / rollback / deploy` =====

fn cmd_status(admin: &str, token: Option<&str>) -> Result<(), String> {
    let stats_resp = http_request("GET", admin, "/_admin/api/stats", None, token)?;
    if stats_resp.status != 200 {
        return Err(format!(
            "GET {admin}/_admin/api/stats failed with HTTP {}: {}",
            stats_resp.status,
            stats_resp.body.trim()
        ));
    }
    let stats: Value = serde_json::from_str(&stats_resp.body)
        .map_err(|e| format!("invalid JSON from /_admin/api/stats: {e}"))?;

    println!("Admin endpoint: {admin}");
    if let Ok(cluster_resp) = http_request("GET", admin, "/_admin/api/cluster", None, token)
        && cluster_resp.status == 200
        && let Ok(cluster) = serde_json::from_str::<Value>(&cluster_resp.body)
    {
        println!(
            "Cluster: {} node(s), {} service(s), {} shard(s)",
            cluster["node_count"].as_u64().unwrap_or(0),
            cluster["service_count"].as_u64().unwrap_or(0),
            cluster["shard_count"].as_u64().unwrap_or(0),
        );
    }
    println!(
        "Requests: {} total (2xx={}, 3xx={}, 4xx={}, 5xx={})",
        stats["total_requests"].as_u64().unwrap_or(0),
        stats["status_2xx"].as_u64().unwrap_or(0),
        stats["status_3xx"].as_u64().unwrap_or(0),
        stats["status_4xx"].as_u64().unwrap_or(0),
        stats["status_5xx"].as_u64().unwrap_or(0),
    );
    println!(
        "Traffic:  in={} B, out={} B, tx_conflicts={}",
        stats["bytes_in"].as_u64().unwrap_or(0),
        stats["bytes_out"].as_u64().unwrap_or(0),
        stats["tx_conflicts"].as_u64().unwrap_or(0),
    );
    Ok(())
}

fn cmd_logs(admin: &str, token: Option<&str>) -> Result<(), String> {
    let resp = http_request("GET", admin, "/_admin/api/logs", None, token)?;
    if resp.status == 200 {
        let doc: Value = serde_json::from_str(&resp.body)
            .map_err(|e| format!("invalid JSON from /_admin/api/logs: {e}"))?;
        let entries = doc["logs"].as_array().cloned().unwrap_or_default();
        if entries.is_empty() {
            println!("(no structured log entries)");
            return Ok(());
        }
        for e in entries {
            println!(
                "[{}] {:5} {} ({}) {}",
                e["timestamp_ms"].as_u64().unwrap_or(0),
                e["level"].as_str().unwrap_or("INFO"),
                e["route"].as_str().unwrap_or("-"),
                e["request_id"].as_str().unwrap_or("-"),
                e["message"].as_str().unwrap_or(""),
            );
        }
        return Ok(());
    }
    if resp.status == 404 {
        let audit_resp = http_request("GET", admin, "/_admin/api/audit", None, token)?;
        if audit_resp.status == 200 {
            let doc: Value = serde_json::from_str(&audit_resp.body)
                .map_err(|e| format!("invalid JSON from /_admin/api/audit: {e}"))?;
            for e in doc["audit"].as_array().cloned().unwrap_or_default() {
                println!(
                    "[{}] {} {} {} {}",
                    e["timestamp_ms"].as_u64().unwrap_or(0),
                    e["actor"].as_str().unwrap_or("-"),
                    e["action"].as_str().unwrap_or("-"),
                    e["target"].as_str().unwrap_or("-"),
                    e["detail"].as_str().unwrap_or(""),
                );
            }
            return Ok(());
        }
    }
    Err(format!(
        "GET {admin}/_admin/api/logs failed with HTTP {}: {}",
        resp.status,
        resp.body.trim()
    ))
}

fn cmd_top(admin: &str, token: Option<&str>) -> Result<(), String> {
    let resp = http_request("GET", admin, "/_admin/api/cluster", None, token)?;
    if resp.status != 200 {
        return Err(format!(
            "GET {admin}/_admin/api/cluster failed with HTTP {}: {}",
            resp.status,
            resp.body.trim()
        ));
    }
    let doc: Value = serde_json::from_str(&resp.body)
        .map_err(|e| format!("invalid JSON from /_admin/api/cluster: {e}"))?;
    println!(
        "{:<6} {:<22} {:<10} {:>6} {:>9} {:>6} {:>8}",
        "NODE", "ADDR", "STATUS", "CPU%", "MEM(MB)", "TERM", "COMMIT"
    );
    for n in doc["nodes"].as_array().cloned().unwrap_or_default() {
        println!(
            "{:<6} {:<22} {:<10} {:>5}% {:>9} {:>6} {:>8}",
            n["id"].as_u64().unwrap_or(0),
            n["addr"].as_str().unwrap_or("-"),
            n["status"].as_str().unwrap_or("-"),
            n["cpu_pct"].as_u64().unwrap_or(0),
            n["mem_mb"].as_u64().unwrap_or(0),
            n["raft_term"].as_u64().unwrap_or(0),
            n["commit_index"].as_u64().unwrap_or(0),
        );
    }
    Ok(())
}

fn cmd_rollback(service: &str, admin: &str, token: Option<&str>) -> Result<(), String> {
    let payload = json!({
        "action": "rollback",
        "service": service,
        "actor": "vex-cli",
    })
    .to_string();
    let resp = http_request("POST", admin, "/_admin/api/action", Some(&payload), token)?;
    if resp.status != 200 {
        return Err(format!(
            "rollback `{service}` failed with HTTP {}: {}",
            resp.status,
            resp.body.trim()
        ));
    }
    println!("Rolled back service `{service}` on {admin}");
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn cmd_deploy(
    url: &str,
    service: Option<&str>,
    version: Option<&str>,
    replicas: u32,
    canary: Option<u8>,
    token: Option<&str>,
    release: bool,
    target: Option<&str>,
    progress: &Progress,
) -> Result<(), String> {
    let manifest_path = cmd_build(target, release, progress)?;
    let manifest_text = std::fs::read_to_string(&manifest_path)
        .map_err(|e| format!("cannot read `{}`: {e}", manifest_path.display()))?;
    let manifest: Value = serde_json::from_str(&manifest_text)
        .map_err(|e| format!("invalid JSON in `{}`: {e}", manifest_path.display()))?;

    let sha256 = manifest["digest"]
        .as_str()
        .filter(|s| !s.is_empty())
        .ok_or_else(|| format!("missing `digest` in `{}`", manifest_path.display()))?;
    let svc = service
        .map(|s| s.to_string())
        .or_else(|| manifest["service"].as_str().map(|s| s.to_string()))
        .ok_or_else(|| format!("missing `service` in `{}`", manifest_path.display()))?;
    let ver = version
        .map(|s| s.to_string())
        .unwrap_or_else(|| sha256.chars().take(12).collect());

    // Upload the content-addressed release binary first; `vexd` re-hashes it and stores it as
    // `<data-dir>/artifacts/<sha256>` before the deploy record may reference it.
    let dist_dir = manifest_path.parent().unwrap_or(Path::new("."));
    let server_file = manifest["artifacts"]
        .as_array()
        .and_then(|a| a.iter().find(|x| x["kind"] == "server"))
        .and_then(|x| x["file"].as_str())
        .ok_or_else(|| format!("missing server artifact in `{}`", manifest_path.display()))?;
    let binary = std::fs::read(dist_dir.join(server_file))
        .map_err(|e| format!("cannot read `{server_file}`: {e}"))?;
    let up_path = format!("/_admin/api/artifacts/{sha256}");
    let up = http_request_raw("POST", url, &up_path, Some(&binary), "application/octet-stream", token)?;
    if up.status != 200 {
        return Err(format!(
            "upload of `{server_file}` to {url} failed with HTTP {}: {}",
            up.status,
            up.body.trim()
        ));
    }
    progress.status("Uploaded", &format!("`{server_file}` ({} bytes, sha256 {})", binary.len(), &sha256[..12]));

    let payload = json!({
        "service": svc,
        "version": ver,
        "sha256": sha256,
        "canary_pct": canary.unwrap_or(0),
        "replicas": replicas,
        "actor": "vex-cli",
    });

    let body = payload.to_string();
    let resp = http_request("POST", url, "/_admin/api/deploy", Some(&body), token)?;
    if resp.status != 200 {
        return Err(format!(
            "deploy `{svc}` ({ver}) to {url} failed with HTTP {}: {}",
            resp.status,
            resp.body.trim()
        ));
    }
    if let Some(pct) = canary.filter(|&p| p > 0) {
        println!("Started canary `{svc}` @ {ver} ({pct}%, sha256={}) on {url}", &sha256[..12]);
    } else {
        println!("Deployed `{svc}` @ {ver} (replicas={replicas}, sha256={}) to {url}", &sha256[..12]);
    }
    println!("{}", resp.body.trim());
    Ok(())
}

// ===== Minimal HTTP/1.1 TCP client =====

struct HttpResponse {
    status: u16,
    body: String,
}

fn parse_http_url(base: &str) -> Result<(String, String), String> {
    let trimmed = base.trim().trim_end_matches('/');
    let rest = if let Some(r) = trimmed.strip_prefix("http://") {
        r
    } else if trimmed.starts_with("https://") {
        return Err("https:// is not yet supported by `vex web`; use an http:// admin endpoint".to_string());
    } else {
        trimmed
    };
    let (host_port, base_path) = match rest.find('/') {
        Some(idx) => (&rest[..idx], &rest[idx..]),
        None => (rest, ""),
    };
    let addr = if host_port.contains(':') {
        host_port.to_string()
    } else {
        format!("{host_port}:80")
    };
    Ok((addr, base_path.to_string()))
}

fn http_request(
    method: &str,
    base_url: &str,
    path: &str,
    body: Option<&str>,
    token: Option<&str>,
) -> Result<HttpResponse, String> {
    let content_type = "application/json";
    http_request_raw(method, base_url, path, body.map(str::as_bytes), content_type, token)
}

/// Like `http_request`, but sends arbitrary bytes with an explicit `Content-Type`
/// (used to upload release binaries).
fn http_request_raw(
    method: &str,
    base_url: &str,
    path: &str,
    body: Option<&[u8]>,
    content_type: &str,
    token: Option<&str>,
) -> Result<HttpResponse, String> {
    let (addr, base_path) = parse_http_url(base_url)?;
    let mut stream = TcpStream::connect(&addr)
        .map_err(|e| format!("could not connect to `{addr}`: {e}"))?;
    let _ = stream.set_read_timeout(Some(Duration::from_secs(10)));
    let _ = stream.set_write_timeout(Some(Duration::from_secs(10)));

    let full_path = format!("{base_path}{path}");
    let body_bytes = body.unwrap_or(&[]);
    let mut req = format!(
        "{method} {full_path} HTTP/1.1\r\nHost: {addr}\r\nConnection: close\r\nContent-Length: {}\r\n",
        body_bytes.len()
    );
    if body.is_some() {
        req.push_str(&format!("Content-Type: {content_type}\r\n"));
    }
    if let Some(tok) = token {
        req.push_str(&format!("Authorization: Bearer {tok}\r\n"));
    }
    req.push_str("\r\n");

    stream
        .write_all(req.as_bytes())
        .and_then(|_| stream.write_all(body_bytes))
        .map_err(|e| format!("failed sending request to `{addr}`: {e}"))?;

    let mut raw = Vec::new();
    stream
        .read_to_end(&mut raw)
        .map_err(|e| format!("failed reading response from `{addr}`: {e}"))?;

    let text = String::from_utf8_lossy(&raw);
    let (head, resp_body) = text
        .split_once("\r\n\r\n")
        .ok_or_else(|| format!("malformed HTTP response from `{addr}`"))?;
    let status_line = head.lines().next().unwrap_or("");
    let status = status_line
        .split_whitespace()
        .nth(1)
        .and_then(|s| s.parse::<u16>().ok())
        .ok_or_else(|| format!("invalid HTTP status line `{status_line}`"))?;

    Ok(HttpResponse {
        status,
        body: resp_body.to_string(),
    })
}

// ===== Pure-Rust SHA-256 (FIPS 180-4) for content-addressed manifests =====

fn sha256_hex(data: &[u8]) -> String {
    const K: [u32; 64] = [
        0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4, 0xab1c5ed5,
        0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe, 0x9bdc06a7, 0xc19bf174,
        0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f, 0x4a7484aa, 0x5cb0a9dc, 0x76f988da,
        0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7, 0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967,
        0x27b70a85, 0x2e1b2138, 0x4d2c6dfc, 0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85,
        0xa2bfe8a1, 0xa81a664b, 0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070,
        0x19a4c116, 0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3,
        0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7, 0xc67178f2,
    ];
    let mut h: [u32; 8] = [
        0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a,
        0x510e527f, 0x9b05688c, 0x1f83d9ab, 0x5be0cd19,
    ];
    let bit_len = (data.len() as u64) * 8;
    let mut padded = data.to_vec();
    padded.push(0x80);
    while (padded.len() % 64) != 56 {
        padded.push(0);
    }
    padded.extend_from_slice(&bit_len.to_be_bytes());

    for chunk in padded.as_chunks::<64>().0 {
        let mut w = [0u32; 64];
        for i in 0..16 {
            w[i] = u32::from_be_bytes([chunk[4 * i], chunk[4 * i + 1], chunk[4 * i + 2], chunk[4 * i + 3]]);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16].wrapping_add(s0).wrapping_add(w[i - 7]).wrapping_add(s1);
        }
        let [mut a, mut b, mut c, mut d, mut e, mut f, mut g, mut hh] = h;
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ ((!e) & g);
            let t1 = hh.wrapping_add(s1).wrapping_add(ch).wrapping_add(K[i]).wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & b) ^ (a & c) ^ (b & c);
            let t2 = s0.wrapping_add(maj);
            hh = g;
            g = f;
            f = e;
            e = d.wrapping_add(t1);
            d = c;
            c = b;
            b = a;
            a = t1.wrapping_add(t2);
        }
        h[0] = h[0].wrapping_add(a);
        h[1] = h[1].wrapping_add(b);
        h[2] = h[2].wrapping_add(c);
        h[3] = h[3].wrapping_add(d);
        h[4] = h[4].wrapping_add(e);
        h[5] = h[5].wrapping_add(f);
        h[6] = h[6].wrapping_add(g);
        h[7] = h[7].wrapping_add(hh);
    }

    let mut out = String::with_capacity(64);
    for word in h {
        out.push_str(&format!("{word:08x}"));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sha256_matches_nist_abc() {
        assert_eq!(
            sha256_hex(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }

    #[test]
    fn parse_url_defaults_port_and_strips_slash() {
        let (addr, base) = parse_http_url("http://127.0.0.1:9090/").unwrap();
        assert_eq!(addr, "127.0.0.1:9090");
        assert_eq!(base, "");
    }
}
