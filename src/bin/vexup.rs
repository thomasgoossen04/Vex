//! `vexup` command-line entry point and multicall shim (`vex`, `vmm`, `vex-lsp`).

use clap::{Parser, Subcommand};
use std::path::{Path, PathBuf};
use std::process::ExitCode;
use vex::toolchain;
use vex::version;
use vex::vexup;

#[derive(Parser)]
#[command(
    name = "vexup",
    version = version::VERSION_LONG,
    about = "The Vex toolchain installer and version manager (manages ~/.vex/toolchains)"
)]
struct Cli {
    #[command(subcommand)]
    command: Option<Cmd>,
}

/// Zig installation options shared by install and update.
#[derive(clap::Args)]
struct ZigOptions {
    /// Skip installing the pinned Zig C compiler
    #[arg(long)]
    no_zig: bool,
    /// Accepted for compatibility with older installation scripts.
    #[arg(long, hide = true, conflicts_with = "no_zig")]
    with_zig: bool,
}

impl ZigOptions {
    /// Use the installed release's Zig pin even when vexup or the active project uses another version.
    fn install(&self, home: &Path, ver: &str) -> Result<(), String> {
        if self.no_zig {
            return Ok(());
        }
        let vex = vexup::toolchain_dir(home, ver).join("bin").join(vexup::exe_file("vex"));
        let status = std::process::Command::new(&vex)
            .args(["toolchain", "install"])
            .status()
            .map_err(|e| format!("cannot run `{}`: {e}", vex.display()))?;
        if !status.success() {
            return Err(format!("Zig installation failed for Vex {ver} ({status})"));
        }
        Ok(())
    }
}

#[derive(Subcommand)]
enum Cmd {
    /// Show the active and installed Vex toolchains and C backend status
    Status,
    /// Download and install the latest Vex release (and set it as the default toolchain),
    /// removing older installed release versions unless `--keep-old` is passed
    Update {
        /// Keep previously installed toolchain versions instead of removing them
        #[arg(long)]
        keep_old: bool,
        #[command(flatten)]
        zig: ZigOptions,
    },
    /// Install a specific Vex version (or `latest`) from the release server
    Install {
        /// Version to install (e.g. `0.1.37`, `v0.1.37`, or `latest`)
        #[arg(default_value = "latest")]
        version: String,
        /// Do not switch the global default toolchain to the newly installed version
        #[arg(long)]
        no_default: bool,
        #[command(flatten)]
        zig: ZigOptions,
    },
    /// Set or show the global default Vex toolchain
    Default {
        /// Toolchain version or linked name (omit to print the current default)
        version: Option<String>,
    },
    /// List installed toolchains (or available remote releases with `--remote`)
    List {
        /// Query available releases from the release server (GitHub Releases by default)
        #[arg(long)]
        remote: bool,
    },
    /// Manage directory-level `.vex-version` toolchain overrides
    Override {
        #[command(subcommand)]
        action: OverrideCmd,
    },
    /// Link a local Vex build or repository checkout as a named toolchain (e.g. `vexup link dev .`)
    Link {
        /// Toolchain alias name (e.g. `dev`)
        name: String,
        /// Path to the Vex repository root or unpacked release directory
        #[arg(default_value = ".")]
        path: PathBuf,
        /// Also set this linked toolchain as the global default
        #[arg(long)]
        default: bool,
    },
    /// Uninstall a Vex toolchain version from `~/.vex/toolchains`
    Uninstall {
        /// Toolchain version or linked name to remove
        version: String,
    },
    /// Print the path to the active toolchain's binary (`vex` or `vmm`) or `std` directory
    Which {
        /// Target to locate: `vex`, `vmm`, or `std`
        #[arg(default_value = "vex")]
        target: String,
    },
    /// Run a command with a specific installed toolchain
    Run {
        /// Toolchain version or name
        version: String,
        /// Command (`vex` or `vmm`) and its arguments
        #[arg(required = true, trailing_var_arg = true, allow_hyphen_values = true)]
        command: Vec<String>,
    },
    /// Manage the `vexup` installation itself
    #[command(name = "self")]
    SelfManage {
        #[command(subcommand)]
        action: SelfAction,
    },
}

#[derive(Subcommand)]
enum OverrideCmd {
    /// Pin the current directory (writes `.vex-version`) to a specific toolchain version
    Set {
        /// Toolchain version or name
        version: String,
    },
    /// Remove the `.vex-version` override in the current directory
    Unset,
    /// Show the active directory override, if any
    Show,
}

#[derive(Subcommand)]
enum SelfAction {
    /// Refresh `~/.vex/bin/{vexup,vex,vmm,vex-lsp}` shims
    InstallShims,
    /// Completely remove `~/.vex` (`$VEX_HOME`)
    Uninstall {
        /// Skip confirmation
        #[arg(short = 'y', long)]
        yes: bool,
    },
}

