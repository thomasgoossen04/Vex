# Shipping a Desktop App in Vex

This guide walks through the native desktop application stack: `signed`, `update`, `license`, and `app`
(on top of `uic` and `ui`). Everything outside `app` has zero UI dependency, so CLI tools and servers can
use `signed`, `update`, and `license` directly.

## 1. Layering

```
std           http.client, archive (tar/zip), atomic fs, os.machine_id/hostname/user_name
pkgs/signed   Ed25519 signed JSON envelopes + keyrings
pkgs/update   signed update feeds, verification, download, apply (inplace / launcher / handoff)
pkgs/license  lease-based offline licensing, trials, perpetual offline files, entitlements
pkgs/app      paths, layered settings, single instance, rotating logs, recovery, crash reports,
              recent docs, shell integration, and ready-made uic screens
```

Add `vex_packages = ["app"]` to `vmm.toml` to pull in the entire desktop stack.

## 2. Startup lifecycle (`app.lifecycle`)

`app.lifecycle.start` initializes every desktop subsystem in dependency order and `app.lifecycle.shutdown`
tears them down in reverse:

1. **Paths (`app.paths`)**: resolves per-OS `config`, `data`, `cache`, `logs`, `temp`, and read-only
   `machine_config` directories (XDG on Linux, `~/Library/...` on macOS, `%APPDATA%`/`%LOCALAPPDATA%` on
   Windows). Drop an empty `portable` (or `.portable`) file beside your binary to switch to portable mode.
   `ui.store` is automatically wired onto `paths.data`.
2. **Rotating logs (`app.log`)**: opens `<logs>/<app_id>.log` with size/count rotation and a 64-line
   in-memory tail ring for crash reports.
3. **Single instance (`app.instance`)**: acquires an advisory lock on `<data>/instance.lock` and opens a
   local IPC socket (Unix domain socket on Unix, named pipe on Windows). A second launch forwards its
   arguments (files to open, `myapp://...` URLs) and exits cleanly.
4. **Crash handler (`app.crash`)**: installs OS signal / unhandled-exception handlers writing reports into
   `<logs>/crashes/`, and lists any pending reports from prior crashes for an opt-in upload prompt.
5. **Launcher confirmation (`update.apply.launcher`)**: confirms a healthy boot when launched via
   `vxlauncher` (preventing automatic rollback).
6. **License & update checks**: checks local license state offline and (when configured) checks the signed
   update feed.

## 3. Licensing (`pkgs/license` + `vxlicense` + `examples/license_server`)

1. Generate a vendor keypair and embed the public keyring in your app:
   ```sh
   vxlicense keygen --id 2026 --key vendor.key --keyring keys.json
   ```
2. For online subscriptions, trials, and floating/concurrent seats, deploy a service modeled on
   `examples/license_server` (`POST /activate`, `/renew`, `/deactivate`, `/trial`, `/admin`).
3. For air-gapped customers or perpetual/site licenses, issue signed offline files:
   ```sh
   vxlicense issue --key vendor.key --product office --customer "Acme" --edition pro \
     --kind Perpetual --seats 10 --entitlements export.pdf,macros --out acme.lic.json
   ```
4. **Degradation policy**: never lock users out of their own documents. When `license.check` reports
   `Expired` or `Unlicensed`, degrade to read-only and export-only mode.

## 4. Self-updating (`pkgs/update` + `vxrelease` + `vxlauncher`)

Desktop apps use side-by-side versioned installs managed by `pkgs/update/tools/vxlauncher`:
- Publish static archives and a signed manifest with `vxrelease pack` and `vxrelease sign`.
- In the app, check `update.client.check`, download/stage with `stage`, and apply with
  `update.apply.launcher.apply`.
- If a new version crashes 3 times before calling `launcher.report_started`, `vxlauncher` rolls back to
  the previous version automatically and blocklists the bad release.

## 5. Documents, recovery & settings (`app.recovery`, `app.settings`, `app.recent`)

- Save user files with `app.recovery.save_safe(path, bytes, keep_backup, alloc)` (atomic temp + fsync +
  rename, optional `.bak`).
- Write periodic autosave journals with `app.recovery.autosave(...)` and clear them on clean save. On
  startup, show `app.ui.recovery_panel` if `list_recoverable` is non-empty.
- Keep typed preferences in `app.settings.Store<T>` (`settings.toml` + optional read-only admin
  `policy.toml` + schema migration hook).

## 6. Bundling & code signing (`vxbundle`)

Build `pkgs/app/tools/vxbundle` to package your executable for each OS:

```sh
# macOS .app bundle (Info.plist + file associations + URL scheme)
vxbundle macos --exe target/release/office_app --name "Vex Office" \
  --id com.vex.office --version 1.0.0 --scheme vexoffice --ext .vdoc --out dist/VexOffice.app

# Linux AppDir (.desktop + AppRun, ready for appimagetool or .tar.gz)
vxbundle linux --exe target/release/office_app --name "Vex Office" \
  --id vex-office --version 1.0.0 --scheme vexoffice --ext .vdoc --out dist/VexOffice.AppDir

# Windows per-user launcher bundle + HKCU registry script
vxbundle windows --exe target/release/office_app.exe --name "Vex Office" \
  --id vex-office --version 1.0.0 --scheme vexoffice --ext .vdoc --out dist/win
```

Then sign with the native platform tools:
- **macOS**: `codesign --deep --force --options runtime --sign "Developer ID Application: ..." dist/VexOffice.app`
  followed by `xcrun notarytool submit VexOffice.zip --apple-id ... --team-id ... --wait` and
  `xcrun stapler staple dist/VexOffice.app`.
- **Windows**: `signtool sign /fd SHA256 /tr http://timestamp.digicert.com /td SHA256 dist/win/office_app.exe`.
- **Linux**: `appimagetool dist/VexOffice.AppDir dist/VexOffice-x86_64.AppImage`.

See `examples/office_app` for a complete working example.
