#ifndef VX_TLS_H
#define VX_TLS_H

#include <stdint.h>
#include <stddef.h>
#include <stdbool.h>
#include <stdlib.h>
#include <string.h>

#if defined(__clang__) || defined(__GNUC__)
#pragma GCC diagnostic push
#pragma GCC diagnostic ignored "-Wunused-function"
#pragma GCC diagnostic ignored "-Wunused-parameter"
#pragma GCC diagnostic ignored "-Wpedantic"
#endif

#include "../third_party/bearssl/inc/bearssl.h"

#if defined(__clang__) || defined(__GNUC__)
#pragma GCC diagnostic pop
#endif

typedef int (*vx_tls_io_read_fn)(void* io_ctx, uint8_t* data, size_t len);
typedef int (*vx_tls_io_write_fn)(void* io_ctx, const uint8_t* data, size_t len);

/* Error codes returned by vx_tls_connect_client / vx_tls_accept_server. */
#define VX_TLS_OK           0
#define VX_TLS_ERR_CONFIG   1
#define VX_TLS_ERR_CERT     2
#define VX_TLS_ERR_HANDSHAKE 3
#define VX_TLS_ERR_IO       4

/* Dynamic byte buffer for PEM decoding. */
typedef struct {
    unsigned char* data;
    size_t len;
    size_t cap;
    bool oom;
} vx_tls_buf;

static void vx_tls_buf_append(void* ctx, const void* src, size_t len) {
    vx_tls_buf* b = (vx_tls_buf*)ctx;
    if (b->oom || len == 0) return;
    if (b->len + len > b->cap) {
        size_t ncap = b->cap == 0 ? 1024 : b->cap * 2;
        while (ncap < b->len + len) ncap *= 2;
        unsigned char* ndata = (unsigned char*)realloc(b->data, ncap);
        if (ndata == nullptr) {
            b->oom = true;
            return;
        }
        b->data = ndata;
        b->cap = ncap;
    }
    memcpy(b->data + b->len, src, len);
    b->len += len;
}

static void vx_tls_buf_free(vx_tls_buf* b) {
    free(b->data);
    b->data = nullptr;
    b->len = 0;
    b->cap = 0;
    b->oom = false;
}

/* Custom X.509 engine for `insecure_skip_verify = true` (extracts leaf public key only). */
typedef struct {
    const br_x509_class* vtable;
    br_x509_decoder_context dc;
    bool first_cert;
    bool got_pkey;
} vx_x509_noanchor_context;

static void vx_x509_na_start_chain(const br_x509_class** ctx, const char* server_name) {
    (void)server_name;
    vx_x509_noanchor_context* xc = (vx_x509_noanchor_context*)ctx;
    xc->first_cert = true;
    xc->got_pkey = false;
}

static void vx_x509_na_start_cert(const br_x509_class** ctx, uint32_t length) {
    (void)length;
    vx_x509_noanchor_context* xc = (vx_x509_noanchor_context*)ctx;
    if (xc->first_cert) {
        br_x509_decoder_init(&xc->dc, nullptr, nullptr);
    }
}

static void vx_x509_na_append(const br_x509_class** ctx, const unsigned char* buf, size_t len) {
    vx_x509_noanchor_context* xc = (vx_x509_noanchor_context*)ctx;
    if (xc->first_cert) {
        br_x509_decoder_push(&xc->dc, buf, len);
    }
}

static void vx_x509_na_end_cert(const br_x509_class** ctx) {
    vx_x509_noanchor_context* xc = (vx_x509_noanchor_context*)ctx;
    if (xc->first_cert) {
        xc->first_cert = false;
        if (br_x509_decoder_last_error(&xc->dc) == 0 &&
            br_x509_decoder_get_pkey(&xc->dc) != nullptr) {
            xc->got_pkey = true;
        }
    }
}

static unsigned vx_x509_na_end_chain(const br_x509_class** ctx) {
    vx_x509_noanchor_context* xc = (vx_x509_noanchor_context*)ctx;
    return xc->got_pkey ? 0 : BR_ERR_X509_EMPTY_CHAIN;
}

static const br_x509_pkey* vx_x509_na_get_pkey(const br_x509_class* const* ctx, unsigned* usages) {
    const vx_x509_noanchor_context* xc = (const vx_x509_noanchor_context*)ctx;
    if (!xc->got_pkey) return nullptr;
    if (usages != nullptr) {
        *usages = BR_KEYTYPE_KEYX | BR_KEYTYPE_SIGN;
    }
    return br_x509_decoder_get_pkey((br_x509_decoder_context*)&xc->dc);
}