fn run_cli() -> Result<ExitCode, String> {
    let cli = Cli::parse();
    let home = toolchain::vex_home();
    let cwd = std::env::current_dir().unwrap_or_else(|_| PathBuf::from("."));

    match cli.command.unwrap_or(Cmd::Status) {
        Cmd::Status => {
            vexup::print_status(&home, &cwd);
            Ok(ExitCode::SUCCESS)
        }
        Cmd::Update { keep_old, zig } => {
            let ver = vexup::install_remote_release(&home, "latest", true)?;
            eprintln!("Installed and activated Vex {ver}");
            zig.install(&home, &ver)?;
            if !keep_old {
                let removed = vexup::prune_old_toolchains(&home, &ver)?;
                if !removed.is_empty() {
                    eprintln!("Removed old toolchain(s): {}", removed.join(", "));
                }
            }
            Ok(ExitCode::SUCCESS)
        }
        Cmd::Install {
            version,
            no_default,
            zig,
        } => {
            let ver = vexup::install_remote_release(&home, &version, !no_default)?;
            zig.install(&home, &ver)?;
            if no_default {
                eprintln!("Installed Vex {ver} (default unchanged)");
            } else {
                eprintln!("Installed and activated Vex {ver}");
            }
            Ok(ExitCode::SUCCESS)
        }
        Cmd::Default { version } => match version {
            Some(v) => {
                let clean = vexup::validate_toolchain_name(&v)?;
                vexup::set_default(&home, clean)?;
                println!("default toolchain set to `{clean}`");
                Ok(ExitCode::SUCCESS)
            }
            None => match vexup::get_default(&home) {
                Some(def) => {
                    println!("{def}");
                    Ok(ExitCode::SUCCESS)
                }
                None => Err("no default toolchain configured (run `vexup default <version>` or `vexup update`)".into()),
            },
        },
        Cmd::List { remote } => {
            let installed = vexup::list_installed(&home);
            let default_tc = vexup::get_default(&home);
            let active = vexup::resolve_active_toolchain(&home, &cwd).map(|(v, _)| v);

            if remote {
                let releases = vexup::fetch_remote_releases()?;
                if releases.is_empty() {
                    println!("no remote releases published yet");
                } else {
                    for r in releases {
                        let ver = r.version();
                        let mut tags = Vec::new();
                        if installed.iter().any(|i| i == ver) {
                            tags.push("installed");
                        }
                        if default_tc.as_deref() == Some(ver) {
                            tags.push("default");
                        }
                        let suffix = if tags.is_empty() { String::new() } else { format!(" ({})", tags.join(", ")) };
                        let date = r.published_at.as_deref().and_then(|d| d.split('T').next()).unwrap_or("");
                        if date.is_empty() {
                            println!("{ver}{suffix}");
                        } else {
                            println!("{ver:<14} {date}{suffix}");
                        }
                    }
                }
            } else if installed.is_empty() {
                println!("no toolchains installed in {}", vexup::toolchains_dir(&home).display());
            } else {
                for name in installed {
                    let mut tags = Vec::new();
                    if default_tc.as_deref() == Some(name.as_str()) {
                        tags.push("default");
                    }
                    if active.as_deref() == Some(name.as_str()) && default_tc.as_deref() != Some(name.as_str()) {
                        tags.push("active");
                    }
                    let suffix = if tags.is_empty() { String::new() } else { format!(" ({})", tags.join(", ")) };
                    println!("{name}{suffix}");
                }
            }
            Ok(ExitCode::SUCCESS)
        }
        Cmd::Override { action } => match action {
            OverrideCmd::Set { version } => {
                let ver = vexup::validate_toolchain_name(&version)?;
                let file = cwd.join(".vex-version");
                std::fs::write(&file, format!("{ver}\n")).map_err(|e| format!("cannot write `{}`: {e}", file.display()))?;
                println!("pinned `{}` to toolchain `{ver}`", file.display());
                Ok(ExitCode::SUCCESS)
            }
            OverrideCmd::Unset => {
                let file = cwd.join(".vex-version");
                if file.exists() {
                    std::fs::remove_file(&file).map_err(|e| format!("cannot remove `{}`: {e}", file.display()))?;
                    println!("removed `{}`", file.display());
                } else {
                    println!("no `.vex-version` file in `{}`", cwd.display());
                }
                Ok(ExitCode::SUCCESS)
            }
            OverrideCmd::Show => {
                match vexup::find_directory_override(&cwd) {
                    Some((ver, src)) => println!("{ver} ({})", src.describe()),
                    None => println!("no directory override active in `{}`", cwd.display()),
                }
                Ok(ExitCode::SUCCESS)
            }
        },
        Cmd::Link { name, path, default } => {
            let dest = vexup::link_local_toolchain(&home, &name, &path)?;
            if let Ok(exe) = std::env::current_exe() {
                let _ = vexup::install_shims(&home, &exe);
            }
            println!("linked `{}` -> {}", vexup::normalize_version(&name), dest.display());
            if default || vexup::get_default(&home).is_none() {
                vexup::set_default(&home, &name)?;
                println!("default toolchain set to `{}`", vexup::normalize_version(&name));
            }
            Ok(ExitCode::SUCCESS)
        }
        Cmd::Uninstall { version } => {
            vexup::uninstall_toolchain(&home, &version)?;
            println!("uninstalled toolchain `{}`", vexup::normalize_version(&version));
            Ok(ExitCode::SUCCESS)
        }
        Cmd::Which { target } => {
            let (ver, _) = vexup::resolve_active_toolchain(&home, &cwd)
                .ok_or_else(|| "no active Vex toolchain found".to_string())?;
            let tc = vexup::toolchain_dir(&home, &ver);
            let path = match target.as_str() {
                "vex" => tc.join("bin").join(vexup::exe_file("vex")),
                "vmm" => tc.join("bin").join(vexup::exe_file("vmm")),
                "std" => tc.join("share/vex/std"),
                other => return Err(format!("unknown target `{other}` (use `vex`, `vmm` or `std`)")),
            };
            if !path.exists() {
                return Err(format!("`{}` does not exist (is toolchain `{ver}` installed?)", path.display()));
            }
            println!("{}", path.display());
            Ok(ExitCode::SUCCESS)
        }
        Cmd::Run { version, command } => {
            let ver = vexup::validate_toolchain_name(&version)?;
            let (tool, rest) = command.split_first().ok_or("missing command")?;
            let mut args = vec![format!("+{ver}")];
            args.extend_from_slice(rest);
            let code = vexup::exec_proxied_tool(tool, &args)?;
            Ok(ExitCode::from(code as u8))
        }
        Cmd::SelfManage { action } => match action {
            SelfAction::InstallShims => {
                let exe = std::env::current_exe().map_err(|e| format!("cannot determine current executable: {e}"))?;
                vexup::install_shims(&home, &exe)?;
                println!("installed shims in {}", vexup::bin_dir(&home).display());
                Ok(ExitCode::SUCCESS)
            }
            SelfAction::Uninstall { yes } => {
                if !yes {
                    return Err(format!(
                        "pass `--yes` to confirm removing `{}` and all installed Vex toolchains",
                        home.display()
                    ));
                }
                if home.exists() {
                    std::fs::remove_dir_all(&home).map_err(|e| format!("cannot remove `{}`: {e}", home.display()))?;
                }
                println!("removed {}", home.display());
                Ok(ExitCode::SUCCESS)
            }
        },
    }
}

