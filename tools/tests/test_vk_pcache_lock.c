/* Patch 2107 (#208): rsx_vk_pcache_lock.h keeps the pipelines.bin saver from reading the pipeline cache while a
 * pipeline is built into it, without builds waiting on one another. Built and run by test_vk_pcache_lock.sh. */
#include <assert.h>
#include <pthread.h>
#include <stdio.h>
#include <time.h>
#include "rsx_vk_pcache_lock.h"

static rsx_vk_pcache_lock_t L = RSX_VK_PCACHE_LOCK_INIT;
static volatile int built;

static void* build(void* a)
{
    (void)a;
    rsx_vk_pcache_build_begin(&L);
    __atomic_store_n(&built, 1, __ATOMIC_RELEASE);
    rsx_vk_pcache_build_end(&L);
    return NULL;
}

static void nap_ms(int ms) { struct timespec t = { 0, ms * 1000000L }; nanosleep(&t, NULL); }

int main(void)
{
    int dirty = 0;
    /* Nothing changed: no save, lock untouched. */
    assert(!rsx_vk_pcache_save_begin(&L, &dirty));
    /* A build is running (the MLAA thread, a graphics pipeline): the saver skips the round, the change stays marked. */
    dirty = 1;
    rsx_vk_pcache_build_begin(&L);
    assert(!rsx_vk_pcache_save_begin(&L, &dirty) && dirty == 1);
    /* A second build at the same time does not wait for the first. */
    pthread_t th;
    assert(pthread_create(&th, NULL, build, NULL) == 0);
    for (int i = 0; i < 200 && !__atomic_load_n(&built, __ATOMIC_ACQUIRE); i++) nap_ms(5);
    assert(built == 1);
    pthread_join(th, NULL);
    rsx_vk_pcache_build_end(&L);
    /* No build: the saver takes it and clears the mark. */
    assert(rsx_vk_pcache_save_begin(&L, &dirty) && dirty == 0);
    /* While the saver reads, a build waits for it. */
    built = 0;
    assert(pthread_create(&th, NULL, build, NULL) == 0);
    nap_ms(100);
    assert(built == 0);
    rsx_vk_pcache_read_end(&L);
    pthread_join(th, NULL);
    assert(built == 1);
    /* Released: nothing changed since, so no save; a new change saves again. */
    assert(!rsx_vk_pcache_save_begin(&L, &dirty));
    dirty = 1;
    assert(rsx_vk_pcache_save_begin(&L, &dirty) && dirty == 0);
    rsx_vk_pcache_read_end(&L);
    puts("test_vk_pcache_lock: ok");
    return 0;
}