static const br_x509_class vx_x509_noanchor_vtable = {
    sizeof(vx_x509_noanchor_context),
    vx_x509_na_start_chain,
    vx_x509_na_start_cert,
    vx_x509_na_append,
    vx_x509_na_end_cert,
    vx_x509_na_end_chain,
    vx_x509_na_get_pkey,
};

/* Wraps another X.509 engine and records the DER of the first (leaf) certificate of the chain. */
#define VX_TLS_PEER_CERT_MAX 8192
typedef struct {
    const br_x509_class* vtable;
    const br_x509_class** inner;
    bool first;
    bool seen;
    bool overflow;
    size_t len;
    unsigned char der[VX_TLS_PEER_CERT_MAX];
} vx_x509_capture_context;

static void vx_x509_cap_start_chain(const br_x509_class** ctx, const char* server_name) {
    vx_x509_capture_context* xc = (vx_x509_capture_context*)ctx;
    xc->first = true; xc->seen = false; xc->overflow = false; xc->len = 0;
    (*xc->inner)->start_chain(xc->inner, server_name);
}
static void vx_x509_cap_start_cert(const br_x509_class** ctx, uint32_t length) {
    vx_x509_capture_context* xc = (vx_x509_capture_context*)ctx;
    if (xc->first && length > VX_TLS_PEER_CERT_MAX) xc->overflow = true;
    (*xc->inner)->start_cert(xc->inner, length);
}
static void vx_x509_cap_append(const br_x509_class** ctx, const unsigned char* buf, size_t len) {
    vx_x509_capture_context* xc = (vx_x509_capture_context*)ctx;
    if (xc->first && !xc->overflow) {
        if (xc->len + len > VX_TLS_PEER_CERT_MAX) xc->overflow = true;
        else { memcpy(xc->der + xc->len, buf, len); xc->len += len; }
    }
    (*xc->inner)->append(xc->inner, buf, len);
}
static void vx_x509_cap_end_cert(const br_x509_class** ctx) {
    vx_x509_capture_context* xc = (vx_x509_capture_context*)ctx;
    if (xc->first) { xc->first = false; xc->seen = !xc->overflow && xc->len > 0; }
    (*xc->inner)->end_cert(xc->inner);
}
static unsigned vx_x509_cap_end_chain(const br_x509_class** ctx) {
    vx_x509_capture_context* xc = (vx_x509_capture_context*)ctx;
    return (*xc->inner)->end_chain(xc->inner);
}
static const br_x509_pkey* vx_x509_cap_get_pkey(const br_x509_class* const* ctx, unsigned* usages) {
    const vx_x509_capture_context* xc = (const vx_x509_capture_context*)ctx;
    return (*xc->inner)->get_pkey(xc->inner, usages);
}
static const br_x509_class vx_x509_capture_vtable = {
    sizeof(vx_x509_capture_context),
    vx_x509_cap_start_chain,
    vx_x509_cap_start_cert,
    vx_x509_cap_append,
    vx_x509_cap_end_cert,
    vx_x509_cap_end_chain,
    vx_x509_cap_get_pkey,
};

typedef struct vx_tls_conn {
    bool is_server;
    union {
        br_ssl_client_context client;
        br_ssl_server_context server;
    } sc;
    br_ssl_engine_context* eng;
    br_sslio_context io;
    unsigned char iobuf[BR_SSL_BUFSIZE_BIDI];

    br_x509_minimal_context x509_min;
    vx_x509_noanchor_context x509_na;
    vx_x509_capture_context x509_cap;
    bool require_client_cert;

    br_x509_trust_anchor* client_tas;
    size_t client_ta_count;
    br_x509_certificate* client_certs;
    size_t client_cert_count;
    br_skey_decoder_context client_skey;

    br_x509_trust_anchor* tas;
    size_t ta_count;

    br_x509_certificate* certs;
    size_t cert_count;
    br_skey_decoder_context skey;

    void* io_ctx;
    vx_tls_io_read_fn read_fn;
    vx_tls_io_write_fn write_fn;
} vx_tls_conn;

static int vx_tls_low_read(void* ctx, unsigned char* data, size_t len) {
    vx_tls_conn* conn = (vx_tls_conn*)ctx;
    return conn->read_fn(conn->io_ctx, (uint8_t*)data, len);
}

