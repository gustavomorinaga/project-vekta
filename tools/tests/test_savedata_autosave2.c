/* Patch 3042: cellSaveDataAutoSave2 mapped the game's dirName to a host pointer and passed that on to
 * cellSaveDataAutoSave, which mapped it again. With the guest space reserved below 4 GiB (as Windows did for a
 * player of the European edition, issue #219) the host pointer was read as a guest address: AutoSave saw an empty
 * name and wrote the save into savedata/ itself, where AutoLoad2 never looks. Here the guest space is mapped low on
 * purpose and AutoSave must still see the game's name. No game data, no GPU; links cellSaveData.c with stubs. */
#define _GNU_SOURCE
#include <stdint.h>
#include <stdio.h>
#include <stdlib.h>
#include <string.h>
#include <sys/mman.h>
#include <unistd.h>

uint8_t* vm_base;
uint32_t ppu_vm_size;
void* g_ps3_guest_caller;
int g_resv_store_active;
uint32_t g_ww_lo, g_ww_hi;
void ppu_resv_break_store(uint64_t ea) { (void)ea; }
void spu_lockline_lock(void) {}
void spu_lockline_unlock(void) {}
void spu_coh_notify_write(uint32_t addr) { (void)addr; }
int ps3_hle_register_ctx(uint32_t nid, void* fn) { (void)nid; (void)fn; return 0; }
void ps3_ww_report_inline(uint32_t ea) { (void)ea; }

int32_t cellSaveDataAutoSave2(uint32_t version, const char* dirName, uint32_t errDialog, void* setBuf,
                              void* funcStat, void* funcFile, uint32_t container, void* userdata);

#define LOW_BASE 0x10000000ull   /* the guest space starts at 256 MiB */
#define SPAN     0x40000000ull   /* 1 GiB: a second mapping of a host pointer still lands inside, on zeros */
#define DIR_EA   0x00800000u

int main(void)
{
    void* m = mmap((void*)LOW_BASE, SPAN, PROT_READ | PROT_WRITE,
                   MAP_PRIVATE | MAP_ANONYMOUS | MAP_NORESERVE | MAP_FIXED_NOREPLACE, -1, 0);
    if (m != (void*)LOW_BASE) { fprintf(stderr, "FAIL: could not map the guest space at 0x%llx\n", LOW_BASE); return 1; }
    vm_base = m;
    ppu_vm_size = (uint32_t)SPAN;
    strcpy((char*)vm_base + DIR_EA, "NPEA00418");

    const char* tmp = getenv("TMPDIR");
    char log[1024];
    snprintf(log, sizeof log, "%s/autosave2_XXXXXX", tmp && *tmp ? tmp : ".");
    int fd = mkstemp(log);
    if (fd < 0) { perror("FAIL: mkstemp"); return 1; }
    fflush(stdout);
    int saved = dup(1);
    dup2(fd, 1);
    /* no setBuf: AutoSave names the directory it was given and returns ERROR_PARAM before touching the disk */
    int32_t r = cellSaveDataAutoSave2(0, (const char*)(uintptr_t)DIR_EA, 0, NULL, (void*)1, NULL, 0, NULL);
    fflush(stdout);
    dup2(saved, 1);

    char buf[4096] = {0};
    lseek(fd, 0, SEEK_SET);
    ssize_t n = read(fd, buf, sizeof buf - 1);
    close(fd);
    unlink(log);
    (void)n; (void)r;
    if (!strstr(buf, "AutoSave2(version=0, dir='NPEA00418')")) { fprintf(stderr, "FAIL: AutoSave2 line:\n%s", buf); return 1; }
    if (!strstr(buf, "AutoSave(version=0, dir='NPEA00418')")) {
        fprintf(stderr, "FAIL: AutoSave did not get the game's directory name:\n%s", buf);
        return 1;
    }
    printf("ok   AutoSave2 hands AutoSave the game's directory name with the guest space below 4 GiB\n");
    return 0;
}
