/* Patch 4028: a USB device that does not answer makes SDL's search for controllers (SDL_InitSubSystem) take 15 s and
 * more on Windows. The title must go on meanwhile: cellPadInit and every other cellPad call return, the keyboard is
 * port 0, no SDL joystick call is made (SDL holds its joystick lock during the search, so it would wait), and the
 * controllers are there once the search has ended.
 *
 * The SDL here is a made-up one whose search ends when the test says so, or after FAKE_LIMIT_S without the patch.
 * Run by test_pad_slow_search.sh, once for each argument: slow, quick, exit. */
#define SDL_MAIN_HANDLED
#include "cellPad.c"   /* from the patched tree, -I $PS3RECOMP_DIR/libs/input */
#include <pthread.h>
#include <sys/mman.h>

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

#define CHECK(c) do { if (!(c)) { fprintf(stderr, "FAIL line %d: %s\n", __LINE__, #c); _exit(1); } } while (0)

/* ---- the made-up SDL: two controllers, X (Square) held on the first --------------------------------------------- */
#define FAKE_LIMIT_S 5
static pthread_mutex_t s_mx = PTHREAD_MUTEX_INITIALIZER;
static pthread_cond_t  s_cv = PTHREAD_COND_INITIALIZER;
static int s_release;      /* the search may end */
static int s_searching;    /* it runs: SDL's joystick lock is held */
static int s_inited, s_init_calls;
static char s_auto[4] = "";   /* SDL_HINT_AUTO_UPDATE_JOYSTICKS */
static int s_pads[2];

static void joystick_call(void)
{
    pthread_mutex_lock(&s_mx);
    CHECK(!s_searching);
    CHECK(s_inited);
    pthread_mutex_unlock(&s_mx);
}
static int searching(void) { pthread_mutex_lock(&s_mx); int r = s_searching; pthread_mutex_unlock(&s_mx); return r; }
static void end_search(void) { pthread_mutex_lock(&s_mx); s_release = 1; pthread_cond_broadcast(&s_cv); pthread_mutex_unlock(&s_mx); }

int SDL_InitSubSystem(Uint32 flags)
{
    CHECK(flags == SDL_INIT_GAMECONTROLLER);
    struct timespec until;
    clock_gettime(CLOCK_REALTIME, &until);
    until.tv_sec += FAKE_LIMIT_S;
    pthread_mutex_lock(&s_mx);
    s_init_calls++;
    s_searching = 1;
    while (!s_release && pthread_cond_timedwait(&s_cv, &s_mx, &until) == 0) {}
    s_searching = 0;
    s_inited = 1;
    pthread_mutex_unlock(&s_mx);
    return 0;
}
Uint32 SDL_WasInit(Uint32 flags)
{
    if (flags == SDL_INIT_VIDEO) return flags;
    pthread_mutex_lock(&s_mx); const int on = s_inited; pthread_mutex_unlock(&s_mx);
    return on ? flags : 0;
}
SDL_bool SDL_SetHint(const char* name, const char* value)
{
    if (!strcmp(name, SDL_HINT_AUTO_UPDATE_JOYSTICKS)) snprintf(s_auto, sizeof s_auto, "%s", value);
    return SDL_TRUE;
}
int SDL_NumJoysticks(void) { joystick_call(); return 2; }
SDL_bool SDL_IsGameController(int i) { joystick_call(); return i < 2 ? SDL_TRUE : SDL_FALSE; }
SDL_JoystickID SDL_JoystickGetDeviceInstanceID(int i) { joystick_call(); return i; }
SDL_JoystickGUID SDL_JoystickGetDeviceGUID(int i) { joystick_call(); SDL_JoystickGUID g; memset(&g, i + 1, sizeof g); return g; }
SDL_GameController* SDL_GameControllerOpen(int i) { joystick_call(); return (SDL_GameController*)&s_pads[i]; }
void SDL_GameControllerClose(SDL_GameController* g) { (void)g; joystick_call(); }
SDL_bool SDL_GameControllerGetAttached(SDL_GameController* g) { (void)g; joystick_call(); return SDL_TRUE; }
const char* SDL_GameControllerName(SDL_GameController* g) { (void)g; joystick_call(); return "Fake"; }
SDL_GameControllerType SDL_GameControllerGetType(SDL_GameController* g) { (void)g; joystick_call(); return SDL_CONTROLLER_TYPE_XBOX360; }
SDL_bool SDL_GameControllerHasRumble(SDL_GameController* g) { (void)g; joystick_call(); return SDL_TRUE; }
SDL_bool SDL_GameControllerHasLED(SDL_GameController* g) { (void)g; joystick_call(); return SDL_FALSE; }
void SDL_GameControllerSetPlayerIndex(SDL_GameController* g, int i) { (void)g; (void)i; joystick_call(); }
int SDL_GameControllerRumble(SDL_GameController* g, Uint16 lo, Uint16 hi, Uint32 ms) { (void)g; (void)lo; (void)hi; (void)ms; joystick_call(); return 0; }
Uint8 SDL_GameControllerGetButton(SDL_GameController* g, SDL_GameControllerButton b)
{ joystick_call(); return g == (SDL_GameController*)&s_pads[0] && b == SDL_CONTROLLER_BUTTON_X; }
Sint16 SDL_GameControllerGetAxis(SDL_GameController* g, SDL_GameControllerAxis a) { (void)g; (void)a; joystick_call(); return 0; }
void SDL_GameControllerUpdate(void) { joystick_call(); }
int SDL_PeepEvents(SDL_Event* e, int n, SDL_eventaction a, Uint32 lo, Uint32 hi) { (void)e; (void)n; (void)a; (void)lo; (void)hi; joystick_call(); return 0; }