static int vx_tls_low_write(void* ctx, const unsigned char* data, size_t len) {
    vx_tls_conn* conn = (vx_tls_conn*)ctx;
    return conn->write_fn(conn->io_ctx, (const uint8_t*)data, len);
}

static void vx_tls_free_tas(br_x509_trust_anchor* tas, size_t count) {
    if (tas == nullptr) return;
    for (size_t i = 0; i < count; i++) {
        free(tas[i].dn.data);
        if (tas[i].pkey.key_type == BR_KEYTYPE_RSA) {
            free(tas[i].pkey.key.rsa.n);
            free(tas[i].pkey.key.rsa.e);
        } else if (tas[i].pkey.key_type == BR_KEYTYPE_EC) {
            free(tas[i].pkey.key.ec.q);
        }
    }
    free(tas);
}

static void vx_tls_free_certs(br_x509_certificate* certs, size_t count) {
    if (certs == nullptr) return;
    for (size_t i = 0; i < count; i++) {
        free(certs[i].data);
    }
    free(certs);
}

static inline void vx_tls_free(vx_tls_conn* conn) {
    if (conn == nullptr) return;
    vx_tls_free_tas(conn->tas, conn->ta_count);
    vx_tls_free_tas(conn->client_tas, conn->client_ta_count);
    vx_tls_free_certs(conn->certs, conn->cert_count);
    vx_tls_free_certs(conn->client_certs, conn->client_cert_count);
    free(conn);
}

/* Parses all CERTIFICATE PEM blocks in `pem` into an array of `br_x509_certificate`. */
static bool vx_tls_parse_certs_pem(
    const uint8_t* pem, size_t pem_len,
    br_x509_certificate** out_certs, size_t* out_count)
{
    *out_certs = nullptr;
    *out_count = 0;
    if (pem == nullptr || pem_len == 0) return false;

    br_pem_decoder_context pc;
    br_pem_decoder_init(&pc);

    vx_tls_buf cur = {0};
    bool in_obj = false;
    bool keep_obj = false;
    br_x509_certificate* list = nullptr;
    size_t count = 0;
    size_t cap = 0;

    size_t pos = 0;
    while (pos <= pem_len) {
        size_t pushed = 0;
        if (pos < pem_len) {
            pushed = br_pem_decoder_push(&pc, pem + pos, pem_len - pos);
            pos += pushed;
        }
        int ev = br_pem_decoder_event(&pc);
        if (ev == BR_PEM_BEGIN_OBJ) {
            const char* name = br_pem_decoder_name(&pc);
            in_obj = true;
            keep_obj = (strcmp(name, "CERTIFICATE") == 0 || strcmp(name, "X509 CERTIFICATE") == 0);
            vx_tls_buf_free(&cur);
            if (keep_obj) {
                br_pem_decoder_setdest(&pc, vx_tls_buf_append, &cur);
            } else {
                br_pem_decoder_setdest(&pc, nullptr, nullptr);
            }
        } else if (ev == BR_PEM_END_OBJ) {
            if (in_obj && keep_obj) {
                if (cur.oom || cur.len == 0) {
                    vx_tls_buf_free(&cur);
                    vx_tls_free_certs(list, count);
                    return false;
                }
                if (count == cap) {
                    size_t ncap = cap == 0 ? 4 : cap * 2;
                    br_x509_certificate* nlist = (br_x509_certificate*)realloc(list, ncap * sizeof(*list));
                    if (nlist == nullptr) {
                        vx_tls_buf_free(&cur);
                        vx_tls_free_certs(list, count);
                        return false;
                    }
                    list = nlist;
                    cap = ncap;
                }
                list[count].data = cur.data;
                list[count].data_len = cur.len;
                count++;
                cur.data = nullptr;
                cur.len = 0;
                cur.cap = 0;
            }
            in_obj = false;
            keep_obj = false;
        } else if (ev == BR_PEM_ERROR) {
            vx_tls_buf_free(&cur);
            vx_tls_free_certs(list, count);
            return false;
        } else {
            if (pos >= pem_len && pushed == 0) break;
        }
    }

    vx_tls_buf_free(&cur);
    if (count == 0) {
        vx_tls_free_certs(list, count);
        return false;
    }
    *out_certs = list;
    *out_count = count;
    return true;
}

