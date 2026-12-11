# Update package (`pkgs/update`, opt-in `vex_packages = ["update"]`)

Self-updating from a signed static feed. It depends on `signed` and `std` only (no UI).

## Modules

`lib.vx` holds the shared `Error`. `version` (semver), `manifest` (the signed document), `verify` (all
acceptance checks, no IO besides hashing a file), `policy` (config / environment / detection / rollout),
`state` (persistence), `client` (HTTP, downloads, unpacking), `files` (tree copy / move / delete),
`apply/{inplace,launcher,handoff}` (installing a staged release). Only `client` touches the network.

Programs: `tools/vxlauncher` (the launcher), `tools/vxrelease` (keys, archives, manifests; the only code that
reads a secret key file).

## Feed

One URL per channel returns a `signed.Envelope` whose payload is the manifest (format in the `update.manifest`
doc comment). `{channel}` in the URL is replaced. The channel is also a signed field, so serving the beta
manifest at the stable URL is refused. Unknown manifest members are ignored, so fields can be added.

## What `check` does, in order

1. `Off` mode: `Disabled`.
2. Records `last_check` (before fetching, so an unreachable server is not retried on every start).
3. Fetches at most `MAX_MANIFEST_BYTES` (1 MiB).
4. `verify.feed`: signature, shape (including `kind == "vex.update"`), product, channel, `not_after`, not
   older than the installed version, not older than the highest version seen on this channel.
5. Records the offered version as seen, even if it is not offered to the user.
6. `UpToDate` when: not newer; pinned to another version; listed in `revoked` or in the local blocklist; or
   outside the rollout. `critical` (installed < `min_supported`, or installed is revoked) skips only the rollout.
7. Picks the asset for the target, else `NoAsset`.

Switching to a slower channel (beta to stable) while running a newer version reports `Downgrade` until that
channel catches up.

Rollout bucket: first 8 bytes of `sha256(install_id "\n" version)`, mod 100; offered when `bucket < rollout`.
The install id is a random UUID that never leaves the machine.

## Data directory

| Path | Contents |
|------|----------|
| `update-state.json` | `last_check`, `install_id`, `seen[{channel, version}]`, `staged_version`, `staged_dir`, `failed[]` (at most 32) |
| `state.lock` | held (blocking) around every read-modify-write of the state |
| `download.lock` | held (non-blocking, else `Busy`) around download and stage |
| `downloads/<version>-<sha16>.<format>[.part]` | finished / partial download; removed after staging |
| `staging/<version>/` | unpacked release; built as `<version>.partial` and renamed |

The state is written with `fs.write_file_atomic`. A damaged state file reads as empty: that drops the
rollback high-water mark, but anyone able to damage the file can delete it.

## Download and stage

The partial file's name includes the hash, so a rebuilt release is never resumed onto old bytes. A complete
file that fails verification is deleted; if it had been resumed, it is fetched whole once more. A short file
is kept for the next resume. Staging reads the archive into memory and verifies those same bytes before
unpacking (no window for the file to change), so memory use is about the archive plus, for `tar.gz`, its
decompressed size. `std.archive` refuses unsafe paths and links.

## Applying

**In place** (`apply/inplace.vx`). The new file is copied to `<exe>.new` and renamed over `<exe>`. Windows
cannot replace a running executable but can rename it, so there `<exe>` goes to `<exe>.old` first, which a
later `clean_up` deletes. Refused for package-manager paths (`Managed`) and when a probe file cannot be created
next to the program (`NotWritable`).

**Launcher** (`apply/launcher.vx`). `<root>/install.json` (`product`, `exe`, `data_dir`, `keep`,
`max_attempts`, `current`, `previous[]`, `pending`, `attempts`), written atomically under `install.lock`;
versions in `<root>/app-<version>/`. `activate` moves a staged tree in and marks it `pending`. The launcher
(`run`) increments `attempts` *before* each start of a pending version, so a hang or power loss counts; it
starts the program as a child with `VEX_LAUNCHER_ROOT` / `VEX_LAUNCHER_VERSION` and waits. `confirm` (called by
the program) clears `pending` and prunes old versions. A clean exit takes the attempt back. After
`max_attempts` failures `rollback` restores `previous[0]`, blocks the bad version in the updater's state and
starts the old one at once. A version replaced while still pending is never used as a fallback.

**Handoff** (`apply/handoff.vx`, `vx_handoff.h`). The new binary runs from `<exe>.new`. Unix: the listening
descriptor is inherited and its number passed in `VEX_HANDOFF_SOCKET`; `inherited` then closes every other
descriptor above 2, since they include the old process's open connections. Windows: the parent sends a
`WSAPROTOCOL_INFO` (from `WSADuplicateSocket` for the child's pid) over the child's stdin. Readiness is a file
the child creates (`VEX_HANDOFF_READY`); if it exits or the timeout passes it is killed, the version is marked
failed and nothing on disk changes. `VEX_HANDOFF_EXE` carries the installed path, because on some systems the
child's own executable path keeps the `.new` name.

## Policy precedence

program defaults < config file `[update]` < CI or package-manager detection (forces `Off`) < `<APP>_UPDATE`.
A config file cannot turn updates back on in CI; the environment variable can. Package managers are detected
from the executable path alone (`policy.package_manager`).

## Tests

`tests/client_test.vx` runs a loopback HTTP server and signs manifests with a fixed-seed key;
`tests/policy_test.vx` covers policy and state; `tests/apply_test.vx` covers in-place replacement and the
launcher, using shell scripts as the installed program (those cases are skipped on Windows). Run by
`update_package_tests_pass` in `src/tests.rs`.

Tests that need real processes are in `src/tests.rs`:
`self_updating_cli_replaces_itself_from_a_signed_feed` (the example, with `vxrelease`),
`handoff_replaces_a_running_server` (`fixtures/handoff_server`, Linux) and `vexd_deploys_from_an_update_feed`
(`fixtures/vexd_release`, Linux).
