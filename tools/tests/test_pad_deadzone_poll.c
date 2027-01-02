/* Patch 4029: the SDL backend's poll with pad_set_dead_zones. Off, a frame is the one of before, byte for byte; on,
 * every controller's sticks and triggers go through pad_deadzone.h, and the keyboard's sticks do not.
 *
 * Built by test_pad_deadzone_poll.sh against the patched tree. No controller and no keyboard: the test defines the SDL
 * calls the backend makes (they take precedence over libSDL2's), as test_pad_actions.c does, and puts two controllers
 * in the backend's slots itself. */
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

/* ---- the fake SDL: two controllers' axes and the keyboard ---- */
typedef struct { Sint16 ax[SDL_CONTROLLER_AXIS_MAX]; } FakePad;
static FakePad s_pad[2];
static Uint8 s_keys[SDL_NUM_SCANCODES];
static int s_focus;
int SDL_NumJoysticks(void) { return 0; }
int SDL_PeepEvents(SDL_Event* ev, int n, SDL_eventaction a, Uint32 lo, Uint32 hi) { (void)ev; (void)n; (void)a; (void)lo; (void)hi; return 0; }
Uint32 SDL_WasInit(Uint32 flags) { return flags; }
int SDL_InitSubSystem(Uint32 flags) { (void)flags; return 0; }
const char* SDL_GetError(void) { return "fake"; }
void SDL_GameControllerUpdate(void) {}
SDL_bool SDL_GameControllerGetAttached(SDL_GameController* gc) { return gc ? SDL_TRUE : SDL_FALSE; }
Uint8 SDL_GameControllerGetButton(SDL_GameController* gc, SDL_GameControllerButton b) { (void)gc; (void)b; return 0; }
Sint16 SDL_GameControllerGetAxis(SDL_GameController* gc, SDL_GameControllerAxis a) { return ((FakePad*)gc)->ax[a]; }
const Uint8* SDL_GetKeyboardState(int* n) { if (n) *n = SDL_NUM_SCANCODES; return s_keys; }
SDL_Window* SDL_GetKeyboardFocus(void) { return s_focus ? (SDL_Window*)&s_keys : NULL; }
SDL_Window* SDL_GetMouseFocus(void) { return NULL; }
Uint32 SDL_GetMouseState(int* x, int* y) { if (x) *x = 0; if (y) *y = 0; return 0; }
SDL_bool SDL_GetRelativeMouseMode(void) { return SDL_FALSE; }
int SDL_SetRelativeMouseMode(SDL_bool on) { (void)on; return 0; }
Uint32 SDL_GetRelativeMouseState(int* x, int* y) { if (x) *x = 0; if (y) *y = 0; return 0; }

static int fails;
static void check(int ok, const char* what)
{
    printf("%s %s\n", ok ? "ok  " : "FAIL", what);
    if (!ok) fails++;
}
static void plug(void)   /* both controllers in the slots the backend opens them in */
{
    for (int i = 0; i < 2; i++) s_sdl_controllers[i] = (SDL_GameController*)&s_pad[i];
}
static void poll(void) { usleep((PAD_POLL_INTERVAL_MS + 2) * 1000); pad_poll_backend(); }
static void axes(int p, int lx, int ly, int rx, int ry, int l2, int r2)
{
    const Sint16 v[] = { (Sint16)lx, (Sint16)ly, (Sint16)rx, (Sint16)ry, (Sint16)l2, (Sint16)r2 };
    memcpy(s_pad[p].ax, v, sizeof v);   /* SDL_CONTROLLER_AXIS_LEFTX, LEFTY, RIGHTX, RIGHTY, TRIGGERLEFT, TRIGGERRIGHT */
}