/* Converts a certificate chain into trust anchors for `br_x509_minimal`. */
static bool vx_tls_parse_tas_pem(
    const uint8_t* pem, size_t pem_len,
    br_x509_trust_anchor** out_tas, size_t* out_count)
{
    *out_tas = nullptr;
    *out_count = 0;
    br_x509_certificate* certs = nullptr;
    size_t cert_count = 0;
    if (!vx_tls_parse_certs_pem(pem, pem_len, &certs, &cert_count)) {
        return false;
    }

    br_x509_trust_anchor* tas = (br_x509_trust_anchor*)calloc(cert_count, sizeof(*tas));
    if (tas == nullptr) {
        vx_tls_free_certs(certs, cert_count);
        return false;
    }

    size_t valid = 0;
    for (size_t i = 0; i < cert_count; i++) {
        br_x509_decoder_context dc;
        vx_tls_buf dn = {0};
        br_x509_decoder_init(&dc, vx_tls_buf_append, &dn);
        br_x509_decoder_push(&dc, certs[i].data, certs[i].data_len);
        if (dn.oom || br_x509_decoder_last_error(&dc) != 0) {
            vx_tls_buf_free(&dn);
            continue;
        }
        const br_x509_pkey* pk = br_x509_decoder_get_pkey(&dc);
        if (pk == nullptr) {
            vx_tls_buf_free(&dn);
            continue;
        }

        br_x509_trust_anchor ta;
        memset(&ta, 0, sizeof(ta));
        ta.dn.data = dn.data;
        ta.dn.len = dn.len;
        ta.flags = br_x509_decoder_isCA(&dc) ? BR_X509_TA_CA : 0;
        ta.pkey.key_type = pk->key_type;

        bool ok = false;
        if (pk->key_type == BR_KEYTYPE_RSA) {
            ta.pkey.key.rsa.n = (unsigned char*)malloc(pk->key.rsa.nlen);
            ta.pkey.key.rsa.e = (unsigned char*)malloc(pk->key.rsa.elen);
            if (ta.pkey.key.rsa.n != nullptr && ta.pkey.key.rsa.e != nullptr) {
                memcpy(ta.pkey.key.rsa.n, pk->key.rsa.n, pk->key.rsa.nlen);
                memcpy(ta.pkey.key.rsa.e, pk->key.rsa.e, pk->key.rsa.elen);
                ta.pkey.key.rsa.nlen = pk->key.rsa.nlen;
                ta.pkey.key.rsa.elen = pk->key.rsa.elen;
                ok = true;
            } else {
                free(ta.pkey.key.rsa.n);
                free(ta.pkey.key.rsa.e);
            }
        } else if (pk->key_type == BR_KEYTYPE_EC) {
            ta.pkey.key.ec.curve = pk->key.ec.curve;
            ta.pkey.key.ec.q = (unsigned char*)malloc(pk->key.ec.qlen);
            if (ta.pkey.key.ec.q != nullptr) {
                memcpy(ta.pkey.key.ec.q, pk->key.ec.q, pk->key.ec.qlen);
                ta.pkey.key.ec.qlen = pk->key.ec.qlen;
                ok = true;
            }
        }
        if (ok) {
            tas[valid++] = ta;
        } else {
            free(ta.dn.data);
        }
    }

    vx_tls_free_certs(certs, cert_count);
    if (valid == 0) {
        vx_tls_free_tas(tas, valid);
        return false;
    }
    *out_tas = tas;
    *out_count = valid;
    return true;
}

/* Parses a PRIVATE KEY / RSA PRIVATE KEY / EC PRIVATE KEY PEM block into `skey`. */
static bool vx_tls_parse_skey_pem(
    const uint8_t* pem, size_t pem_len,
    br_skey_decoder_context* skey)
{
    if (pem == nullptr || pem_len == 0) return false;

    br_pem_decoder_context pc;
    br_pem_decoder_init(&pc);
    vx_tls_buf cur = {0};
    bool in_obj = false;
    bool keep_obj = false;
    bool decoded = false;

    size_t pos = 0;
    while (pos <= pem_len) {
        size_t pushed = 0;
        if (pos < pem_len) {
            pushed = br_pem_decoder_push(&pc, pem + pos, pem_len - pos);
            pos += pushed;
        }
        int ev = br_pem_decoder_event(&pc);
        if (ev == BR_PEM_BEGIN_OBJ) {
            const char* name = br_pem_decoder_name(&pc);
            in_obj = true;
            keep_obj = (strcmp(name, "PRIVATE KEY") == 0 ||
                        strcmp(name, "RSA PRIVATE KEY") == 0 ||
                        strcmp(name, "EC PRIVATE KEY") == 0);
            vx_tls_buf_free(&cur);
            if (keep_obj) {
                br_pem_decoder_setdest(&pc, vx_tls_buf_append, &cur);
            } else {
                br_pem_decoder_setdest(&pc, nullptr, nullptr);
            }
        } else if (ev == BR_PEM_END_OBJ) {
            if (in_obj && keep_obj && !cur.oom && cur.len > 0) {
                br_skey_decoder_init(skey);
                br_skey_decoder_push(skey, cur.data, cur.len);
                if (br_skey_decoder_last_error(skey) == 0 &&
                    br_skey_decoder_key_type(skey) != 0) {
                    decoded = true;
                    break;
                }
            }
            in_obj = false;
            keep_obj = false;
        } else if (ev == BR_PEM_ERROR) {
            break;
        } else {
            if (pos >= pem_len && pushed == 0) break;
        }
    }

    vx_tls_buf_free(&cur);
    return decoded;
}

