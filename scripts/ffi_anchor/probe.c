/* probe.c -- one-shot diagnostic: the 7-Zip C SDK encodes a small sample,
 * liblzma decodes it; the exact lzma_ret is printed for diagnosis. */
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <stdint.h>

#include "LzmaEnc.h"
#include "LzmaDec.h"
#include "Alloc.h"
#include "lzma.h"

int main(void) {
  enum { N = 32000 };
  uint8_t src[N];
  for (unsigned i = 0; i < N; i++)
    src[i] = (uint8_t)(i * 7 + (i >> 9) * 13);

  uint8_t dest[N + 8192];
  size_t dest_len = sizeof dest;
  uint8_t props[5];
  size_t props_size = 5;
  CLzmaEncProps enc_props;
  LzmaEncProps_Init(&enc_props);
  enc_props.level = 3;
  enc_props.dictSize = 1u << 18;
  enc_props.lc = 3;
  enc_props.lp = 0;
  enc_props.pb = 2;

  SRes res = LzmaEncode(dest, &dest_len, src, N, &enc_props, props,
                        &props_size, 0, NULL, &g_Alloc, &g_BigAlloc);
  printf("7zip encode ret=%d body=%zu props=%02x %02x %02x %02x %02x\n", res,
         dest_len, props[0], props[1], props[2], props[3], props[4]);

  lzma_options_lzma opts;
  lzma_filter filters[2];
  if (lzma_lzma_preset(&opts, 6) != LZMA_OK)
    return 2;
  opts.dict_size = 1u << 18;
  opts.lc = 3;
  opts.lp = 0;
  opts.pb = 2;
  filters[0].id = LZMA_FILTER_LZMA1;
  filters[0].options = &opts;
  filters[1].id = LZMA_VLI_UNKNOWN;
  filters[1].options = NULL;

  uint8_t out[N];
  size_t in_pos = 0;
  size_t out_pos = 0;
  lzma_ret ret = lzma_raw_buffer_decode(filters, NULL, dest, &in_pos, dest_len,
                                        out, &out_pos, N);
  printf("liblzma decode ret=%d in_pos=%zu out_pos=%zu want=%d\n", (int)ret,
         in_pos, out_pos, N);
  printf("match=%d\n", memcmp(out, src, N) == 0);
  return 0;
}
