//! `vexup` — the Vex toolchain and version manager (`~/.vex/toolchains/<ver>`), plus the multicall
//! proxy shim for `vex`, `vmm` and `vex-lsp`.

use crate::toolchain;
use crate::version::{self, cmp_version_str};
use serde::Deserialize;
use std::path::{Path, PathBuf};
use std::process::Command;

/// Default server hosting Vex releases. `https://github.com` uses the GitHub Releases API; any other server is
/// treated as a Forgejo / Gitea instance (`<server>/api/v1`).
pub const DEFAULT_SERVER: &str = "https://github.com";

/// Default `owner/repo` path of the release repository.
pub const DEFAULT_REPO: &str = "thomasgoossen04/Vex";

/// How the active toolchain was selected.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ToolchainSource {
    /// `+version` command-line shorthand (e.g. `vex +0.1.37 build`).
    PlusArg,
    /// `VEXUP_TOOLCHAIN` environment variable.
    Env,
    /// `.vex-version` file in the project or an ancestor directory.
    VersionFile(PathBuf),
    /// `[package] toolchain = "..."` in `vmm.toml`.
    Manifest(PathBuf),
    /// Global default in `~/.vex/default`.
    Default,
    /// Fallback when only a single toolchain is installed and no default file exists yet.
    Fallback,
}

impl ToolchainSource {
    pub fn describe(&self) -> String {
        match self {
            ToolchainSource::PlusArg => "command-line `+version`".into(),
            ToolchainSource::Env => "environment variable `VEXUP_TOOLCHAIN`".into(),
            ToolchainSource::VersionFile(p) => format!("override file `{}`", p.display()),
            ToolchainSource::Manifest(p) => format!("manifest `{}`", p.display()),
            ToolchainSource::Default => "default".into(),
            ToolchainSource::Fallback => "installed fallback".into(),
        }
    }
}

/// A release returned by the Forgejo / GitHub Releases API.
#[derive(Clone, Debug, Deserialize)]
pub struct RemoteRelease {
    pub tag_name: String,
    #[serde(default)]
    pub name: String,
    #[serde(default)]
    pub draft: bool,
    #[serde(default)]
    pub prerelease: bool,
    #[serde(default)]
    pub published_at: Option<String>,
    #[serde(default)]
    pub assets: Vec<RemoteAsset>,
}

impl RemoteRelease {
    /// Clean version string without a leading `'v'`.
    pub fn version(&self) -> &str {
        self.tag_name.trim_start_matches('v')
    }
}

/// An asset attached to a [`RemoteRelease`].
#[derive(Clone, Debug, Deserialize)]
pub struct RemoteAsset {
    pub name: String,
    pub browser_download_url: String,
    #[serde(default)]
    pub size: u64,
}

/// Directory holding all installed Vex toolchains (`~/.vex/toolchains`).
pub fn toolchains_dir(home: &Path) -> PathBuf {
    home.join("toolchains")
}

/// Directory of one installed toolchain (`~/.vex/toolchains/<name>`).
pub fn toolchain_dir(home: &Path, name: &str) -> PathBuf {
    toolchains_dir(home).join(normalize_version(name))
}

/// Directory holding the user-facing shim binaries (`~/.vex/bin`).
pub fn bin_dir(home: &Path) -> PathBuf {
    home.join("bin")
}

/// File storing the global default toolchain name (`~/.vex/default`).
pub fn default_file(home: &Path) -> PathBuf {
    home.join("default")
}

/// Normalizes a version / toolchain identifier (`"v0.1.37"` -> `"0.1.37"`, `"dev"` -> `"dev"`).
pub fn normalize_version(raw: &str) -> &str {
    let s = raw.trim();
    if let Some(rest) = s.strip_prefix('v')
        && rest.chars().next().is_some_and(|c| c.is_ascii_digit())
    {
        return rest;
    }
    s
}

/// Validates a toolchain directory name to prevent path traversal.
pub fn validate_toolchain_name(name: &str) -> Result<&str, String> {
    let n = normalize_version(name);
    if n.is_empty() || n.contains('/') || n.contains('\\') || n == "." || n == ".." {
        return Err(format!("invalid toolchain name `{name}`"));
    }
    Ok(n)
}

/// Host platform identifier used in release archive names (`<arch>-<os>`, e.g. `"x86_64-linux"`).
pub fn host_target() -> String {
    format!("{}-{}", std::env::consts::ARCH, std::env::consts::OS)
}

/// Executable filename with `.exe` on Windows.
pub fn exe_file(stem: &str) -> String {
    if cfg!(windows) { format!("{stem}.exe") } else { stem.to_string() }
}

/// Lists all installed toolchains under `~/.vex/toolchains/`, sorted newest first.
pub fn list_installed(home: &Path) -> Vec<String> {
    let dir = toolchains_dir(home);
    let Ok(entries) = std::fs::read_dir(dir) else { return Vec::new() };
    let mut names: Vec<String> = entries
        .flatten()
        .filter_map(|e| {
            let p = e.path();
            let bin = p.join("bin").join(exe_file("vex"));
            bin.is_file().then(|| e.file_name().to_string_lossy().into_owned())
        })
        .collect();
    names.sort_by(|a, b| cmp_version_str(b, a));
    names
}