static int vx_tls_map_br_error(int err) {
    if (err == BR_ERR_OK) return VX_TLS_OK;
    if (err >= 32 && err < 64) return VX_TLS_ERR_CERT;
    if (err == BR_ERR_IO) return VX_TLS_ERR_IO;
    return VX_TLS_ERR_HANDSHAKE;
}

/* Performs a TLS client handshake over the provided I/O callbacks. */
static inline int vx_tls_client_handshake(
    vx_tls_conn** out_conn,
    void* io_ctx,
    vx_tls_io_read_fn read_fn,
    vx_tls_io_write_fn write_fn,
    const uint8_t* server_name, size_t server_name_len,
    const uint8_t* ca_pem, size_t ca_pem_len,
    bool insecure_skip_verify,
    const uint8_t* client_cert_pem, size_t client_cert_pem_len,
    const uint8_t* client_key_pem, size_t client_key_pem_len,
    const uint8_t seed32[32])
{
    *out_conn = nullptr;
    vx_tls_conn* conn = (vx_tls_conn*)calloc(1, sizeof(*conn));
    if (conn == nullptr) return VX_TLS_ERR_HANDSHAKE;

    conn->is_server = false;
    conn->io_ctx = io_ctx;
    conn->read_fn = read_fn;
    conn->write_fn = write_fn;

    if (insecure_skip_verify) {
        conn->x509_na.vtable = &vx_x509_noanchor_vtable;
        br_ssl_client_init_full(&conn->sc.client, &conn->x509_min, nullptr, 0);
        br_ssl_engine_set_x509(&conn->sc.client.eng, &conn->x509_na.vtable);
    } else {
        if (ca_pem != nullptr && ca_pem_len > 0) {
            if (!vx_tls_parse_tas_pem(ca_pem, ca_pem_len, &conn->tas, &conn->ta_count)) {
                vx_tls_free(conn);
                return VX_TLS_ERR_CONFIG;
            }
        }
        br_ssl_client_init_full(&conn->sc.client, &conn->x509_min, conn->tas, conn->ta_count);
    }

    if (client_cert_pem != nullptr && client_cert_pem_len > 0 && client_key_pem_len > 0) {
        if (!vx_tls_parse_certs_pem(client_cert_pem, client_cert_pem_len, &conn->client_certs, &conn->client_cert_count)
            || !vx_tls_parse_skey_pem(client_key_pem, client_key_pem_len, &conn->client_skey)) {
            vx_tls_free(conn);
            return VX_TLS_ERR_CONFIG;
        }
        int kt = br_skey_decoder_key_type(&conn->client_skey);
        if (kt == BR_KEYTYPE_RSA) {
            br_ssl_client_set_single_rsa(&conn->sc.client, conn->client_certs, conn->client_cert_count,
                br_skey_decoder_get_rsa(&conn->client_skey), br_rsa_pkcs1_sign_get_default());
        } else if (kt == BR_KEYTYPE_EC) {
            br_ssl_client_set_single_ec(&conn->sc.client, conn->client_certs, conn->client_cert_count,
                br_skey_decoder_get_ec(&conn->client_skey), BR_KEYTYPE_KEYX | BR_KEYTYPE_SIGN,
                BR_KEYTYPE_EC, br_ssl_engine_get_ec(&conn->sc.client.eng), br_ecdsa_sign_asn1_get_default());
        } else {
            vx_tls_free(conn);
            return VX_TLS_ERR_CONFIG;
        }
    }

    conn->eng = &conn->sc.client.eng;
    br_ssl_engine_set_buffer(conn->eng, conn->iobuf, sizeof(conn->iobuf), 1);
    br_ssl_engine_set_versions(conn->eng, BR_TLS12, BR_TLS12);
    br_ssl_engine_inject_entropy(conn->eng, seed32, 32);

    char* sni = nullptr;
    if (server_name != nullptr && server_name_len > 0) {
        sni = (char*)malloc(server_name_len + 1);
        if (sni == nullptr) {
            vx_tls_free(conn);
            return VX_TLS_ERR_HANDSHAKE;
        }
        memcpy(sni, server_name, server_name_len);
        sni[server_name_len] = '\0';
    }

    int ok = br_ssl_client_reset(&conn->sc.client, sni, 0);
    free(sni);
    if (!ok) {
        vx_tls_free(conn);
        return VX_TLS_ERR_HANDSHAKE;
    }

    br_sslio_init(&conn->io, conn->eng, vx_tls_low_read, conn, vx_tls_low_write, conn);
    if (br_sslio_flush(&conn->io) < 0) {
        int err = br_ssl_engine_last_error(conn->eng);
        vx_tls_free(conn);
        return vx_tls_map_br_error(err);
    }

    *out_conn = conn;
    return VX_TLS_OK;
}

