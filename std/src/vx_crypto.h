#ifndef VX_CRYPTO_H
#define VX_CRYPTO_H

#include <stdint.h>
#include <stddef.h>
#include <stdbool.h>
#include <string.h>

#if defined(__clang__) || defined(__GNUC__)
#pragma GCC diagnostic push
#pragma GCC diagnostic ignored "-Wunused-function"
#pragma GCC diagnostic ignored "-Wunused-const-variable"
#pragma GCC diagnostic ignored "-Wunused-parameter"
#pragma GCC diagnostic ignored "-Wsign-conversion"
#pragma GCC diagnostic ignored "-Wconversion"
#pragma GCC diagnostic ignored "-Wshadow"
#pragma GCC diagnostic ignored "-Wpedantic"
#pragma GCC diagnostic ignored "-Wmissing-field-initializers"
#endif

/*
 * Pre-declare all Monocypher public functions with `static` so that per ISO C
 * (6.2.2p4) their subsequent declarations in monocypher.h and definitions in
 * monocypher.c / monocypher-ed25519.c inherit internal linkage. This keeps the
 * vendored upstream files completely unmodified while allowing vx_crypto.h to be
 * included in both single-TU and split-TU incremental builds with zero duplicate
 * symbol errors across Linux, macOS, Windows, and WebAssembly.
 */
static int crypto_verify16(const uint8_t a[16], const uint8_t b[16]);
static int crypto_verify32(const uint8_t a[32], const uint8_t b[32]);
static int crypto_verify64(const uint8_t a[64], const uint8_t b[64]);
static void crypto_wipe(void *secret, size_t size);
static void crypto_aead_lock(uint8_t *cipher_text, uint8_t mac[16], const uint8_t key[32],
                             const uint8_t nonce[24], const uint8_t *ad, size_t ad_size,
                             const uint8_t *plain_text, size_t text_size);
static int crypto_aead_unlock(uint8_t *plain_text, const uint8_t mac[16], const uint8_t key[32],
                              const uint8_t nonce[24], const uint8_t *ad, size_t ad_size,
                              const uint8_t *cipher_text, size_t text_size);
static void crypto_blake2b(uint8_t *hash, size_t hash_size, const uint8_t *message, size_t message_size);
static void crypto_blake2b_keyed(uint8_t *hash, size_t hash_size, const uint8_t *key, size_t key_size,
                                 const uint8_t *message, size_t message_size);
static void crypto_x25519_public_key(uint8_t public_key[32], const uint8_t secret_key[32]);
static void crypto_x25519(uint8_t raw_shared_secret[32], const uint8_t your_secret_key[32],
                          const uint8_t their_public_key[32]);
static void crypto_x25519_to_eddsa(uint8_t eddsa[32], const uint8_t x25519[32]);
static void crypto_x25519_inverse(uint8_t blind_salt[32], const uint8_t private_key[32], const uint8_t curve_point[32]);
static void crypto_x25519_dirty_small(uint8_t pk[32], const uint8_t sk[32]);
static void crypto_x25519_dirty_fast(uint8_t pk[32], const uint8_t sk[32]);
static void crypto_eddsa_key_pair(uint8_t secret_key[64], uint8_t public_key[32], uint8_t seed[32]);
static void crypto_eddsa_sign(uint8_t signature[64], const uint8_t secret_key[64],
                              const uint8_t *message, size_t message_size);
static int crypto_eddsa_check(const uint8_t signature[64], const uint8_t public_key[32],
                              const uint8_t *message, size_t message_size);
static void crypto_eddsa_to_x25519(uint8_t x25519[32], const uint8_t eddsa[32]);
static void crypto_eddsa_trim_scalar(uint8_t out[32], const uint8_t in[32]);
static void crypto_eddsa_reduce(uint8_t reduced[32], const uint8_t expanded[64]);
static void crypto_eddsa_mul_add(uint8_t r[32], const uint8_t a[32], const uint8_t b[32], const uint8_t c[32]);
static void crypto_eddsa_scalarbase(uint8_t point[32], const uint8_t scalar[32]);
static int crypto_eddsa_check_equation(const uint8_t signature[64], const uint8_t public_key[32],
                                       const uint8_t h_ram[32]);
static void crypto_chacha20_h(uint8_t out[32], const uint8_t key[32], const uint8_t in[16]);
static uint64_t crypto_chacha20_djb(uint8_t *cipher_text, const uint8_t *plain_text, size_t text_size,
                                    const uint8_t key[32], const uint8_t nonce[8], uint64_t ctr);