/* The bytes cellPad gave before the patch for these axes */
static int as_before(const PadHostState* h, const FakePad* f)
{
    u16 btns = 0;
    if (f->ax[4] > 3000) btns |= CELL_PAD_CTRL_L2;
    if (f->ax[5] > 3000) btns |= CELL_PAD_CTRL_R2;
#define STICK(i) (u8)(((f->ax[i] + 32768) * 255) / 65535)
    return h->connected && h->buttons == btns && h->analog_lx == STICK(0) && h->analog_ly == STICK(1) &&
           h->analog_rx == STICK(2) && h->analog_ry == STICK(3) &&
           h->trigger_l2 == (u8)((f->ax[4] * 255) / 32767) && h->trigger_r2 == (u8)((f->ax[5] * 255) / 32767);
#undef STICK
}
static int sweep_as_before(void)
{
    static const int v[] = { -32768, -20000, -6000, -4368, -300, -1, 0, 1, 300, 4368, 6000, 20000, 32767 };
    static const int t[] = { 0, 1, 2999, 3000, 3001, 9000, 32767 };
    int ok = 1;
    for (unsigned i = 0; i < sizeof v / sizeof *v; i++) {
        axes(0, v[i], v[(i + 3) % 13], v[(i + 5) % 13], v[(i + 7) % 13], t[i % 7], t[(i + 2) % 7]);
        axes(1, v[(i + 1) % 13], v[(i + 9) % 13], v[i], v[(i + 4) % 13], t[(i + 1) % 7], t[(i + 4) % 7]);
        poll();
        ok &= as_before(&s_host_state[0], &s_pad[0]) && as_before(&s_host_state[1], &s_pad[1]);
    }
    return ok;
}

int main(void)
{
    /* W is the left stick up, one fixed key for the keyboard's part */
    char path[] = "/tmp/pad_deadzone_XXXXXX";
    const int fd = mkstemp(path);
    FILE* f = fdopen(fd, "w");
    if (!f) return 2;
    fputs("LS_UP = W\n", f);
    fclose(f);
    setenv("PAD_KEYMAP", path, 1);
    setenv("PAD_MERGE", "0", 1);   /* one port for each controller */
    pad_poll_backend();            /* the backend's own start, without a controller */
    plug();

    check(sweep_as_before(), "never set: both ports as before");
    pad_set_dead_zones(13, 9);
    check(sweep_as_before(), "set below the game's own zones: as before");

    const PadHostState* p0 = &s_host_state[0];
    const PadHostState* p1 = &s_host_state[1];
    axes(0, 6000, 0, 0, -6000, 3001, 0);
    axes(1, 0, 6000, -6000, 0, 0, 3001);
    pad_set_dead_zones(0, 0); poll();
    check(p0->analog_lx == 150 && p1->analog_ly == 150 && p0->analog_ry == 104 && p1->analog_rx == 104, "off: a worn stick moves");
    check((p0->buttons & CELL_PAD_CTRL_L2) && (p1->buttons & CELL_PAD_CTRL_R2), "off: L2 and R2 from 3001");

    pad_set_dead_zones(20, 30); poll();
    check(p0->analog_lx == 127 && p0->analog_ry == 127 && p1->analog_ly == 127 && p1->analog_rx == 127,
          "20 %: centred, both sticks of both controllers");
    check(p0->buttons == 0 && p0->trigger_l2 == 0 && p1->buttons == 0 && p1->trigger_r2 == 0, "30 %: no press, no analog value");

    axes(0, 32767, 0, 0, -32768, 9830, 9831);
    axes(1, 6600, 0, 32767, 0, 32767, 0); poll();
    check(p0->analog_lx == 255 && p0->analog_ry == 0 && p1->analog_rx == 255, "20 %: full tilt is full");
    check(p1->analog_lx == pad_sdl_axis_to_u8(4418), "20 %: outside the zone, from the game's own");
    check(p0->buttons == CELL_PAD_CTRL_R2 && p0->trigger_l2 == 0 && p0->trigger_r2 == pad_sdl_trigger_to_u8(9831),
          "30 %: a press from 9831, with the value of before");
    check(p1->buttons == CELL_PAD_CTRL_L2 && p1->trigger_l2 == 255, "30 %: a full pull");

    axes(0, 6000, 0, 0, 0, 0, 0); axes(1, 0, 0, 0, 0, 0, 0);
    pad_set_dead_zones(40, 70);
    s_focus = 1; s_keys[SDL_SCANCODE_W] = 1; poll();
    check(p0->analog_ly == 0 && p0->analog_lx == 127, "40 %: the keyboard's stick keeps its full value");
    s_keys[SDL_SCANCODE_W] = 0; s_focus = 0;

    pad_set_dead_zones(0, 0);
    check(sweep_as_before(), "off again: as before");

    unlink(path);
    printf("test_pad_deadzone_poll: %s\n", fails ? "FAIL" : "ok");
    return fails != 0;
}
