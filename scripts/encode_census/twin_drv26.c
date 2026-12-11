/* Encode-campaign C-leg driver for the vendored 26.06 SDK: one-shot
 * LzmaEncode at the audit's matched setting (level 5, dict 8 MiB, one
 * thread, no end marker) per FILE, printing `path unpacked packed wall_ms
 * rc` — the same row shape as twin_drv.c, so a paired run's walls read
 * side by side. Links against external/7zip-2606/C (already vendored;
 * build_twin26.sh compiles it). */
#include <stdio.h>
#include <stdlib.h>
#include <time.h>
#include "LzmaEnc.h"
#include "Alloc.h"
int main(int argc,char**argv){
  for(int a=1;a<argc;a++){
    FILE*f=fopen(argv[a],"rb"); fseek(f,0,SEEK_END); long n=ftell(f); fseek(f,0,SEEK_SET);
    unsigned char*in=malloc(n); if(fread(in,1,n,f)!=(size_t)n) return 1; fclose(f);
    size_t cap=n+n/2+1024; unsigned char*out=malloc(cap);
    CLzmaEncProps p; LzmaEncProps_Init(&p); p.level=5; p.dictSize=8<<20; p.numThreads=1; p.writeEndMark=0;
    unsigned char props[5]; size_t ps=5; size_t outLen=cap;
    struct timespec t0,t1; clock_gettime(CLOCK_MONOTONIC,&t0);
    int r=LzmaEncode(out,&outLen,in,n,&p,props,&ps,0,NULL,&g_Alloc,&g_Alloc);
    clock_gettime(CLOCK_MONOTONIC,&t1);
    double ms=(t1.tv_sec-t0.tv_sec)*1e3+(t1.tv_nsec-t0.tv_nsec)/1e6;
    printf("%s\t%ld\t%zu\t%.1f\t%d\n",argv[a],n,outLen,ms,r);
    free(in);free(out);
  }
}
