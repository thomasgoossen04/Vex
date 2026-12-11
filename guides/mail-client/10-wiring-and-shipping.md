# Part 10: Wiring Everything Together & Shipping

Look at how Postbox grew from one `src/main.vx` in Part 1 to a clean, modular application —
without a single speculative abstraction:

```text
postbox/
├── vmm.toml
└── src/
    ├── main.vx               ← thin boot sequence (app.lifecycle + ui.run)
    ├── model.vx              ← pure data structs & helpers (zero UI/net imports)
    ├── mail_io.vx            ← RFC 5322 & MIME parse/render (arena-scoped)
    ├── sync/
    │   ├── client.vx         ← IMAP + JMAP fetch & IDLE push
    │   └── outbox.vx         ← SMTP submission & retry rules
    ├── store/
    │   └── storage.vx        ← app.paths, app.settings, std.kv offline cache
    ├── platform/
    │   ├── reliability.vx    ← app.recovery drafts, rotating logs, crash reports
    │   ├── desktop.vx        ← app.instance IPC, app.recent, app.shell
    │   └── distribution.vx   ← shared signed.Keyring, license & update policy
    └── ui/
        └── shell.vx          ← three-pane PostboxView + app.ui banners
```

```mermaid
flowchart TD
    MAIN["src/main.vx (thin entry point)"]
    UI["src/ui/shell.vx"]
    SYNC["src/sync/{client,outbox}.vx"]
    STORE["src/store/storage.vx"]
    PLAT["src/platform/{reliability,desktop,distribution}.vx"]
    MIME["src/mail_io.vx"]
    MODEL["src/model.vx (pure data)"]

    MAIN --> UI
    MAIN --> SYNC
    MAIN --> STORE
    MAIN --> PLAT
    UI --> MODEL
    SYNC --> MIME
    SYNC --> MODEL
    STORE --> MODEL
    MIME --> MODEL
```

Every arrow points **downward**. There are no circular imports, every non-UI module can be tested
headlessly, and `main.vx` only coordinates startup and shutdown.

---

## 1. Booting in the right order with `app.lifecycle`

Startup order matters in a desktop app: logs must open before anything fails, single-instance must
exit secondary copies before opening `mailbox.kv`, crash handlers must install before user code
runs, and `vxlauncher.report_started()` must confirm a healthy boot.

`app.lifecycle.start` runs all of those steps in order — and `defer lifecycle.shutdown(runtime)`
tears them down in reverse order:

1. `app.paths.resolve` + `ensure_all` + `ui.store.set_data_dir(dirs.data)`
2. `app.log.open` (`RotatingFileSink`)
3. `app.instance.acquire` (secondary launches forward `mailto:`/`.eml` args and exit `0`)
4. `app.crash.install` + `pending_reports`
5. `update.apply.launcher.report_started`
6. `license.client.check` (offline)
7. `update.client.check`
8. Launch `ui.run(&mut view, cfg)` (Desktop or `--web` / `--export-wasm`)

---

## 2. The finished `src/main.vx`

Notice how `main.vx` stays concise and readable even with every production feature wired in —
including the `app.ui.*` update, license, and draft-recovery banners right above the mail workspace:

```vex no_run
module postbox;

import std.core.*;
import std.log;
import std.mem.arena_allocator.ArenaAllocator;
import std.mem.heap_allocator.HeapAllocator;
import std.os;
import std.path;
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
import uic.icons.LucideIcon;
import uic.text_area;
import uic.text_area.TextArea;
import uic.tokens.Size;
import uic.tokens.Variant;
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
    TextField search_input;
    TextArea composer;
    TextField key_field;
}

pub mut Element* render(mut PostboxApp* self, mut Cx* cx) {
    mut Element* sidebar = ui.column().width(200.0).padding(12.0).gap(6.0).children([
        ui.row().gap(8.0).children([uic.icon(LucideIcon.Mail, 18.0), uic.heading("Postbox", 4)]),
        uic.btn("Compose", Variant.Primary, Size.Sm).full_width().on_click_action(Action { kind: 10 }),
        uic.btn("Inbox", Variant.Secondary, Size.Sm).full_width().on_click_action(Action { kind: 11 }),
        uic.btn("Sent", Variant.Ghost, Size.Sm).full_width().on_click_action(Action { kind: 12 }),
    ]);
    mut Element* workspace = ui.column().grow(1.0).padding(16.0).gap(12.0).children([
        ui.text_input(&mut self.search_input).full_width(),
        app_ui.update_banner(cx, &self.upd, Action { kind: 1 }, Action { kind: 2 }, Action { kind: 3 }),
        app_ui.license_banner(cx, &self.rt.license_status, Action { kind: 4 }),
        app_ui.recovery_panel(cx, self.recoverable, Action { kind: 5 }, Action { kind: 6 }),
        uic.text_area(&mut self.composer, 280.0),
    ]);
    return ui.row().full_size().children([sidebar, workspace]);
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
                search_input: TextField.create(&mut heap, "search"),
                composer: text_area.TextArea.create(&mut heap, "compose"),
                key_field: TextField.create(&mut heap, "lic-key"),
            };
            defer view.search_input.destroy();
            defer view.composer.destroy();
            defer view.key_field.destroy();

            mut ui.AppConfig ucfg = ui.AppConfig.default("Postbox");
            ucfg.storage_id = "postbox";
            ucfg.theme = some(uic.geist_dark());
            for (arg in os.args()) {
                if (arg == "--web") {
                    ucfg.renderer = ui.Renderer.WebSsr;
                    ucfg.web_port = 8080;
                } else if (arg == "--export-wasm") {
                    ucfg.renderer = ui.Renderer.WebStatic;
                    ucfg.web_out_path = "dist/web";
                }
            }
            _ = ui.run(&mut view, ucfg);
            return 0;
        }
    }
}
```

---

## 3. Packaging & shipping

Build release binaries (`vmm build --release`, or cross-compile with `--target windows` /
`--target macos`), then package with `pkgs/app/tools/vxbundle`:

```sh
# macOS .app bundle (Info.plist with .eml & mailto:)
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

### Code signing & web deployment

- **macOS**: `codesign --deep --force --options runtime --sign "Developer ID Application: ..." dist/Postbox.app`, then `xcrun notarytool submit` and `xcrun stapler staple`.
- **Windows**: `signtool sign /fd SHA256 /tr http://timestamp.digicert.com /td SHA256 dist/postbox-win/postbox.exe`.
- **Linux**: `appimagetool dist/Postbox.AppDir dist/Postbox-x86_64.AppImage`.
- **Webmail**: run `postbox --web` behind HTTPS for universal IMAP/SMTP webmail (`WebSsr`), or
  `vmm build --target wasm --release` for a static JMAP bundle (`WebStatic`).

---

## 4. Pre-release checklist

- [ ] Embed your production `signed.Keyring` (never ship a private key in the client).
- [ ] Confirm IMAP/SMTP/JMAP default to `Security.Tls` with OS root verification.
- [ ] Test offline launch (`std.kv`), draft recovery (`app.recovery`), and expired-license read-only mode.
- [ ] Test `mailto:` and `.eml` forwarding while Postbox is already running (`app.instance`).
- [ ] Verify `vxlauncher` rolls back after 3 crashes before `report_started()`.
- [ ] Explore `examples/office_app` and `examples/license_server` in this repository for full
  reference implementations.
