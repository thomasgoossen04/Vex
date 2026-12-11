# Part 9: Licensing, Entitlements & Safe Self-Updating

If you ship Postbox as a commercial desktop product, you need two things that share the exact same
cryptographic foundation: **offline-verifiable licensing** (`pkgs/license`) and **signed
self-updates with automatic crash rollback** (`pkgs/update`). Both verify Ed25519 `signed.Envelope`
documents against one `signed.Keyring` compiled into Postbox, so they belong together in
`src/platform/distribution.vx`.

---

## 1. Where the project grows

```text
postbox/
└── src/
    ├── main.vx
    ├── model.vx
    ├── mail_io.vx
    ├── sync/
    │   ├── client.vx
    │   └── outbox.vx
    ├── store/
    │   └── storage.vx
    ├── platform/
    │   ├── reliability.vx
    │   ├── desktop.vx
    │   └── distribution.vx ← NEW: shared Keyring, license checks, update policy
    └── ui/
        └── shell.vx
```

---

## 2. Offline licensing & ethical degradation (`pkgs/license`)

Instead of phoning home on every startup, your license server (see `examples/license_server`) signs
a time-bounded **Lease** bound to `product` and this machine's privacy-preserving salted
fingerprint (`license.fingerprint`). Locally, `license.state` protects the lease and a clock
high-water mark with an HMAC.

When evaluating `license.check.evaluate(...)`:
- **`Valid` / `RenewSoon`** — full functionality (renew silently in the background during `RenewSoon`).
- **`Grace`** — still usable, with a non-blocking `app.ui.license_banner`.
- **`Expired` / `Unlicensed`** — **never lock users out of their own email**: fall back to
  read-only and `.eml` export mode, and gate Pro features with `res.has("pgp.sign")`.
- **Air-gapped customers** — `lc.export_request` / `lc.import_lease` (already wired into
  `app.ui.license_activation_dialog`).

```vex no_run
module postbox.platform.licensing;

import std.crypto.ed25519;
import std.encoding.base64;
import std.mem.arena_allocator.ArenaAllocator;
import std.mem.heap_allocator.HeapAllocator;
import std.string as str;
import signed;
import license.check;
import license.check.CheckResult;
import license.fingerprint;
import license.state;
import license.token;

int main() {
    mut HeapAllocator heap = HeapAllocator {};
    mut ArenaAllocator arena = ArenaAllocator { child: &mut heap };
    defer arena.destroy();

    // Deterministic vendor keypair for testing (in production, run `vxlicense keygen`).
    mut u8[32] seed = [];
    for (i in 0..32) seed[i] = 0x42;
    ed25519.KeyPair kp = ed25519.from_seed(seed);
    string pub_b64 = base64.encode_alloc(&mut arena, &kp.public, base64.Variant.Standard).unwrap();
    signed.Key[1] keys = [signed.Key { id: "2026", public_key: pub_b64 }];
    signed.Keyring ring = signed.Keyring { keys: &keys };

    string fp = fingerprint.from_raw("com.example.postbox", "machine-id-xyz", &mut arena).unwrap();

    // Sign a 14-day Pro lease with feature entitlements.
    string[2] ents = ["pgp.sign", "rules.advanced"];
    token.Lease lease = token.Lease {
        kind: token.KIND_LEASE,
        license_id: "lic-postbox-1",
        product: "postbox",
        customer: "Acme Engineering",
        edition: "pro",
        license_kind: "Subscription",
        entitlements: &ents,
        seats: 5,
        machine_fingerprint: fp,
        issued: 1000000,
        renew_after: 1000000 + 3 * 86400,
        valid_until: 1000000 + 14 * 86400,
        server_time: 1000000,
    };
    string payload = lease.to_json(&mut arena).unwrap();
    signed.Envelope env = signed.sign(str.as_bytes(payload), kp.secret, "2026", &mut arena).unwrap();
    string env_json = signed.to_json(&env, &mut arena).unwrap();

    state.State st = state.State { lease_envelope: env_json, high_water_time: 1000000 };
    check.Policy pol = check.Policy { product: "postbox", fingerprint: fp, grace_days: 7 };

    // Day 1 -> Valid, Pro feature unlocked.
    CheckResult day1 = check.evaluate(&st, &ring, &pol, 1000000 + 86400, &mut arena);
    assert_eq(check.status_name(day1.status), "Valid");
    assert(day1.has("pgp.sign"));
    assert(!day1.has("enterprise.audit"));

    // Day 16 -> Grace period (still usable).
    CheckResult day16 = check.evaluate(&st, &ring, &pol, 1000000 + 16 * 86400, &mut arena);
    assert_eq(check.status_name(day16.status), "Grace");
    assert(day16.is_usable());

    // Day 25 -> Expired (degrade gracefully to read-only / export-only).
    CheckResult day25 = check.evaluate(&st, &ring, &pol, 1000000 + 25 * 86400, &mut arena);
    assert_eq(check.status_name(day25.status), "Expired");
    assert(!day25.is_usable());
    return 0;
}
```