/// Reads the global default toolchain name from `~/.vex/default`.
pub fn get_default(home: &Path) -> Option<String> {
    std::fs::read_to_string(default_file(home))
        .ok()
        .map(|s| normalize_version(&s).to_string())
        .filter(|s| !s.is_empty())
}

/// Sets the global default toolchain name in `~/.vex/default`.
pub fn set_default(home: &Path, version: &str) -> Result<(), String> {
    let ver = validate_toolchain_name(version)?;
    let tc = toolchain_dir(home, ver);
    if !tc.join("bin").join(exe_file("vex")).is_file() {
        return Err(format!("toolchain `{ver}` is not installed (run `vexup install {ver}`)"));
    }
    std::fs::create_dir_all(home).map_err(|e| format!("cannot create `{}`: {e}", home.display()))?;
    std::fs::write(default_file(home), format!("{ver}\n")).map_err(|e| format!("cannot write `{}`: {e}", default_file(home).display()))
}

/// Walks up from `start_dir` looking for `.vex-version` or `vmm.toml` `[package] toolchain = "..."`.
pub fn find_directory_override(start_dir: &Path) -> Option<(String, ToolchainSource)> {
    let mut cur = start_dir.to_path_buf();
    loop {
        let ver_file = cur.join(".vex-version");
        if ver_file.is_file()
            && let Ok(text) = std::fs::read_to_string(&ver_file)
        {
            let v = normalize_version(&text).to_string();
            if !v.is_empty() {
                return Some((v, ToolchainSource::VersionFile(ver_file)));
            }
        }
        let manifest_file = cur.join("vmm.toml");
        if manifest_file.is_file()
            && let Ok(text) = std::fs::read_to_string(&manifest_file)
            && let Ok(val) = toml::from_str::<toml::Value>(&text)
            && let Some(tc) = val.get("package").and_then(|p| p.get("toolchain")).and_then(|t| t.as_str())
        {
            let v = normalize_version(tc).to_string();
            if !v.is_empty() {
                return Some((v, ToolchainSource::Manifest(manifest_file)));
            }
        }
        if !cur.pop() {
            break;
        }
    }
    None
}

/// Resolves the active toolchain for `cwd`:
/// 1. `VEXUP_TOOLCHAIN` env var
/// 2. `.vex-version` or `vmm.toml` (`[package] toolchain`) in `cwd` or an ancestor directory
/// 3. `~/.vex/default`
/// 4. Newest installed toolchain
pub fn resolve_active_toolchain(home: &Path, cwd: &Path) -> Option<(String, ToolchainSource)> {
    if let Ok(env_tc) = std::env::var("VEXUP_TOOLCHAIN") {
        let v = normalize_version(&env_tc).to_string();
        if !v.is_empty() {
            return Some((v, ToolchainSource::Env));
        }
    }
    if let Some(ov) = find_directory_override(cwd) {
        return Some(ov);
    }
    if let Some(def) = get_default(home) {
        return Some((def, ToolchainSource::Default));
    }
    list_installed(home).into_iter().next().map(|v| (v, ToolchainSource::Fallback))
}

/// Queries the current version string of an installed toolchain by running its `vex --version`.
pub fn query_toolchain_version(home: &Path, name: &str) -> Option<String> {
    let bin = toolchain_dir(home, name).join("bin").join(exe_file("vex"));
    let out = Command::new(bin).arg("--version").output().ok()?;
    out.status.success().then(|| String::from_utf8_lossy(&out.stdout).trim().to_string())
}

/// Creates or refreshes the shims (`vex`, `vmm`, `vex-lsp`) and `vexup` binary inside `~/.vex/bin/`.
pub fn install_shims(home: &Path, vexup_source: &Path) -> Result<(), String> {
    let bdir = bin_dir(home);
    std::fs::create_dir_all(&bdir).map_err(|e| format!("cannot create `{}`: {e}", bdir.display()))?;
    let vexup_dest = bdir.join(exe_file("vexup"));

    let same_file = std::fs::canonicalize(vexup_source).ok() == std::fs::canonicalize(&vexup_dest).ok() && vexup_dest.is_file();
    if !same_file {
        atomic_copy_exe(vexup_source, &vexup_dest)?;
    }

    for tool in ["vex", "vmm", "vex-lsp"] {
        let shim = bdir.join(exe_file(tool));
        create_shim(&vexup_dest, &shim)?;
    }
    Ok(())
}

/// Atomically copies an executable to `dest` (`dest.new` + rename) so running processes never hit `ETXTBSY`.
pub fn atomic_copy_exe(src: &Path, dest: &Path) -> Result<(), String> {
    let tmp = dest.with_extension(format!("new-{}", std::process::id()));
    std::fs::copy(src, &tmp).map_err(|e| format!("cannot copy `{}` to `{}`: {e}", src.display(), tmp.display()))?;
    set_executable(&tmp)?;
    if cfg!(windows) && dest.exists() {
        let old = dest.with_extension("old");
        let _ = std::fs::remove_file(&old);
        let _ = std::fs::rename(dest, &old);
    }
    std::fs::rename(&tmp, dest).map_err(|e| format!("cannot install `{}`: {e}", dest.display()))?;
    Ok(())
}

