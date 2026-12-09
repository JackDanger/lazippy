/* audit_bridge.c -- bench-only C glue for the lazippy confidence audit.
 *
 * The audited competitor C legs live as depth-1 submodules under external/:
 *   - external/7zip   = 7-Zip 25.01's C/LzmaEnc.c + LzmaDec.c + LzFind.c
 *   - external/xz     = xz 5.6.4's liblzma (lzma_raw_* family)
 *   - external/p7zip  = p7zip 16.02's C/LzmaEnc.c + LzmaDec.c + LzFind.c
 *
 * This TU is the single place that touches their C APIs, so the Rust side
 * binds six one-shot functions (src/ffi_anchor.rs). Compiled with
 * `-I external/7zip/C -I external/p7zip/C -I external/xz/src/liblzma/api`
 * plus the objcopy-computed rename step for the p7zip legs (the build
 * script prefixes every externally-defined p7zip symbol with `lz16_` so two
 * SDK generations can link into one bench binary). Everything here is behind
 * the bench-only `ffi-anchor` cargo feature.
 *
 * Flags mirror scripts/encode_census/build_twin.sh: gcc -O2 -DNDEBUG with
 * -DZ7_ST (25.01 single-thread build) and -D_7ZIP_ST (16.02 single-thread).
 * The 7-Zip decode asm leg (Asm/arm64/LzmaDecOpt.S on aarch64) rides
 * -DZ7_LZMA_DEC_OPT like 7zip_gcc_c.mak's GNUC/ARM64 rule.
 */

#include <stddef.h>
#include <stdint.h>

/* ---- 7-Zip 25.01 C legs (unrenamed) ------------------------------------ */

#include "LzmaEnc.h"
#include "LzmaDec.h"
#include "Alloc.h"

/* ---- p7zip 16.02 legs (symbols objcopy-prefixed `lz16_`; the prototypes
 *      the bridge needs are hand-declared, struct layouts transcribed from
 *      external/p7zip/C/{LzmaEnc.h,7zTypes.h}) ---------------------------- */

typedef struct {
  int level;
  uint32_t dictSize;
  uint64_t reduceSize;
  int lc;
  int lp;
  int pb;
  int algo;
  int fb;
  int btMode;
  int numHashBytes;
  uint32_t mc;
  unsigned writeEndMark;
  int numThreads;
} lz16_props;

typedef struct lz16_alloc_s {
  void *(*Alloc)(const struct lz16_alloc_s *p, size_t size);
  void (*Free)(const struct lz16_alloc_s *p, void *address);
} lz16_iszalloc;

extern const lz16_iszalloc lz16_g_Alloc;
extern const lz16_iszalloc lz16_g_BigAlloc;

/* SRes == int; ELzmaFinishMode/ELzmaStatus == int in both SDKs. */
extern int lz16_LzmaEncProps_Init(lz16_props *p);
extern int lz16_LzmaEncode(unsigned char *dest, size_t *destLen,
                           const unsigned char *src, size_t srcLen,
                           const lz16_props *props, unsigned char *propsEncoded,
                           size_t *propsSize, int writeEndMark,
                           const void *progress, const lz16_iszalloc *alloc,
                           const lz16_iszalloc *allocBig);
extern int lz16_LzmaDecode(unsigned char *dest, size_t *destLen,
                           const unsigned char *src, size_t *srcLen,
                           const unsigned char *propData, unsigned propSize,
                           int finishMode, int *status,
                           const lz16_iszalloc *alloc);

/* ---- liblzma (xz 5.6.4) ------------------------------------------------- */

#include "lzma.h"

/* ---- one-shot row functions ---------------------------------------------
 * Every function returns 0 on success, -1 otherwise. Dest buffers come
 * pre-sized from the caller so a bench row never reallocs. */

