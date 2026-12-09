/* audit_bridge_58.c -- ffi_anchor bridge for the xz 5.8.x pin check.
 *
 * The confidence audit pinned liblzma 5.6.4 (external/xz). This TU binds
 * the vendored 5.8.5 liblzma (external/xz-584, the 2026-12-03 security
 * release carrying the GHSA-6237-3fq8-r2hg x86-converter revision)
 * exactly like audit_bridge.c binds 5.6.4, with every externally-defined
 * 5.8.5 symbol objcopy-prefixed `xz58_` (build.rs copies the cmake-built
 * liblzma.a and rewrites it) so the two liblzma generations share one
 * bench binary. Bench-only, behind the `ffi-anchor` cargo feature; the
 * production path never links these.
 *
 * The headers included here are 5.8.5's own (struct layouts must be this
 * generation's), while every function call targets the xz58_-renamed
 * symbol. Body == audit_bridge.c's audit_xz_* functions, one symbol
 * prefix apart.
 */

#include <stddef.h>
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>

#include "lzma.h"

extern unsigned char xz58_lzma_lzma_preset(lzma_options_lzma *options,
                                           uint32_t preset);
extern int xz58_lzma_raw_encoder(lzma_stream *strm,
                                 const lzma_filter *filters);
extern int xz58_lzma_raw_buffer_decode(
    const lzma_filter *filters, const void *allocator, const uint8_t *in,
    size_t *in_pos, size_t in_size, uint8_t *out, size_t *out_pos,
    size_t out_size);
extern int xz58_lzma_code(lzma_stream *strm, int action);
extern void xz58_lzma_end(lzma_stream *strm);

/* liblzma 5.8.5, one-shot: raw LZMA1 at preset 6 (its own parse class)
 * with the audit's matched dict/lc/lp/pb overrides, as in the 5.6.4
 * audit_xz_encode body. Returns 0 on success, -1 otherwise. */
int audit_xz58_encode(const uint8_t *src, size_t src_len, uint32_t dict_size,
                      uint8_t *dest, size_t dest_cap, uint8_t *props5,
                      size_t *body_len) {
  lzma_options_lzma opts;
  lzma_filter filters[2];
  lzma_stream strm = LZMA_STREAM_INIT;
  size_t body;
  if (xz58_lzma_lzma_preset(&opts, 6) != 0) {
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

  if (xz58_lzma_raw_encoder(&strm, filters) != LZMA_OK) {
    xz58_lzma_end(&strm);
    return -1;
  }
  strm.next_in = src;
  strm.avail_in = src_len;
  strm.next_out = dest;
  strm.avail_out = dest_cap;
  if (xz58_lzma_code(&strm, LZMA_FINISH) != LZMA_STREAM_END) {
    xz58_lzma_end(&strm);
    return -1;
  }
  body = dest_cap - strm.avail_out;
  xz58_lzma_end(&strm);
  *body_len = body;
  /* 7z-style 5-byte props blob for the round-trip receipt (93 = lc3/lp0/pb2) */
  props5[0] = 93;
  props5[1] = (uint8_t)(dict_size & 0xff);
  props5[2] = (uint8_t)((dict_size >> 8) & 0xff);
  props5[3] = (uint8_t)((dict_size >> 16) & 0xff);
  props5[4] = (uint8_t)((dict_size >> 24) & 0xff);
  return 0;
}

/* lzma_raw_buffer_decode, one call: LZMA_OK/LZMA_STREAM_END both success
 * (the decode-terminates-on-marker receipt carries unchanged). */
int audit_xz58_decode(const uint8_t *src, size_t src_len,
                      const uint8_t *props5, uint8_t *dest, size_t dest_cap,
                      size_t *out_len) {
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
  if (xz58_lzma_lzma_preset(&opts, 6) != 0) {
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
  int ret = xz58_lzma_raw_buffer_decode(filters, NULL, src, &in_pos, src_len,
                                        dest, &out_pos, dest_cap);
  if (ret != LZMA_OK && ret != LZMA_STREAM_END) {
    /* Failure receipt beautifier: what the 5.8.5 generation returned,
     * where it stopped — the decode-terminates-on-marker contract can
     * differ between pins and the grid prints this one line. */
    const char *v = getenv("AUDIT_BRIDGE_DEBUG");
    if (v) {
      fprintf(stderr, "xz58 decode ret=%d in_pos=%zu/%zu out_pos=%zu/%zu\n",
              ret, in_pos, src_len, out_pos, dest_cap);
    }
    return -1;
  }
  *out_len = out_pos;
  return 0;
}