#[cfg(unix)]
fn set_executable(path: &Path) -> Result<(), String> {
    use std::os::unix::fs::PermissionsExt;
    let mut perms = std::fs::metadata(path).map_err(|e| e.to_string())?.permissions();
    perms.set_mode(0o755);
    std::fs::set_permissions(path, perms).map_err(|e| e.to_string())
}

#[cfg(not(unix))]
fn set_executable(_path: &Path) -> Result<(), String> {
    Ok(())
}

#[cfg(unix)]
fn create_shim(vexup_bin: &Path, shim: &Path) -> Result<(), String> {
    let tmp = shim.with_extension(format!("new-{}", std::process::id()));
    let _ = std::fs::remove_file(&tmp);
    std::os::unix::fs::symlink("vexup", &tmp)
        .or_else(|_| std::fs::hard_link(vexup_bin, &tmp))
        .or_else(|_| std::fs::copy(vexup_bin, &tmp).map(|_| ()))
        .map_err(|e| format!("cannot create shim `{}`: {e}", shim.display()))?;
    std::fs::rename(&tmp, shim).map_err(|e| format!("cannot install shim `{}`: {e}", shim.display()))
}

#[cfg(not(unix))]
fn create_shim(vexup_bin: &Path, shim: &Path) -> Result<(), String> {
    let _ = std::fs::remove_file(shim);
    std::fs::hard_link(vexup_bin, shim)
        .or_else(|_| atomic_copy_exe(vexup_bin, shim))
        .map_err(|e| format!("cannot create shim `{}`: {e}", shim.display()))
}

/// Links a local build/checkout directory as a named toolchain (`~/.vex/toolchains/<name>`).
/// Accepts either a repository root (with `target/release` or `target/debug` and `std/`) or an unpacked
/// release prefix (with `bin/` and `share/vex/std/`).
pub fn link_local_toolchain(home: &Path, name: &str, path: &Path) -> Result<PathBuf, String> {
    let name = validate_toolchain_name(name)?;
    let abs = std::fs::canonicalize(path)
        .map(crate::driver::clean_path)
        .map_err(|e| format!("cannot resolve `{}`: {e}", path.display()))?;

    let (bin_src, std_src) = if abs.join("bin").join(exe_file("vex")).is_file() {
        (abs.join("bin"), abs.join("share/vex/std"))
    } else if abs.join("target/release").join(exe_file("vex")).is_file() {
        (abs.join("target/release"), abs.join("std"))
    } else if abs.join("target/debug").join(exe_file("vex")).is_file() {
        (abs.join("target/debug"), abs.join("std"))
    } else {
        return Err(format!(
            "`{}` does not contain built `vex`/`vmm` binaries (expected `bin/`, `target/release/` or `target/debug/`)",
            abs.display()
        ));
    };
    if !std_src.join("src/lib.vx").is_file() {
        return Err(format!("standard library not found at `{}`", std_src.display()));
    }

    let dest = toolchain_dir(home, name);
    let _ = std::fs::remove_dir_all(&dest);
    std::fs::create_dir_all(dest.join("bin")).map_err(|e| format!("cannot create `{}`: {e}", dest.display()))?;
    std::fs::create_dir_all(dest.join("share/vex")).map_err(|e| format!("cannot create `{}`: {e}", dest.display()))?;

    for tool in ["vex", "vmm"] {
        let src = bin_src.join(exe_file(tool));
        if !src.is_file() {
            return Err(format!("missing `{}` in `{}`", exe_file(tool), bin_src.display()));
        }
        let dst = dest.join("bin").join(exe_file(tool));
        link_or_copy_file(&src, &dst)?;
    }
    link_or_copy_dir(&std_src, &dest.join("share/vex/std"))?;
    std::fs::write(dest.join(".linked-from"), format!("{}\n", abs.display())).ok();
    Ok(dest)
}