static uint32_t crypto_chacha20_ietf(uint8_t *cipher_text, const uint8_t *plain_text, size_t text_size,
                                     const uint8_t key[32], const uint8_t nonce[12], uint32_t ctr);
static uint64_t crypto_chacha20_x(uint8_t *cipher_text, const uint8_t *plain_text, size_t text_size,
                                  const uint8_t key[32], const uint8_t nonce[24], uint64_t ctr);
static void crypto_poly1305(uint8_t mac[16], const uint8_t *message, size_t message_size, const uint8_t key[32]);
static void crypto_elligator_map(uint8_t curve[32], const uint8_t hidden[32]);
static void crypto_elligator_key_pair(uint8_t hidden[32], uint8_t secret_key[32], uint8_t seed[32]);
static int crypto_elligator_rev(uint8_t hidden[32], const uint8_t curve[32], uint8_t tweak);

/* Include monocypher.h with `extern` -> `static` for crypto_argon2_no_extras,
 * and pre-declare struct-taking functions as static right before monocypher.c. */
#define crypto_aead_init_x    static crypto_aead_init_x
#define crypto_aead_init_djb  static crypto_aead_init_djb
#define crypto_aead_init_ietf static crypto_aead_init_ietf
#define crypto_aead_write     static crypto_aead_write
#define crypto_aead_read      static crypto_aead_read
#define crypto_blake2b_init       static crypto_blake2b_init
#define crypto_blake2b_keyed_init static crypto_blake2b_keyed_init
#define crypto_blake2b_update     static crypto_blake2b_update
#define crypto_blake2b_final      static crypto_blake2b_final
#define crypto_argon2             static crypto_argon2
#define crypto_poly1305_init      static crypto_poly1305_init
#define crypto_poly1305_update    static crypto_poly1305_update
#define crypto_poly1305_final     static crypto_poly1305_final
#define extern static
#include "../third_party/monocypher/monocypher.h"
#undef extern
#undef crypto_aead_init_x
#undef crypto_aead_init_djb
#undef crypto_aead_init_ietf
#undef crypto_aead_write
#undef crypto_aead_read
#undef crypto_blake2b_init
#undef crypto_blake2b_keyed_init
#undef crypto_blake2b_update
#undef crypto_blake2b_final
#undef crypto_argon2
#undef crypto_poly1305_init
#undef crypto_poly1305_update
#undef crypto_poly1305_final

#define crypto_argon2_no_extras static crypto_argon2_no_extras
#include "../third_party/monocypher/monocypher.c"
#undef crypto_argon2_no_extras

/* Clean up monocypher.c internal macros before including monocypher-ed25519.c */
#undef FOR
#undef COPY
#undef ZERO
#undef WIPE_CTX
#undef WIPE_BUFFER
#undef MIN
#undef MAX

#define crypto_sha512_init        static crypto_sha512_init
#define crypto_sha512_update      static crypto_sha512_update
#define crypto_sha512_final       static crypto_sha512_final
#define crypto_sha512             static crypto_sha512
#define crypto_sha512_hmac_init   static crypto_sha512_hmac_init
#define crypto_sha512_hmac_update static crypto_sha512_hmac_update
#define crypto_sha512_hmac_final  static crypto_sha512_hmac_final
#define crypto_sha512_hmac        static crypto_sha512_hmac
#define crypto_sha512_hkdf_expand static crypto_sha512_hkdf_expand
#define crypto_sha512_hkdf        static crypto_sha512_hkdf
#define crypto_ed25519_key_pair   static crypto_ed25519_key_pair
#define crypto_ed25519_sign       static crypto_ed25519_sign
#define crypto_ed25519_check      static crypto_ed25519_check
#define crypto_ed25519_ph_sign    static crypto_ed25519_ph_sign
#define crypto_ed25519_ph_check   static crypto_ed25519_ph_check
#include "../third_party/monocypher/monocypher-ed25519.h"
#undef crypto_sha512_init
#undef crypto_sha512_update
#undef crypto_sha512_final
#undef crypto_sha512
#undef crypto_sha512_hmac_init
#undef crypto_sha512_hmac_update
#undef crypto_sha512_hmac_final
#undef crypto_sha512_hmac
#undef crypto_sha512_hkdf_expand
#undef crypto_sha512_hkdf
#undef crypto_ed25519_key_pair
#undef crypto_ed25519_sign
#undef crypto_ed25519_check
#undef crypto_ed25519_ph_sign
#undef crypto_ed25519_ph_check

