//! Exercise compiler selection with an isolated PATH and VEX_HOME.
#![cfg(unix)]

use std::process::Command;

/// An unpacked release in CI should fetch Zig even when a system compiler is available.
#[test]
fn ci_prefers_zig_unless_overridden() {
    let dir = std::env::temp_dir().join(format!("vex-ci-toolchain-{}", std::process::id()));
    std::fs::create_dir(&dir).unwrap();
    // No curl on PATH, so an attempted download fails without accessing the network.
    std::fs::write(dir.join("clang"), "").unwrap();
    std::fs::write(dir.join("main.vx"), "module main; int main() { return 0; }").unwrap();
    let mut check = Command::new(env!("CARGO_BIN_EXE_vex"));
    check.current_dir(&dir)
        .env("VEX_HOME", &dir)
        .env("PATH", &dir)
        .env_remove("VEX_CC")
        .env_remove("VEX_TARGET")
        .env("CI", "true")
        .args(["check", "main.vx"]);
    let default = check.output().unwrap();
    let explicit = check.env("VEX_CC", "clang").output().unwrap();
    std::fs::remove_dir_all(&dir).unwrap();

    assert!(!default.status.success());
    assert!(String::from_utf8_lossy(&default.stderr).contains("downloading zig"), "{default:?}");
    assert!(explicit.status.success(), "{explicit:?}");
}
