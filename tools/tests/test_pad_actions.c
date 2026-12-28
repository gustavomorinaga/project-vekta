/* Patch 4026: targets the title names itself (pad_keymap_actions) are bound by the key map file, press no pad button,
 * and pad_actions_take() returns each press once: not again while held, not while a menu has the pointer.
 *
 * Built by test_pad_actions.sh against the patched tree. No window and no keyboard: the test defines the SDL calls the
 * backend makes (they take precedence over libSDL2's), as test_pad_mouse_drop.c does. */
#define SDL_MAIN_HANDLED
#include "cellPad.c"   /* from the patched tree, -I $PS3RECOMP_DIR/libs/input */
#include <stdio.h>
#include <sys/mman.h>
#include <unistd.h>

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

/* ---- the fake SDL: a focus flag, relative mode and the motion SDL has counted ---- */
static Uint8 s_keys[SDL_NUM_SCANCODES];
static int s_focus, s_rel, s_mdx, s_mdy;
int SDL_NumJoysticks(void) { return 0; }
int SDL_PeepEvents(SDL_Event* ev, int n, SDL_eventaction a, Uint32 lo, Uint32 hi) { (void)ev; (void)n; (void)a; (void)lo; (void)hi; return 0; }
Uint32 SDL_WasInit(Uint32 flags) { return flags; }
int SDL_InitSubSystem(Uint32 flags) { (void)flags; return 0; }
const char* SDL_GetError(void) { return "fake"; }
void SDL_GameControllerUpdate(void) {}
const Uint8* SDL_GetKeyboardState(int* n) { if (n) *n = SDL_NUM_SCANCODES; return s_keys; }
SDL_Window* SDL_GetKeyboardFocus(void) { return s_focus ? (SDL_Window*)&s_keys : NULL; }
SDL_Window* SDL_GetMouseFocus(void) { return NULL; }
Uint32 SDL_GetMouseState(int* x, int* y) { if (x) *x = 0; if (y) *y = 0; return 0; }
SDL_bool SDL_GetRelativeMouseMode(void) { return s_rel ? SDL_TRUE : SDL_FALSE; }
int SDL_SetRelativeMouseMode(SDL_bool on) { s_rel = on; return 0; }
Uint32 SDL_GetRelativeMouseState(int* x, int* y)
{
    if (x) *x = s_mdx;
    if (y) *y = s_mdy;
    s_mdx = s_mdy = 0;
    return 0;
}

static int fails;
static void poll(void) { usleep((PAD_POLL_INTERVAL_MS + 2) * 1000); pad_poll_backend(); }
static void expect(unsigned want, const char* what)
{
    const unsigned got = pad_actions_take();
    if (got != want) { fprintf(stderr, "FAIL: %s: %x, want %x\n", what, got, want); fails++; }
    else printf("ok   %s\n", what);
}

int main(void)
{
    char path[] = "/tmp/pad_actions_XXXXXX";
    const int fd = mkstemp(path);
    FILE* f = fdopen(fd, "w");
    if (!f) return 2;
    fputs("CROSS = E\nWEAPON1 = 1 # first\nWEAPON2 = 2, F\nWEAPON3 =\nOTHER = 4\n", f);
    fclose(f);
    setenv("PAD_KEYMAP", path, 1);
    static const char* const names[] = { "WEAPON1", "WEAPON2", "WEAPON3" };
    pad_keymap_actions(names, 3);
    s_focus = s_rel = 1;

    poll(); expect(0, "nothing pressed");
    s_keys[SDL_SCANCODE_1] = 1; poll();
    if (s_host_state[0].buttons) { fprintf(stderr, "FAIL: 1 pressed a pad button\n"); fails++; }
    s_keys[SDL_SCANCODE_1] = 0; poll();
    expect(1, "a tap between two reads of the title is kept");
    s_keys[SDL_SCANCODE_F] = 1; poll(); expect(2, "the second input of a target");
    poll(); poll(); expect(0, "held: counted once");
    s_keys[SDL_SCANCODE_F] = 0; poll();
    s_keys[SDL_SCANCODE_2] = 1; poll(); expect(2, "pressed again");
    s_keys[SDL_SCANCODE_2] = 0; poll();
    s_keys[SDL_SCANCODE_3] = s_keys[SDL_SCANCODE_4] = 1; poll(); expect(0, "a target left empty, and an unknown one");
    s_keys[SDL_SCANCODE_3] = s_keys[SDL_SCANCODE_4] = 0; poll();
    s_keys[SDL_SCANCODE_E] = 1; poll(); expect(0, "a pad button is no action");
    if (s_host_state[0].buttons != CELL_PAD_CTRL_CROSS) { fprintf(stderr, "FAIL: E is not Cross\n"); fails++; }
    s_keys[SDL_SCANCODE_E] = 0; poll();

    g_pad_mouse_ui = 1; s_keys[SDL_SCANCODE_1] = 1; poll(); expect(0, "pressed in a menu");
    g_pad_mouse_ui = 0; poll(); expect(0, "still held as the menu closes");
    s_keys[SDL_SCANCODE_1] = 0; poll();
    s_keys[SDL_SCANCODE_1] = 1; poll(); expect(1, "back in play");

    unlink(path);
    if (fails) return 1;
    puts("test_pad_actions: ok");
    return 0;
}
