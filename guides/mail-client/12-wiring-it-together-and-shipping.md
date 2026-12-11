# Wiring the Full App & Shipping to Linux, macOS, Windows & the Web

You now understand every building block of a commercial desktop and web mail client. In this final
lesson, we wire all of them together in the exact right boot order with **`app.lifecycle`**, package
native installers with **`vxbundle`**, and deploy the web edition.

---

## 1. Why initialization order matters (`app.lifecycle`)

A desktop application has subtle startup dependencies. Getting the order wrong causes silent bugs
(such as logs disappearing before directories exist, or a second launch overwriting the first
instance's `std.kv` database). `app.lifecycle.start` enforces the exact safe sequence:

```mermaid
flowchart TD
    S1["1. app.paths.resolve + ensure_all<br/>Wire ui.store.set_data_dir(dirs.data)"]
    S2["2. app.log.open (RotatingFileSink)<br/>Logs ready before anything can fail"]
    S3["3. app.instance.acquire<br/>If Secondary: forward mailto:/.eml args & exit 0"]
    S4["4. app.crash.install + pending_reports<br/>Catch crashes from here onward"]
    S5["5. update.apply.launcher.report_started<br/>Confirm healthy boot to vxlauncher"]
    S6["6. license.client.check (offline)<br/>Compute entitlements & read-only status"]
    S7["7. update.client.check<br/>Discover available / critical updates"]
    S8["8. Launch ui.run(&mut PostboxView, cfg)<br/>Desktop GPU/Software OR WebSsr / WebStatic"]
    S9["9. app.lifecycle.shutdown (reverse order)<br/>Close IPC guard, flush & close logs"]

    S1 --> S2 --> S3 --> S4 --> S5 --> S6 --> S7 --> S8 --> S9
```

---

## 2. Putting Postbox together

Here is the complete top-level entry point combining `app.lifecycle`, `app.settings`,
`app.recovery`, `app.recent`, `app.ui.*` screens, and `PostboxView`. Notice how concise `main()`
becomes when every layer has a clear job:

```vex no_run
module postbox_main;

import std.core.*;
import std.fs;
import std.io;
import std.log;
import std.mem.Allocator;
import std.mem.arena_allocator.ArenaAllocator;
import std.mem.heap_allocator.HeapAllocator;
import std.os;
import std.path;
import std.string as str;
import std.string.builder;
import signed;
import license.client as lic_client;
import update.client as upd_client;
import update.policy as upd_policy;
import ui;
import ui.controls.TextField;
import ui.cx.Cx;
import ui.element.Element;
import ui.event.Action;
import uic;
import uic.text_area;
import uic.text_area.TextArea;
import app.lifecycle;
import app.recovery;
import app.settings;
import app.ui as app_ui;

signed.Key[1] POSTBOX_KEYS = [signed.Key {
    id: "2026",
    public_key: "11qYAYKxCrfVS/7TyWQHOg7hcvPapiMlrwIaaPcHURo=",
}];

struct PostboxSettings {
    string theme;
    int sync_interval_secs;
    bool block_remote_images;
}

struct PostboxApp : ui.View {
    mut lifecycle.Runtime* rt;
    mut settings.Store<PostboxSettings>* prefs;
    recovery.Entry[] recoverable;
    app_ui.UpdateBannerState upd;
    TextArea composer;
    TextField key_field;
}

pub mut Element* render(mut PostboxApp* self, mut Cx* cx) {
    return ui.column().full_size().padding(16.0).gap(12.0).children([
        uic.heading("Postbox Mail", 3),
        app_ui.update_banner(cx, &self.upd, Action { kind: 1 }, Action { kind: 2 }, Action { kind: 3 }),
        app_ui.license_banner(cx, &self.rt.license_status, Action { kind: 4 }),
        app_ui.recovery_panel(cx, self.recoverable, Action { kind: 5 }, Action { kind: 6 }),
        uic.text_area(&mut self.composer, 280.0),
    ]);
}

pub void on_action(mut PostboxApp* self, Action act, mut Cx* cx) {
    _ = self;
    _ = act;
    _ = cx;
}

int main() {
    mut HeapAllocator heap = HeapAllocator {};
    mut ArenaAllocator arena = ArenaAllocator { child: &mut heap };
    defer arena.destroy();

    lifecycle.Config cfg = lifecycle.Config {
        app_id: "postbox",
        name: "Postbox",
        version: "1.0.0",
        single_instance: true,
        log_level: log.Level.Info,
        license: lic_client.Config {
            product: "postbox",
            server_url: os.env("POSTBOX_LICENSE_URL") ?? "https://license.postbox.example",
            keys: signed.Keyring { keys: &POSTBOX_KEYS },
            app_salt: "com.example.postbox",
        },
        update: upd_client.Config {
            product: "postbox",
            version: "1.0.0",
            feed_url: os.env("POSTBOX_UPDATE_FEED") ?? "",
            keys: signed.Keyring { keys: &POSTBOX_KEYS },
            policy: upd_policy.Policy { mode: upd_policy.Mode.Notify },
        },
    };

    mut lifecycle.StartResult sr = lifecycle.start(&cfg, &mut arena).expect("postbox start");
    match (&mut sr) {
        lifecycle.StartResult.Secondary => return 0,
        lifecycle.StartResult.Ready { runtime } => {
            defer lifecycle.shutdown(runtime);

            mut builder.StringBuilder ub = builder.create(&mut arena);
            _ = path.join(&mut ub, runtime.dirs.config, "settings.toml");
            mut builder.StringBuilder pb = builder.create(&mut arena);
            _ = path.join(&mut pb, runtime.dirs.machine_config, "policy.toml");

            PostboxSettings def = PostboxSettings {
                theme: "geist_dark",
                sync_interval_secs: 60,
                block_remote_images: true,
            };
            mut settings.Store<PostboxSettings> prefs = settings.load<PostboxSettings>(
                ub.finish(), pb.finish(), def, 1, null, &mut arena
            ).unwrap();

            recovery.Entry[] rec = recovery.list_recoverable(runtime.dirs.data, &mut arena).unwrap();
            mut PostboxApp view = PostboxApp {
                rt: runtime,
                prefs: &mut prefs,
                recoverable: rec,
                composer: text_area.TextArea.create(&mut heap, "compose"),
                key_field: TextField.create(&mut heap, "lic-key"),
            };
            defer view.composer.destroy();
            defer view.key_field.destroy();

            mut ui.AppConfig ucfg = ui.AppConfig.default("Postbox");
            ucfg.theme = some(uic.geist_dark());
            _ = ui.run(&mut view, ucfg);
            return 0;
        }
    }
}
```

---

## 3. Bundling & code signing for every platform (`vxbundle`)

Build release binaries (`vmm build --release` or cross-compile with `--target windows` /
`--target macos`), then package them with `pkgs/app/tools/vxbundle`:

```sh
# macOS .app bundle (Contents/MacOS, Resources, Info.plist with .eml & mailto:)
vxbundle macos --exe target/aarch64-macos/release/postbox --name "Postbox" \
  --id com.example.postbox --version 1.0.0 --scheme mailto --ext .eml --mime message/rfc822 \
  --out dist/Postbox.app

# Linux AppDir (.desktop + AppRun, ready for appimagetool or .tar.gz)
vxbundle linux --exe target/release/postbox --name "Postbox" \
  --id postbox --version 1.0.0 --scheme mailto --ext .eml --mime message/rfc822 \
  --out dist/Postbox.AppDir

# Windows per-user staging folder + HKCU registry script
vxbundle windows --exe target/x86_64-windows-gnu/release/postbox.exe --name "Postbox" \
  --id postbox --version 1.0.0 --scheme mailto --ext .eml --mime message/rfc822 \
  --out dist/postbox-win
```

### Platform signing & notarization

OS Gatekeeper and SmartScreen require code signing with your developer certificate:
- **macOS**:
  ```sh
  codesign --deep --force --options runtime --sign "Developer ID Application: Your Co" dist/Postbox.app
  ditto -c -k --keepParent dist/Postbox.app dist/Postbox.zip
  xcrun notarytool submit dist/Postbox.zip --apple-id you@example.com --team-id TEAMID --wait
  xcrun stapler staple dist/Postbox.app
  ```
- **Windows**:
  ```sh
  signtool sign /fd SHA256 /tr http://timestamp.digicert.com /td SHA256 dist/postbox-win/postbox.exe
  ```
- **Linux**:
  ```sh
  appimagetool dist/Postbox.AppDir dist/Postbox-x86_64.AppImage
  ```

---

## 4. Deploying the webmail edition

- **Server-rendered IMAP/SMTP webmail (`Renderer.WebSsr`)**: run `postbox --web` behind a TLS
  reverse proxy (or `vexd`), and every user with a browser gets the exact same three-pane Postbox
  interface over HTTPS with zero browser-plugin or raw-socket restrictions.
- **Static WASM JMAP webmail (`Renderer.WebStatic`)**: run `vmm build --target wasm --release` and
  host the generated `index.html` + `postbox.wasm` on any static CDN.

---

## 5. Pre-release shipping checklist

- [ ] Embed your production `signed.Keyring` (never ship a secret key in the client binary).
- [ ] Verify IMAP/SMTP/JMAP default to `Security.Tls` with OS root certificates (`insecure_skip_verify = false`).
- [ ] Test offline launch, draft crash recovery (`app.recovery`), and expired-license read-only mode.
- [ ] Test `mailto:` and `.eml` forwarding while Postbox is already running (`app.instance`).
- [ ] Verify `vxlauncher` rolls back cleanly if a broken release crashes 3 times before `report_started`.
- [ ] Run `examples/office_app` and `examples/license_server` in this repository as living reference
  implementations of every piece in this guide!