/* Shared for both C SDKs: encode with the audit's matched settings —
 * level 5 (the SDKs' own level-5 parse class), caller's dict, lc/lp/pb
 * 3/0/2, no end marker. props5 receives the SDK's own 5-byte props blob.
 * fb_override < 0 keeps the SDK's own level-default value; >= 0 replaces
 * it (the comparison-validity legs, e.g. fb 64 = our greedy's nice 96
 * class against their level-5 default 32). */
static int sdk_encode(int which, const uint8_t *src, size_t src_len,
                      uint32_t dict_size, uint8_t *dest, size_t dest_cap,
                      uint8_t *props5, size_t *body_len, int fb_override) {
  size_t dest_len = dest_cap;
  size_t props_size = 5;
  int rc;
  if (which == 0) { /* 7-Zip 25.01 */
    CLzmaEncProps p;
    LzmaEncProps_Init(&p);
    p.level = 5;
    p.dictSize = dict_size;
    p.lc = 3;
    p.lp = 0;
    p.pb = 2;
    p.writeEndMark = 0;
    if (fb_override >= 0) {
      p.fb = fb_override;
    }
    rc = LzmaEncode(dest, &dest_len, src, src_len, &p, props5, &props_size,
                    0, NULL, &g_Alloc, &g_BigAlloc);
  } else { /* p7zip 16.02 */
    lz16_props p;
    lz16_LzmaEncProps_Init(&p);
    p.level = 5;
    p.dictSize = dict_size;
    p.lc = 3;
    p.lp = 0;
    p.pb = 2;
    p.writeEndMark = 0;
    rc = lz16_LzmaEncode(dest, &dest_len, src, src_len, &p, props5,
                         &props_size, 0, NULL, &lz16_g_Alloc,
                         &lz16_g_Alloc);
  }
  if (rc != 0) {
    return -1;
  }
  *body_len = dest_len;
  return 0;
}

int audit_7zip_encode(const uint8_t *src, size_t src_len, uint32_t dict_size,
                      uint8_t *dest, size_t dest_cap, uint8_t *props5,
                      size_t *body_len) {
  return sdk_encode(0, src, src_len, dict_size, dest, dest_cap, props5,
                    body_len, -1);
}

/* The comparison-validity entry point: same row, the 25.01 fast-bytes
 * budget forced to `fb` (the audit's nice_len check at OUR disadvantage
 * classes). */
int audit_7zip_encode_fb(const uint8_t *src, size_t src_len,
                         uint32_t dict_size, uint8_t *dest, size_t dest_cap,
                         uint8_t *props5, size_t *body_len, int fb) {
  return sdk_encode(0, src, src_len, dict_size, dest, dest_cap, props5,
                    body_len, fb);
}

int audit_p7zip_encode(const uint8_t *src, size_t src_len, uint32_t dict_size,
                       uint8_t *dest, size_t dest_cap, uint8_t *props5,
                       size_t *body_len) {
  return sdk_encode(1, src, src_len, dict_size, dest, dest_cap, props5,
                    body_len, -1);
}

/* finishMode=1 (LZMA_FINISH_END) with the dest cap set to the exactly-known
 * uncompressed size: both SDKs return SZ_OK and the full size for
 * marker-less sized streams, the audit's canonical shape. */
static int sdk_decode(int which, const uint8_t *src, size_t src_len,
                      const uint8_t *props5, uint8_t *dest, size_t dest_cap,
                      size_t *out_len) {
  size_t dest_len = dest_cap;
  size_t src_left = src_len;
  int status = 0;
  int rc;
  if (which == 0) {
    rc = LzmaDecode(dest, &dest_len, src, &src_left, props5, 5,
                    1 /* LZMA_FINISH_END */, &status, &g_Alloc);
  } else {
    rc = lz16_LzmaDecode(dest, &dest_len, src, &src_left, props5, 5,
                         1, &status, &lz16_g_Alloc);
  }
  if (rc != 0) {
    return -1;
  }
  *out_len = dest_len;
  return 0;
}

int audit_7zip_decode(const uint8_t *src, size_t src_len,
                      const uint8_t *props5, uint8_t *dest, size_t dest_cap,
                      size_t *out_len) {
  return sdk_decode(0, src, src_len, props5, dest, dest_cap, out_len);
}

