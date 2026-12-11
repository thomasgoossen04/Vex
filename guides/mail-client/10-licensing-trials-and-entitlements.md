# Monetization: Signed Leases, Trials, Offline Licenses & Ethical Degradation

If you are shipping Postbox as a commercial product, you want a licensing system that:
- **Works offline** (on airplanes, behind strict firewalls) without nagging users every launch.
- **Supports trials, subscriptions, perpetual licenses, and floating team seats**.
- **Respects users**: never deletes or locks users out of their own emails when a subscription
  expires.

Vex's `pkgs/signed` and `pkgs/license` implement this entire model cleanly with zero external
services required.

---

## 1. The cryptographic foundation (`pkgs/signed`)

Both licensing (`pkgs/license`) and self-updating (`pkgs/update`) share one trust primitive:
**a JSON document signed with Ed25519 by the vendor, verified offline against public keys compiled
into the application.**

A `signed.Envelope` looks like this:

```json
{
  "payload": "<base64 of exact JSON bytes>",
  "signatures": [
    { "key_id": "2026", "sig": "<base64 of 64-byte Ed25519 signature>" }
  ]
}
```

Why base64-encode the payload instead of signing a parsed JSON tree? Because JSON has no single
canonical whitespace/key-ordering format — signing the **exact payload bytes** completely eliminates
canonicalization bugs.

### Key rotation & domain separation

- **Key rotation**: ship your new public key in a `signed.Keyring` one release *before* you switch
  signing to it (and dual-sign during the overlap window). `signed.Key.not_after` lets old keys
  expire cleanly.
- **Domain separation**: every license document carries `"kind": "vex.license"` or `"kind": "vex.lease"`
  plus `"product": "postbox"`, so an update manifest signed with the same key can never be replayed
  as a license.

---

## 2. How lease-based licensing works (`pkgs/license`)

Instead of calling home on every startup, the license server (`examples/license_server`) signs a
short-lived **Lease** (for example, `valid_until = now + 14 days`, `renew_after = now + 3 days`)
bound to `product` and this machine's **salted fingerprint**:

```mermaid
stateDiagram-v2
    [*] --> Unlicensed
    Unlicensed --> Valid: activate(key) / start_trial() / import_lease()
    Valid --> RenewSoon: now >= renew_after
    RenewSoon --> Valid: background maybe_renew() succeeds
    RenewSoon --> Grace: offline past valid_until
    Grace --> Valid: online renew() succeeds
    Grace --> Expired: past grace_days (default 7)
    Valid --> Invalid: clock moved backwards past tolerance
    Invalid --> Valid: online renew() resets high-water clock
```

Notice three thoughtful security details built into `pkgs/license`:
1. **Privacy-preserving machine fingerprints (`license.fingerprint`)**: reads `std.os.machine_id()`
   and hashes `"vex.license.fp.v1\n" + app_salt + "\n" + raw_id` with SHA-256. The raw OS machine ID
   never leaves the user's computer, and two different vendors cannot correlate the same machine.
2. **Tamper-evident local state (`license.state`)**: `<paths.data>/license-state.json` stores the
   signed lease and a `high_water_time` clock watermark, protected by an HMAC-SHA256 tag derived
   from the machine's fingerprint. Casual edits or copying the file to another PC yield
   `Reason.Tampered`.
3. **Clock-rollback detection**: if the system clock jumps backwards more than 1 hour behind
   `high_water_time`, `license.check` reports `Invalid { reason: Reason.ClockRollback }` and asks
   for an online renewal (which resets `high_water_time` to `lease.server_time`).

---

## 3. Ethical degradation & entitlements

When `res.status` is `Expired` or `Unlicensed`, **never lock users out of their own email**. Follow
the same degradation policy as desktop office suites:
- **`Valid` / `RenewSoon`**: full functionality; call `lc.maybe_renew(alloc)` silently in the
  background during `RenewSoon`.
- **`Grace { days_left }`**: full functionality + non-blocking `app.ui.license_banner` warning.
- **`Expired` / `Unlicensed`**: read-only and export-only mode (users can always read, search, and
  export their `.eml` mail), plus gate Pro features with `res.has("pgp.sign")` or
  `res.has("rules.advanced")`.

### Honest scope

Client-side license checks deter casual copying and accidental team seat over-allocation only. A
determined attacker with control of their own machine can patch any local binary — never rely on
client-side licensing to protect server secrets.

---

## 4. Evaluating leases, entitlements & air-gapped activation in Vex

```vex no_run
module postbox_license;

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

    // Generate a deterministic vendor keypair for this test (in production, use `vxlicense keygen`).
    mut u8[32] seed = [];
    for (i in 0..32) seed[i] = 0x42;
    ed25519.KeyPair kp = ed25519.from_seed(seed);
    string pub_b64 = base64.encode_alloc(&mut arena, &kp.public, base64.Variant.Standard).unwrap();
    signed.Key[1] keys = [signed.Key { id: "2026", public_key: pub_b64 }];
    signed.Keyring ring = signed.Keyring { keys: &keys };

    // Salted fingerprint for this machine.
    string fp = fingerprint.from_raw("com.example.postbox", "machine-id-xyz", &mut arena).unwrap();

    // Vendor server signs a 14-day Pro lease with specific feature entitlements.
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

    // Day 1 -> Valid, Pro features unlocked.
    CheckResult day1 = check.evaluate(&st, &ring, &pol, 1000000 + 86400, &mut arena);
    assert_eq(check.status_name(day1.status), "Valid");
    assert(day1.has("pgp.sign"));
    assert(!day1.has("enterprise.audit"));

    // Day 16 (2 days past valid_until) -> Grace period (5 days left), still usable.
    CheckResult day16 = check.evaluate(&st, &ring, &pol, 1000000 + 16 * 86400, &mut arena);
    assert_eq(check.status_name(day16.status), "Grace");
    assert(day16.is_usable());

    // Day 25 -> Expired, degrade gracefully to read-only / export-only.
    CheckResult day25 = check.evaluate(&st, &ring, &pol, 1000000 + 25 * 86400, &mut arena);
    assert_eq(check.status_name(day25.status), "Expired");
    assert(!day25.is_usable());
    return 0;
}
```

For air-gapped enterprise customers, Postbox calls `lc.export_request(key, path, alloc)` to write an
unsigned request file; the vendor issues a signed offline license with `vxlicense issue`, and the
user imports it with `lc.import_lease(path, alloc)` — all already wired into
`app.ui.license_activation_dialog`!

Next, let's give Postbox safe, automatic self-updates with zero server infrastructure
([Self-Updating Safely](guide:mail-client/self-updating-safely)).