---

## 3. Safe self-updating with zero server code (`pkgs/update`)

`pkgs/update` serves signed static manifests from any CDN, S3 bucket, or GitHub Release (no custom
update server needed), verifying Ed25519 signatures, SHA-256 archive hashes, manifest expiry, and
anti-downgrade state automatically.

On desktop, **`vxlauncher`** installs each version side-by-side (`app-1.0.0/`, `app-1.1.0/`)
without admin rights. When Postbox boots cleanly, `app.lifecycle.start` calls
`launcher.report_started()`. If a bad release crashes 3 times before reporting healthy, `vxlauncher`
automatically rolls back to the previous version and blocklists the broken one.

`update.policy.resolve` also respects package managers (Homebrew, `apt`), CI environments, user
config, and `POSTBOX_UPDATE` overrides:

```vex
module postbox.platform.distribution;

import std.mem.arena_allocator.ArenaAllocator;
import std.mem.heap_allocator.HeapAllocator;
import update.policy;
import update.version;

int main() {
    mut HeapAllocator heap = HeapAllocator {};
    mut ArenaAllocator arena = ArenaAllocator { child: &mut heap };
    defer arena.destroy();

    policy.Policy defaults = policy.Policy {
        mode: policy.Mode.Notify,
        channel: "stable",
        check_interval_hours: 24,
    };
    policy.Policy effective = policy.resolve(defaults, "postbox", "", &mut arena).unwrap();
    assert(effective.channel == "stable");

    assert(version.is_newer("1.1.0", "1.0.0"));
    assert(version.is_newer("1.1.0", "1.1.0-rc.1"));
    assert(!version.is_newer("1.0.0", "1.1.0"));
    return 0;
}
```

### Publishing a signed update feed with `vxrelease`

```sh
# One-time: generate keypair (embed keys.json in Postbox; keep vendor.key offline/CI-only)
vxrelease keygen --id 2026 --key vendor.key --keyring keys.json

# Pack each platform build and sign the feed
vxrelease pack dist/postbox-linux-x64   --out dist/postbox-1.1.0-linux-x64.tar.gz
vxrelease pack dist/postbox-windows-x64 --out dist/postbox-1.1.0-windows-x64.zip
vxrelease sign release.toml --key vendor.key --out dist/stable.json

# Ramp staged rollout (10% -> 100%) or revoke a bad release
vxrelease promote dist/stable.json --key vendor.key --rollout 100
vxrelease revoke  dist/stable.json 1.1.0 --key vendor.key
```

---

## Architecture note: one place for trust & keys

Keeping your embedded `signed.Keyring`, license policy, and updater policy in
`src/platform/distribution.vx` means key rotation happens in one file — and never leaks into your
UI or mail code.

We now have every single piece of Postbox built and tested. In our final part, we wire all of them
into `src/main.vx` with `app.lifecycle` and ship Postbox to Linux, macOS, Windows, and the Web
([Part 10: Wiring Everything Together & Shipping](guide:mail-client/wiring-and-shipping)).
