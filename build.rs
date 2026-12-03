//! Build script: exports the Vex compiler version (`Cargo.toml`'s `version`, or `$VEX_RELEASE_VERSION`
//! when set) and embeds the short Git commit hash and date for `--version` and `@if(vex.*)`.

use std::process::Command;

fn git(args: &[&str]) -> Option<String> {
    let out = Command::new("git").args(args).output().ok()?;
    out.status.success().then(|| String::from_utf8_lossy(&out.stdout).trim().to_string()).filter(|s| !s.is_empty())
}

fn main() {
    println!("cargo:rerun-if-changed=.git/HEAD");
    println!("cargo:rerun-if-changed=.git/refs");
    println!("cargo:rerun-if-changed=.git/packed-refs");
    println!("cargo:rerun-if-env-changed=VEX_RELEASE_VERSION");

    let pkg_ver = std::env::var("CARGO_PKG_VERSION").unwrap_or_else(|_| "0.1.0".into());
    let mut parts = pkg_ver.split('.');
    let major: u64 = parts.next().and_then(|s| s.parse().ok()).unwrap_or(0);
    let minor: u64 = parts.next().and_then(|s| s.parse().ok()).unwrap_or(1);
    let patch: u64 = parts.next().and_then(|s| s.parse().ok()).unwrap_or(0);

    let (version, major, minor, patch) = if let Ok(explicit) = std::env::var("VEX_RELEASE_VERSION")
        && !explicit.trim().is_empty()
    {
        let clean = explicit.trim().trim_start_matches('v').to_string();
        let mut p = clean.split('.');
        let maj = p.next().and_then(|s| s.parse().ok()).unwrap_or(major);
        let min = p.next().and_then(|s| s.parse().ok()).unwrap_or(minor);
        let pat = p.next().and_then(|s| s.parse().ok()).unwrap_or(patch);
        (clean, maj, min, pat)
    } else {
        (format!("{major}.{minor}.{patch}"), major, minor, patch)
    };

    let commit = git(&["rev-parse", "--short=7", "HEAD"]).unwrap_or_else(|| "unknown".into());
    let dirty = git(&["status", "--porcelain"]).is_some_and(|s| !s.is_empty());
    let commit_full = if dirty && commit != "unknown" { format!("{commit}-dirty") } else { commit };
    let date = git(&["log", "-1", "--format=%cs", "HEAD"]).unwrap_or_default();

    let long = match (commit_full.as_str(), date.is_empty()) {
        ("unknown", _) => version.clone(),
        (c, true) => format!("{version} ({c})"),
        (c, false) => format!("{version} ({c} {date})"),
    };

    println!("cargo:rustc-env=VEX_VERSION={version}");
    println!("cargo:rustc-env=VEX_VERSION_MAJOR={major}");
    println!("cargo:rustc-env=VEX_VERSION_MINOR={minor}");
    println!("cargo:rustc-env=VEX_VERSION_PATCH={patch}");
    println!("cargo:rustc-env=VEX_COMMIT={commit_full}");
    println!("cargo:rustc-env=VEX_COMMIT_DATE={date}");
    println!("cargo:rustc-env=VEX_VERSION_LONG={long}");
}