static Uint8 s_keys[SDL_NUM_SCANCODES];
const Uint8* SDL_GetKeyboardState(int* n) { if (n) *n = SDL_NUM_SCANCODES; return s_keys; }
SDL_Window* SDL_GetKeyboardFocus(void) { return (SDL_Window*)&s_keys; }
SDL_Window* SDL_GetMouseFocus(void) { return NULL; }
Uint32 SDL_GetMouseState(int* x, int* y) { if (x) *x = 0; if (y) *y = 0; return 0; }
Uint32 SDL_GetRelativeMouseState(int* x, int* y) { if (x) *x = 0; if (y) *y = 0; return 0; }
SDL_bool SDL_GetRelativeMouseMode(void) { return SDL_FALSE; }
int SDL_SetRelativeMouseMode(SDL_bool on) { (void)on; return 0; }
void SDL_Delay(Uint32 ms) { struct timespec t = { ms / 1000, (long)(ms % 1000) * 1000000 }; nanosleep(&t, NULL); }

/* ---- what the title sees ---------------------------------------------------------------------------------------- */
#define EA 0x1000u
static u32 be32(u32 ea) { const u8* p = vm_base + ea; return (u32)p[0] << 24 | (u32)p[1] << 16 | (u32)p[2] << 8 | p[3]; }
static u32 port_status(int port)   /* a new poll, then cellPadGetInfo2 */
{
    SDL_Delay(PAD_POLL_INTERVAL_MS + 2);
    CHECK(cellPadGetInfo2((CellPadInfo2*)(uintptr_t)EA) == CELL_OK);
    return be32(EA + (u32)offsetof(CellPadInfo2, port_status) + 4u * (u32)port);
}
static unsigned buttons(void)      /* port 0's, as polled */
{
    SDL_Delay(PAD_POLL_INTERVAL_MS + 2);
    CHECK(cellPadGetData(0, (CellPadData*)(uintptr_t)(EA + 0x400)) == CELL_OK);
    return s_host_state[0].buttons;
}

int main(int argc, char** argv)
{
    const char* mode = argc > 1 ? argv[1] : "";
    vm_base = mmap(NULL, 0x10000, PROT_READ | PROT_WRITE, MAP_PRIVATE | MAP_ANONYMOUS, -1, 0);
    CHECK(vm_base != MAP_FAILED);
    pad_set_players(2);   /* so port 1 says whether a controller is there */

    if (!strcmp(mode, "quick")) {   /* a healthy system: as before the patch, all there when cellPadInit returns */
        s_release = 1;
        CHECK(cellPadInit(7) == CELL_OK);
        CHECK(s_sdl_controllers[0] && s_sdl_controllers[1]);
        CHECK(port_status(1) == CELL_PAD_STATUS_CONNECTED);   /* the baseline, not a change */
        CHECK(!strcmp(s_auto, "1"));
        CHECK(cellPadEnd() == CELL_OK);
        puts("ok: a quick search: the controllers are there when cellPadInit returns");
        return 0;
    }

    CHECK(cellPadInit(7) == CELL_OK);
    CHECK(searching());   /* it returned before the search ended */
    if (!strcmp(mode, "exit")) {   /* leaving in the middle of it: the .sh gives it less time than the search */
        CHECK(cellPadEnd() == CELL_OK);
        CHECK(searching());
        puts("ok: cellPadEnd and the program's end do not wait for the search");
        return 0;
    }

    CHECK(!strcmp(s_auto, "0"));   /* SDL3's event loop keeps away from the joysticks too */
    CHECK(port_status(0) & CELL_PAD_STATUS_CONNECTED);
    CHECK(port_status(1) == CELL_PAD_STATUS_DISCONNECTED);
    CHECK(buttons() == 0 && s_host_state[0].analog_lx == 128 && s_host_state[0].analog_ry == 128);
    s_keys[SDL_SCANCODE_RETURN] = 1;
    CHECK(buttons() == CELL_PAD_CTRL_START);
    s_keys[SDL_SCANCODE_RETURN] = 0;
    CHECK(buttons() == 0);
    CHECK(cellPadSetActDirect(0, (CellPadActParam*)(uintptr_t)(EA + 0x800)) == CELL_OK);
    CHECK(cellPadEnd() == CELL_OK);
    CHECK(cellPadInit(7) == CELL_OK);
    CHECK(searching() && s_init_calls == 1);

    end_search();
    for (int i = 0; i < 1000 && !s_sdl_controllers[0]; i++) buttons();
    CHECK(s_sdl_controllers[0] && s_sdl_controllers[1]);
    CHECK(!strcmp(s_auto, "1"));
    CHECK(buttons() == CELL_PAD_CTRL_SQUARE);
    CHECK(port_status(1) == (CELL_PAD_STATUS_CONNECTED | CELL_PAD_STATUS_ASSIGN_CHANGES));   /* as if plugged in now */
    CHECK(port_status(1) == CELL_PAD_STATUS_CONNECTED);
    CHECK(cellPadEnd() == CELL_OK);
    puts("ok: a slow search: the title goes on with the keyboard, the controllers come when it ends");
    return 0;
}