int audit_p7zip_decode(const uint8_t *src, size_t src_len,
                       const uint8_t *props5, uint8_t *dest, size_t dest_cap,
                       size_t *out_len) {
  return sdk_decode(1, src, src_len, props5, dest, dest_cap, out_len);
}

/* liblzma raw LZMA1, one-shot: the preset supplies the engine's own
 * preset-6 parse parameters (nice_len/depth/mf/mode); dict/lc/lp/pb are
 * overridden to the audit's matched rows. */
int audit_xz_encode(const uint8_t *src, size_t src_len, uint32_t dict_size,
                    uint8_t *dest, size_t dest_cap, uint8_t *props5,
                    size_t *body_len) {
  lzma_options_lzma opts;
  lzma_filter filters[2];
  lzma_stream strm = LZMA_STREAM_INIT;
  size_t body;
  if (lzma_lzma_preset(&opts, 6) != LZMA_OK) {
    return -1;
  }
  opts.dict_size = dict_size;
  opts.lc = 3;
  opts.lp = 0;
  opts.pb = 2;
  filters[0].id = LZMA_FILTER_LZMA1;
  filters[0].options = &opts;
  filters[1].id = LZMA_VLI_UNKNOWN;
  filters[1].options = NULL;

  if (lzma_raw_encoder(&strm, filters) != LZMA_OK) {
    lzma_end(&strm);
    return -1;
  }
  strm.next_in = src;
  strm.avail_in = src_len;
  strm.next_out = dest;
  strm.avail_out = dest_cap;
  if (lzma_code(&strm, LZMA_FINISH) != LZMA_STREAM_END) {
    lzma_end(&strm);
    return -1;
  }
  body = dest_cap - strm.avail_out;
  lzma_end(&strm);
  *body_len = body;
  /* 7z-style 5-byte props blob for the round-trip receipt: 93 = lc3/lp0/pb2 */
  props5[0] = 93;
  props5[1] = (uint8_t)(dict_size & 0xff);
  props5[2] = (uint8_t)((dict_size >> 8) & 0xff);
  props5[3] = (uint8_t)((dict_size >> 16) & 0xff);
  props5[4] = (uint8_t)((dict_size >> 24) & 0xff);
  return 0;
}

int audit_xz_decode(const uint8_t *src, size_t src_len, const uint8_t *props5,
                    uint8_t *dest, size_t dest_cap, size_t *out_len) {
  lzma_options_lzma opts;
  lzma_filter filters[2];
  size_t in_pos = 0;
  size_t out_pos = 0;
  unsigned pbByte = props5[0];
  unsigned lc = pbByte % 9;
  unsigned rest = pbByte / 9;
  unsigned lp = rest % 5;
  unsigned pb = rest / 5;
  uint32_t dict = (uint32_t)props5[1] | ((uint32_t)props5[2] << 8) |
                  ((uint32_t)props5[3] << 16) | ((uint32_t)props5[4] << 24);
  if (lzma_lzma_preset(&opts, 6) != LZMA_OK) {
    return -1;
  }
  opts.dict_size = dict == 0 ? (1u << 23) : dict;
  opts.lc = lc;
  opts.lp = lp;
  opts.pb = pb;
  filters[0].id = LZMA_FILTER_LZMA1;
  filters[0].options = &opts;
  filters[1].id = LZMA_VLI_UNKNOWN;
  filters[1].options = NULL;
  /* LZMA_OK and LZMA_STREAM_END are both success returns of
   * lzma_raw_buffer_decode; anything else is a decode failure. */
  lzma_ret ret = lzma_raw_buffer_decode(filters, NULL, src, &in_pos, src_len,
                                        dest, &out_pos, dest_cap);
  if (ret != LZMA_OK && ret != LZMA_STREAM_END) {
    return -1;
  }
  *out_len = out_pos;
  return 0;
}