#define align vx_mc_ed25519_align
#define hash_reduce vx_mc_ed25519_hash_reduce
#include "../third_party/monocypher/monocypher-ed25519.c"
#undef hash_reduce
#undef align

#if defined(__clang__) || defined(__GNUC__)
#pragma GCC diagnostic pop
#endif

/* ---- Clean Vex FFI surface ---- */

typedef crypto_sha512_ctx vx_sha512_ctx;

static inline void vx_sha512_init(vx_sha512_ctx* ctx) {
    crypto_sha512_init(ctx);
}

static inline void vx_sha512_update(vx_sha512_ctx* ctx, const uint8_t* data, size_t len) {
    if (len > 0 && data != nullptr) {
        crypto_sha512_update(ctx, data, len);
    }
}

static inline void vx_sha512_final(vx_sha512_ctx* ctx, uint8_t out[64]) {
    crypto_sha512_final(ctx, out);
}

static inline void vx_sha512(uint8_t out[64], const uint8_t* data, size_t len) {
    crypto_sha512(out, data, len);
}

/* SHA-384 (FIPS 180-4): SHA-512 compression with distinct IVs and 48-byte output. */
static inline void vx_sha384_init(vx_sha512_ctx* ctx) {
    crypto_sha512_init(ctx);
    ctx->hash[0] = 0xcbbb9d5dc1059ed8ULL;
    ctx->hash[1] = 0x629a292a367cd507ULL;
    ctx->hash[2] = 0x9159015a3070dd17ULL;
    ctx->hash[3] = 0x152fecd8f70e5939ULL;
    ctx->hash[4] = 0x67332667ffc00b31ULL;
    ctx->hash[5] = 0x8eb44a8768581511ULL;
    ctx->hash[6] = 0xdb0c2e0d64f98fa7ULL;
    ctx->hash[7] = 0x47b5481dbefa4fa4ULL;
}

static inline void vx_sha384_update(vx_sha512_ctx* ctx, const uint8_t* data, size_t len) {
    if (len > 0 && data != nullptr) {
        crypto_sha512_update(ctx, data, len);
    }
}

static inline void vx_sha384_final(vx_sha512_ctx* ctx, uint8_t out[48]) {
    uint8_t full[64];
    crypto_sha512_final(ctx, full);
    memcpy(out, full, 48);
    crypto_wipe(full, sizeof(full));
}

static inline void vx_sha384(uint8_t out[48], const uint8_t* data, size_t len) {
    vx_sha512_ctx ctx;
    vx_sha384_init(&ctx);
    vx_sha384_update(&ctx, data, len);
    vx_sha384_final(&ctx, out);
}

static inline void vx_hmac_sha512(uint8_t out[64], const uint8_t* key, size_t key_len,
                                  const uint8_t* msg, size_t msg_len) {
    crypto_sha512_hmac(out, key, key_len, msg, msg_len);
}

static inline void vx_hmac_sha384(uint8_t out[48], const uint8_t* key, size_t key_len,
                                  const uint8_t* msg, size_t msg_len) {
    uint8_t kblock[128];
    memset(kblock, 0, sizeof(kblock));
    if (key_len > 128) {
        vx_sha384(kblock, key, key_len);
    } else if (key_len > 0 && key != nullptr) {
        memcpy(kblock, key, key_len);
    }
    uint8_t pad[128];
    for (size_t i = 0; i < 128; i++) pad[i] = (uint8_t)(kblock[i] ^ 0x36);
    vx_sha512_ctx inner;
    vx_sha384_init(&inner);
    vx_sha384_update(&inner, pad, 128);
    vx_sha384_update(&inner, msg, msg_len);
    uint8_t inner_hash[48];
    vx_sha384_final(&inner, inner_hash);

    for (size_t i = 0; i < 128; i++) pad[i] = (uint8_t)(kblock[i] ^ 0x5c);
    vx_sha512_ctx outer;
    vx_sha384_init(&outer);
    vx_sha384_update(&outer, pad, 128);
    vx_sha384_update(&outer, inner_hash, 48);
    vx_sha384_final(&outer, out);

    crypto_wipe(kblock, sizeof(kblock));
    crypto_wipe(pad, sizeof(pad));
    crypto_wipe(inner_hash, sizeof(inner_hash));
}

