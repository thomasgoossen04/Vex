# Signed documents package (`pkgs/signed`, opt-in `vex_packages = ["signed"]`)

"A JSON document signed by the vendor, checked offline against keys compiled into the program." It is the
trust layer under the planned update and license packages. Pure Vex over `std.crypto.ed25519`, `std.json` and
`std.encoding.base64`; one module, `src/lib.vx`.

## Formats

Envelope:

```json
{"payload": "<base64>", "signatures": [{"key_id": "2026", "sig": "<base64, 64 bytes>"}]}
```

Keyring:

```json
{"threshold": 1, "keys": [{"id": "2026", "public_key": "<base64, 32 bytes>", "not_after": 0}]}
```

Base64 is the standard alphabet (padding optional when reading). `not_after` is Unix seconds, 0 = never;
`threshold` 0 means 1.

The signature is plain Ed25519 over the **decoded payload bytes**. Nothing is re-serialized, so there is no
canonical JSON form to agree on. `key_id` and the envelope itself are not signed: they only select which key
to try.

## Verification rules

- The keyring is checked on every call: at least one key, ids non-empty and unique, public keys 32 bytes and
  unique, `threshold` no larger than the key count. Unique public keys matter because the threshold counts
  keys: one key listed under two ids would otherwise satisfy a threshold of 2.
- The loop runs over the keyring, not the signatures, so repeating a signature adds nothing.
- Signatures by unknown ids are ignored (dual signing during rotation depends on this). A bad or expired
  signature is also ignored once enough other keys signed.
- When the threshold is not reached the error is, in this order of preference: `BadSignature`, `ExpiredKey`,
  `UnknownKey` (no good signature), `TooFewSignatures`.
- `MAX_SIGNATURES` (16) bounds the work an untrusted envelope can ask for.
- `not_after` is compared with the verification time, not a signing time (an envelope carries none), so an
  expired key also invalidates old documents.

## Not covered here

A valid signature says nothing about freshness or purpose: there is no domain separation between document
kinds. Consumers must check a product / kind field and an expiry inside the payload (as `update` does with
`"kind": "vex.update"`), or use separate keys.

`sign` and `add_signature` exist for vendor tools. A program that only verifies never references them, so
tree shaking drops them from its release build. Secret key file handling belongs to those tools, not to this
package.

## Tests

`tests/signed_test.vx` (deterministic keys from fixed seeds), run by `signed_package_tests_pass` in
`src/tests.rs`.
