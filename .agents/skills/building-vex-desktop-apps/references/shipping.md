# Persistence, integration and shipping

Use the sections relevant to the task. Confirm installed APIs with `vex docs show app.lifecycle`, `vex docs show app.settings`, `vex docs show update.client` and `vex docs show signed`.

## State ownership

| Data | Owner and lifetime |
| --- | --- |
| Current selection, in-progress edits, undo | View or document model. Keep undo independent of frame rebuilds. |
| Ephemeral UI state | `ui.store.session()` for session values. Use `ui.store.local()` for durable UI conveniences such as pane widths. Copy frame-scoped reads before retaining. |
| User preferences | `app.settings.Store<T>` and layered TOML in the runtime config directory. Keep a versioned schema and one source of truth for each option. |
| User documents | Explicit document paths, atomic saves, separate recovery journals and `app.recent`. Keep reconstructible caches in the cache directory. |
| Logs and reports | `app.log` and `app.crash` in runtime log paths. Minimize private information and obtain consent before uploading reports. |

Use `app.paths` for OS and portable paths. Keep a stable app ID across upgrades. Test with temporary roots via `resolve_portable` and `ensure_all`. Use the platform credential store for secrets when available. Exclude credentials from preferences, logs, recent items and diagnostic exports.

For a portable single executable, a `portable` or `.portable` marker beside the running binary makes `app.paths.resolve` anchor storage there. In 0.2.16 the directory tree is `<root>/data/{config,data,cache,logs,temp,policy}`. Use the returned fields instead of rebuilding these paths. A launcher may run different executables from version directories. Keep journals, settings and updater state outside trees that rollback or pruning can remove. Use standard per-user paths or choose a stable shared portable root with `resolve_portable` and explicitly wire the services to those paths. Test an upgrade followed by rollback with an unsaved journal.

Load defaults, user file and optional policy via `app.settings.load<T>`. Apply migrations deliberately and preserve policy restrictions. Handle malformed files without overwriting the user's only copy. Test save and fresh reload with non-default strings, paths containing spaces, quotes and backslashes, booleans and numeric values. In particular, verify string serialization on Vex 0.2.16. Inspect the emitted TOML if a round trip loses fields. Where supported, reconcile `reload_if_changed` with unsaved drafts. Avoid reloading over focused edits.

For documents, validate an open into temporary state before replacing the current model. Record a recent item only after a successful operation. Track dirty revisions, autosave changed documents with stable IDs via `app.recovery.autosave`, and write explicit saves with `save_safe`. Clear the matching journal only after a successful save of that revision or intentional discard. On launch inspect `list_recoverable`, offer restore or discard with `app.ui.recovery_panel`, and avoid silently replacing the original. Handle a failed write, interrupted save and close with edits. Use `app.shell` for supported open/reveal, file association and startup integration when requested.

## Signed releases and update UX

Before implementing, establish the distribution model, supported operating systems and architectures, product ID, channel, release version source, public keyring and feed location. Development builds should remain usable with no feed. Keep self-replacement disabled when trust material or install ownership is unknown. Use existing release infrastructure when provided.

1. **Produce artifacts.** Build each supported target and package the actual executable and resources. Use the same version in the manifest, About UI and release metadata. In a Vex checkout see `pkgs/app/tools/vxbundle` for AppDir, macOS bundle and Windows staging, and `pkgs/update/tools/vxrelease` for release tooling. Check their help for the installed revision. Platform signing, notarization and installer generation are separate steps. Calculate published digests from the final distributed bytes.
2. **Establish trust.** Embed the release public keyring with `@embed`, parse it with `signed.parse_keyring`, and keep the backing text alive. Keep private signing material outside the application and source tree. Plan overlapping trust during rotation. Sign the manifest envelope, including product, channel, version, expiry and target assets with sizes and SHA-256 digests. Serve it over HTTPS. Publish assets before advertising a release. A version string or release URL alone cannot establish trust.
3. **Check on a worker.** Create an `update.client.Client` with product, installed version, feed, keys, policy and writable data directory. Calls block. The convenience lifecycle can check synchronously during startup, so avoid configuring a duplicate startup check when using a worker. Use `is_due` for periodic checks, support manual checks when allowed and respect policy, metered or offline workflows and package ownership. Keep worker-owned configuration and returned release data alive through staging.
4. **Offer and stage.** Match `Check.UpToDate` and `Check.Available`. Surface manual check failures in the initiating view. Use `app.ui.update_banner` or `critical_update_dialog` where appropriate. Bind buttons to the specific offered release. Show progress and allow deferral. Prevent duplicate installs. `client.stage` verifies the archive before unpacking it. Use the package checks for target, signature, product, channel, expiration, version history, revocation and rollout. On failure retain the working install and offer retry. Never bypass failed verification.
5. **Apply according to ownership.** For a managed installation use the system package workflow or direct the user to it. For a self-contained executable consult `update.apply.inplace.check_target` and `apply`. For a multi-file application prefer `update.apply.launcher` and `vxlauncher` with versioned installs, activation and rollback. Installer-based distributions may need a platform helper after exit. `update.apply.handoff` is for services transferring a listening socket. It is rarely a desktop restart mechanism.
6. **Restart cleanly.** Ask before interrupting work, resolve dirty documents, stop workers, release the instance guard and ensure the new process starts after shutdown. In launcher mode account for `app.lifecycle.start` calling `report_started` during startup. If health requires a successful first frame, design the confirmation boundary explicitly. Test failure before confirmation and recovery to the previous version.

If licensing is requested, inspect `license.client`, `license.check`, `app.ui.license_banner` and the activation and details panels. Define offline, expiry and grace behavior. Keep license trust and update trust separate.

## Release tests

Use disposable install roots and test keys. Check a valid release, forged signature, modified archive, wrong architecture or channel, expired feed, downgrade, interruption, cancellation, read-only install and restart with unsaved edits. Test launcher rollback when applicable. Distinguish offline verification from a loopback download, a real installer test and a live rollout. State any missing platform, key, feed or environment coverage. Shipping guidance alone is no authorization to publish a release or replace a user's installation.