/* IETF ChaCha20-Poly1305 (RFC 8439, 12-byte nonce). */
static inline void vx_aead_chacha20_poly1305_seal(
    uint8_t* ciphertext,
    uint8_t tag[16],
    const uint8_t key[32],
    const uint8_t nonce[12],
    const uint8_t* aad, size_t aad_len,
    const uint8_t* plaintext, size_t len)
{
    crypto_aead_ctx ctx;
    crypto_aead_init_ietf(&ctx, key, nonce);
    crypto_aead_write(&ctx, ciphertext, tag, aad, aad_len, plaintext, len);
    crypto_wipe(&ctx, sizeof(ctx));
}

static inline bool vx_aead_chacha20_poly1305_open(
    uint8_t* plaintext,
    const uint8_t tag[16],
    const uint8_t key[32],
    const uint8_t nonce[12],
    const uint8_t* aad, size_t aad_len,
    const uint8_t* ciphertext, size_t len)
{
    crypto_aead_ctx ctx;
    crypto_aead_init_ietf(&ctx, key, nonce);
    int rc = crypto_aead_read(&ctx, plaintext, tag, aad, aad_len, ciphertext, len);
    crypto_wipe(&ctx, sizeof(ctx));
    return rc == 0;
}

/* XChaCha20-Poly1305 (24-byte nonce). */
static inline void vx_aead_xchacha20_poly1305_seal(
    uint8_t* ciphertext,
    uint8_t tag[16],
    const uint8_t key[32],
    const uint8_t nonce[24],
    const uint8_t* aad, size_t aad_len,
    const uint8_t* plaintext, size_t len)
{
    crypto_aead_lock(ciphertext, tag, key, nonce, aad, aad_len, plaintext, len);
}

static inline bool vx_aead_xchacha20_poly1305_open(
    uint8_t* plaintext,
    const uint8_t tag[16],
    const uint8_t key[32],
    const uint8_t nonce[24],
    const uint8_t* aad, size_t aad_len,
    const uint8_t* ciphertext, size_t len)
{
    return crypto_aead_unlock(plaintext, tag, key, nonce, aad, aad_len, ciphertext, len) == 0;
}

/* Argon2id (RFC 9106). Caller supplies work_area of (nb_blocks * 1024) bytes. */
static inline void vx_argon2id(
    uint8_t* out, uint32_t out_len,
    void* work_area,
    uint32_t nb_blocks, uint32_t nb_passes, uint32_t nb_lanes,
    const uint8_t* pass, uint32_t pass_len,
    const uint8_t* salt, uint32_t salt_len,
    const uint8_t* key, uint32_t key_len,
    const uint8_t* ad, uint32_t ad_len)
{
    crypto_argon2_config cfg = {
        .algorithm = CRYPTO_ARGON2_ID,
        .nb_blocks = nb_blocks,
        .nb_passes = nb_passes,
        .nb_lanes  = nb_lanes,
    };
    crypto_argon2_inputs inputs = {
        .pass = pass,
        .salt = salt,
        .pass_size = pass_len,
        .salt_size = salt_len,
    };
    crypto_argon2_extras extras = {
        .key = key,
        .ad = ad,
        .key_size = key_len,
        .ad_size = ad_len,
    };
    crypto_argon2(out, out_len, work_area, cfg, inputs, extras);
}

/* Ed25519 (RFC 8032). Note: Monocypher's crypto_ed25519_key_pair wipes `seed`,
 * so we copy it first to preserve the caller's slice. */
static inline void vx_ed25519_keypair(uint8_t secret_key[64], uint8_t public_key[32], const uint8_t seed[32]) {
    uint8_t tmp[32];
    memcpy(tmp, seed, 32);
    crypto_ed25519_key_pair(secret_key, public_key, tmp);
    crypto_wipe(tmp, sizeof(tmp));
}

static inline void vx_ed25519_sign(uint8_t sig[64], const uint8_t secret_key[64], const uint8_t* msg, size_t msg_len) {
    crypto_ed25519_sign(sig, secret_key, msg, msg_len);
}

static inline bool vx_ed25519_verify(const uint8_t sig[64], const uint8_t public_key[32], const uint8_t* msg, size_t msg_len) {
    return crypto_ed25519_check(sig, public_key, msg, msg_len) == 0;
}

static inline void vx_crypto_wipe(void* ptr, size_t len) {
    crypto_wipe(ptr, len);
}

#endif