fn main() -> ExitCode {
    let mut args = std::env::args();
    let arg0 = args.next().unwrap_or_default();
    let rest: Vec<String> = args.collect();

    if let Some(tool) = vexup::invoked_shim_tool(&arg0) {
        return match vexup::exec_proxied_tool(tool, &rest) {
            Ok(code) => ExitCode::from(code as u8),
            Err(msg) => {
                eprintln!("error: {msg}");
                ExitCode::FAILURE
            }
        };
    }

    // Also inspect `current_exe()` filename in case a parent caller set `argv[0]` to a full path or custom name.
    if let Ok(exe) = std::env::current_exe()
        && let Some(name) = exe.file_name().and_then(|s| s.to_str())
        && let Some(tool) = vexup::invoked_shim_tool(name)
        && !Path::new(&arg0).file_name().is_some_and(|n| n.to_string_lossy().contains("vexup"))
    {
        return match vexup::exec_proxied_tool(tool, &rest) {
            Ok(code) => ExitCode::from(code as u8),
            Err(msg) => {
                eprintln!("error: {msg}");
                ExitCode::FAILURE
            }
        };
    }

    match run_cli() {
        Ok(code) => code,
        Err(msg) => {
            eprintln!("error: {msg}");
            ExitCode::FAILURE
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Both release commands install Zig unless explicitly opted out.
    #[test]
    fn zig_install_flags() {
        for cmd in ["install", "update"] {
            for flag in [None, Some("--no-zig"), Some("--with-zig")] {
                let cli = Cli::try_parse_from(["vexup", cmd].into_iter().chain(flag)).unwrap();
                let zig = match cli.command.unwrap() {
                    Cmd::Install { zig, .. } | Cmd::Update { zig, .. } => zig,
                    _ => unreachable!(),
                };
                assert_eq!(zig.no_zig, flag == Some("--no-zig"));
            }
        }
    }
}