/* Performs a TLS server handshake over the provided I/O callbacks. */
static inline int vx_tls_server_handshake(
    vx_tls_conn** out_conn,
    void* io_ctx,
    vx_tls_io_read_fn read_fn,
    vx_tls_io_write_fn write_fn,
    const uint8_t* cert_pem, size_t cert_pem_len,
    const uint8_t* key_pem, size_t key_pem_len,
    const uint8_t* client_ca_pem, size_t client_ca_pem_len,
    bool require_client_cert,
    const uint8_t seed32[32])
{
    *out_conn = nullptr;
    vx_tls_conn* conn = (vx_tls_conn*)calloc(1, sizeof(*conn));
    if (conn == nullptr) return VX_TLS_ERR_HANDSHAKE;

    conn->is_server = true;
    conn->require_client_cert = require_client_cert;
    conn->io_ctx = io_ctx;
    conn->read_fn = read_fn;
    conn->write_fn = write_fn;

    if (!vx_tls_parse_certs_pem(cert_pem, cert_pem_len, &conn->certs, &conn->cert_count)) {
        vx_tls_free(conn);
        return VX_TLS_ERR_CONFIG;
    }
    if (!vx_tls_parse_skey_pem(key_pem, key_pem_len, &conn->skey)) {
        vx_tls_free(conn);
        return VX_TLS_ERR_CONFIG;
    }

    int ktype = br_skey_decoder_key_type(&conn->skey);
    if (ktype == BR_KEYTYPE_RSA) {
        br_ssl_server_init_full_rsa(
            &conn->sc.server,
            conn->certs, conn->cert_count,
            br_skey_decoder_get_rsa(&conn->skey));
    } else if (ktype == BR_KEYTYPE_EC) {
        br_ssl_server_init_full_ec(
            &conn->sc.server,
            conn->certs, conn->cert_count,
            BR_KEYTYPE_KEYX | BR_KEYTYPE_SIGN,
            br_skey_decoder_get_ec(&conn->skey));
    } else {
        vx_tls_free(conn);
        return VX_TLS_ERR_CONFIG;
    }

    conn->eng = &conn->sc.server.eng;
    if (client_ca_pem != nullptr && client_ca_pem_len > 0) {
        if (!vx_tls_parse_tas_pem(client_ca_pem, client_ca_pem_len, &conn->client_tas, &conn->client_ta_count)) {
            vx_tls_free(conn);
            return VX_TLS_ERR_CONFIG;
        }
        br_x509_minimal_init_full(&conn->x509_min, conn->client_tas, conn->client_ta_count);
        conn->x509_cap.vtable = &vx_x509_capture_vtable;
        conn->x509_cap.inner = &conn->x509_min.vtable;
        br_ssl_engine_set_x509(conn->eng, &conn->x509_cap.vtable);
        br_ssl_engine_set_default_ecdsa(conn->eng);
        br_ssl_engine_set_default_rsavrfy(conn->eng);
        br_ssl_server_set_trust_anchor_names_alt(&conn->sc.server, conn->client_tas, conn->client_ta_count);
    }
    br_ssl_engine_set_buffer(conn->eng, conn->iobuf, sizeof(conn->iobuf), 1);
    br_ssl_engine_set_versions(conn->eng, BR_TLS12, BR_TLS12);
    br_ssl_engine_inject_entropy(conn->eng, seed32, 32);

    if (!br_ssl_server_reset(&conn->sc.server)) {
        vx_tls_free(conn);
        return VX_TLS_ERR_HANDSHAKE;
    }

    br_sslio_init(&conn->io, conn->eng, vx_tls_low_read, conn, vx_tls_low_write, conn);
    if (br_sslio_flush(&conn->io) < 0) {
        int err = br_ssl_engine_last_error(conn->eng);
        vx_tls_free(conn);
        return vx_tls_map_br_error(err);
    }
    if (conn->is_server && conn->require_client_cert && !conn->x509_cap.seen) {
        vx_tls_free(conn);
        return VX_TLS_ERR_CERT;
    }
    *out_conn = conn;
    return VX_TLS_OK;
}

