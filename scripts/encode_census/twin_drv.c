/* Encode-census C twin driver: one-shot LzmaEncode at 7zz -mx5 settings
 * (level 5, dict 1 MiB, one thread, no end marker) over each FILE, printing
 * `path unpacked packed wall_ms rc`. Links against 7-Zip's own C sources
 * (not vendored here; see build_twin.sh). Its packed sizes reproduce
 * `7zz a -t7z -m0=lzma -md=1m -mmt=1 -mx=5` byte counts minus the 7z
 * archive header. */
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
    CLzmaEncProps p; LzmaEncProps_Init(&p); p.level=5; p.dictSize=1<<20; p.numThreads=1; p.writeEndMark=0;
    unsigned char props[5]; size_t ps=5; size_t outLen=cap;
    struct timespec t0,t1; clock_gettime(CLOCK_MONOTONIC,&t0);
    int r=LzmaEncode(out,&outLen,in,n,&p,props,&ps,0,NULL,&g_Alloc,&g_Alloc);
    clock_gettime(CLOCK_MONOTONIC,&t1);
    double ms=(t1.tv_sec-t0.tv_sec)*1e3+(t1.tv_nsec-t0.tv_nsec)/1e6;
    printf("%s\t%ld\t%zu\t%.1f\t%d\n",argv[a],n,outLen,ms,r);
    free(in);free(out);
  }
}
