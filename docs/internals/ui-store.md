# ui.store internals (pkgs/ui/src/store.vx)

`ui.store` gives apps `localStorage` / `sessionStorage` semantics on every backend. One module, two
implementations picked at compile time (`@if(target.arch == "wasm32")`) behind the same function names.

## Native
- `Store` owns a `std.kv` `Db` with a single `ui_store` table (`string -> string`). `Scope.Local` opens
  `<data dir>/<app id>/ui-local.kv` with `Durability.Eventual` (no fsync per `set`: a crash can lose the last
  writes but never corrupts, and sliders can write every frame); `Scope.Session` uses `kv.open_memory`.
- `data_dir`: `%APPDATA%`, else `$XDG_DATA_HOME`, else `~/Library/Application Support` (macOS) /
  `~/.local/share`, then `/<app id>`.
- `std.kv` is single process (`KvError.Locked`), so a second copy of the app, or a directory that cannot be created,
  falls back to an in-memory store with `persistent == false` instead of failing. `get` copies the value out of the
  read transaction (views die with it) into the frame arena of the `Cx` you pass.

## Web (wasm)
- `vx_web_wasm.h` declares six imports in the `vx` wasm namespace (`storage_get/set/remove/count/key/clear`,
  `import_module("vx")`). The loader page in `backend/web.vx` implements them over `localStorage` (area 0) and
  `sessionStorage` (area 1) and falls back to in-memory maps when the browser blocks storage.
- Keys are stored as `vx:<app id>:<key>` so several apps on one origin never collide; `count` / `key` / `clear` filter
  by that prefix. `*_get` and `*_key` return the full byte length (a value longer than the buffer is fetched again
  with a bigger one) or -1 when absent.

## Where the app id and mode come from
- `ui.run` calls `store.set_app_id(cfg.storage_id or cfg.title)`; ids are sanitised to `[A-Za-z0-9_-]`.
- `Renderer.WebStatic` calls `store.set_ephemeral(true)` before rendering the page on the build machine, so saved
  data of the developer never lands in the exported HTML (the wasm reads the visitor's real storage on start).
- `Renderer.WebSsr` runs the app on the server, so both scopes use the server's file and memory, not the browser's.
