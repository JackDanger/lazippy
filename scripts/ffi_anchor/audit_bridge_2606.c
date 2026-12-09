/* audit_bridge_2606.c -- ffi_anchor bridge for the 7-Zip 26.06 pin check.
 *
 * The confidence audit pinned 7-Zip 25.01 (external/7zip) but the family
 * census oracle pins 26.06 (d3296e3). This TU binds the vendored 26.06
 * legs exactly like audit_bridge.c binds the 25.01 ones, with every
 * externally-defined 26.06 symbol objcopy-prefixed `z726_` (build.rs
 * builds the rename map the same way it does for the p7zip legs) so both
 * SDK generations share one bench binary. Bench-only, behind the
 * `ffi-anchor` cargo feature; the production path never links these.
 *
 * Build recipe == audit_bridge.c's: gcc -O2 -DNDEBUG with -DZ7_ST
 * (single thread) and, on aarch64, the decode asm leg riding
 * -DZ7_LZMA_DEC_OPT + Asm/arm64/LzmaDecOpt.S — the same flags
 * 7zip_gcc_c.mak and scripts/encode_census/build_twin.sh use, applied to
 * the 26.06 tree.
 */

#include <stddef.h>
#include <stdint.h>

/* 26.06's own headers supply the struct layouts (CLzmaEncProps, ISzAlloc,
 * ELzmaStatus...); every *function* symbol is the objcopy-renamed
 * `z726_` form, so the declarations below carry that prefix. */
#include "LzmaEnc.h"
#include "LzmaDec.h"

extern int z726_LzmaEncProps_Init(CLzmaEncProps *p);
extern int z726_LzmaEncode(unsigned char *dest, size_t *destLen,
                           const unsigned char *src, size_t srcLen,
                           const CLzmaEncProps *props,
                           unsigned char *propsEncoded, size_t *propsSize,
                           int writeEndMark, void *progress,
                           const ISzAlloc *alloc, const ISzAlloc *allocBig);
extern int z726_LzmaDecode(unsigned char *dest, size_t *destLen,
                           const unsigned char *src, size_t *srcLen,
                           const unsigned char *propData, unsigned propSize,
                           int finishMode, int *status, const ISzAlloc *alloc);
extern const ISzAlloc z726_g_Alloc;
extern const ISzAlloc z726_g_BigAlloc;

/* Encode with the audit's matched settings: level 5, caller's dict,
 * lc/lp/pb = 3/0/2, no end marker — identical to the 25.01 sdk_encode
 * body in audit_bridge.c. fb_override >= 0 replaces the SDK's own level-5
 * fast-bytes value (the comparison-validity legs). Returns 0 on success,
 * -1 otherwise. */
static int z726_encode(const uint8_t *src, size_t src_len, uint32_t dict_size,
                       uint8_t *dest, size_t dest_cap, uint8_t *props5,
                       size_t *body_len, int fb_override) {
  size_t dest_len = dest_cap;
  size_t props_size = 5;
  CLzmaEncProps p;
  z726_LzmaEncProps_Init(&p);
  p.level = 5;
  p.dictSize = dict_size;
  p.lc = 3;
  p.lp = 0;
  p.pb = 2;
  p.writeEndMark = 0;
  if (fb_override >= 0) {
    p.fb = fb_override;
  }
  int rc = z726_LzmaEncode(dest, &dest_len, src, src_len, &p, props5,
                           &props_size, 0, NULL, &z726_g_Alloc,
                           &z726_g_BigAlloc);
  if (rc != 0) {
    return -1;
  }
  *body_len = dest_len;
  return 0;
}

int audit_7zip26_encode(const uint8_t *src, size_t src_len,
                        uint32_t dict_size, uint8_t *dest, size_t dest_cap,
                        uint8_t *props5, size_t *body_len) {
  return z726_encode(src, src_len, dict_size, dest, dest_cap, props5,
                     body_len, -1);
}

/* The comparison-validity entry point: same row, the 26.06 fast-bytes
 * budget forced to `fb`. */
int audit_7zip26_encode_fb(const uint8_t *src, size_t src_len,
                           uint32_t dict_size, uint8_t *dest,
                           size_t dest_cap, uint8_t *props5,
                           size_t *body_len, int fb) {
  return z726_encode(src, src_len, dict_size, dest, dest_cap, props5,
                     body_len, fb);
}

/* finishMode=1 (LZMA_FINISH_END) with the dest cap set to the
 * exactly-known uncompressed size: the audit's canonical marker-less
 * sized shape, same contract the 25.01 bridge documents. */
int audit_7zip26_decode(const uint8_t *src, size_t src_len,
                        const uint8_t *props5, uint8_t *dest, size_t dest_cap,
                        size_t *out_len) {
  size_t dest_len = dest_cap;
  size_t src_left = src_len;
  int status = 0;
  int rc = z726_LzmaDecode(dest, &dest_len, src, &src_left, props5, 5,
                           1 /* LZMA_FINISH_END */, &status, &z726_g_Alloc);
  if (rc != 0) {
    return -1;
  }
  *out_len = dest_len;
  return 0;
}
