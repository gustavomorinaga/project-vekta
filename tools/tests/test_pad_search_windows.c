/* Patch 4028 on Windows: SDL's search for controllers runs on a thread of its own, and SDL's message windows belong to
 * that thread. DirectInput needs one of them to open a controller, and a message sent to a window waits for its owner:
 * so after the search the windows are still there, and the thread answers for them.
 * Run by tools/wine-host-tests.sh with the real SDL2.dll. No controller, no window on the screen. */
#define SDL_MAIN_HANDLED
#include "cellPad.c"   /* from the patched tree, -I $PS3RECOMP_DIR/libs/input */

uint8_t* vm_base;
uint32_t ppu_vm_size;
int g_resv_store_active;
uint32_t g_ww_lo, g_ww_hi;
void ppu_resv_break_store(uint64_t a) { (void)a; }
void ps3_ww_report_inline(uint32_t a, uint64_t v, int w) { (void)a; (void)v; (void)w; }
int spu_coh_is_reserved(uint32_t a) { (void)a; return 0; }
void spu_coh_notify_write(uint32_t a) { (void)a; }
void spu_lockline_lock(void) {}
void spu_lockline_unlock(void) {}
u32 cellGcm_flip_request_count(void) { return 0; }

#define CHECK(c) do { if (!(c)) { fprintf(stderr, "FAIL line %d: %s\n", __LINE__, #c); return 1; } } while (0)

int main(void)
{
    vm_base = calloc(1, 0x10000);
    CHECK(vm_base && cellPadInit(7) == CELL_OK);
    for (int i = 0; i < 3000 && !__atomic_load_n(&s_sdl_found, __ATOMIC_ACQUIRE); i++) Sleep(10);   /* a slow machine */
    CHECK(__atomic_load_n(&s_sdl_found, __ATOMIC_ACQUIRE));
    static const char* const cls[] = { "SDLHelperWindowInputCatcher", "SDL_HIDAPI_DEVICE_DETECTION" };
    for (int i = 0; i < 2; i++) {
        const HWND w = FindWindowExA(HWND_MESSAGE, NULL, cls[i], NULL);
        CHECK(w != NULL);
        CHECK(GetWindowThreadProcessId(w, NULL) != GetCurrentThreadId());   /* else this test proves nothing */
        DWORD_PTR r;
        CHECK(SendMessageTimeoutA(w, WM_NULL, 0, 0, SMTO_NORMAL, 5000, &r));
    }
    CHECK(cellPadEnd() == CELL_OK);
    puts("ok: the search thread keeps SDL's windows and answers their messages");
    return 0;
}
