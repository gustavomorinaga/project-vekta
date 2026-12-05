/* Patch 2106 (#209): rsx_vk_wsi.h reads a whole surface format list of any length, and says who closes the window.
 * Built and run by test_vk_wsi.sh. */
#include <assert.h>
#include <stdio.h>
#include <string.h>
#include "rsx_vk_wsi.h"

typedef struct { uint32_t fmt, cs; } pair;   /* the layout of VkSurfaceFormatKHR */

/* A fake surface with `total` pairs; `grow` pairs more appear after the first count, once. */
typedef struct { uint32_t total, grow, calls; int fail; } surf;

static int fake_get(void* ctx, uint32_t* n, void* out)
{
    surf* s = (surf*)ctx;
    s->calls++;
    if (s->fail) return s->fail;
    if (!out) { *n = s->total; if (s->grow) { s->total += s->grow; s->grow = 0; } return 0; }
    uint32_t k = *n < s->total ? *n : s->total;
    for (uint32_t i = 0; i < k; i++) ((pair*)out)[i] = (pair){ 100 + i, i % 3 };
    *n = k;
    return k < s->total ? RSX_VK_ENUM_INCOMPLETE : 0;
}

int main(void)
{
    uint32_t n; int r;
    /* More than 64 pairs, as the Steam Deck's Wayland surface lists: all of them, no failure. */
    surf big = { 130, 0, 0, 0 };
    pair* p = (pair*)rsx_vk_enum_all(fake_get, &big, sizeof(pair), &n, &r);
    assert(p && r == 0 && n == 130);
    assert(p[0].fmt == 100 && p[129].fmt == 229);   /* the last entry is there */
    free(p);
    /* The list grew between the count and the fill (VK_INCOMPLETE): asked again, the longer list. */
    surf grow = { 10, 5, 0, 0 };
    p = (pair*)rsx_vk_enum_all(fake_get, &grow, sizeof(pair), &n, &r);
    assert(p && r == 0 && n == 15 && grow.calls == 4);
    free(p);
    /* Empty: NULL, no error. A real failure: NULL with its result. */
    surf none = { 0, 0, 0, 0 };
    assert(!rsx_vk_enum_all(fake_get, &none, sizeof(pair), &n, &r) && r == 0 && n == 0);
    surf bad = { 4, 0, 0, -3 };   /* VK_ERROR_INITIALIZATION_FAILED */
    assert(!rsx_vk_enum_all(fake_get, &bad, sizeof(pair), &n, &r) && r == -3 && n == 0);
    /* Who closes the window. */
    assert(rsx_vk_drop_hands_off(1, 0) == 1);   /* its own thread, called from the frame loop: hand off */
    assert(rsx_vk_drop_hands_off(1, 1) == 0);   /* on the window's thread itself */
    assert(rsx_vk_drop_hands_off(0, 0) == 0);   /* PS3RECOMP_VK_WINDOW_THREAD=0, or not open yet */
    puts("test_vk_wsi: ok");
    return 0;
}