/// Copies a built toolchain (`bin_src/{vex,vmm}` + `std_src`) into `~/.vex/toolchains/<version>/` as a standalone
/// installed version (used by `install.sh --local` and `vexup install --from-source`).
pub fn install_built_toolchain(home: &Path, version: &str, bin_src: &Path, std_src: &Path) -> Result<PathBuf, String> {
    let ver = validate_toolchain_name(version)?;
    let dest = toolchain_dir(home, ver);
    let staging = toolchains_dir(home).join(format!(".staging-{ver}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&staging);
    std::fs::create_dir_all(staging.join("bin")).map_err(|e| format!("cannot create `{}`: {e}", staging.display()))?;
    std::fs::create_dir_all(staging.join("share/vex/std")).map_err(|e| format!("cannot create `{}`: {e}", staging.display()))?;

    for tool in ["vex", "vmm", "vexup"] {
        let src = bin_src.join(exe_file(tool));
        if src.is_file() {
            atomic_copy_exe(&src, &staging.join("bin").join(exe_file(tool)))?;
        } else if tool != "vexup" {
            let _ = std::fs::remove_dir_all(&staging);
            return Err(format!("missing `{}` in `{}`", exe_file(tool), bin_src.display()));
        }
    }
    copy_dir_recursive(&std_src.join("src"), &staging.join("share/vex/std/src"))?;
    // Module kind emitters (`clib`, `gc`, ...; spec/20-module-kinds.md) live next to `src/`.
    if std_src.join("emitters").is_dir() {
        copy_dir_recursive(&std_src.join("emitters"), &staging.join("share/vex/std/emitters"))?;
    }
    // Vendored C libraries (Monocypher, BearSSL) imported by `std.crypto.*` and `std.tls`.
    if std_src.join("third_party").is_dir() {
        copy_dir_recursive(&std_src.join("third_party"), &staging.join("share/vex/std/third_party"))?;
    }
    let vmm_toml = std_src.join("vmm.toml");
    if vmm_toml.is_file() {
        let stamped = stamp_manifest_version(&std::fs::read_to_string(&vmm_toml).map_err(|e| e.to_string())?, ver);
        std::fs::write(staging.join("share/vex/std/vmm.toml"), stamped).map_err(|e| e.to_string())?;
    }

    let _ = std::fs::remove_dir_all(&dest);
    std::fs::rename(&staging, &dest).map_err(|e| format!("cannot move toolchain into `{}`: {e}", dest.display()))?;
    Ok(dest)
}

#[cfg(unix)]
fn link_or_copy_file(src: &Path, dst: &Path) -> Result<(), String> {
    std::os::unix::fs::symlink(src, dst)
        .or_else(|_| atomic_copy_exe(src, dst))
        .map_err(|e| format!("cannot link `{}` -> `{}`: {e}", dst.display(), src.display()))
}

#[cfg(not(unix))]
fn link_or_copy_file(src: &Path, dst: &Path) -> Result<(), String> {
    atomic_copy_exe(src, dst)
}

#[cfg(unix)]
fn link_or_copy_dir(src: &Path, dst: &Path) -> Result<(), String> {
    std::os::unix::fs::symlink(src, dst)
        .or_else(|_| copy_dir_recursive(src, dst))
        .map_err(|e| format!("cannot link `{}` -> `{}`: {e}", dst.display(), src.display()))
}

#[cfg(not(unix))]
fn link_or_copy_dir(src: &Path, dst: &Path) -> Result<(), String> {
    copy_dir_recursive(src, dst)
}

fn stamp_manifest_version(manifest_toml: &str, ver: &str) -> String {
    let mut replaced = false;
    manifest_toml
        .lines()
        .map(|line| {
            if !replaced && line.trim_start().starts_with("version =") {
                replaced = true;
                format!("version = {ver:?}")
            } else {
                line.to_string()
            }
        })
        .collect::<Vec<_>>()
        .join("\n")
        + "\n"
}

pub fn copy_dir_recursive(src: &Path, dst: &Path) -> Result<(), String> {
    std::fs::create_dir_all(dst).map_err(|e| format!("cannot create `{}`: {e}", dst.display()))?;
    let entries = std::fs::read_dir(src).map_err(|e| format!("cannot read `{}`: {e}", src.display()))?;
    for entry in entries.flatten() {
        let path = entry.path();
        let target = dst.join(entry.file_name());
        if path.is_dir() {
            copy_dir_recursive(&path, &target)?;
        } else {
            std::fs::copy(&path, &target).map_err(|e| format!("cannot copy `{}`: {e}", path.display()))?;
        }
    }
    Ok(())
}

/// Configured release server URL (`$VEXUP_SERVER`, else [`DEFAULT_SERVER`]).
pub fn release_server() -> String {
    std::env::var("VEXUP_SERVER")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| DEFAULT_SERVER.to_string())
        .trim_end_matches('/')
        .to_string()
}

/// Configured repository (`$VEXUP_REPO`, else [`DEFAULT_REPO`]).
pub fn release_repo() -> String {
    std::env::var("VEXUP_REPO")
        .ok()
        .filter(|s| !s.trim().is_empty())
        .unwrap_or_else(|| DEFAULT_REPO.to_string())
        .trim_matches('/')
        .to_string()
}

/// The releases-list API URL for `server` / `repo`: GitHub's REST API for `github.com`, else Forgejo / Gitea's.
fn releases_api_url(server: &str, repo: &str) -> String {
    let host = server.trim_start_matches("https://").trim_start_matches("http://");
    if host == "github.com" || host == "www.github.com" {
        format!("https://api.github.com/repos/{repo}/releases?per_page=50")
    } else {
        format!("{server}/api/v1/repos/{repo}/releases?limit=50")
    }
}

/// A `curl` command that sends `$VEXUP_TOKEN` (else `$GITHUB_TOKEN`) as an API token when set, which lifts
/// GitHub's anonymous rate limit and gives access to private repositories.
fn curl_command() -> Command {
    let mut cmd = Command::new("curl");
    if let Ok(token) = std::env::var("VEXUP_TOKEN").or_else(|_| std::env::var("GITHUB_TOKEN"))
        && !token.trim().is_empty()
    {
        cmd.args(["-H", &format!("Authorization: token {}", token.trim())]);
    }
    cmd
}

/// Fetches available releases from the GitHub (or Forgejo / Gitea) Releases API, sorted newest first.
pub fn fetch_remote_releases() -> Result<Vec<RemoteRelease>, String> {
    let server = release_server();
    let repo = release_repo();
    let url = releases_api_url(&server, &repo);
    let out = curl_command()
        .args(["-sSL", "-w", "\n%{http_code}", "-H", "Accept: application/json", &url])
        .output()
        .map_err(|e| format!("could not run `curl` to query releases: {e}"))?;
    let stdout = String::from_utf8_lossy(&out.stdout);
    let (body, status_str) = stdout.rsplit_once('\n').unwrap_or((&stdout, ""));
    let http_code: u16 = status_str.trim().parse().unwrap_or(0);
    if !out.status.success() || http_code >= 400 {
        if http_code == 403 && server.contains("github.com") {
            return Err(format!(
                "GitHub refused the release query for `{repo}` (HTTP 403, usually the anonymous rate limit); retry later or set `VEXUP_TOKEN=<github-token>`"
            ));
        }
        if http_code == 404 {
            return Err(format!(
                "repository `{repo}` on `{server}` returned 404 (check `VEXUP_REPO`; for a private repository set `VEXUP_TOKEN=<access-token>`)"
            ));
        }
        let stderr = String::from_utf8_lossy(&out.stderr);
        return Err(format!("could not fetch releases from `{url}` (HTTP {http_code}): {}", stderr.trim()));
    }
    let mut releases: Vec<RemoteRelease> =
        serde_json::from_str(body).map_err(|e| format!("invalid release JSON from `{url}`: {e}"))?;
    releases.retain(|r| !r.draft);
    releases.sort_by(|a, b| cmp_version_str(b.version(), a.version()));
    Ok(releases)
}

/// Finds and downloads a release (`"latest"` or a specific version like `"0.1.37"`), unpacks it into
/// `~/.vex/toolchains/<ver>/`, updates shims if it includes `vexup`, and sets it as the default when `make_default` is true.
pub fn install_remote_release(home: &Path, requested: &str, make_default: bool) -> Result<String, String> {
    let releases = fetch_remote_releases()?;
    if releases.is_empty() {
        return Err(format!("no published releases found on {}/{}", release_server(), release_repo()));
    }
    let req = normalize_version(requested);
    let release = if req.is_empty() || req == "latest" {
        releases.iter().find(|r| !r.prerelease).or_else(|| releases.first()).unwrap()
    } else {
        releases
            .iter()
            .find(|r| r.version() == req)
            .ok_or_else(|| format!("release `{req}` not found (run `vexup list --remote` to see available versions)"))?
    };

    let ver = release.version().to_string();
    let target = host_target();
    let expected_tar = format!("vex-{ver}-{target}.tar.gz");
    let expected_zip = format!("vex-{ver}-{target}.zip");

    let asset = release
        .assets
        .iter()
        .find(|a| a.name == expected_tar || a.name == expected_zip)
        .ok_or_else(|| {
            let avail: Vec<&str> = release.assets.iter().map(|a| a.name.as_str()).collect();
            format!(
                "release `{ver}` has no prebuilt archive for `{target}` (available assets: {})",
                if avail.is_empty() { "none".into() } else { avail.join(", ") }
            )
        })?;

    eprintln!("Downloading Vex {ver} for {target}...");
    let work = toolchains_dir(home).join(format!(".download-{ver}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&work);
    std::fs::create_dir_all(&work).map_err(|e| format!("cannot create `{}`: {e}", work.display()))?;

    let res = (|| -> Result<(), String> {
        let archive = work.join(&asset.name);
        let status = curl_command()
            .args(["-fL", "--progress-bar", "-o"])
            .arg(&archive)
            .arg(&asset.browser_download_url)
            .status()
            .map_err(|e| format!("could not run `curl`: {e}"))?;
        if !status.success() {
            return Err(format!("failed to download `{}`", asset.browser_download_url));
        }

        // Verify SHA-256 against `sha256sums.txt` asset when present.
        if let Some(sums_asset) = release.assets.iter().find(|a| a.name == "sha256sums.txt") {
            let out = curl_command()
                .args(["-fsSL", &sums_asset.browser_download_url])
                .output()
                .map_err(|e| format!("could not fetch `sha256sums.txt`: {e}"))?;
            if out.status.success() {
                let sums = String::from_utf8_lossy(&out.stdout);
                if let Some(expected_sha) = sums.lines().find_map(|line| {
                    let mut it = line.split_whitespace();
                    let sha = it.next()?;
                    let file = it.next()?.trim_start_matches('*');
                    (file == asset.name).then_some(sha)
                }) {
                    let actual_sha = sha256_file(&archive)?;
                    if !actual_sha.eq_ignore_ascii_case(expected_sha) {
                        return Err(format!("SHA-256 mismatch for `{}`: expected {expected_sha}, got {actual_sha}", asset.name));
                    }
                }
            }
        }

        let unpack_dir = work.join("unpack");
        std::fs::create_dir_all(&unpack_dir).map_err(|e| e.to_string())?;
        let unpack = if asset.name.ends_with(".zip") {
            Command::new("tar").arg("-xf").arg(&archive).arg("-C").arg(&unpack_dir).status()
        } else {
            Command::new("tar").arg("-xzf").arg(&archive).arg("-C").arg(&unpack_dir).status()
        };
        match unpack {
            Ok(s) if s.success() => {}
            Ok(_) => return Err(format!("`tar` failed to unpack `{}`", asset.name)),
            Err(e) => return Err(format!("could not run `tar`: {e}")),
        }

        // Archives may contain either a top-level `vex-<ver>-<target>/` folder or `bin/` directly.
        let root = find_unpacked_root(&unpack_dir)?;
        let dest = toolchain_dir(home, &ver);
        let _ = std::fs::remove_dir_all(&dest);
        std::fs::rename(&root, &dest).map_err(|e| format!("cannot install into `{}`: {e}", dest.display()))?;

        for tool in ["vex", "vmm", "vexup"] {
            let p = dest.join("bin").join(exe_file(tool));
            if p.is_file() {
                set_executable(&p)?;
            }
        }

        // Refresh shims (and self-update `~/.vex/bin/vexup` if bundled in the release).
        let bundled_vexup = dest.join("bin").join(exe_file("vexup"));
        if bundled_vexup.is_file() {
            install_shims(home, &bundled_vexup)?;
        } else if let Ok(self_exe) = std::env::current_exe() {
            let _ = install_shims(home, &self_exe);
        }
        Ok(())
    })();

    let _ = std::fs::remove_dir_all(&work);
    res?;

    if make_default || get_default(home).is_none() {
        set_default(home, &ver)?;
    }
    Ok(ver)
}

fn find_unpacked_root(dir: &Path) -> Result<PathBuf, String> {
    if dir.join("bin").join(exe_file("vex")).is_file() {
        return Ok(dir.to_path_buf());
    }
    let entries = std::fs::read_dir(dir).map_err(|e| e.to_string())?;
    for entry in entries.flatten() {
        let p = entry.path();
        if p.is_dir() && p.join("bin").join(exe_file("vex")).is_file() {
            return Ok(p);
        }
    }
    Err("release archive did not contain `bin/vex`".into())
}

fn sha256_file(file: &Path) -> Result<String, String> {
    let out = Command::new("sha256sum")
        .arg(file)
        .output()
        .or_else(|_| Command::new("shasum").args(["-a", "256"]).arg(file).output())
        .or_else(|_| Command::new("certutil").args(["-hashfile"]).arg(file).arg("SHA256").output())
        .map_err(|e| format!("could not run `sha256sum`, `shasum` or `certutil`: {e}"))?;
    if !out.status.success() {
        return Err("checksum command failed".into());
    }
    let text = String::from_utf8_lossy(&out.stdout);
    if let Some(hex) = text.split_whitespace().find(|tok| tok.len() == 64 && tok.chars().all(|c| c.is_ascii_hexdigit())) {
        return Ok(hex.to_ascii_lowercase());
    }
    Ok(text.split_whitespace().next().unwrap_or("").to_ascii_lowercase())
}

/// Returns true if `name` is a locally linked toolchain (`vexup link`), marked by `.linked-from`.
pub fn is_linked_toolchain(home: &Path, name: &str) -> bool {
    toolchain_dir(home, name).join(".linked-from").is_file()
}

/// Removes all installed non-linked toolchains other than `keep_version`, returning the removed names.
pub fn prune_old_toolchains(home: &Path, keep_version: &str) -> Result<Vec<String>, String> {
    let keep = normalize_version(keep_version);
    let mut removed = Vec::new();
    for name in list_installed(home) {
        if name == keep || is_linked_toolchain(home, &name) {
            continue;
        }
        let dir = toolchain_dir(home, &name);
        std::fs::remove_dir_all(&dir)
            .map_err(|e| format!("cannot remove old toolchain `{name}` at `{}`: {e}", dir.display()))?;
        removed.push(name);
    }
    if get_default(home).is_some_and(|d| removed.iter().any(|r| r == &d)) {
        let _ = set_default(home, keep);
    }
    Ok(removed)
}

/// Uninstalls one toolchain version from `~/.vex/toolchains/<ver>`.
pub fn uninstall_toolchain(home: &Path, version: &str) -> Result<(), String> {
    let ver = validate_toolchain_name(version)?;
    let dir = toolchain_dir(home, ver);
    if !dir.exists() {
        return Err(format!("toolchain `{ver}` is not installed"));
    }
    std::fs::remove_dir_all(&dir).map_err(|e| format!("cannot remove `{}`: {e}", dir.display()))?;
    if get_default(home).as_deref() == Some(ver) {
        let _ = std::fs::remove_file(default_file(home));
        if let Some(next) = list_installed(home).first() {
            let _ = set_default(home, next);
            eprintln!("note: default toolchain switched to `{next}`");
        }
    }
    Ok(())
}

/// Checks if the current invocation is a shim call (`vex`, `vmm` or `vex-lsp`) and returns the tool name.
pub fn invoked_shim_tool(arg0: &str) -> Option<&'static str> {
    let name = Path::new(arg0)
        .file_stem()
        .map(|s| s.to_string_lossy().to_ascii_lowercase())
        .unwrap_or_default();
    match name.as_str() {
        "vex" => Some("vex"),
        "vmm" => Some("vmm"),
        "vex-lsp" => Some("vex-lsp"),
        _ => None,
    }
}

/// Executes `tool` (`"vex"`, `"vmm"` or `"vex-lsp"`) from the resolved toolchain, supporting a leading
/// `+<version>` argument (`vex +0.1.36 build ...`). Never returns on Unix (`exec`).
pub fn exec_proxied_tool(tool: &str, raw_args: &[String]) -> Result<i32, String> {
    let home = toolchain::vex_home();
    let cwd = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));

    let (ver, args) = if let Some(first) = raw_args.first()
        && let Some(plus_ver) = first.strip_prefix('+')
        && !plus_ver.is_empty()
    {
        (validate_toolchain_name(plus_ver)?.to_string(), &raw_args[1..])
    } else {
        let (v, _) = resolve_active_toolchain(&home, &cwd).ok_or_else(|| {
            format!(
                "no Vex toolchain is configured in `{}`; run `vexup update` or `vexup default <version>`",
                home.display()
            )
        })?;
        (v, raw_args)
    };

    let tc_dir = toolchain_dir(&home, &ver);
    let (real_bin, prepend_lsp) = match tool {
        "vex-lsp" => (tc_dir.join("bin").join(exe_file("vex")), true),
        other => (tc_dir.join("bin").join(exe_file(other)), false),
    };

    if !real_bin.is_file() {
        return Err(format!(
            "toolchain `{ver}` is not installed (missing `{}`); run `vexup install {ver}`",
            real_bin.display()
        ));
    }

    let mut cmd = Command::new(&real_bin);
    if prepend_lsp {
        cmd.arg("lsp");
    }
    cmd.args(args);
    cmd.env("VEXUP_TOOLCHAIN", &ver);

    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        let err = cmd.exec();
        Err(format!("could not exec `{}`: {err}", real_bin.display()))
    }
    #[cfg(not(unix))]
    {
        let status = cmd.status().map_err(|e| format!("could not run `{}`: {e}", real_bin.display()))?;
        Ok(status.code().unwrap_or(1))
    }
}