/* Reads up to `len` decrypted bytes. Returns >0 on data, 0 on clean EOF, -1 on error. */
static inline int64_t vx_tls_read(vx_tls_conn* conn, void* io_ctx, uint8_t* buf, size_t len) {
    if (conn == nullptr) return -1;
    if (len == 0) return 0;
    conn->io_ctx = io_ctx;
    int n = br_sslio_read(&conn->io, buf, len);
    if (n > 0) return (int64_t)n;
    int err = br_ssl_engine_last_error(conn->eng);
    if (err == BR_ERR_OK) return 0;
    return -1;
}

/* True when decrypted application data is buffered and a read would return it without I/O. */
static inline bool vx_tls_has_buffered(const vx_tls_conn* conn) {
    if (conn == nullptr) return false;
    return (br_ssl_engine_current_state(conn->eng) & BR_SSL_RECVAPP) != 0;
}

/* Encrypts and writes `data`. Returns bytes written (>0), or -1 on error. */
static inline int64_t vx_tls_write(vx_tls_conn* conn, void* io_ctx, const uint8_t* data, size_t len) {
    if (conn == nullptr) return -1;
    if (len == 0) return 0;
    conn->io_ctx = io_ctx;
    int n = br_sslio_write(&conn->io, data, len);
    if (n < 0) return -1;
    if (br_sslio_flush(&conn->io) < 0) return -1;
    return (int64_t)n;
}

static inline int vx_tls_flush(vx_tls_conn* conn, void* io_ctx) {
    if (conn == nullptr) return -1;
    conn->io_ctx = io_ctx;
    return br_sslio_flush(&conn->io);
}

static inline void vx_tls_close(vx_tls_conn* conn, void* io_ctx) {
    if (conn == nullptr) return;
    conn->io_ctx = io_ctx;
    /* Send our TLS close_notify alert without blocking indefinitely for the peer's close_notify
       (RFC 5246 §7.2.1 permits closing immediately after sending close_notify; servers like CDNs
       and HTTP redirects often keep the TCP socket open until read timeout). */
    br_ssl_engine_close(conn->io.engine);
    for (int i = 0; i < 8; i++) {
        unsigned st = br_ssl_engine_current_state(conn->io.engine);
        if ((st & BR_SSL_SENDREC) == 0) break;
        size_t len = 0;
        unsigned char* buf = br_ssl_engine_sendrec_buf(conn->io.engine, &len);
        if (buf == nullptr || len == 0) break;
        int wlen = conn->io.low_write(conn->io.write_context, buf, len);
        if (wlen <= 0) break;
        br_ssl_engine_sendrec_ack(conn->io.engine, (size_t)wlen);
    }
    vx_tls_free(conn);
}

/* Returns the DER of the peer's leaf certificate (mTLS), or NULL when none was presented. */
static inline const uint8_t* vx_tls_peer_cert(vx_tls_conn* conn, size_t* len) {
    *len = 0;
    if (conn == nullptr || !conn->is_server || !conn->x509_cap.seen) return nullptr;
    *len = conn->x509_cap.len;
    return conn->x509_cap.der;
}

typedef struct { unsigned char dn[1024]; size_t len; bool overflow; } vx_dn_buf;
static void vx_dn_append(void* ctx, const void* buf, size_t len) {
    vx_dn_buf* d = (vx_dn_buf*)ctx;
    if (d->len + len > sizeof(d->dn)) { d->overflow = true; return; }
    memcpy(d->dn + d->len, buf, len);
    d->len += len;
}

/* Extracts the subject Common Name (OID 2.5.4.3) of a DER certificate into `out` (not
 * NUL-terminated). Returns the CN length, or -1 when the certificate or CN is missing. */
