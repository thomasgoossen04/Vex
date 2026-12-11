# License package (`pkgs/license`, opt-in `vex_packages = ["license"]`)

Offline-checkable software licensing built on `pkgs/signed` and `std` (no UI dependency).

## Model

The vendor's license server signs short-lived **leases** (`kind: "vex.lease"`) bound to a product and a
machine's salted fingerprint. The application checks them offline against public keys compiled into the
binary; "works N days offline" falls directly out of the lease duration (`valid_until`) plus the configured
grace period (`grace_days`, default 7).

Air-gapped machines use `export_request` (unsigned JSON containing product, license key, fingerprint, and
device label) and `import_lease` (accepts either a signed `Lease` or a standalone signed `License` document
with `kind: "vex.license"`, such as a perpetual or site license issued by `vxlicense`).

## Modules

| Module | Responsibility |
|--------|----------------|
| `license` | `Error`, `error_name`, `describe`, public re-imports |
| `license.token` | `Kind`, `License`, `Lease`, `to_json`, `verify_license`, `verify_lease`, `has_entitlement` |
| `license.fingerprint` | `from_raw`, `compute` (SHA-256 of `"vex.license.fp.v1\n" + salt + "\n" + os.machine_id`), `device_label` |
| `license.state` | `State`, `load`, `save`, `clear` (`<data_dir>/license-state.json`, atomic write, HMAC-SHA256 MAC keyed from fingerprint) |
| `license.check` | `LicenseStatus` (`Valid`, `RenewSoon`, `Grace { days_left }`, `Expired`, `Invalid { reason }`, `Unlicensed`), `Reason`, `CheckResult`, `evaluate`, `.is_usable()`, `.has(feature)` |
| `license.client` | `Config`, `Client`, `check`, `check_at`, `has`, `activate`, `renew`, `deactivate`, `start_trial`, `maybe_renew`, `export_request`, `import_lease`, `import_lease_bytes` |

## Integrity & clock rollback

- `license-state.json` carries a 64-char hex HMAC-SHA256 over version, `high_water_time`, `license_key`,
  `license_envelope`, and `lease_envelope`, using a key derived from `"vex.license.state.mac.v1\n" + fingerprint`.
  Casual edits or copying the file to another machine yield `Error.TamperedState` / `Reason.Tampered`.
- `high_water_time` advances on every `check_at` and is seeded from `lease.server_time` / `issued`. If
  `now + clock_tolerance_secs < high_water_time` (default tolerance 1 hour), `evaluate` returns
  `Invalid { reason: Reason.ClockRollback }`. A successful online `renew` resets `high_water_time` to the
  server's current clock.

## Scope

Client-side license checks deter casual copying and accidental seat over-allocation only; a user with control
of the local machine can patch the binary. Recommended degradation: never lock users out of their own
documents — degrade `Expired` / `Unlicensed` to read-only and export-only mode.

## Tools & examples

- `pkgs/license/tools/vxlicense`: CLI for `keygen`, `issue` (offline perpetual/site licenses), `inspect`, and `verify`.
- `examples/license_server`: `web` service with `activate`, `renew`, `deactivate`, `trial`, floating seat
  tracking, and an admin UI.

## Tests

`pkgs/license/tests/license_test.vx`, run by `license_package_tests_pass` in `src/tests.rs`.
