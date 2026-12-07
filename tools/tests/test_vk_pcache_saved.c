/* Patch 2108 (rsx_vk_pcache_saved.h): the pipelines.bin saver skips a blob the file already holds, and writes one
 * that changed in size or in content. */
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include "rsx_vk_pcache_saved.h"

static int fails;
#define EXPECT(c) do { if (!(c)) { fprintf(stderr, "FAIL: %s\n", #c); fails++; } } while (0)

int main(void)
{
    const size_t n = 8u << 20;   /* the size seen on VADER */
    unsigned char* a = malloc(n);
    if (!a) return 1;
    for (size_t i = 0; i < n; i++) a[i] = (unsigned char)(i * 2654435761u >> 13);
    rsx_vk_pcache_saved_t s = { 0, 0 };
    uint64_t h;

    EXPECT(!rsx_vk_pcache_same(&s, a, n, &h));   /* nothing known: written */
    rsx_vk_pcache_saved_set(&s, n, h);
    uint64_t h2;
    EXPECT(rsx_vk_pcache_same(&s, a, n, &h2));    /* the same bytes again (driver-cache hits): skipped */
    EXPECT(h2 == h);
    a[n / 2] ^= 1;                                /* same size, one byte changed: written */
    EXPECT(!rsx_vk_pcache_same(&s, a, n, &h2));
    a[n / 2] ^= 1;
    EXPECT(!rsx_vk_pcache_same(&s, a, n - 1, &h2));   /* another size: written */
    rsx_vk_pcache_saved_t empty = { 0, 0 };
    EXPECT(!rsx_vk_pcache_same(&empty, "", 0, &h2));  /* a zero size is never "same" */
    /* FNV-1a 64 reference values */
    EXPECT(rsx_vk_pcache_hash("", 0) == 0xcbf29ce484222325ull);
    EXPECT(rsx_vk_pcache_hash("a", 1) == 0xaf63dc4c8601ec8cull);
    free(a);
    if (fails) return 1;
    puts("test_vk_pcache_saved: ok");
    return 0;
}