/// Prints a human-readable status summary of `vexup`, installed toolchains, active overrides, and Zig.
pub fn print_status(home: &Path, cwd: &Path) {
    println!("vexup {}", version::VERSION_LONG);
    println!("vex home: {}", home.display());
    println!("release server: {}/{}", release_server(), release_repo());
    println!();

    let installed = list_installed(home);
    let default_tc = get_default(home);
    let active = resolve_active_toolchain(home, cwd);

    println!("installed toolchains:");
    if installed.is_empty() {
        println!("  (none — run `vexup update` or `vexup link dev <repo>`)");
    } else {
        for name in &installed {
            let mut tags = Vec::new();
            if default_tc.as_deref() == Some(name.as_str()) {
                tags.push("default");
            }
            if active.as_ref().is_some_and(|(a, _)| a == name) && default_tc.as_deref() != Some(name.as_str()) {
                tags.push("active");
            }
            let suffix = if tags.is_empty() { String::new() } else { format!(" ({})", tags.join(", ")) };
            let linked = std::fs::read_to_string(toolchain_dir(home, name).join(".linked-from"))
                .ok()
                .map(|s| format!(" -> {}", s.trim()))
                .unwrap_or_default();
            println!("  {name}{suffix}{linked}");
        }
    }

    println!();
    println!("active toolchain:");
    match active {
        Some((ver, src)) => {
            let detail = query_toolchain_version(home, &ver).unwrap_or_else(|| format!("vex {ver}"));
            println!("  {ver} ({}) — {detail}", src.describe());
        }
        None => println!("  (none)"),
    }

    println!();
    println!("C toolchain:");
    match toolchain::Toolchain::select(None, None, false) {
        Ok(tc) => println!("  {}", tc.describe()),
        Err(e) => println!("  not configured ({e})"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temp_home(tag: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("vexup-test-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    fn fake_toolchain(home: &Path, ver: &str) {
        let tc = toolchain_dir(home, ver);
        std::fs::create_dir_all(tc.join("bin")).unwrap();
        std::fs::create_dir_all(tc.join("share/vex/std/src")).unwrap();
        let vex_bin = tc.join("bin").join(exe_file("vex"));
        std::fs::write(&vex_bin, "#!/bin/sh\necho vex\n").unwrap();
        let vmm_bin = tc.join("bin").join(exe_file("vmm"));
        std::fs::write(&vmm_bin, "#!/bin/sh\necho vmm\n").unwrap();
        std::fs::write(tc.join("share/vex/std/src/lib.vx"), "module std;\n").unwrap();
    }

    #[test]
    fn toolchain_resolution_and_overrides() {
        let home = temp_home("resolve");
        fake_toolchain(&home, "0.1.35");
        fake_toolchain(&home, "0.1.37");

        assert_eq!(list_installed(&home), vec!["0.1.37".to_string(), "0.1.35".to_string()]);
        set_default(&home, "v0.1.35").unwrap();
        assert_eq!(get_default(&home).as_deref(), Some("0.1.35"));

        let proj = home.join("proj");
        let sub = proj.join("src");
        std::fs::create_dir_all(&sub).unwrap();

        let (active, src) = resolve_active_toolchain(&home, &sub).unwrap();
        assert_eq!(active, "0.1.35");
        assert_eq!(src, ToolchainSource::Default);

        // `vmm.toml` [package] toolchain override
        std::fs::write(proj.join("vmm.toml"), "[package]\nname = \"app\"\ntoolchain = \"0.1.37\"\n").unwrap();
        let (active, src) = resolve_active_toolchain(&home, &sub).unwrap();
        assert_eq!(active, "0.1.37");
        assert!(matches!(src, ToolchainSource::Manifest(_)));

        // `.vex-version` beats `vmm.toml` in the same directory
        std::fs::write(proj.join(".vex-version"), "v0.1.35\n").unwrap();
        let (active, src) = resolve_active_toolchain(&home, &sub).unwrap();
        assert_eq!(active, "0.1.35");
        assert!(matches!(src, ToolchainSource::VersionFile(_)));

        // Uninstalling the default toolchain falls back to the remaining installed one
        uninstall_toolchain(&home, "0.1.35").unwrap();
        assert_eq!(get_default(&home).as_deref(), Some("0.1.37"));

        let _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn link_local_and_shims() {
        let home = temp_home("link");
        let repo = home.join("repo");
        std::fs::create_dir_all(repo.join("bin")).unwrap();
        std::fs::create_dir_all(repo.join("share/vex/std/src")).unwrap();
        std::fs::write(repo.join("bin").join(exe_file("vex")), "#!/bin/sh\n").unwrap();
        std::fs::write(repo.join("bin").join(exe_file("vmm")), "#!/bin/sh\n").unwrap();
        std::fs::write(repo.join("bin").join(exe_file("vexup")), "#!/bin/sh\n").unwrap();
        std::fs::write(repo.join("share/vex/std/src/lib.vx"), "module std;\n").unwrap();

        link_local_toolchain(&home, "dev", &repo).unwrap();
        set_default(&home, "dev").unwrap();
        assert_eq!(list_installed(&home), vec!["dev".to_string()]);

        install_shims(&home, &repo.join("bin").join(exe_file("vexup"))).unwrap();
        assert!(bin_dir(&home).join(exe_file("vex")).exists());
        assert!(bin_dir(&home).join(exe_file("vmm")).exists());
        assert!(bin_dir(&home).join(exe_file("vex-lsp")).exists());

        let _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn prune_old_toolchains_keeps_latest_and_linked() {
        let home = temp_home("prune");
        fake_toolchain(&home, "0.1.35");
        fake_toolchain(&home, "0.1.36");
        fake_toolchain(&home, "0.1.37");

        // Linked local toolchain should never be pruned by `vexup update`.
        let repo = home.join("repo");
        std::fs::create_dir_all(repo.join("bin")).unwrap();
        std::fs::create_dir_all(repo.join("share/vex/std/src")).unwrap();
        std::fs::write(repo.join("bin").join(exe_file("vex")), "#!/bin/sh\n").unwrap();
        std::fs::write(repo.join("bin").join(exe_file("vmm")), "#!/bin/sh\n").unwrap();
        std::fs::write(repo.join("share/vex/std/src/lib.vx"), "module std;\n").unwrap();
        link_local_toolchain(&home, "dev", &repo).unwrap();

        set_default(&home, "0.1.35").unwrap();
        assert!(is_linked_toolchain(&home, "dev"));
        assert!(!is_linked_toolchain(&home, "0.1.37"));

        let removed = prune_old_toolchains(&home, "v0.1.37").unwrap();
        assert_eq!(removed, vec!["0.1.36".to_string(), "0.1.35".to_string()]);
        assert_eq!(list_installed(&home), vec!["dev".to_string(), "0.1.37".to_string()]);
        assert_eq!(get_default(&home).as_deref(), Some("0.1.37"));

        // Running again when only latest + linked remain is a no-op.
        let removed_again = prune_old_toolchains(&home, "0.1.37").unwrap();
        assert!(removed_again.is_empty());

        let _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn install_built_toolchain_copies_std_assets() {
        let home = temp_home("install-built");
        let bin_src = home.join("bin_src");
        let std_src = home.join("std_src");
        std::fs::create_dir_all(&bin_src).unwrap();
        std::fs::create_dir_all(std_src.join("src")).unwrap();
        std::fs::create_dir_all(std_src.join("emitters/clib")).unwrap();
        std::fs::create_dir_all(std_src.join("third_party/monocypher")).unwrap();
        std::fs::create_dir_all(std_src.join("third_party/bearssl/inc")).unwrap();
        std::fs::write(bin_src.join(exe_file("vex")), "#!/bin/sh\n").unwrap();
        std::fs::write(bin_src.join(exe_file("vmm")), "#!/bin/sh\n").unwrap();
        std::fs::write(std_src.join("vmm.toml"), "[package]\nname = \"std\"\nversion = \"0.0.0\"\n").unwrap();
        std::fs::write(std_src.join("src/lib.vx"), "module std;\n").unwrap();
        std::fs::write(std_src.join("emitters/clib/main.vx"), "module main;\n").unwrap();
        std::fs::write(std_src.join("third_party/monocypher/monocypher.h"), "/* h */\n").unwrap();
        std::fs::write(std_src.join("third_party/bearssl/inc/bearssl.h"), "/* h */\n").unwrap();

        let dest = install_built_toolchain(&home, "0.2.9", &bin_src, &std_src).unwrap();
        assert!(dest.join("share/vex/std/src/lib.vx").is_file());
        assert!(dest.join("share/vex/std/emitters/clib/main.vx").is_file());
        assert!(dest.join("share/vex/std/third_party/monocypher/monocypher.h").is_file());
        assert!(dest.join("share/vex/std/third_party/bearssl/inc/bearssl.h").is_file());
        let manifest = std::fs::read_to_string(dest.join("share/vex/std/vmm.toml")).unwrap();
        assert!(manifest.contains("version = \"0.2.9\""));

        let _ = std::fs::remove_dir_all(&home);
    }
}
