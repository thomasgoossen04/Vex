# Desktop application package (`pkgs/app`, opt-in `vex_packages = ["app"]`)

Desktop integration and application lifecycle glue built on `update`, `license`, `uic` (and transitively
`ui`, `signed`, `gpu`).

## Modules

| Module | Responsibility |
|--------|----------------|
| `app` | `Error`, `error_name`, `describe`, public re-imports |
| `app.paths` | Per-OS `config`/`data`/`cache`/`logs`/`temp`/`machine_config` directories + portable mode (`portable`/`.portable` next to `os.current_exe`) |
| `app.settings` | Typed `@schema` + `std.toml` settings store: defaults, schema version migrations, read-only admin policy overlay, atomic save, external-edit hot reload + change callbacks |
| `app.instance` | Single-instance per user: `fs.File.try_lock_exclusive` + local IPC (`AF_UNIX` socket on Unix, named pipe on Windows via `vx_app_sys.h`) forwarding CLI args / URLs from secondary launches |
| `app.log` | `RotatingFileSink : std.log.Sink` with size/count rotation and a 64-line in-memory tail ring for crash reports |
| `app.recovery` | Crash-safe saves (`write_file_atomic` + optional `.bak`) and per-document autosave journals under `<data>/recovery/` |
| `app.crash` | Signal handler (`SIGSEGV`/`SIGABRT`/`SIGFPE`/`SIGILL`/`SIGBUS` + `backtrace` where available) / Win32 `SetUnhandledExceptionFilter` writing into `<logs>/crashes/`, plus opt-in HTTP upload |
| `app.recent` | Persisted MRU recent documents list (`<data>/recent.json`) |
| `app.shell` | `open_url`, `reveal_in_file_manager`, `.desktop` / `Info.plist` / `.reg` generators, per-user desktop entry & autostart registration, per-user install/uninstall over `update.apply.launcher` |
| `app.lifecycle` | `start` / `shutdown` / `run<V: ui.View>` initializing paths (and `ui.store.set_data_dir`), logs, single instance, crash handler, launcher health confirm, license check, and update check in order |
| `app.ui` | Ready-made `uic` banners, dialogs, and panels: `update_banner`, `critical_update_dialog`, `license_banner`, `license_activation_dialog`, `license_details_panel`, `crash_report_prompt`, `recovery_panel`, schema-driven `settings_panel<T>` |

## Tools

- `pkgs/app/tools/vxbundle`: bundles an executable into a macOS `.app` (`Info.plist`), Linux AppDir
  (`.desktop` + `AppRun`), or Windows launcher staging directory (`register.reg`). Code signing and
  notarization use the platform tools (`codesign`, `xcrun notarytool`, `signtool`).

## Tests

`pkgs/app/tests/app_test.vx`, run by `app_package_tests_pass` in `src/tests.rs`.

## Desktop guidance in vmm

`src/ai_setup.rs` embeds the desktop skill alongside `writing-vex`. Keep the canonical files in
`.agents/skills/building-vex-desktop-apps/` and the repository's Claude symlink pointing there.
List new references in `SKILL_FILES` so standalone binaries install the same relative links in both
layouts. Rebuild vmm and run `cargo test ai_setup` after edits. Keep optional styling decisions in
`visual-defaults.md` so the stack guidance also works with a user-specified design.