static inline int vx_x509_subject_cn(const uint8_t* der, size_t der_len, uint8_t* out, size_t cap) {
    br_x509_decoder_context dc;
    vx_dn_buf dn = {{0}, 0, false};
    br_x509_decoder_init(&dc, vx_dn_append, &dn);
    br_x509_decoder_push(&dc, der, der_len);
    if (br_x509_decoder_last_error(&dc) != 0 || dn.overflow) return -1;
    static const unsigned char cn_oid[3] = {0x55, 0x04, 0x03};
    for (size_t i = 0; i + 5 < dn.len; i++) {
        if (memcmp(dn.dn + i, cn_oid, 3) == 0 && i > 0 && dn.dn[i - 1] == 0x03 /* OID len */) {
            size_t tag = i + 3;           /* string type tag */
            if (tag + 1 >= dn.len) return -1;
            size_t vlen = dn.dn[tag + 1];
            size_t vstart = tag + 2;
            if (vlen > 127 || vstart + vlen > dn.len || vlen > cap) return -1;
            memcpy(out, dn.dn + vstart, vlen);
            return (int)vlen;
        }
    }
    return -1;
}

/* RSASSA-PKCS1-v1_5 / SHA-256 signature verification; `hash` is the 32-byte digest. */
static inline bool vx_rsa_pkcs1_sha256_verify(
    const uint8_t* n, size_t n_len, const uint8_t* e, size_t e_len,
    const uint8_t* hash, const uint8_t* sig, size_t sig_len)
{
    br_rsa_public_key pk = { (unsigned char*)n, n_len, (unsigned char*)e, e_len };
    unsigned char out[32];
    br_rsa_pkcs1_vrfy vrfy = br_rsa_pkcs1_vrfy_get_default();
    if (!vrfy((const unsigned char*)sig, sig_len, BR_HASH_OID_SHA256, 32, &pk, out)) return false;
    return memcmp(out, hash, 32) == 0;
}

/* ECDSA P-256 verification of a raw (r||s, 64-byte) signature over a 32-byte digest.
 * `q` is the uncompressed point 0x04||X||Y (65 bytes). */
static inline bool vx_ecdsa_p256_verify_raw(
    const uint8_t* q, size_t q_len, const uint8_t* hash, const uint8_t* sig, size_t sig_len)
{
    br_ec_public_key pk = { BR_EC_secp256r1, (unsigned char*)q, q_len };
    br_ecdsa_vrfy v = br_ecdsa_vrfy_raw_get_default();
    return v(br_ec_get_default(), hash, 32, &pk, sig, sig_len) == 1;
}

/* Extracts the P-256 public key (uncompressed point, 65 bytes) of a DER certificate. */
static inline bool vx_x509_leaf_p256(const uint8_t* der, size_t der_len, uint8_t* out_q65) {
    br_x509_decoder_context dc;
    br_x509_decoder_init(&dc, nullptr, nullptr);
    br_x509_decoder_push(&dc, der, der_len);
    if (br_x509_decoder_last_error(&dc) != 0) return false;
    const br_x509_pkey* pk = br_x509_decoder_get_pkey(&dc);
    if (pk == nullptr || pk->key_type != BR_KEYTYPE_EC) return false;
    if (pk->key.ec.curve != BR_EC_secp256r1 || pk->key.ec.qlen != 65) return false;
    memcpy(out_q65, pk->key.ec.q, 65);
    return true;
}

/* Calls `fn(ctx, der, len)` for every certificate in the Windows "ROOT" system store and returns how
 * many were visited, or -1 when the store cannot be opened (always -1 off Windows). */
typedef void (*vx_tls_root_fn)(void* ctx, const uint8_t* der, size_t len);
#if defined(_WIN32)
#include <winsock2.h>
#include <windows.h>
#include <wincrypt.h>
static inline int64_t vx_tls_windows_roots(void* ctx, vx_tls_root_fn fn) {
    HCERTSTORE store = CertOpenSystemStoreA(0, "ROOT");
    if (store == NULL) return -1;
    int64_t n = 0;
    PCCERT_CONTEXT cert = NULL;
    while ((cert = CertEnumCertificatesInStore(store, cert)) != NULL) {
        if (cert->dwCertEncodingType == X509_ASN_ENCODING) {
            fn(ctx, cert->pbCertEncoded, (size_t)cert->cbCertEncoded);
            n++;
        }
    }
    CertCloseStore(store, 0);
    return n;
}
#else
static inline int64_t vx_tls_windows_roots(void* ctx, vx_tls_root_fn fn) {
    (void)ctx;
    (void)fn;
    return -1;
}
#endif

#endif
